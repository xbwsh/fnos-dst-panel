import {computed,inject,onBeforeUnmount,ref,type Ref} from 'vue'
import type {ModTask,Workshop} from '../api'
import {usePanel} from '../stores/panel'
import {controlsKey} from './context'
import {activeTask,sendTask} from './tasks'

export interface Removal {
  id:string
  name:string
  manifest?:string
  reason:string
}

// Only the NAS owns the queue. Keep the user's version snapshot until the
// submission is acknowledged, and never replay a destructive request on timeout.
export function useRemovals(error:Ref<string>,notice:Ref<string>,label?:(id:string)=>string){
  const panel=usePanel(),controls=inject(controlsKey)!
  const library=computed<Workshop|undefined>(()=>panel.management?.workshop)
  const items=computed(()=>new Map(library.value?.items.map(m=>[m.id,m])))
  const name=(id:string)=>label?.(id)||items.value.get(id)?.name||id
  const submitting=ref(false)
  let gone=false
  onBeforeUnmount(()=>{gone=true})

  // Evaluate the same rules for the library and for historical retry targets.
  // Resolve the draft again at confirmation, even if the room snapshot is unchanged.
  function blockedIds(){
    const reasons=new Map<string,string>()
    for(const task of library.value?.tasks??[]){
      if(!activeTask(task))continue
      for(const id of task.reservedIds??[])reasons.set(id,'任务正在占用')
      if(task.mode==='remove')continue
      reasons.set(task.id,'任务正在占用')
      for(const dep of task.dependencies??[])reasons.set(dep.id,'任务正在占用')
    }
    const job=library.value?.job
    if(job?.stage==='running')for(const id of [job.id,job.rootId])reasons.set(id,'正在下载该模组')
    for(const room of [...panel.rooms,controls.modDraft()]){
      if(!room)continue
      for(const id of [...room.modsM??[],...room.modsC??[]])reasons.set(id,'房间或草稿正在引用')
    }
    return reasons
  }
  const blocked=computed(blockedIds)
  function removalBlock(id:string,manifest?:string,reasons=blocked.value){
    if(!library.value||panel.roomsStale||panel.sessionExpired)return '无法核对房间状态，请刷新后重试'
    const item=items.value.get(id)
    if(!item)return '已不在模组库中'
    if(manifest!==undefined&&(item.manifest??'')!==manifest)return '本地版本已变化，请重新确认'
    return library.value.queueError||reasons.get(id)||''
  }
  function retryRows(task:ModTask){
    if(task.mode!=='remove'||activeTask(task))return []
    return (task.entries??[]).filter(e=>e.state==='failed'||e.state==='cancelled').map(e=>({
      id:e.id,manifest:e.manifest,name:name(e.id),reason:removalBlock(e.id,e.manifest??'')
    }))
  }
  function retryLabel(task:ModTask){
    const count=retryRows(task).filter(row=>!row.reason).length
    if(!count)return ''
    return (task.entries?.some(e=>e.state==='cancelled')?'重新移除':'重试失败项')+' · '+count
  }
  function dependents(targets:Set<string>){
    return library.value?.items.filter(m=>!targets.has(m.id)&&m.requires?.some(id=>targets.has(id))).map(m=>m.id)??[]
  }
  async function submit(selection:Removal[],single=false,original?:ModTask){
    if(gone||submitting.value||panel.sessionExpired)return
    const rows=selection.filter(m=>!m.reason)
    if(!rows.length)return
    error.value=notice.value=''
    if(rows.length>256){error.value='一次最多移除 256 个模组，请分批选择。';return}
    const targets=new Set(rows.map(row=>row.id))
    const skipped=selection.filter(m=>m.reason)
    const deps=dependents(targets)
    const describe=(ids:string[])=>ids.map(id=>name(id)+'（'+id+'）').join('、')
    const message=['将删除本地文件，使用时需重新下载。',describe([...targets])]
    if(deps.length)message.push('以下模组依赖这些文件，移除后再启用时需要补齐前置。\n'+describe(deps))
    if(skipped.length)message.push('跳过 '+skipped.length+' 个模组',...skipped.map(m=>m.name+' · '+m.reason))
    if(rows.length>1)message.push('取消任务只会停止后续移除，已移除的模组不会恢复。')
    message.push('收到任务提交成功的提示后即可关闭面板。')
    const title=single?'移除模组 '+rows[0].id:'移除 '+rows.length+' 个模组'
    submitting.value=true
    try{
      if(!await controls.requestConfirm(title,message.join('\n'),single?'移除':'确认移除','error')||gone)return
      notice.value='正在核对模组版本和房间引用…'
      await panel.refresh()
      if(gone)return
      if(document.hidden||panel.roomsStale||!library.value)throw Error('无法核对模组和房间状态，请刷新后重新确认。')
      if(original&&!library.value.tasks?.some(t=>t.key===original.key&&t.mode==='remove'&&!activeTask(t)))
        throw Error('移除记录已变化，请刷新后重新确认。')
      const reasons=blockedIds()
      for(const row of rows){
        const reason=removalBlock(row.id,row.manifest??'',reasons)
        if(reason)throw Error(row.name+' · '+reason+'，未提交移除任务。')
        if(!/^[1-9]\d{0,19}$/.test(row.id)||!/^\d{0,20}$/.test(row.manifest??''))throw Error('模组 ID 或版本无效，请刷新后重试。')
      }
      if(dependents(targets).some(id=>!deps.includes(id)))throw Error('有新的模组依赖这些文件，请重新确认。')
      notice.value='正在提交移除任务，请稍候…'
      try{
        const receipt=await sendTask('submit','remove',rows.map(m=>m.id+':'+(m.manifest??'')).join(','))
        if(receipt?.protocol!==1||receipt.accepted!==true||typeof receipt.key!=='string'||!receipt.key.trim())
          throw Error('未收到有效的移除任务回执')
        notice.value='移除任务已提交，关闭面板后仍会继续执行。'
        return receipt.key as string
      }catch(e){
        throw Error((e as Error).message+'。请先核对任务中心的移除记录，避免重复提交。')
      }finally{
        if(panel.busy)await panel.refresh()
        await panel.refresh()
      }
    }catch(e){
      notice.value=''
      error.value=(e as Error).message
    }finally{submitting.value=false}
  }
  return {submitting,submit,retryRows,retryLabel,removalBlock}
}

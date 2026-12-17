import {computed,ref,watch} from 'vue'
import {defineStore} from 'pinia'
import {postRoom,type Room,type Workshop} from '../api'
import {usePanel} from '../stores/panel'
import {activeTask} from './tasks'

type References=Pick<Room,'modsM'|'modsC'>
export interface Removal {
  id:string
  name:string
  manifest?:string
  reason:string
}
interface Entry extends Removal {
  state:'待移除'|'移除中'|'已移除'|'已跳过'|'失败'
}
export function removalBlock(library:Workshop,id:string,used:boolean){
  if(used)return '房间或草稿正在引用'
  if(library.queueError)return library.queueError
  const active=(library.tasks??[]).filter(activeTask)
  if(active.some(t=>t.id===id||t.reservedIds?.includes(id)||t.dependencies?.some(d=>d.id===id)))return '任务正在占用'
  if(library.job?.stage==='running'||active.some(t=>t.state==='running'))return '请等待模组下载完成'
  return ''
}
function recheck(row:Removal,rooms:References[],library:Workshop,draft:References|null){
  const item=library.items.find(m=>m.id===row.id)
  if(!item)return '已不在模组库中'
  if(item.manifest!==row.manifest)return '本地版本已变化，请重新确认'
  const used=(r:References)=>!!(r.modsM?.includes(row.id)||r.modsC?.includes(row.id))
  return removalBlock(library,row.id,rooms.some(used)||!!draft&&used(draft))
}
function guardClose(event:BeforeUnloadEvent){
  event.preventDefault()
  event.returnValue=true
}

// This queue lives for the open panel, independent of the route. It never
// persists destructive requests or automatically replays them after refresh.
export const useRemovals=defineStore('mod-removals',()=>{
  const panel=usePanel()
  const running=ref(false)
  const entries=ref<Entry[]>([])
  const failed=computed(()=>entries.value.filter(row=>row.state==='失败'))
  const done=computed(()=>entries.value.filter(row=>row.state==='已移除').length)
  const skipped=computed(()=>entries.value.filter(row=>row.state==='已跳过').length)
  const current=computed(()=>entries.value.find(row=>row.state==='移除中'))
  watch(()=>panel.sessionExpired,expired=>{if(expired)entries.value=[]},{flush:'sync'})

  async function start(selection:Removal[],getDraft:()=>References|null){
    if(running.value||panel.sessionExpired||!selection.length)return
    running.value=true
    entries.value=selection.map(row=>({...row,state:row.reason?'已跳过':'待移除'}))
    window.addEventListener('beforeunload',guardClose)
    try{
      await panel.refresh()
      // A successful removal also returns a fresh room and library snapshot.
      // Check it as well as the live draft and any later poll before each write.
      let latest:{rooms:Room[],workshop:Workshop}|undefined
      for(const row of entries.value){
        if(panel.sessionExpired)break
        if(row.state!=='待移除')continue
        const library:Workshop|undefined=panel.management?.workshop
        const draft=getDraft()
        const blocked=panel.roomsStale||!library?'无法核对房间状态，请刷新后重试':
          recheck(row,panel.rooms,library,draft)||(latest&&recheck(row,latest.rooms,latest.workshop,draft))
        if(blocked){
          row.state='已跳过'
          row.reason=blocked
          continue
        }
        row.state='移除中'
        try{
          const data=await postRoom('workshop\nremove\n'+row.id)
          latest=Array.isArray(data.rooms)&&data.workshop?.items?data:undefined
          row.state='已移除'
        }catch(e){
          row.state='失败'
          row.reason=e instanceof Error?e.message:'移除失败，请核对模组库'
          latest=undefined
          if(!panel.sessionExpired)await panel.refresh()
        }
      }
      if(panel.busy)await panel.refresh()
      await panel.refresh()
    }finally{
      window.removeEventListener('beforeunload',guardClose)
      running.value=false
    }
  }
  return {running,entries,failed,done,skipped,current,start}
})

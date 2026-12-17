<script setup lang="ts">
import {computed,inject,onBeforeUnmount,ref,watch} from 'vue'
import {onBeforeRouteLeave} from 'vue-router'
import {NButton,NSelect,NTabs,NTab} from 'naive-ui'
import {Archive,Download,HardDrive,ShieldCheck,Upload,ArrowRightLeft,History,CalendarClock,LockKeyhole,LockKeyholeOpen} from '@lucide/vue'
import {usePanel} from '../stores/panel'
import {controlsKey} from '../management/context'
import {postRoom} from '../api'
import {panelFetch} from '../gateway'
import {confirmDiscard,usePageRefresh,useUnsavedChanges} from '../interactions'
import MoreActions from './MoreActions.vue'

interface Backup {id:string; at:number; bytes:number; auto:boolean; kind?:string; master:boolean; caves:boolean; broken?:boolean; damaged?:boolean;importIssue?:string;locked?:boolean}
interface Plan {hours:number;keep:number;next:number;rev:string;last?:number;message?:string;error?:string;failed?:boolean;repairable?:boolean}
const panel=usePanel(),controls=inject(controlsKey)!
const selected=ref<number>()
const room=computed(()=>panel.rooms.find(r=>r.id===selected.value)??panel.rooms[0])
const active=computed(()=>!!room.value?.phase&&room.value.phase!=='failed')
const backupPending=computed(()=>{
  const r=room.value
  return r&&active.value&&(r.phase!=='running'||r.caves&&r.cavesPhase!=null&&!['running','','failed'].includes(r.cavesPhase))
})
const rewindBlocked=computed(()=>{
  const r=room.value
  return !r||r.phase!=='running'||r.masterLogOnly||r.caves&&r.cavesPhase!=null&&r.cavesPhase!=='running'
})
const items=ref<Backup[]>([]),task=ref(''),message=ref(''),error=ref('')
const sending=ref(false),ready=ref(false),saving=ref(false),failed=ref(false)
const transfer=ref<''|'upload'|'submit'>('')
const transferError=ref('')
const transferLabel=computed(()=>transfer.value==='submit'?'正在提交导入，等待服务器确认…':'正在上传，请保持页面打开…')
const blocked=computed(()=>!!task.value||sending.value||!ready.value||!!transfer.value||saving.value)
const format=(bytes:number)=>bytes>=1073741824?(bytes/1073741824).toFixed(2)+' GiB':bytes>=1048576?(bytes/1048576).toFixed(1)+' MiB':Math.ceil(bytes/1024)+' KiB'
const stamp=(at:number)=>new Date(at*1000).toLocaleString('zh-CN',{hour12:false})
const when=(b:Backup)=>b.broken?'记录损坏':stamp(b.at)
const worlds=(b:Backup)=>b.master?(b.caves?'地面 + 洞穴':'仅地面'):'仅洞穴'
const kinds:Record<string,string>={manual:'手动备份',protect:'恢复前保护',scheduled:'定时备份',import:'外部导入',migration:'房间迁移',rollback:'回档前保护'}
const origin=(b:Backup)=>b.broken?'记录损坏':kinds[b.kind||'']||(b.auto?'恢复前保护':'手动备份')
const usage=computed(()=>{
  const groups=new Map<string,{count:number;bytes:number;missing:number}>()
  let total=0,locked=0,missing=0
  for(const b of items.value){
    const name=origin(b)
    const group=groups.get(name)??{count:0,bytes:0,missing:0}
    group.count++
    if(b.locked)locked++
    if(Number.isFinite(b.bytes)){total+=b.bytes;group.bytes+=b.bytes}
    else{missing++;group.missing++}
    groups.set(name,group)
  }
  return {total,locked,missing,groups:Array.from(groups,([name,g])=>({name,...g}))}
})
const tab=ref('list'),file=ref<HTMLInputElement>(),count=ref(1)
const plan=ref<Plan>(),baseline=ref<Plan>(),hours=ref(3),keep=ref(24)
const dirty=computed(()=>!!baseline.value&&(hours.value!==baseline.value.hours||keep.value!==baseline.value.keep))
const conflict=computed(()=>!!baseline.value&&plan.value?.rev!==baseline.value.rev)
const unreadable=computed(()=>!!plan.value?.error&&plan.value.repairable===false)
const notice=ref('')
watch(dirty,changed=>{if(changed)notice.value=''})
const summary=(p:Plan)=>p.error?'计划异常':p.hours?'每 '+p.hours+' 小时 · 保留 '+p.keep+' 份':'未启用'
const nextTime=(p:Plan)=>p.next?'下次 '+stamp(p.next):'等待首次调度'
function useLatest(){
  if(!plan.value)return
  baseline.value=plan.value
  hours.value=plan.value.hours
  keep.value=plan.value.keep
}
const discardPlan=()=>confirmDiscard(controls.requestConfirm,'备份计划')
async function resetPlan(){
  const r=room.value
  if(r&&dirty.value&&await discardPlan()&&current(r)&&!saving.value){useLatest();error.value=''}
}
async function chooseRoom(id:number){
  const r=room.value
  if(!r||id===r.id||saving.value||transfer.value)return
  if(dirty.value&&!await discardPlan())return
  if(current(r)&&panel.rooms.some(v=>v.id===id))selected.value=id
}
const snapshots=ref<{number:string;at:number;bytes:number}[]>([])
const from=ref<number>(),sources=ref<Backup[]>([]),sourceNote=ref('')
const others=computed(()=>panel.rooms.filter(r=>r.id!==room.value?.id))
const options=(ns:number[],label:(n:number)=>string)=>ns.map(value=>({value,label:label(value)}))
const retention=options(Array.from({length:50},(_,i)=>i+1),n=>n+' 份')
let version=0,timer:number|undefined,sourceSeq=0,disposed=false
let pending:Promise<void>|undefined
function scheduleRefresh(){
  clearTimeout(timer)
  if(!disposed)timer=window.setTimeout(()=>load(),task.value?1100:15000)
}
function load(op='list',key=''){
  if(disposed||transfer.value||!room.value)return Promise.resolve()
  if(pending)return pending
  const seq=++version
  pending=request(op,key,seq).finally(()=>{
    if(seq!==version)return
    pending=undefined
    sending.value=false
    scheduleRefresh()
  })
  return pending
}
async function request(op:string,key:string,seq:number){
  clearTimeout(timer)
  const r=room.value
  if(!r)return
  sending.value=true
  error.value=''
  try{
    const send=(action:string,id='')=>postRoom(['archive',r.id,r.rev,action,id].join('\n'))
    if(op!=='list'){
      notice.value=''
      try{await send(op,key)}
      catch(e){
        if(seq!==version)return
        error.value=(e as Error).message
      }
      if(seq!==version)return
    }
    const data=await send('list')
    if(seq!==version)return
    task.value=data.task
    message.value=data.message
    failed.value=!!data.failed
    items.value=data.items
    snapshots.value=data.snapshots||[]
    if(typeof data.schedule?.rev!=='string'||!data.schedule.rev)throw Error('无法读取计划版本，请确认面板已升级并刷新。')
    if(plan.value?.rev!==data.schedule.rev)notice.value=''
    plan.value=data.schedule
    const saved=!error.value&&(op==='schedule'||op==='repair')&&
      hours.value===plan.value?.hours&&keep.value===plan.value?.keep&&!plan.value?.error
    // Keep the draft's original version while polling. A newer plan must
    // never silently grant an old browser tab permission to overwrite it.
    if(!baseline.value||!dirty.value||saved)useLatest()
    ready.value=true
    if(saved)notice.value=op==='repair'?'备份计划已重建。':'备份计划已保存。'
    if(!error.value&&op==='migrate')tab.value='list'
  }catch(e){
    if(seq===version){error.value=(e as Error).message;ready.value=false}
  }
}
watch([()=>room.value?.id,()=>room.value?.rev],([id],[old])=>{
  version++;clearTimeout(timer);pending=undefined;sending.value=false
  ready.value=false
  notice.value=''
  if(id!==old){
    selected.value=id
    transferError.value=''
    items.value=[];task.value='';message.value='';failed.value=false;from.value=undefined
    plan.value=baseline.value=undefined
    count.value=1;snapshots.value=[]
  }
  void load()
},{immediate:true})
onBeforeUnmount(()=>{disposed=true;version++;sourceSeq++;clearTimeout(timer);uploadController?.abort()})
function current(r:{id:number;rev:string}){
  return !disposed&&room.value?.id===r.id&&room.value.rev===r.rev
}
async function savePlan(){
  const r=room.value,p=baseline.value
  if(!r||!p||blocked.value||conflict.value||unreadable.value||(!dirty.value&&!p.error))return
  const key=[hours.value,keep.value,p.rev].join(':')
  if(p.error){
    if(!await controls.requestConfirm('重建定时备份计划','「'+r.name+'」的原计划无法读取。将按当前选择重建计划，已有备份保持不变。','确认重建','warning'))return
  }else if(hours.value&&keep.value<p.keep){
    if(!await controls.requestConfirm('减少保留数量','「'+r.name+'」下次成功生成定时备份时，将只保留最近 '+keep.value+' 份未锁定的定时备份。请先锁定重要记录。','确认减少','warning'))return
  }
  if(!current(r)||conflict.value||plan.value?.rev!==p.rev||blocked.value||key!==[hours.value,keep.value,p.rev].join(':'))return
  saving.value=true
  try{await load(p.error?'repair':'schedule',key)}
  finally{saving.value=false}
}
async function lockBackup(b:Backup){
  const r=room.value
  if(!r||blocked.value)return
  if(b.locked&&!await controls.requestConfirm('解除备份锁定','「'+r.name+'」 · '+when(b)+'\n解锁后可以删除此备份。属于自动轮换的备份可能在下次清理时移除。','确认解锁','warning'))return
  if(current(r)&&!blocked.value&&items.value.some(v=>v.id===b.id&&v.locked===b.locked))void load(b.locked?'unlock':'lock',b.id)
}
async function askBackup(b:Backup,op:'restore'|'delete'){
  const r=room.value
  if(!r||blocked.value||(op==='delete'&&b.locked))return
  const restore=op==='restore'
  const body='「'+r.name+'」 · '+when(b)+'\n'+(restore?
    '将恢复'+worlds(b)+'的进度。当前进度会先自动备份，备份中没有的世界进度会被清除。房间配置和模组保持不变。':
    '永久删除这份本地备份，不影响当前世界进度。')
  if(await controls.requestConfirm(restore?'恢复世界进度':'删除备份',body,restore?'确认恢复':'永久删除','error')
    &&current(r)&&!blocked.value&&items.value.some(v=>v.id===b.id&&(restore?!v.broken&&!v.damaged&&!active.value:!v.locked)))void load(op,b.id)
}
let uploadController:AbortController|undefined
let leaveDecision:Promise<boolean>|undefined,submission:Promise<boolean>|undefined
useUnsavedChanges(()=>dirty.value||saving.value||!!transfer.value)
onBeforeRouteLeave(async()=>{
  if(leaveDecision)return false
  if(transfer.value==='upload'){
    const body='离开后将放弃本次上传，存档不会导入。'+(dirty.value?'备份计划的未保存修改也会丢失。':'')
    leaveDecision=controls.requestConfirm('放弃上传？',body,'放弃并离开','warning','继续上传')
    try{
      if(!await leaveDecision)return false
      uploadController?.abort()
      return true
    }finally{leaveDecision=undefined}
  }
  // A submitted import cannot be recalled. Wait for the daemon to acknowledge
  // ownership of the file, then let navigation proceed without waiting for extraction.
  if(transfer.value==='submit'&&!await submission)return false
  if(saving.value){await pending;if(error.value||dirty.value)return false}
  return !dirty.value||await discardPlan()
})
async function upload(){
  const input=file.value,r=room.value,f=input?.files?.[0]
  if(!input||!r||!f)return
  input.value=''
  if(!f.size||f.size>512*1024*1024){transferError.value='请选择非空且不超过 512 MiB 的压缩包';return}
  if(pending)await pending
  if(!current(r)||blocked.value){transferError.value='房间状态已变化，请重新选择存档。';return}
  transfer.value='upload';transferError.value=error.value=notice.value='';clearTimeout(timer)
  const controller=uploadController=new AbortController()
  const timeout=window.setTimeout(()=>controller.abort(),610000)
  let key=''
  let accepted=false
  try{
    const response=await panelFetch('/app/dstpanel/api/archive/upload',{method:'POST',headers:{'X-DST-Action':'rooms','Content-Type':'application/octet-stream'},body:f,redirect:'manual',signal:controller.signal})
    if(!response.headers.get('content-type')?.includes('application/json'))throw Error('上传失败，请检查登录状态和网关上传大小限制')
    const data=await response.json()
    if(!response.ok||typeof data.key!=='string'||!/^[a-f0-9]{32}$/.test(data.key))throw Error(data.error||'上传失败')
    clearTimeout(timeout)
    key=data.key
    // If the upload finishes with a leave prompt open, hold the ticket until
    // the decision is final. Never start the import behind that prompt.
    if((leaveDecision&&await leaveDecision)||controller.signal.aborted)return
    if(!current(r))throw Error('目标房间已变化，未导入')
    transfer.value='submit'
    submission=postRoom(['archive',r.id,r.rev,'import',key].join('\n')).then(result=>{
      if(current(r)){task.value=result.task||'导入';tab.value='list'}
      return true
    },e=>{
      if(current(r))transferError.value='未确认导入。'+(e as Error).message+'，请刷新备份记录后再试。'
      return false
    })
    accepted=await submission
  }catch(e){if(!disposed)transferError.value=controller.signal.aborted?'上传已中止，请重新选择存档。':(e as Error).message}
  finally{
    clearTimeout(timeout)
    uploadController=undefined
    submission=undefined
    transfer.value=''
    if(key&&!accepted){
      const rev=panel.rooms.find(v=>v.id===r.id)?.rev??r.rev
      // A lost connection or a ticket already claimed by a worker may reject
      // this cleanup. The inbox also expires abandoned uploads server-side.
      void postRoom(['archive',r.id,rev,'discard-upload',key].join('\n')).catch(()=>{})
    }
    if(accepted||!ready.value)void load()
    else scheduleRefresh()
  }
}
const source=computed(()=>others.value.find(v=>v.id===from.value))
const sourceReady=ref(false)
let sourcePending:Promise<void>|undefined
function readSource(){
  const r=source.value
  if(disposed||!r)return
  if(sourcePending)return sourcePending
  const seq=++sourceSeq
  sourceReady.value=false
  if(!sources.value.length)sourceNote.value='正在读取备份…'
  sourcePending=postRoom(['archive',r.id,r.rev,'list',''].join('\n')).then(data=>{
    if(seq!==sourceSeq)return
    sources.value=data.items.filter((b:Backup)=>!b.broken&&!b.damaged)
    sourceReady.value=true
    sourceNote.value=sources.value.length?'':'来源房间暂无可用备份，请先为它创建一份备份。'
  }).catch(e=>{
    if(seq===sourceSeq)sourceNote.value='来源备份读取失败，已暂停复制。'+(e as Error).message
  }).finally(()=>{if(seq===sourceSeq)sourcePending=undefined})
  return sourcePending
}
watch([from,()=>source.value?.rev],()=>{
  sourceSeq++;sourcePending=undefined;sourceReady.value=false
  sources.value=[];sourceNote.value=''
  if(!source.value)from.value=undefined
  else void readSource()
})
function refreshLists(){return Promise.all([load(),readSource()])}
usePageRefresh(async panelRequest=>{
  await panelRequest
  if(!disposed)await refreshLists()
})
async function migrate(b:Backup){
  const r=room.value,src=source.value
  if(!r||!src||!sourceReady.value||blocked.value)return
  if(!await controls.requestConfirm('复制存档到当前房间','从「'+src.name+'」复制 '+when(b)+' 的备份到「'+r.name+'」。两边现有进度均不改变。','复制备份'))return
  if(!current(r)||blocked.value||!sourceReady.value||source.value?.id!==src.id||source.value.rev!==src.rev||!sources.value.some(v=>v.id===b.id)){
    error.value='来源备份或目标房间已变化，请刷新后重试。'
    return
  }
  void load('migrate',src.id+':'+b.id)
}
async function rewind(){
  const r=room.value,n=count.value
  if(!r||rewindBlocked.value)return
  if(!await controls.requestConfirm('确认游戏回档','「'+r.name+'」会先备份磁盘上的进度，再向地面提交回退 '+n+' 次保存的请求。在线玩家可能断线，未保存的进度无法保留。','提交回档','error'))return
  if(!current(r)||blocked.value||rewindBlocked.value||r.runtimeRev!==room.value?.runtimeRev){
    error.value='世界状态已变化，请刷新后重新确认。'
    return
  }
  void load('rewind',String(n))
}
</script>
<template>
<div class="archives">
  <article v-if="!room"><h2>还没有房间</h2><p>请先在运行概览创建房间，然后导入存档或保存游戏进度。</p></article>
  <template v-else>
    <article class="summary">
      <div class="row">
        <div class="picker"><label>当前房间</label>
          <NSelect aria-label="选择房间" :disabled="!!transfer||saving" :value="room.id" :options="panel.rooms.map(r=>({label:r.name,value:r.id}))" @update:value="chooseRoom"/>
        </div>
        <div class="actions">
          <NButton :disabled="sending||!!transfer" @click="refreshLists()">刷新列表</NButton>
          <NButton type="primary" :disabled="blocked||backupPending" :loading="!!task" @click="load('create')">
            <template #icon><Archive :size="17"/></template>{{task?'正在'+task:'立即备份'}}
          </NButton>
        </div>
      </div>
      <div class="facts" v-if="plan">
        <div>
          <span><CalendarClock :size="16"/>备份计划</span>
          <strong :class="{warn:plan.error}">{{summary(plan)}}</strong>
          <small v-if="!plan.error">{{plan.hours?nextTime(plan):'可在「定时备份」中开启'}}</small>
        </div>
        <div>
          <span><HardDrive :size="16"/>压缩包占用</span>
          <strong>{{usage.missing?'已知 ':''}}{{format(usage.total)}}</strong>
          <small>共 {{items.length}} / 500 份<span v-if="usage.missing"> · {{usage.missing}} 份大小未知</span></small>
        </div>
        <div>
          <span><LockKeyhole :size="16"/>已锁定</span>
          <strong>{{usage.locked}} 份</strong>
          <small>不参与轮换，解锁后才可删除</small>
        </div>
      </div>
      <div v-if="plan?.error" role="alert" class="row issue">
        <span>{{plan.error}}</span>
        <NButton v-if="tab!=='plan'&&!unreadable" size="small" @click="tab='plan'">检查计划</NButton>
      </div>
      <p v-else-if="plan?.last" :class="{warn:plan.failed}">上次执行　{{stamp(plan.last)}} · {{plan.message}}</p>
      <p>{{active?'可备份已写入磁盘的进度。恢复备份需先正常停服。':'备份包含地面和洞穴已有进度，包括已停用的洞穴。'}} 不含房间配置、服务器令牌和模组文件。</p>
      <p v-if="items.length>=500" class="warn">已达到 500 份上限。手动备份、导入和迁移需要空位。定时和保护备份需要有同类未锁定的记录可供轮换。</p>
      <p v-if="error" role="alert" class="warn">{{error}}</p>
      <p v-else-if="transfer||task||(tab!=='plan'&&notice)||(!notice&&message&&message!==plan?.message)" role="status" :class="{warn:failed&&!transfer&&!task&&!notice}">{{transfer?transferLabel:task?'正在'+task+'，可离开此页面。':notice||message}}</p>
    </article>
    <NTabs v-model:value="tab" type="line" animated>
      <NTab name="list">本地备份 · {{items.length}}</NTab><NTab name="transfer">导入与迁移</NTab>
      <NTab name="history">游戏回档</NTab><NTab name="plan">定时备份</NTab>
    </NTabs>
    <article v-if="tab==='list'">
      <h2>备份记录</h2>
      <details v-if="items.length" class="usage">
        <summary>按来源查看空间占用</summary>
        <dl>
          <div v-for="g in usage.groups" :key="g.name">
            <dt>{{g.name}} · {{g.count}} 份</dt>
            <dd>{{g.missing===g.count?'大小未知':(g.missing?'已知 ':'')+format(g.bytes)}}</dd>
          </div>
        </dl>
        <small>按备份记录中的压缩包大小统计，不含临时文件。已锁定备份计入原来源。</small>
      </details>
      <p>恢复前会自动备份当前已有进度。锁定后不能删除该备份或所属房间，重要备份请另行下载留存。</p>
      <div v-if="!items.length" class="empty"><ShieldCheck :size="32"/>{{ready?'暂无备份，建议在更换模组前备份一次。':error?'暂时无法读取备份':'正在读取备份…'}}</div>
      <div v-for="b in items" :key="b.id" class="row record">
        <div>
          <div class="identity"><strong>{{when(b)}}</strong><span v-if="!b.broken" class="badge">{{origin(b)}}</span>
            <span v-if="b.locked" class="badge locked"><LockKeyhole :size="12"/>已锁定</span>
          </div>
          <small v-if="!b.broken"><span>{{worlds(b)}}</span> · {{format(b.bytes)}}</small>
          <small v-else>无法读取备份信息，已禁用恢复。</small>
          <template v-if="!b.broken">
            <small v-if="b.damaged" class="warn">备份校验失败，已禁用恢复和迁移。{{b.importIssue}}</small>
            <small v-else-if="b.importIssue" class="warn">仅打包 · 无法重新导入 · {{b.importIssue}}</small>
            <small v-else-if="b.importIssue===''">可重新导入</small>
            <small v-else class="warn">旧版备份 · 尚未检查导入兼容性</small>
          </template>
        </div>
        <div class="actions">
          <NButton v-if="!b.broken" size="small" :disabled="blocked" title="核对 SHA-256 和导入兼容性" @click="load('check',b.id)">校验备份</NButton>
          <NButton size="small" :disabled="blocked" @click="lockBackup(b)">
            <template #icon><LockKeyholeOpen v-if="b.locked" :size="14"/><LockKeyhole v-else :size="14"/></template>
            {{b.locked?'解锁':'锁定'}}
          </NButton>
          <a :href="'/app/dstpanel/backup/'+room.id+'/'+b.id" download><Download :size="16"/>下载</a>
          <MoreActions label="更多备份操作" action="删除备份" :disabled="blocked||b.locked" @select="askBackup(b,'delete')"/>
          <NButton size="small" :disabled="active||blocked||b.broken||b.damaged" @click="askBackup(b,'restore')">恢复</NButton>
        </div>
      </div>
    </article>
    <template v-else-if="tab==='transfer'">
      <article>
        <div class="row"><h2><Upload/> 导入压缩包</h2>
          <input ref="file" hidden type="file" accept=".zip,.tar.gz,.tgz" @change="upload"/>
          <NButton type="primary" :disabled="blocked" :loading="!!transfer" @click="file?.click()">{{transfer==='upload'?'正在上传':transfer==='submit'?'正在提交导入':'选择存档'}}</NButton>
        </div>
        <p v-if="transferError" role="alert" class="warn">{{transferError}}</p>
        <p>支持 ZIP、tar.gz，最大 512 MiB。请打包一个房间，保留 Master/save 或 Caves/save 目录结构。</p>
        <p>仅将世界进度添加到「{{room.name}}」的本地备份。请核对世界范围和模组，停服后点击「恢复」生效。</p>
      </article>
      <article>
        <div class="row"><h2><ArrowRightLeft/> 从其他房间复制</h2>
          <div class="picker" v-if="others.length"><NSelect v-model:value="from" placeholder="选择来源房间" aria-label="来源房间" :options="others.map(r=>({label:r.name,value:r.id}))"/></div>
        </div>
        <p>{{!others.length?'创建第二个房间后即可在房间间迁移存档。':sourceNote||'复制所选备份到「'+room.name+'」，保留原房间。需要在本地备份中恢复才能生效。'}}</p>
        <div v-for="b in sources" :key="b.id" class="row record"><div><strong>{{when(b)}}</strong><small>{{worlds(b)}} · {{format(b.bytes)}}</small></div><NButton :disabled="blocked||!sourceReady" @click="migrate(b)">复制到当前房间</NButton></div>
      </article>
    </template>
    <article v-else-if="tab==='history'">
      <div class="row"><h2><History/> 游戏回档</h2>
        <div class="picker"><NSelect aria-label="回退次数" v-model:value="count" :options="options([1,2,3,4,5,6,7,8,9,10],n=>'回退 '+n+' 次保存')"/>
        <NButton type="error" secondary :disabled="blocked||rewindBlocked" @click="rewind">游戏回档</NButton></div>
      </div>
      <p v-if="room.caves&&room.cavesPhase!=null&&room.cavesPhase!=='running'" class="notice">此房间启用了洞穴。请先启动地面和洞穴，等两个世界都就绪后再回档。</p>
      <p>所有启用的世界运行且地面控制台就绪后可用。回档前会自动备份已落盘进度。下方时间仅供参考，游戏按保存次数和最近保存时间决定回档位置。</p>
      <div v-if="!snapshots.length" class="empty">暂未识别到地面快照，请确认世界已保存。</div>
      <div v-for="s in snapshots" :key="s.number" class="row record"><strong>{{stamp(s.at)}}</strong><small>地面快照 #{{s.number}} · {{format(s.bytes)}}</small></div>
    </article>
    <article v-else-if="plan&&!unreadable" class="backup-plan">
      <h2><CalendarClock/> 定时备份</h2>
      <p>按房间独立执行，无需打开面板。存档没有变化时跳过本次定时备份。</p>
      <div v-if="conflict" role="alert" class="row issue">
        <span>计划已在其他页面更改，当前草稿尚未保存。请载入最新计划后重新调整。</span>
        <NButton size="small" :disabled="!ready||sending||!!transfer" @click="resetPlan">载入最新计划</NButton>
      </div>
      <p v-else-if="plan.error" class="warn">下方是重建草稿，确认重建前不会执行。原计划文件会保留。</p>
      <div class="settings">
        <label>备份间隔<NSelect aria-label="备份间隔" v-model:value="hours" :disabled="conflict||saving||!!transfer" :options="options([0,1,3,6,12,24],n=>n?'每 '+n+' 小时':'关闭')"/></label>
        <label>保留数量<NSelect aria-label="保留数量" v-model:value="keep" :disabled="conflict||saving||!!transfer" :options="retention" :virtual-scroll="false"/></label>
      </div>
      <dl class="policy">
        <div><dt>定时备份</dt><dd>{{hours?'保留最近 '+keep+' 份':'关闭后保留现有记录'}}</dd></div>
        <div><dt>恢复前保护、回档前保护</dt><dd>各保留最近 5 份</dd></div>
        <div><dt>手动、导入、迁移、已锁定</dt><dd>不自动清理</dd></div>
      </dl>
      <small>新备份写入并通过校验后才清理同类旧记录。锁定的备份不占轮换名额，仍计入房间总数。</small>
      <div class="actions plan-actions">
        <span v-if="notice&&!saving" role="status">{{notice}}</span>
        <span v-else-if="dirty&&!saving&&!conflict" class="warn">{{error||'有未保存的更改'}}</span>
        <NButton :disabled="!dirty||conflict||saving||!!transfer" @click="resetPlan">取消修改</NButton>
        <NButton type="primary" :disabled="blocked||conflict||(!dirty&&!plan.error)" :loading="saving" @click="savePlan">{{saving?'正在保存':plan.error?'重建计划':'保存计划'}}</NButton>
      </div>
    </article>
  </template>
</div>
</template>
<style scoped>
h2{display:flex;align-items:center;gap:9px}
h2 svg{width:20px;color:var(--accent)}
.settings{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,220px),1fr));gap:16px;margin:22px 0}
.settings label{display:grid;gap:8px}
.archives{display:grid;gap:16px;grid-template-columns:minmax(0,1fr)}
.summary{background:color-mix(in srgb,var(--accent) 5%,var(--card))}
.facts,.usage dl{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,200px),1fr));gap:14px 20px}
.facts{margin-top:18px;padding:16px 0;border-block:1px solid var(--line)}
.facts>div>span,.locked{display:flex;align-items:center;gap:6px}
.facts>div>span{font-size:13px;color:var(--sub)}
.facts strong{display:block;font-size:18px;margin-top:4px;font-variant-numeric:tabular-nums}
.row,.picker,.actions,.identity,a{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
.row{justify-content:space-between;gap:16px}
.row>.actions{margin-left:auto;justify-content:flex-end}
.plan-actions{justify-content:flex-end;border-top:1px solid var(--line);padding-top:16px;margin-top:18px}
.plan-actions>span{margin-right:auto;font-size:14px;overflow-wrap:anywhere}
.picker{width:min(100%,360px)}
.picker :deep(.n-select){flex:1;min-width:130px}
.usage,.issue,.policy{border-radius:var(--dst-radius-group);padding:12px 16px;margin:12px 0;background:var(--bg)}
.usage summary{cursor:pointer;color:var(--accent);font-size:14px}
.usage dl{margin:10px 0 6px}
.usage dd{text-align:start;font-weight:600}
.policy div{display:flex;align-items:center;gap:4px 16px;flex-wrap:wrap;justify-content:space-between;padding:8px 0}
.policy div+div{border-top:1px solid var(--line)}
.issue{background:color-mix(in srgb,var(--warn) 9%,var(--card));color:var(--warn)}
p,small,.empty{color:var(--sub)}
.warn{color:var(--warn)}
.record{padding:18px 0;border-top:1px solid var(--line)}
.record:last-child{padding-bottom:0}
article>p{margin:12px 0}
.summary p:last-child{margin-bottom:0}
small{display:block;margin-top:5px}
.badge{font-size:12px;padding:3px 9px;border-radius:var(--dst-radius-pill);background:color-mix(in srgb,var(--accent) 9%,transparent)}
a,.badge,[role=status]:not(.warn){color:var(--accent)}
a{gap:5px;font-size:14px;margin-right:6px}
.empty{display:grid;justify-items:center;text-align:center;gap:12px;padding:44px 0}
@media(max-width:580px){
  .facts{grid-template-columns:repeat(2,minmax(0,1fr))}
  .facts>div:first-child{grid-column:1/-1}
  .facts strong{font-size:16px}
  .actions{gap:8px}
  .plan-actions>span{flex-basis:100%}
}
</style>

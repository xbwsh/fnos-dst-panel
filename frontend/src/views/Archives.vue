<script setup lang="ts">
import {computed,inject,onBeforeUnmount,ref,watch} from 'vue'
import {NButton,NSelect,NTabs,NTab} from 'naive-ui'
import {Archive,Download,HardDrive,ShieldCheck,Upload,ArrowRightLeft,History,CalendarClock} from '@lucide/vue'
import {usePanel} from '../stores/panel'
import {controlsKey} from '../management/context'
import {postRoom} from '../api'
import {panelFetch} from '../gateway'

interface Backup {id:string; at:number; bytes:number; auto:boolean; kind?:string; master:boolean; caves:boolean; broken?:boolean; importIssue?:string}
interface Plan {hours:number;keep:number;next:number;last?:number;message?:string}
const panel=usePanel(),controls=inject(controlsKey)!
const selected=ref<number>()
const room=computed(()=>panel.rooms.find(r=>r.id===selected.value)??panel.rooms[0])
const active=computed(()=>!!room.value?.phase&&room.value.phase!=='failed')
const items=ref<Backup[]>([]),task=ref(''),message=ref(''),error=ref('')
const sending=ref(false),ready=ref(false),uploading=ref(false)
const blocked=computed(()=>!!task.value||sending.value||!ready.value||uploading.value)
const total=computed(()=>items.value.reduce((n,b)=>n+(b.bytes||0),0))
const format=(bytes:number)=>bytes>=1048576?(bytes/1048576).toFixed(1)+' MiB':Math.ceil(bytes/1024)+' KiB'
const stamp=(at:number)=>new Date(at*1000).toLocaleString('zh-CN',{hour12:false})
const when=(b:Backup)=>b.broken?'记录损坏':stamp(b.at)
const worlds=(b:Backup)=>b.master?(b.caves?'地面 + 洞穴':'仅地面'):'仅洞穴'
const kinds:Record<string,string>={manual:'手动备份',protect:'恢复前保护',scheduled:'定时备份',import:'外部导入',migration:'房间迁移',rollback:'回档前保护'}
const tab=ref('list'),file=ref<HTMLInputElement>(),count=ref(1)
const plan=ref<Plan>({hours:0,keep:7,next:0}),hours=ref(0),keep=ref(7)
const dirty=computed(()=>hours.value!==plan.value.hours||keep.value!==plan.value.keep)
const snapshots=ref<{number:string;at:number;bytes:number}[]>([])
const from=ref<number>(),sources=ref<Backup[]>([]),sourceNote=ref('')
const others=computed(()=>panel.rooms.filter(r=>r.id!==room.value?.id))
const options=(ns:number[],label:(n:number)=>string)=>ns.map(value=>({value,label:label(value)}))
let version=0,timer:number|undefined,sourceSeq=0,disposed=false
async function load(op='list',key=''){
  clearTimeout(timer)
  const r=room.value,seq=++version
  if(!r||uploading.value)return
  sending.value=true
  error.value=''
  try{
    const send=(action:string,id='')=>postRoom(['archive',r.id,r.rev,action,id].join('\n'))
    if(op!=='list')await send(op,key)
    const data=await send('list')
    if(seq!==version)return
    task.value=data.task
    message.value=data.message
    items.value=data.items
    snapshots.value=data.snapshots||[]
    if(data.schedule){
      if(!ready.value||!dirty.value||op==='schedule'){
        hours.value=data.schedule.hours;keep.value=data.schedule.keep
      }
      plan.value=data.schedule
    }
    ready.value=true
    if(op==='import'||op==='migrate')tab.value='list'
  }catch(e){
    if(seq===version){error.value=(e as Error).message;ready.value=false}
  }finally{
    if(seq===version){
      sending.value=false
      if(!error.value)timer=window.setTimeout(()=>load(),task.value?1100:15000)
    }
  }
}
watch(()=>[room.value?.id,room.value?.rev].join('/'),()=>{
  ready.value=false;items.value=[];task.value='';message.value='';from.value=undefined
  count.value=1;snapshots.value=[];sources.value=[];sourceNote.value=''
  void load()
},{immediate:true})
onBeforeUnmount(()=>{disposed=true;version++;sourceSeq++;clearTimeout(timer)})
function current(r:{id:number;rev:string}){
  return !disposed&&room.value?.id===r.id&&room.value.rev===r.rev
}
async function askBackup(b:Backup,op:'restore'|'delete'){
  const r=room.value
  if(!r)return
  const restore=op==='restore'
  const body='「'+r.name+'」 · '+when(b)+'\n'+(restore?
    '将恢复'+worlds(b)+'的进度。当前进度会先自动备份，备份中没有的世界进度会被清除。房间配置和模组保持不变。':
    '永久删除这份本地备份，不影响当前世界进度。')
  if(await controls.requestConfirm(restore?'恢复世界进度':'删除备份',body,restore?'确认恢复':'永久删除','error')
    &&current(r)&&!task.value)void load(op,b.id)
}
async function upload(){
  const input=file.value,r=room.value,f=input?.files?.[0]
  if(!input||!r||!f)return
  input.value=''
  if(!f.size||f.size>512*1024*1024){error.value='请选择非空且不超过 512 MiB 的压缩包';return}
  uploading.value=true;error.value='';clearTimeout(timer)
  try{
    const response=await panelFetch('/app/dstpanel/api/archive/upload',{method:'POST',headers:{'X-DST-Action':'rooms','Content-Type':'application/octet-stream'},body:f,redirect:'manual',signal:AbortSignal.timeout(610000)})
    if(!response.headers.get('content-type')?.includes('application/json'))throw Error('上传失败，请检查登录状态和网关上传大小限制')
    const data=await response.json()
    if(!response.ok||!data.key)throw Error(data.error||'上传失败')
    if(!current(r))throw Error('目标房间已变化，未导入')
    uploading.value=false
    await load('import',data.key)
  }catch(e){if(!disposed)error.value=(e as Error).message}
  finally{uploading.value=false}
}
async function readSource(){
  const seq=++sourceSeq,r=others.value.find(v=>v.id===from.value)
  sources.value=[];sourceNote.value=''
  if(!r)return
  sourceNote.value='正在读取备份…'
  try{
    const data=await postRoom(['archive',r.id,r.rev,'list',''].join('\n'))
    if(seq!==sourceSeq)return
    sources.value=data.items.filter((b:Backup)=>!b.broken)
    sourceNote.value=sources.value.length?'':'来源房间暂无可用备份，请先为它创建一份备份。'
  }catch(e){if(seq===sourceSeq)sourceNote.value=(e as Error).message}
}
watch(from,readSource)
async function migrate(b:Backup){
  const r=room.value,src=others.value.find(s=>s.id===from.value)
  if(r&&src&&await controls.requestConfirm('复制存档到当前房间','从「'+src.name+'」复制 '+when(b)+' 的备份到「'+r.name+'」。两边现有进度均不改变。','复制备份')&&current(r))void load('migrate',src.id+':'+b.id)
}
async function rewind(){
  const r=room.value,n=count.value
  if(r&&await controls.requestConfirm('确认游戏回档','「'+r.name+'」会先备份磁盘上的进度，再向地面提交回退 '+n+' 次保存的请求。在线玩家可能断线，未保存的进度无法保留。','提交回档','error')&&current(r))void load('rewind',String(n))
}
</script>
<template>
<div class="archives">
  <article v-if="!room"><h2>还没有房间</h2><p>请先在运行概览创建房间，然后导入存档或保存游戏进度。</p></article>
  <template v-else>
    <article class="summary">
      <div class="row">
        <div class="picker"><label>当前房间</label>
          <NSelect aria-label="选择房间" :disabled="uploading" :value="room.id" :options="panel.rooms.map(r=>({label:r.name,value:r.id}))" @update:value="selected=$event"/>
        </div>
        <div class="actions">
          <NButton :disabled="sending||uploading" @click="load()">刷新列表</NButton>
          <NButton type="primary" :disabled="blocked||(active&&room.phase!=='running')" :loading="!!task" @click="load('create')">
            <template #icon><Archive :size="17"/></template>{{task?'正在'+task:'立即备份'}}
          </NButton>
        </div>
      </div>
      <p>{{active?'可备份已写入磁盘的进度。恢复备份需先正常停服。':'备份包含地面和洞穴已有进度，包括已停用的洞穴。'}} 不含房间配置、服务器令牌和模组文件。</p>
      <p v-if="items.length>=500" class="warn">已达到 500 份上限。手动备份、导入、迁移和保护备份需要空位，请先下载并清理旧备份。定时任务只能轮换已有的定时备份。</p>
      <p v-if="error" role="alert" class="warn">{{error}}</p>
      <p v-else-if="uploading||task||message" role="status">{{uploading?'正在上传，请保持页面打开…':task?'正在'+task+'，可离开此页面。':message}}</p>
    </article>
    <NTabs v-model:value="tab" type="line" animated>
      <NTab name="list">本地备份 · {{items.length}}</NTab><NTab name="transfer">导入与迁移</NTab>
      <NTab name="history">游戏回档</NTab><NTab name="plan">定时备份</NTab>
    </NTabs>
    <article v-if="tab==='list'">
      <div class="row"><h2>备份记录</h2><span class="size"><HardDrive :size="16"/> {{format(total)}}</span></div>
      <p>恢复前会自动备份当前已有进度。删除房间会一并删除本地备份，请提前下载留存。</p>
      <div v-if="!items.length" class="empty"><ShieldCheck :size="32"/>{{ready?'暂无备份，建议在更换模组前备份一次。':error?'暂时无法读取备份':'正在读取备份…'}}</div>
      <div v-for="b in items" :key="b.id" class="row record">
        <div>
          <div class="identity"><strong>{{when(b)}}</strong><span v-if="!b.broken" class="badge">{{kinds[b.kind||'']||(b.auto?'恢复前保护':'手动备份')}}</span></div>
          <small v-if="!b.broken"><span>{{worlds(b)}}</span> · {{format(b.bytes)}}</small>
          <small v-else>无法读取备份信息，已禁用恢复。</small>
          <template v-if="!b.broken">
            <small v-if="b.importIssue" class="warn">仅打包 · 无法重新导入 · {{b.importIssue}}</small>
            <small v-else-if="b.importIssue===''">可重新导入</small>
            <small v-else class="warn">旧版备份 · 尚未检查导入兼容性</small>
          </template>
        </div>
        <div class="actions">
          <NButton v-if="!b.broken&&b.importIssue==null" size="small" :disabled="blocked" @click="load('check',b.id)">检查导入</NButton>
          <a :href="'/app/dstpanel/backup/'+room.id+'/'+b.id" download><Download :size="16"/>下载</a>
          <NButton size="small" :disabled="active||blocked||b.broken" @click="askBackup(b,'restore')">恢复</NButton>
          <NButton size="small" type="error" secondary :disabled="blocked" @click="askBackup(b,'delete')">删除</NButton>
        </div>
      </div>
    </article>
    <template v-else-if="tab==='transfer'">
      <article>
        <div class="row"><h2><Upload/> 导入压缩包</h2>
          <input ref="file" hidden type="file" accept=".zip,.tar.gz,.tgz" @change="upload"/>
          <NButton type="primary" :disabled="blocked" :loading="uploading" @click="file?.click()">选择存档</NButton>
        </div>
        <p>支持 ZIP、tar.gz，最大 512 MiB。请打包一个房间，保留 Master/save 或 Caves/save 目录结构。</p>
        <p>仅将世界进度添加到「{{room.name}}」的本地备份。请核对世界范围和模组，停服后点击「恢复」生效。</p>
      </article>
      <article>
        <div class="row"><h2><ArrowRightLeft/> 从其他房间复制</h2>
          <div class="picker" v-if="others.length"><NSelect v-model:value="from" placeholder="选择来源房间" aria-label="来源房间" :options="others.map(r=>({label:r.name,value:r.id}))"/></div>
        </div>
        <p>{{!others.length?'创建第二个房间后即可在房间间迁移存档。':sourceNote||'复制所选备份到「'+room.name+'」，保留原房间。需要在本地备份中恢复才能生效。'}}</p>
        <div v-for="b in sources" :key="b.id" class="row record"><div><strong>{{when(b)}}</strong><small>{{worlds(b)}} · {{format(b.bytes)}}</small></div><NButton :disabled="blocked" @click="migrate(b)">复制到当前房间</NButton></div>
      </article>
    </template>
    <article v-else-if="tab==='history'">
      <div class="row"><h2><History/> 游戏回档</h2>
        <div class="picker"><NSelect aria-label="回退次数" v-model:value="count" :options="options([1,2,3,4,5,6,7,8,9,10],n=>'回退 '+n+' 次保存')"/>
        <NButton type="error" secondary :disabled="blocked||room.phase!=='running'" @click="rewind">游戏回档</NButton></div>
      </div>
      <p>房间运行且地面控制台就绪后可用。回档前会自动备份已落盘进度。下方时间仅供参考，游戏按保存次数和最近保存时间决定回档位置。</p>
      <div v-if="!snapshots.length" class="empty">暂未识别到地面快照，请确认世界已保存。</div>
      <div v-for="s in snapshots" :key="s.number" class="row record"><strong>{{stamp(s.at)}}</strong><small>地面快照 #{{s.number}} · {{format(s.bytes)}}</small></div>
    </article>
    <article v-else>
      <div class="row"><h2><CalendarClock/> 定时备份</h2><NButton type="primary" :disabled="blocked||!dirty" @click="load('schedule',hours+':'+keep)">保存计划</NButton></div>
      <p>按房间独立执行，无需打开面板。只清理超出保留数量的定时备份，不会删除手动、导入或保护备份。</p>
      <div class="settings">
        <label>备份间隔<NSelect aria-label="备份间隔" v-model:value="hours" :options="options([0,1,3,6,12,24],n=>n?'每 '+n+' 小时':'关闭')"/></label>
        <label>保留数量<NSelect aria-label="保留数量" v-model:value="keep" :options="options([1,3,5,7,10,14,20,30,50],n=>n+' 份')"/></label>
      </div>
      <p>下次计划　{{plan.hours?stamp(plan.next):'未启用'}}</p><p v-if="plan.last">上次执行　{{stamp(plan.last)}} · {{plan.message}}</p>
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
.row,.picker,.actions,.identity,.size,a{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
.row{justify-content:space-between;gap:16px}
.picker{width:min(100%,360px)}
.picker :deep(.n-select){flex:1;min-width:130px}
p,small,.size,.empty{color:var(--sub)}
.warn{color:var(--warn)}
.record{padding:18px 0;border-top:1px solid var(--line)}
.record:last-child{padding-bottom:0}
article>p{margin:12px 0}
.summary p:last-child{margin-bottom:0}
small{display:block;margin-top:5px}
.badge{font-size:12px;padding:3px 9px;border-radius:var(--dst-radius-pill);background:color-mix(in srgb,var(--accent) 9%,transparent)}
a,.badge,[role=status]{color:var(--accent)}
a{gap:5px;font-size:14px;margin-right:6px}
.empty{display:grid;justify-items:center;text-align:center;gap:12px;padding:44px 0}
</style>

<script setup lang="ts">
import {computed,inject,onBeforeUnmount,ref,watch} from 'vue'
import {NButton,NSelect} from 'naive-ui'
import {Archive,Download,HardDrive,ShieldCheck} from '@lucide/vue'
import {usePanel} from '../stores/panel'
import {controlsKey} from '../management/context'
import {postRoom} from '../api'

interface Backup {id:string; at:number; bytes:number; auto:boolean; master:boolean; caves:boolean; broken?:boolean}
const panel=usePanel(),controls=inject(controlsKey)!
const selected=ref<number>()
const room=computed(()=>panel.rooms.find(r=>r.id===selected.value)??panel.rooms[0])
const active=computed(()=>!!room.value?.phase&&room.value.phase!=='failed')
const items=ref<Backup[]>([]),task=ref(''),message=ref(''),error=ref('')
const sending=ref(false),ready=ref(false)
const blocked=computed(()=>!!task.value||sending.value||!ready.value)
const total=computed(()=>items.value.reduce((n,b)=>n+(b.bytes||0),0))
const format=(bytes:number)=>bytes>=1048576?(bytes/1048576).toFixed(1)+' MiB':Math.ceil(bytes/1024)+' KiB'
const when=(b:Backup)=>b.broken?'记录损坏':new Date(b.at*1000).toLocaleString('zh-CN',{hour12:false})
const worlds=(b:Backup)=>b.master?(b.caves?'地面 + 洞穴':'仅地面'):'仅洞穴'
let version=0,timer:number|undefined
async function load(op='list',key=''){
  clearTimeout(timer)
  const r=room.value,seq=++version
  if(!r)return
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
    ready.value=true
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
  ready.value=false;items.value=[];task.value='';message.value=''
  void load()
},{immediate:true})
onBeforeUnmount(()=>{version++;clearTimeout(timer)})
async function askBackup(b:Backup,op:'restore'|'delete'){
  const r=room.value
  if(!r)return
  const restore=op==='restore'
  const body='「'+r.name+'」 · '+when(b)+'\n'+(restore?
    '将恢复'+worlds(b)+'的进度。当前进度会先自动备份，备份中没有的世界进度会被清除。房间配置和模组保持不变。':
    '永久删除这份本地备份，不影响当前世界进度。')
  if(await controls.requestConfirm(restore?'恢复世界进度':'删除备份',body,restore?'确认恢复':'永久删除','error')
    &&r.id===room.value?.id&&r.rev===room.value.rev&&!task.value)void load(op,b.id)
}
</script>
<template>
<div class="archives">
  <article v-if="!room"><h2>还没有房间</h2><p>请先在运行概览创建房间，进入游戏保存进度后再来备份。</p></article>
  <template v-else>
    <article class="summary">
      <div class="row">
        <div class="picker"><label>选择房间</label>
          <NSelect aria-label="选择房间" :value="room.id" :options="panel.rooms.map(r=>({label:r.name,value:r.id}))" @update:value="selected=$event"/>
        </div>
        <div class="actions">
          <NButton :disabled="sending" @click="load()">刷新列表</NButton>
          <NButton type="primary" :disabled="active||blocked" :loading="!!task" @click="load('create')">
            <template #icon><Archive :size="17"/></template>{{task?'正在'+task:'立即备份'}}
          </NButton>
        </div>
      </div>
      <p v-if="active" class="warn">请先正常停止房间，再备份或恢复。已有备份仍可下载。</p>
      <p v-else>一并保存地面和洞穴已有进度，包括已停用的洞穴。备份不含房间配置、服务器令牌和模组文件。</p>
      <p v-if="error" role="alert" class="warn">{{error}}</p>
      <p v-else-if="task||message" role="status">{{task?'正在'+task+'，可离开此页面，完成前请勿启动房间。':message}}</p>
    </article>
    <article>
      <div class="row"><h2>本地备份 · {{items.length}}</h2><span class="size"><HardDrive :size="16"/> {{format(total)}}</span></div>
      <p>恢复前会自动备份当前已有进度。删除房间会一并删除本地备份，请提前下载留存。</p>
      <div v-if="!items.length" class="empty"><ShieldCheck :size="32"/>{{ready?'暂无备份，建议在更换模组前备份一次。':error?'暂时无法读取备份':'正在读取备份…'}}</div>
      <div v-for="b in items" :key="b.id" class="row record">
        <div>
          <div class="identity"><strong>{{when(b)}}</strong><span v-if="!b.broken" class="badge">{{b.auto?'恢复前自动备份':'手动备份'}}</span></div>
          <small v-if="!b.broken"><span>{{worlds(b)}}</span> · {{format(b.bytes)}}</small>
          <small v-else>无法读取备份信息，已禁用恢复。</small>
        </div>
        <div class="actions">
          <a :href="'/app/dstpanel/backup/'+room.id+'/'+b.id" download><Download :size="16"/>下载</a>
          <NButton size="small" :disabled="active||blocked||b.broken" @click="askBackup(b,'restore')">恢复</NButton>
          <NButton size="small" type="error" secondary :disabled="blocked" @click="askBackup(b,'delete')">删除</NButton>
        </div>
      </div>
    </article>
  </template>
</div>
</template>
<style scoped>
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

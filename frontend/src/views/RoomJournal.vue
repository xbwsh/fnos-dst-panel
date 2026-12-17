<script setup lang="ts">
import {computed,onBeforeUnmount,ref,watch} from 'vue'
import {NButton,NDrawer,NDrawerContent,NSelect,NTab,NTabs,NTag} from 'naive-ui'
import {runtime,type JournalRecord,type JournalSource,type Operation,type Room} from '../api'
import {usePageRefresh} from '../interactions'
import {sourceNames} from '../roomRuntime'
import {usePanel} from '../stores/panel'

const props=defineProps<{room:Room,initial:'journal'|'alerts'}>()
const emit=defineEmits<{close:[]}>()
const panel=usePanel()
const tab=ref(props.initial),source=ref<JournalSource|''>('')
const sources=[{label:'全部来源',value:''},...Object.entries(sourceNames).map(([value,label])=>({value,label}))]
const records=ref<JournalRecord[]>([])
const loading=ref(false),saving=ref(false),more=ref(false),error=ref('')
const list=ref<HTMLElement>()
const alerts=computed(()=>tab.value==='alerts')
const unread=computed(()=>alerts.value?records.value.find(r=>r.ack===false):undefined)
const pendingNew=computed(()=>alerts.value&&props.room.lastAlert&&!records.value.some(r=>r.id===props.room.lastAlert?.id))
const stamp=(t:number)=>new Date(t*1000).toLocaleString('zh-CN',{hour12:false})
const levels={error:'异常',warning:'警告',info:'记录'}
function valid(row:JournalRecord){
  return row&&typeof row.message==='string'&&Number.isFinite(row.time)&&typeof row.id==='string'&&
    /^[0-9a-f]{16}$/.test(row.id)&&Object.hasOwn(sourceNames,row.shard)&&Object.hasOwn(levels,row.level)&&
    (!alerts.value||typeof row.ack==='boolean')
}
let request=0,disposed=false
onBeforeUnmount(()=>{disposed=true;request++})
async function load(older=false){
  if(disposed||saving.value||panel.sessionExpired)return
  const before=older?records.value.at(-1)?.id:''
  if(older&&(!before||loading.value||!more.value))return
  const turn=++request
  const op:Operation=alerts.value?(before?`alerts:${before}`:'alerts'):
    source.value?`journal:${source.value}:${before}`:before?`journal:${before}`:'journal'
  error.value=''
  loading.value=true
  try{
    const data=await runtime(props.room,op)
    if(turn!==request)return
    if(data.protocol!==1||!Array.isArray(data.records)||!data.records.every(valid)||
       typeof data.more!=='boolean'||data.more&&!data.records.length)throw Error('记录不完整，请刷新重试。')
    if(older)records.value.push(...data.records)
    else{
      records.value=data.records
      if(list.value)list.value.scrollTop=0
    }
    more.value=data.more
  }catch(e){if(turn===request)error.value=(e as Error).message}
  finally{if(turn===request)loading.value=false}
}
watch([tab,source],()=>{
  records.value=[]
  more.value=false
  void load()
},{immediate:true})
usePageRefresh(async refresh=>{
  await refresh
  if(!disposed&&!saving.value&&!loading.value)await load()
})
async function acknowledge(){
  // Mark only the displayed snapshot and earlier entries. Never consume an
  // alert that arrived while the administrator was reading an older page.
  const item=unread.value
  if(!item||loading.value||saving.value||panel.roomsStale||panel.sessionExpired)return
  saving.value=true
  error.value=''
  try{
    const reply=await runtime(props.room,`ack:${item.id}`)
    if(reply.protocol!==1||reply.accepted!==true)throw Error('未确认告警状态，请刷新核对。')
    for(const row of records.value)row.ack=true
  }catch(e){error.value=(e as Error).message}
  finally{
    if(panel.busy)await panel.refresh()
    await panel.refresh()
    saving.value=false
  }
}
</script>

<template>
  <NDrawer :show="true" width="min(640px, 100vw)" @update:show="show=>{if(!show)emit('close')}">
    <NDrawerContent :native-scrollbar="true" :header-style="{paddingBlock:'10px'}">
      <template #header>
        <div class="journal-header">
          <strong>房间记录</strong>
          <NButton @click="emit('close')">返回房间</NButton>
        </div>
      </template>
      <div class="room-journal">
        <h2>{{room.name}}</h2>
        <NTabs v-model:value="tab" type="line">
          <NTab :disabled="saving" name="journal">历史日志</NTab>
          <NTab :disabled="saving" name="alerts">异常告警{{room.alertCount?' · '+room.alertCount:''}}</NTab>
        </NTabs>
        <div class="toolbar">
          <NSelect v-if="!alerts" v-model:value="source" :options="sources" size="small" aria-label="日志来源"/>
          <NButton size="small" :loading="loading" :disabled="saving" @click="load()">刷新记录</NButton>
          <NButton v-if="alerts" size="small" type="primary" :loading="saving" :disabled="!unread||loading||panel.roomsStale||!!error" @click="acknowledge">标记为已读</NButton>
        </div>
        <small v-if="alerts">保留最近 100 条告警。标记已读会覆盖当前最新记录及更早的告警，保留历史记录。</small>
        <small v-else>按时间倒序显示历次运行记录。查看实时输出请返回房间，点击「日志」。</small>
        <small v-if="!loading&&pendingNew" role="status">有新告警，请刷新记录查看。</small>
        <small v-if="room.journalError" role="alert">存储异常，日志或告警可能不完整。</small>
        <small v-if="panel.roomsStale" role="alert">房间状态未同步，暂时无法标记已读。</small>
        <div v-if="error" role="alert">{{error}}</div>
        <div ref="list" class="records" tabindex="0" :aria-label="alerts?'告警列表':'历史记录'" :aria-busy="loading">
          <div v-if="!records.length&&!error" class="empty" role="status">{{loading?'正在读取…':alerts?'暂无异常告警':'暂无历史日志'}}</div>
          <ol>
            <li v-for="row in records" :key="row.id">
              <div class="meta">
                <time>{{stamp(row.time)}}</time>
                <b>{{sourceNames[row.shard]}}</b>
                <NTag v-if="row.level!=='info'" size="small" :type="row.level==='error'?'error':'warning'" :bordered="false">{{levels[row.level]}}</NTag>
                <span v-if="alerts">{{row.ack?'已读':'未读'}}</span>
              </div>
              <div class="message">{{row.message}}</div>
            </li>
          </ol>
          <NButton v-if="more" size="small" :disabled="loading||saving" block @click="load(true)">加载更早记录</NButton>
        </div>
      </div>
    </NDrawerContent>
  </NDrawer>
</template>

<style scoped>
.journal-header{display:flex;align-items:center;justify-content:space-between;gap:12px}
.journal-header :deep(.n-button){min-height:40px}
.room-journal{display:flex;flex-direction:column;height:100%;gap:12px;overflow-wrap:anywhere}
.room-journal h2{line-height:1.45}
.toolbar,.meta{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.toolbar{justify-content:space-between}
.toolbar :deep(.n-select){width:124px}
.records{flex:1;min-height:130px;overflow:auto;overscroll-behavior:contain}
.empty{text-align:center;padding:28px 0}
.meta,small{font-size:13px;line-height:1.6;color:inherit}
time{font-variant-numeric:tabular-nums;opacity:.8}
.meta span{margin-left:auto}
li{border-top:1px solid var(--n-divider-color);padding:12px 0}
.message{margin-top:4px;white-space:pre-wrap;line-height:1.65;unicode-bidi:plaintext}
[role=alert]{font-weight:600}
@media (max-width:420px){.room-journal{gap:9px}.meta{font-size:12px;gap:6px}}
</style>

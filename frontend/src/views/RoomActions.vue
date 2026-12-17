<script setup lang="ts">
import {ref,computed,inject,onBeforeUnmount,watch} from 'vue'
import {controlsKey} from '../management/context'
const controls=inject(controlsKey)!
import {NButton} from 'naive-ui'
import {BellRing,LoaderCircle} from '@lucide/vue'
import MoreActions from './MoreActions.vue'
import RoomJournal from './RoomJournal.vue'
import {runtime,type Room,type WorldOp} from '../api'
import {usePanel} from '../stores/panel'
import {engine,masterRunning,off,phaseText,separate,sourceNames} from '../roomRuntime'
const props=defineProps<{room:Room}>()
const panel=usePanel()
const busy=ref(false),error=ref('')
const journal=ref<'alerts'|'journal'>()
const blocked=computed(()=>busy.value||panel.roomsStale||panel.sessionExpired)
const worlds=['Master','Caves'] as const
const whole={start:'启动房间',restart:'重启房间',stop:'停止房间',force:'强制停止房间'}
const single:Record<WorldOp,string>={
  'start-master':'仅启动地面','restart-master':'重启地面','stop-master':'停止地面',
  'start-caves':'启动洞穴','restart-caves':'重启洞穴','stop-caves':'停止洞穴','force-caves':'强制停止洞穴'
}
const phase=(world:typeof worlds[number])=>(world==='Master'?props.room.masterPhase:props.room.cavesPhase)??''
const working=(value:string)=>['starting','restarting','stopping'].includes(value)
const worldOps=computed(()=>{
  const r=props.room
  const master=phase('Master'),caves=phase('Caves')
  const ops:{Master:WorldOp[],Caves:WorldOp[]}={Master:[],Caves:[]}
  if(!separate(r))return ops
  if(off(r.phase)){
    if(r.token)ops.Master.push('start-master')
    return ops
  }
  if(!['running','unconfirmed','starting'].includes(r.phase))return ops
  if(off(caves)){
    if(['running','unconfirmed'].includes(master)){
      if(r.masterReady){
        ops.Master.push('restart-master')
        ops.Caves.push('start-caves')
      }
      ops.Master.push('stop-master')
    }
  }else if(caves==='timeout')ops.Caves.push('force-caves')
  else{
    if(r.masterReady&&['running','unconfirmed'].includes(caves))ops.Caves.push('restart-caves')
    if(['starting','running','unconfirmed','backoff','restarting'].includes(caves))ops.Caves.push('stop-caves')
  }
  return ops
})
function caption(op:WorldOp){
  return op==='stop-caves'&&props.room.cavesPhase==='backoff'?'取消洞穴重试':single[op]
}
function impact(r:Room){
  const access=r.locked?'玩家加入需要房间密码。':'玩家无需密码即可加入。'
  return {
    start:(r.caves?'将启动地面和洞穴。':'将启动联网专服。')+access,
    stop:r.phase==='backoff'?'取消后需要手动启动房间。':'将保存退出所有运行中的世界，在线玩家会断开。',
    restart:'将保存退出，在线玩家会断开。'+(r.caves?'随后重新启动地面和洞穴。':'随后重新启动地面。'),
    force:'将强制结束房间进程，可能丢失未保存的游戏进度。',
    'start-master':'本次只启动地面，就绪后可单独启动洞穴。'+access,
    'restart-master':'地面将保存退出并重新启动，在线玩家会断开。洞穴保持关闭。',
    'stop-master':'地面将保存退出，在线玩家会断开，房间将关闭。',
    'start-caves':'将启动洞穴，地面继续运行。请等洞穴就绪后再进入。',
    'restart-caves':'洞穴将保存退出并重新启动，洞穴玩家可能断线。地面继续运行。',
    'stop-caves':r.cavesPhase==='backoff'?'取消后需手动启动洞穴。地面继续运行。':'洞穴将保存退出，洞穴玩家可能断线。地面继续运行，暂时无法进入洞穴。',
    'force-caves':'仅强制结束洞穴进程，洞穴中未保存的进度可能丢失。地面继续运行。'
  }
}
let disposed=false
onBeforeUnmount(()=>{disposed=true})
watch(()=>props.room.rev,()=>{journal.value=undefined;error.value=''})
function snapshot(r:Room){
  return [r.id,r.rev,r.runtimeRev,r.phase,r.masterPhase,r.cavesPhase,r.retries,r.cavesRetries].join('/')
}
async function ask(action:keyof typeof whole|WorldOp){
  if(blocked.value)return
  const selected=props.room
  const original=snapshot(selected)
  const title=action==='stop'&&selected.phase==='backoff'?'取消重试':
    action in whole?whole[action as keyof typeof whole]:caption(action as WorldOp)
  const tip='「'+selected.name+'」'+impact(selected)[action]
  const tone=action.startsWith('force')?'error':action.startsWith('start')?'info':'warning'
  if(!await controls.requestConfirm(title,tip,title,tone)||disposed||blocked.value)return
  busy.value=true
  error.value=''
  try{
    await panel.refresh()
    if(disposed)return
    if(document.hidden||panel.roomsStale||panel.sessionExpired||original!==snapshot(props.room))
      throw Error('房间或世界状态已变化，请刷新后重新确认。')
    await runtime(selected,action)
  }catch(e){error.value=(e as Error).message}
  finally{
    // A previous poll may have read the room just before the operation.
    if(panel.busy)await panel.refresh()
    await panel.refresh()
    busy.value=false
  }
}
</script>
<template>
<section v-if="separate(room)" class="world-controls" aria-label="世界管理">
  <div v-for="world in worlds" :key="world" class="world-row" :data-world="world">
    <div class="world-label"><strong>{{sourceNames[world]}}</strong><small>{{room.port+(world==='Caves'?1:0)}}</small></div>
    <span class="world-state" :class="{good:phase(world)==='running',warn:['failed','timeout','backoff','unconfirmed'].includes(phase(world))}">
      <LoaderCircle v-if="working(phase(world))" class="room-spinner" :size="14" aria-hidden="true"/>
      {{phaseText(phase(world))}}
    </span>
    <small v-if="room.jit&&phase(world)==='running'" class="world-engine">{{engine(room,world)}}</small>
    <div v-if="worldOps[world].length" class="world-actions">
      <NButton v-for="op in worldOps[world]" :key="op" size="small" :disabled="blocked" :type="op==='force-caves'?'error':'default'" @click="ask(op)">{{caption(op)}}</NButton>
    </div>
    <small v-else-if="world==='Master'&&room.masterReady&&!off(phase('Caves'))" class="world-help">单独操作地面前请先停洞穴</small>
    <small v-else-if="world==='Caves'&&off(phase(world))&&!room.masterReady" class="world-help">地面就绪后可单独启动</small>
  </div>
  <div v-if="room.cavesPhase==='backoff'" class="warn">约 {{room.cavesWait}} 秒后自动重试洞穴 · 第 {{room.cavesRetries}} / 3 次</div>
  <div v-if="room.cavesPhase==='failed'" class="warn">请检查洞穴日志，处理异常后可单独启动洞穴。</div>
  <div v-if="room.cavesError&&room.cavesError!==room.lastAlert?.message&&['failed','timeout','backoff'].includes(phase('Caves'))" class="warn">{{room.cavesError}}</div>
  <div v-if="room.cavesFallback" class="warn">洞穴回退原版 · {{room.cavesFallback}}</div>
</section>
<div v-if="room.lastAlert" class="room-alert" role="status">
  <BellRing :size="17" aria-hidden="true"/>
  <div class="alert-detail"><strong>未读告警 · {{room.alertCount}} 条</strong>
    <time>{{new Date(room.lastAlert.time*1000).toLocaleString('zh-CN',{hour12:false})}}</time>
    <div>{{sourceNames[room.lastAlert.shard]}} · {{room.lastAlert.message}}</div>
  </div>
  <NButton size="small" @click="journal='alerts'">查看告警</NButton>
</div>
<p v-if="room.journalError" role="alert" class="notice">日志或告警记录异常，部分内容可能缺失。请检查应用目录权限和存储空间。</p>
<div class="room-actions flex gap-2 items-center justify-end flex-wrap mt-4">
  <div class="room-links flex gap-4 mr-auto">
    <RouterLink class="primary" :to="'/performance?tab=monitor&room='+room.id">性能详情</RouterLink>
    <RouterLink class="primary" :to="{path:'/lobby',query:{name:room.name,port:room.port}}">查大厅</RouterLink>
  </div>
  <NButton size="small" title="本次启动的实时日志" @click="controls.viewLog(room)">日志</NButton>
  <NButton size="small" title="历次运行的日志与告警" @click="journal='journal'">历史日志</NButton>
  <NButton v-if="masterRunning(room)" size="small" @click="controls.viewMonitor(room)">玩家与资源</NButton>
  <template v-if="!room.phase||room.phase==='failed'">
    <NButton size="small" :disabled="busy" @click="controls.editRoom(room)">编辑</NButton>
    <MoreActions label="更多房间操作" action="删除房间" :disabled="busy" @select="controls.askDelete(room)"/>
  </template>
  <NButton type="primary" v-if="!room.phase||room.phase==='failed'" :disabled="busy" @click="room.token?ask('start'):controls.configureToken(room)">{{room.token?'启动':'配置令牌'}}</NButton>
  <NButton v-else-if="room.phase==='timeout'" type="error" :disabled="busy" @click="ask('force')">强制停止</NButton>
  <template v-else-if="room.phase!=='stopping'">
    <NButton v-if="room.phase==='running'" :disabled="blocked" @click="ask('restart')">{{separate(room)?'重启全房':'重启'}}</NButton>
    <NButton v-if="!worldOps.Master.includes('stop-master')" :disabled="blocked" @click="ask('stop')">{{room.phase==='backoff'?'取消重试':separate(room)?'停止全房':'停止'}}</NButton>
  </template>
</div>
<p v-if="error" class="notice" role="alert">{{error}}</p>
<RoomJournal v-if="journal" :room="room" :initial="journal" @close="journal=undefined"/>
</template>
<style scoped>
.world-controls{display:grid;gap:8px;margin-top:14px;padding:12px;background:var(--bg);border-radius:var(--dst-radius-group);overflow-wrap:anywhere;font-size:14px}
.world-row,.world-label,.world-state,.world-actions,.room-alert{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.world-row{gap:8px 14px;min-height:30px}
.world-row+.world-row{border-top:1px solid var(--line);padding-top:8px}
.world-label small{font-variant-numeric:tabular-nums}
.world-state{gap:4px}
.world-actions,.world-help{margin-left:auto;justify-content:flex-end}
.room-alert{border-radius:var(--dst-radius-group);margin-top:12px;padding:12px;background:color-mix(in srgb,var(--warn) 8%,var(--card));color:var(--warn);font-size:14px}
.alert-detail{flex:1 1 158px;min-width:0;overflow-wrap:anywhere}
.alert-detail time{display:inline-block;font-size:13px;font-variant-numeric:tabular-nums}
.alert-detail strong{margin-right:10px}
.room-alert :deep(.n-button){margin-left:auto}
.notice{overflow-wrap:anywhere}
.room-actions a{display:inline-flex;align-items:center;min-height:32px}
@container (max-width:410px){.world-actions,.world-help{width:100%}}
@container (max-width:490px){.room-links{width:100%}}
@container (max-width:310px){.room-actions :deep(.n-button){padding-inline:8px}}
</style>

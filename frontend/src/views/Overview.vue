<script setup lang="ts">
import DirectConnect from './DirectConnect.vue'
import RoomActions from './RoomActions.vue'
import {computed,inject,ref} from 'vue'
import {NButton} from 'naive-ui'
import {controlsKey} from '../management/context'
const controls=inject(controlsKey)!
import {House,Users,MemoryStick,LoaderCircle} from '@lucide/vue'
import {usePanel} from '../stores/panel'
import {size,runtime,type RoomIssue} from '../api'
import {phaseText,separate,masterRunning,engine} from '../roomRuntime'
const panel=usePanel()
const issues=computed<RoomIssue[]>(()=>panel.management?.roomIssues??[])
const stopping=ref<number>()
const stopError=ref('')
async function stopIssue(room:RoomIssue){
  if(!room.rev||stopping.value)return
  const force=room.phase==='timeout'
  const action=force?'强制停止':'停止房间'
  const tip=force?'强制停止可能丢失未保存的进度。':'将请求保存退出，在线玩家会断开。'
  if(!await controls.requestConfirm(action,'房间 #'+room.id+' · '+tip,action,force?'error':'warning'))return
  if(!issues.value.some(r=>r.active&&r.id===room.id&&r.rev===room.rev&&r.phase===room.phase)){
    stopError.value='房间状态已变化，请重新确认'
    return
  }
  stopping.value=room.id
  stopError.value=''
  try{await runtime({id:room.id,rev:room.rev},force?'force':'stop');await panel.refresh()}
  catch(e){stopError.value=(e as Error).message}
  finally{stopping.value=undefined}
}
const running=computed(()=>panel.rooms.filter(masterRunning))
const online=computed(()=>running.value.some(r=>r.online==null)?'同步中':running.value.reduce((n,r)=>n+(r.online??0),0))
</script>
<template>
<div v-if="panel.device" class="metrics">
  <article><House/><small>{{issues.length?'运行房间（仅统计配置正常的房间）':'运行房间'}}</small><b>{{ running.length }} / {{panel.rooms.length}}</b></article>
  <article><Users/><small>在线玩家</small><b>{{online}}</b></article>
  <article><MemoryStick/><small>可用内存</small><b>{{size(panel.device.available)}}</b></article>
</div>
<div class="flex flex-wrap items-center justify-between gap-2 my-5"><h2>我的房间</h2><div class="flex gap-2 flex-wrap ml-auto justify-end">
<NButton :disabled="!!panel.management?.globalError" @click="controls.manageToken()">全局令牌{{panel.management?.globalError?' · 读取失败':panel.management?.globalRev?' · 已配置':''}}</NButton>
<NButton type="primary" @click="controls.editRoom(null)">新建房间</NButton>
</div></div>
<p v-if="panel.management?.globalError" class="notice" role="alert">全局令牌读取失败 · {{panel.management.globalError}}</p>
<p v-if="stopError" class="notice" role="alert">{{stopError}}</p>
<div class="rooms">
  <article v-for="issue in issues" :key="'issue-'+issue.id" class="room-issue">
    <div class="flex justify-between gap-3 items-center">
      <h3>房间 #{{issue.id}} · 配置异常</h3>
      <span v-if="issue.active" class="badge warn">{{phaseText(issue.phase)}}</span>
    </div>
    <p class="notice" role="alert">{{issue.message}}</p>
    <p>请检查该房间的配置和存储状态，修复后刷新页面。</p>
    <NButton v-if="issue.active&&issue.rev&&issue.phase!=='stopping'" size="small" :disabled="!!stopping"
      :type="issue.phase==='timeout'?'error':'default'" @click="stopIssue(issue)">
      {{issue.phase==='timeout'?'强制停止':'停止房间'}}
    </NButton>
    <p v-if="issue.active&&!issue.rev">无法核对房间版本，请先从应用中心安全停服，再检查配置。</p>
  </article>
  <article v-for="room in panel.rooms" :key="room.id">
    <div class="flex justify-between gap-3 items-center">
      <h3>{{room.name}}</h3>
      <span class="badge" role="status" :class="{good:masterRunning(room)&&room.cavesPhase!=='failed',warn:['failed','timeout','unconfirmed'].includes(room.phase)||room.cavesPhase==='failed'}">
        <LoaderCircle v-if="room.phase==='starting'" class="room-spinner" :size="15" aria-hidden="true"/>
        {{masterRunning(room)&&separate(room)&&room.cavesPhase!=='running'?'地面运行中':phaseText(room.phase)}}
      </span>
    </div>
    <p v-if="!separate(room)">地面 {{room.port}}　{{room.caves?'洞穴 '+(room.port+1):'仅地面'}}</p>
    <div class="room-body"><div>
    <DirectConnect :key="room.rev" :room="room"/>
    <p v-if="room.masterLogOnly || room.cavesLogOnly" class="notice">{{ [room.masterLogOnly?'地面':'',room.cavesLogOnly?'洞穴':''].filter(Boolean).join('、') }}已通过日志确认启动，控制台待响应。</p>
    <div class="detail">在线玩家 <b>{{masterRunning(room)?(room.online??'同步中'):0}} / {{room.players}}</b></div>
    </div><div>
    <p>{{room.token?(room.shared?'全局令牌':'独立令牌'):'待配置令牌'}} · {{room.locked?'需要密码':'公开加入'}}<span v-if="room.auto"> · 自动恢复已开启</span></p>
    <p v-if="!separate(room)&&(room.phase==='starting'||room.phase==='unconfirmed')">地面 {{room.masterReady?'就绪':'等待响应'}} <span v-if="room.caves"> · 洞穴 {{room.cavesReady?'就绪':'等待响应'}}</span></p>
    <p v-if="room.phase==='backoff'" class="notice">房间将在约 {{room.wait}} 秒后重试 · 第 {{room.retries}} / 3 次</p>
    <template v-if="room.jit">
      <p>已选 {{room.starvejit?'StarveJIT':'JIT2'}}</p>
      <p v-if="room.reverted" class="notice">{{ masterRunning(room)?'已回退原版':'上次回退' }}　{{room.fallbackReason}}</p>
      <template v-if="!separate(room)&&room.phase==='running'">
        <div class="detail">地面引擎 <b>{{engine(room,'Master')}}</b></div>
        <div v-if="room.caves" class="detail">洞穴引擎 <b>{{engine(room,'Caves')}}</b></div>
      </template>
    </template>
    </div></div>
    <RoomActions :room="room"/>
  </article>
  <article v-if="!panel.rooms.length&&!issues.length">暂无房间，点击「新建房间」配置地面与洞穴。</article>
</div>
</template>

<script setup lang="ts">
import DirectConnect from './DirectConnect.vue'
import RoomActions from './RoomActions.vue'
import {computed,inject} from 'vue'
import {NButton} from 'naive-ui'
import {controlsKey} from '../management/context'
const controls=inject(controlsKey)!
import {House,Users,MemoryStick,LoaderCircle} from '@lucide/vue'
import {usePanel} from '../stores/panel'
import {size} from '../api'
const panel=usePanel()
const running=computed(()=>panel.rooms.filter(r=>r.phase==='running'))
const online=computed(()=>running.value.some(r=>r.online==null)?'同步中':running.value.reduce((n,r)=>n+(r.online??0),0))
const phases:Record<string,string>={'':'已关闭',running:'运行中',starting:'开启中',stopping:'关闭中',failed:'异常退出',timeout:'退出超时',backoff:'等待重试',unconfirmed:'等待响应',restarting:'重启中'}
</script>
<template>
<div v-if="panel.device" class="metrics">
  <article><House/><small>运行房间</small><b>{{ running.length }} / {{panel.rooms.length}}</b></article>
  <article><Users/><small>在线玩家</small><b>{{online}}</b></article>
  <article><MemoryStick/><small>可用内存</small><b>{{size(panel.device.available)}}</b></article>
</div>
<div class="flex items-center justify-between gap-2 my-5"><h2>我的房间</h2><div class="flex gap-2 flex-wrap">
<NButton @click="controls.manageToken()">全局令牌{{panel.management?.globalRev?' · 已配置':''}}</NButton>
<NButton type="primary" @click="controls.editRoom(null)">新建房间</NButton>
</div></div>
<div class="rooms">
  <article v-for="room in panel.rooms" :key="room.id">
    <div class="flex justify-between gap-3 items-center">
      <h3>{{room.name}}</h3>
      <span class="badge" role="status" :class="{good:room.phase==='running',warn:['failed','timeout'].includes(room.phase)}">
        <LoaderCircle v-if="room.phase==='starting'" class="room-spinner" :size="15" aria-hidden="true"/>
        {{phases[room.phase]??'未知'}}
      </span>
    </div>
    <p>地面 {{room.port}}　{{room.caves?'洞穴 '+(room.port+1):'仅地面'}}</p>
    <div class="room-body"><div>
    <DirectConnect :key="room.rev" :room="room"/>
    <p v-if="room.masterLogOnly || room.cavesLogOnly" class="notice">{{ [room.masterLogOnly?'地面':'',room.cavesLogOnly?'洞穴':''].filter(Boolean).join('、') }}已通过日志确认启动，控制台待响应。</p>
    <div class="detail">在线玩家 <b>{{room.phase==='running'?(room.online??'同步中'):0}} / {{room.players}}</b></div>
    </div><div>
    <p>{{room.token?(room.shared?'全局令牌':'独立令牌'):'待配置令牌'}} · {{room.locked?'需要密码':'公开加入'}}</p>
    <p v-if="room.phase==='starting'||room.phase==='unconfirmed'">地面 {{room.masterReady?'就绪':'等待响应'}} <span v-if="room.caves"> · 洞穴 {{room.cavesReady?'就绪':'等待响应'}}</span></p>
    <template v-if="room.jit">
      <p>已选 {{room.starvejit?'StarveJIT':'JIT2'}}</p>
      <p v-if="room.reverted" class="notice">{{ room.phase==='running'?'已回退原版':'上次回退' }}　{{room.fallbackReason}}</p>
      <template v-if="room.phase==='running'">
        <div class="detail">地面引擎 <b>{{room.reverted?'原版 Lua':room.masterVm}}</b></div>
        <div v-if="room.caves" class="detail">洞穴引擎 <b>{{room.reverted?'原版 Lua':room.cavesVm}}</b></div>
      </template>
    </template>
    </div></div>
    <RoomActions :room="room"/>
  </article>
  <article v-if="!panel.rooms.length">暂无房间，点击「新建房间」配置地面与洞穴。</article>
</div>
</template>

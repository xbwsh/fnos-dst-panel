<script setup lang="ts">
import {ref,inject} from 'vue'
import {controlsKey} from '../management/context'
const controls=inject(controlsKey)!
import {NButton} from 'naive-ui'
import MoreActions from './MoreActions.vue'
import {runtime,type Room} from '../api'
import {usePanel} from '../stores/panel'
const props=defineProps<{room:Room}>()
const panel=usePanel()
const busy=ref(false),error=ref('')
const actions={start:'启动',restart:'重启',stop:'停止',force:'强制停止'}
type Op=keyof typeof actions
async function ask(action:Op){
  if(busy.value)return
  const selected=props.room
  const retry=action==='stop'&&selected.phase==='backoff'
  const title=retry?'取消重试':actions[action]+'房间'
  const tip='「'+selected.name+'」'+(retry?'取消后需要手动启动。':{
    start:selected.locked?'将启动联网专服，玩家加入需要房间密码。':'将启动公开专服，玩家无需密码即可加入。',
    stop:'将保存退出，在线玩家会断开。',restart:'将保存退出并重新启动，在线玩家会断开。',force:'可能丢失未保存的游戏进度。'
  }[action])
  if(!await controls.requestConfirm(title,tip,title,action==='force'?'error':action==='start'?'info':'warning'))return
  if(selected.id!==props.room.id||selected.phase!==props.room.phase||selected.rev!==props.room.rev){error.value='房间已变化，请重新确认';return}
  busy.value=true
  error.value=''
  try{await runtime(selected,action);await panel.refresh()}
  catch(e){error.value=(e as Error).message}
  finally{busy.value=false}
}
</script>
<template>
<div class="room-actions flex gap-2 items-center justify-end flex-wrap mt-4">
  <RouterLink class="primary mr-auto" :to="'/performance?tab=monitor&room='+room.id">性能详情</RouterLink>
  <NButton size="small" @click="controls.viewLog(room)">日志</NButton>
  <NButton v-if="room.phase==='running'" size="small" @click="controls.viewMonitor(room)">玩家与资源</NButton>
  <template v-if="!room.phase||room.phase==='failed'">
    <NButton size="small" :disabled="busy" @click="controls.editRoom(room)">编辑</NButton>
    <MoreActions label="更多房间操作" action="删除房间" :disabled="busy" @select="controls.askDelete(room)"/>
  </template>
  <NButton type="primary" v-if="!room.phase||room.phase==='failed'" :disabled="busy" @click="room.token?ask('start'):controls.configureToken(room)">{{room.token?'启动':'配置令牌'}}</NButton>
  <NButton v-else-if="room.phase==='timeout'" type="error" :disabled="busy" @click="ask('force')">强制停止</NButton>
  <template v-else-if="room.phase!=='stopping'">
    <NButton v-if="room.phase==='running'" :disabled="busy" @click="ask('restart')">重启</NButton>
    <NButton :disabled="busy" @click="ask('stop')">{{room.phase==='backoff'?'取消重试':'停止'}}</NButton>
  </template>
</div>
<p v-if="error" class="notice" role="alert">{{error}}</p>
</template>
<style scoped>
.room-actions a{display:inline-flex;align-items:center;min-height:32px}
@container (max-width:395px){.room-actions a{width:100%}}
@container (max-width:310px){.room-actions :deep(.n-button){padding-inline:8px}}
</style>

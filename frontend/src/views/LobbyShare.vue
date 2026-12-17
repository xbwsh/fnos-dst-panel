<script setup lang="ts">
import {computed,inject,onBeforeUnmount,onMounted,ref} from 'vue'
import {NButton} from 'naive-ui'
import {Link2,Copy,Check} from '@lucide/vue'
import {postLobby} from '../api'
import {controlsKey} from '../management/context'
import {usePageRefresh} from '../interactions'
import {copyText} from '../clipboard'

type Change='enable'|'rotate'|'disable'
type State={enabled:boolean,active:boolean,port:number,key:string}
const controls=inject(controlsKey)!
const state=ref<State>()
const pending=ref<Change|'status'|''>('')
const error=ref(''),notice=ref(''),copyState=ref('')
const host=location.hostname
const ipv6=host.includes(':')
const link=computed(()=>state.value?.active&&!ipv6?'http://'+host+':'+state.value.port+'/#'+state.value.key:'')
let timer:number|undefined,retry:number|undefined,disposed=false
onBeforeUnmount(()=>{disposed=true;clearTimeout(timer);clearTimeout(retry)})
async function request(action:Change|'status'):Promise<State>{
  const r=await postLobby(action)
  if(r?.protocol!==1||typeof r.active!=='boolean'||typeof r.enabled!=='boolean'||r.port!==18977||
    r.active&&(!r.enabled||typeof r.key!=='string'||!/^[a-f0-9]{64}$/.test(r.key)))throw Error('无法核对玩家链接状态，请重试。')
  if(state.value?.key!==r.key||!r.active)copyState.value=''
  return r
}
function failed(message:string){
  state.value=undefined
  error.value=message
  if(!disposed)retry=window.setTimeout(refresh,12000)
}
async function refresh(){
  if(pending.value||disposed)return
  clearTimeout(retry)
  pending.value='status'
  try{
    state.value=await request('status')
    error.value=notice.value=''
  }catch{failed('暂时无法读取玩家链接状态，稍后自动重试。')}
  finally{pending.value=''}
}
onMounted(refresh)
usePageRefresh(refresh)
const actionLabels={enable:'开启链接',rotate:'更换链接',disable:'关闭链接'}
const effects={
  enable:'NAS 将监听 TCP 18977。持有链接的玩家可通过私有 IPv4 网络查询公开大厅，无需飞牛账号。链接使用明文 HTTP，请仅在可信局域网内分享，不要转发到公网。',
  rotate:'原有玩家链接将立即失效。请重新复制链接，发给可信局域网内的玩家。',
  disable:'旧链接将失效，玩家将无法继续查询。游戏房间和面板查询不受影响。'
}
async function change(action:Change){
  const before=state.value
  if(!before||pending.value)return
  const label=action==='enable'&&before.enabled?'重试开启':actionLabels[action]
  pending.value=action
  notice.value=''
  try{
    if(!await controls.requestConfirm(label+'？',effects[action],label,action==='enable'?'warning':'error')||disposed)return
    const current=await request('status')
    if(disposed)return
    if(before.enabled!==current.enabled||before.active!==current.active||before.key!==current.key){
      state.value=current
      notice.value='链接状态已变化，请核对后重新操作。'
      return
    }
    state.value=await request(action)
    if(action==='rotate'&&state.value.active)notice.value='已更换链接，请重新分享。'
  }catch(e){
    failed((e instanceof Error&&e.name==='Error'?e.message:'操作结果尚未确认。')+' 请重新读取链接状态。')
  }finally{pending.value=''}
}
async function copy(){
  const url=link.value
  if(!url||pending.value)return
  const done=await copyText(url)
  if(disposed||url!==link.value)return
  clearTimeout(timer)
  copyState.value=done?'done':'manual'
  timer=window.setTimeout(()=>copyState.value='',done?2000:30000)
}
</script>
<template>
<article class="lobby-share">
  <div class="line">
    <div>
      <h2><Link2 :size="20"/>玩家查询链接
        <small v-if="state" class="badge" :class="{good:state.active,warn:state.enabled&&!state.active}">{{state.active?'已开启':state.enabled?'未监听':'已关闭'}}</small>
      </h2>
      <small v-if="state?.active&&!ipv6">仅限可信局域网 · HTTP 明文 · {{host}}:{{state.port}}</small>
      <small v-else>仅供玩家查询公开大厅，无需登录飞牛。</small>
    </div>
    <div class="actions">
      <NButton v-if="error" :loading="!!pending" @click="refresh">重新读取</NButton>
      <span v-else-if="!state" role="status">正在读取…</span>
      <template v-else>
        <NButton v-if="state.enabled" :disabled="!!pending" :loading="pending==='disable'" @click="change('disable')">关闭链接</NButton>
        <NButton v-if="state.active" :disabled="!!pending" :loading="pending==='rotate'" @click="change('rotate')">更换链接</NButton>
        <NButton v-if="state.active" secondary type="primary" :disabled="!!pending||!link" @click="copy">
          <template #icon><Check v-if="copyState==='done'" :size="16"/><Copy v-else :size="16"/></template>
          {{copyState==='done'?'已复制':'复制链接'}}
        </NButton>
        <NButton v-else :disabled="!!pending" :loading="pending==='enable'" @click="change('enable')">{{state.enabled?'重试开启':'开启链接'}}</NButton>
      </template>
    </div>
  </div>
  <p v-if="error" role="alert" class="warn">{{error}}</p>
  <p v-else-if="state?.enabled&&!state.active" role="alert" class="warn">监听失败，请检查 TCP 18977 是否被其他应用占用。</p>
  <template v-if="state?.active">
    <p v-if="ipv6" class="warn">玩家链接只支持 IPv4。请通过 NAS 局域网 IPv4 地址打开面板后复制链接。</p>
    <p v-else-if="!/^\d+\.\d+\.\d+\.\d+$/.test(host)">请确认此主机名指向 NAS 局域网 IPv4 地址后再分享。</p>
    <p v-if="copyState==='manual'&&link" role="status" class="warn">请手动复制 <code>{{link}}</code></p>
  </template>
  <p v-if="notice" role="status">{{notice}}</p>
</article>
</template>
<style scoped>
.lobby-share{overflow-wrap:anywhere}
.line,h2,.actions{display:flex;align-items:center;flex-wrap:wrap;gap:10px}
.line>div:first-child{flex:1 1 280px}
.actions{margin-left:auto;justify-content:flex-end}
h2{font-size:16px;margin-bottom:4px}
svg{color:var(--accent)}
code{user-select:all}
@media(max-width:540px){
  .actions{gap:5px}
  .actions :deep(.n-button){padding-inline:7px}
  .actions :deep(.n-button__icon){display:none}
}
</style>

<script setup lang="ts">
import {computed,ref,onBeforeUnmount} from 'vue'
import {NButton} from 'naive-ui'
import {Copy,Check} from '@lucide/vue'

import {readRoomPassword,type Room} from '../api'
const props=defineProps<{room:Room}>()
const busy=ref(false),error=ref('')
let disposed=false
const host=window.location.hostname
const address=computed(()=>host+':'+props.room.port)

const copied=ref(''),manual=ref('')
let timer:number|undefined
onBeforeUnmount(()=>{disposed=true;clearTimeout(timer)})

// LAN HTTP and embedded desktops may not expose the Clipboard API.
function copySelection(text:string){
 const input=document.createElement('textarea')
 input.value=text
 input.readOnly=true
 input.className='copy-source'
 const previous=document.activeElement
 document.body.append(input)
 try{
   input.select()
   return document.execCommand('copy')
 }catch{return false}
 finally{
   input.remove()
   if(previous instanceof HTMLElement)previous.focus({preventScroll:true})
 }
}
async function copy(kind:'address'|'command'){
 if(busy.value)return
 clearTimeout(timer)
 copied.value=manual.value=error.value=''
 let text=address.value
 if(kind==='command'){
   const args=[JSON.stringify(host.replace(/^\[|\]$/g,'')),String(props.room.port)]
   if(props.room.locked){
     busy.value=true
     try{args.push(JSON.stringify(await readRoomPassword(props.room)))}
     catch{error.value='无法读取房间密码，请刷新后重试。';return}
     finally{busy.value=false}
     if(disposed)return
   }
   text='c_connect('+args.join(', ')+')'
 }
 try{await navigator.clipboard.writeText(text)}
 catch{
   if(!copySelection(text)){
     manual.value=text
     timer=window.setTimeout(()=>manual.value='',30000)
     return
   }
 }
 copied.value=kind
 timer=window.setTimeout(()=>copied.value='',1800)
}
</script>
<template>
<div class="detail direct">
 <span>直连地址</span>
 <div class="target">
  <code :title="address">{{address}}</code>
  <NButton v-if="!room.locked" size="small" quaternary :aria-label="copied==='address'?'地址已复制':'复制直连地址'" title="复制直连地址" @click="copy('address')">
   <Check v-if="copied==='address'" :size="16"/><Copy v-else :size="16"/>
  </NButton>
  <NButton size="small" secondary :loading="busy" :title="room.locked?'指令包含房间密码，请仅分享给受邀玩家':'复制游戏控制台 c_connect 指令'" @click="copy('command')">{{copied==='command'?'已复制':room.locked?'复制指令（含密码）':'复制指令'}}</NButton>
 </div>
 <small v-if="!/^\d+\.\d+\.\d+\.\d+$/.test(host)" class="hint">使用当前面板主机名，远程访问时请核对游戏服务器地址。</small>
 <small v-if="error" role="alert" class="hint">{{error}}</small>
 <small v-if="manual" role="status" class="hint">请手动复制 <code>{{manual}}</code></small>
</div>
</template>
<style scoped>
.direct,.target{display:flex;align-items:center;flex-wrap:wrap;gap:6px}
.target{min-width:0;margin-left:auto;justify-content:flex-end}
code{user-select:all;overflow-wrap:anywhere;font-size:13px;color:var(--accent)}
.hint{width:100%}
</style>
<style>
.copy-source{position:fixed;left:-9999px;top:0;opacity:0}
</style>

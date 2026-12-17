<script setup lang="ts">
import {ref,nextTick,onBeforeUnmount} from 'vue'
import {NDialog,NButton} from 'naive-ui'
const layer=ref<HTMLDialogElement>()
type Tone='warning'|'error'|'info'
const question=ref<{title:string,body:string,action:string,tone:Tone,cancel:string}>()
let respond:((answer:boolean)=>void)|undefined
function ask(title:string,body:string,action:string,tone:Tone='warning',cancel='取消'){
  if(respond)return Promise.resolve(false)
  return new Promise<boolean>(resolve=>{
    respond=resolve
    question.value={title,body,action,tone,cancel}
    nextTick(()=>{
      if(respond!==resolve)return
      if(!layer.value?.isConnected)return finish()
      // Keep confirmations above open player and token dialogs.
      layer.value.showModal()
      layer.value.querySelector<HTMLButtonElement>('[data-cancel]')?.focus()
    })
  })
}
function finish(answer=false){
  const resolve=respond
  respond=undefined
  layer.value?.close()
  question.value=undefined
  resolve?.(answer)
}
onBeforeUnmount(()=>finish())
defineExpose({ask,dismiss:(title?:string)=>{if(!title||question.value?.title===title)finish()}})
</script>
<template>
  <dialog ref="layer" class="panel-confirm" aria-labelledby="question-title" aria-describedby="question-body"
    @cancel.prevent="finish()" @click.self="finish()" @close="!layer?.open && finish()">
    <NDialog v-if="question" :type="question.tone" :closable="false">
      <template #header><span id="question-title">{{ question.title }}</span></template>
      <div id="question-body">{{ question.body }}</div>
      <template #action>
        <NButton data-cancel autofocus @click="finish()">{{question.cancel}}</NButton>
        <NButton :type="question.tone==='error'?'error':'primary'" @click="finish(true)">{{ question.action }}</NButton>
      </template>
    </NDialog>
  </dialog>
</template>
<style scoped>
.panel-confirm{background:transparent;border:0;padding:0;margin:auto;width:min(440px,calc(100vw - 32px));max-height:calc(100dvh - 32px);border-radius:var(--dst-radius-surface);box-shadow:0 18px 70px #071c2444}
.panel-confirm::backdrop{background:#0a252599;backdrop-filter:blur(3px)}
.panel-confirm :deep(.n-dialog){width:100%;box-sizing:border-box}
.panel-confirm :deep(.n-dialog__action){flex-wrap:wrap}
#question-body{max-height:50dvh;overflow:auto;overscroll-behavior:contain;overflow-wrap:anywhere;line-height:1.75;white-space:pre-line}
</style>

<script setup lang="ts">
import {onMounted,onBeforeUnmount,shallowReactive} from 'vue'
import {NSelect} from 'naive-ui'

// The shadow form owns the values and change handlers. Slot Vue controls into it
// so they inherit the same theme, menu placement and keyboard support as the page.
const {root}=defineProps<{root:ShadowRoot}>()
let serial=0
function read(field:HTMLSelectElement,slot:string){
  return {
    slot,field,world:!!field.closest('.worldStep'),value:field.value,
    label:field.ariaLabel||field.labels?.[0]?.firstChild?.textContent?.trim()||field.id,
    title:field.title,disabled:field.matches(':disabled'),
    options:Array.from(field.options,o=>({label:o.text,value:o.value,disabled:o.disabled}))
  }
}
const controls=shallowReactive(new Map<HTMLSelectElement,ReturnType<typeof read>>())
function sync(field:HTMLSelectElement){
  const current=controls.get(field)
  if(!root.contains(field)){
    controls.delete(field)
    return
  }
  const slot=current?.slot??'picker-'+(++serial)
  if(!current){
    const outlet=document.createElement('slot')
    outlet.name=slot
    field.hidden=true
    field.after(outlet)
  }
  controls.set(field,read(field,slot))
}
function choose(field:HTMLSelectElement,value:string){
  if(field.matches(':disabled')||field.value===value)return
  field.value=value
  field.dispatchEvent(new Event('change',{bubbles:true}))
  sync(field)
}
function collect(node:Node,fields:Set<HTMLSelectElement>){
  if(!(node instanceof Element))return
  if(node instanceof HTMLSelectElement)fields.add(node)
  else node.querySelectorAll('select').forEach(f=>fields.add(f))
}
const observer=new MutationObserver(records=>{
  const fields=new Set<HTMLSelectElement>()
  for(const record of records){
    const field=(record.target as Element).closest('select')
    if(field)fields.add(field)
    if(record.target instanceof HTMLFieldSetElement&&record.attributeName==='disabled'){
      collect(record.target,fields)
    }
    if(record.type==='childList'&&!field){
      record.addedNodes.forEach(n=>collect(n,fields))
      record.removedNodes.forEach(n=>collect(n,fields))
    }
  }
  fields.forEach(sync)
})
function reset(event:Event){
  const form=event.target as HTMLFormElement
  queueMicrotask(()=>form.querySelectorAll('select').forEach(sync))
}
onMounted(()=>{
  root.querySelectorAll('select').forEach(sync)
  observer.observe(root,{subtree:true,childList:true,attributes:true,attributeFilter:['disabled','title']})
  root.addEventListener('reset',reset)
})
onBeforeUnmount(()=>{
  observer.disconnect()
  root.removeEventListener('reset',reset)
})
</script>

<template>
  <Teleport :to="root.host">
    <div v-for="c in controls.values()" :key="c.slot" :slot="c.slot" class="form-picker" @keydown.esc.stop
      :class="{'world-picker':c.world}" :data-field="c.field.id" :title="c.title">
      <NSelect :value="c.value" :aria-label="c.label" :aria-describedby="c.field.getAttribute('aria-describedby')||undefined" :disabled="c.disabled" :options="c.options"
        :consistent-menu-width="!c.world" :show-arrow="!c.world" :size="c.world?'small':'medium'"
        @update:value="choose(c.field,$event)"/>
    </div>
  </Teleport>
</template>

<style scoped>
.form-picker{min-width:0;max-width:100%}
.world-picker :deep(.n-base-selection){--n-color:transparent!important;--n-color-disabled:transparent!important;--n-border:none!important;--n-border-hover:none!important;border-radius:var(--dst-radius-flat)}
.world-picker :deep(.n-base-selection-label){height:32px;font-size:12px;font-weight:600;color:inherit;text-align:center}
.world-picker :deep(.n-base-selection-label .n-base-selection-input){padding:0 3px}
</style>

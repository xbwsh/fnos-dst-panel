<script setup lang="ts">
import {computed,ref} from 'vue'
import type {ModTask} from '../api'
import {activeTask} from '../management/tasks'

const props=defineProps<{task:ModTask}>()
const expanded=ref(false)
const entries=computed(()=>props.task.entries??[])
const labels={pending:'待移除',done:'已移除',failed:'失败',skipped:'已跳过',cancelled:'已取消'}
const counts=computed(()=>{
  const count={pending:0,done:0,failed:0,skipped:0,cancelled:0}
  for(const row of entries.value)count[row.state]++
  return count
})
const processed=computed(()=>entries.value.length-counts.value.pending)
</script>
<template>
  <div class="removal-report">
    <div class="removal-line" role="status">
      <strong v-if="activeTask(task)">后台移除 · 已处理 {{processed}} / {{entries.length}}</strong>
      <strong v-else>已移除 {{counts.done}} 个模组</strong>
      <span v-if="counts.skipped">已跳过 {{counts.skipped}} 项</span>
      <span v-if="counts.failed" class="warn">失败 {{counts.failed}} 项</span>
      <span v-if="counts.cancelled">已取消 {{counts.cancelled}} 项</span>
      <slot/>
    </div>
    <div v-if="activeTask(task)&&entries.length" class="meter" role="progressbar" aria-label="模组移除进度"
      aria-valuemin="0" :aria-valuenow="processed" :aria-valuemax="entries.length">
      <i :style="{width:processed/entries.length*100+'%'}"/>
    </div>
    <details v-if="entries.length" @toggle="expanded=($event.currentTarget as HTMLDetailsElement).open">
      <summary>查看移除明细</summary>
      <ul v-if="expanded" tabindex="0" aria-label="移除结果">
        <li v-for="row in entries" :key="row.id" :class="{warn:row.state==='failed'}">
          {{row.name||'工坊模组'}}（{{row.id}}） · {{labels[row.state]}}{{row.message&&row.message!==labels[row.state]?' · '+row.message:''}}
        </li>
      </ul>
    </details>
  </div>
</template>
<style scoped>
.removal-report{font-size:14px;overflow-wrap:anywhere;display:grid;gap:6px;grid-template-columns:minmax(0,1fr)}
.removal-line{display:flex;gap:8px;align-items:center;flex-wrap:wrap}
.removal-line strong{color:var(--accent);margin-right:auto}
.warn{color:var(--warn)}
.meter{height:5px;border-radius:var(--dst-radius-pill);background:var(--line);overflow:hidden}
.meter i{display:block;height:100%;background:var(--accent);border-radius:var(--dst-radius-pill)}
@media(prefers-reduced-motion:no-preference){.meter i{transition:width .25s ease}}
summary{color:var(--accent);cursor:pointer;width:fit-content}
ul{max-height:32dvh;overflow:auto;overscroll-behavior:contain;line-height:1.9}
</style>

<script setup lang="ts">
import {computed} from 'vue'
import {NButton} from 'naive-ui'
import {ArrowDownToLine,CircleAlert,CircleStop} from '@lucide/vue'
import type {Workshop} from '../api'

const props=defineProps<{
  job:NonNullable<Workshop['job']>
  total:number
  name:string
  busy:boolean
  canRetry:boolean
  fallback?:boolean
  onCancel:(id:string)=>void
  onRetry:()=>void
}>()
const running=computed(()=>props.job.stage==='running')
const percent=computed(()=>props.total>0&&props.job.bytes>0?Math.min(99,Math.floor(props.job.bytes*100/props.total)):null)
function bytes(n:number){
  return n<1024?n+' B':n<1048576?(n/1024).toFixed(1)+' KiB':(n/1048576).toFixed(2)+' MiB'
}
</script>

<template>
  <div class="transfer" :class="{fallback,failed:job.stage==='failed'}">
    <div class="phase" role="status">
      <ArrowDownToLine v-if="running" :size="16"/>
      <CircleAlert v-else-if="job.stage==='failed'" :size="16"/>
      <CircleStop v-else :size="16"/>
      <span>{{job.control?.cancelling?'正在取消下载':job.message}}</span>
      <strong v-if="running&&percent!==null">约 {{percent}}%</strong>
    </div>
    <small v-if="fallback||job.count>1">
      {{job.count>1?job.position+' / '+job.count+' · ':''}}{{job.id!==job.rootId?'前置 · ':''}}{{name}}
    </small>
    <div v-if="running" class="track" role="progressbar" :aria-label="name+' 下载进度'" :aria-valuenow="percent??undefined">
      <i :key="job.id" :class="{pending:percent===null}" :style="percent===null?undefined:{width:percent+'%'}"/>
    </div>
    <div class="meta">
      <small v-if="running">
        <template v-if="job.bytes">{{bytes(job.bytes)}}{{total?' / '+bytes(total):''}} · </template>已用 {{job.elapsed}} 秒
      </small>
      <NButton v-if="job.control" size="small" :disabled="busy||!job.control.canCancel||job.control.cancelling" @click="onCancel(job.control.id)">{{job.control.cancelling?'正在取消':'取消下载'}}</NButton>
      <NButton v-else-if="!running&&canRetry" size="small" :disabled="busy" @click="onRetry">重新下载</NButton>
    </div>
  </div>
</template>

<style scoped>
.transfer{grid-column:1/-1;display:grid;gap:9px;min-width:0;overflow-wrap:anywhere;color:var(--accent);font-variant-numeric:tabular-nums}
.fallback{padding:12px 16px;background:var(--card);border:1px solid var(--line);border-radius:var(--dst-radius-group)}
.failed{color:var(--warn)}
.phase,.meta{display:flex;align-items:center;gap:6px;font-size:14px}
.phase span{flex:1;font-weight:600}
.meta{flex-wrap:wrap;justify-content:space-between}
.meta:empty{display:none}
.meta .n-button{margin-left:auto}
small{color:var(--sub);font-size:13px}
.track{height:7px;background:color-mix(in srgb,var(--accent) 14%,transparent);overflow:hidden;border-radius:var(--dst-radius-pill)}
.track i{display:block;height:100%;border-radius:var(--dst-radius-pill);background:linear-gradient(90deg,var(--accent),color-mix(in srgb,var(--accent) 55%,#35ce92))}
.pending{width:36%}
@media(prefers-reduced-motion:no-preference){
  .track i{transition:width .45s ease-out}
  .pending{animation:travel 1.55s ease-in-out infinite alternate}
}
@keyframes travel{from{transform:translateX(0)}to{transform:translateX(178%)}}
</style>

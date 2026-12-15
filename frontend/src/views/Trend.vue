<script setup lang="ts">
import {computed} from 'vue'
import type {History} from '../api'
const props=defineProps<{data:NonNullable<History['Master']>,index:1|2|3|4}>()
const graph=computed(()=>{
  const values=props.data.map(p=>p[props.index])
  const peak=Math.max(1,...values.map(x=>x??0))
  const span=Math.max(60,props.data[0]?.[0]??0)
  let path='',drawing=false
  props.data.forEach((point,i)=>{
    const y=values[i]
    if(y==null){drawing=false;return}
    if(i&&props.data[i-1][0]-point[0]>16)drawing=false
    path+=(drawing?'L':'M')+(400-point[0]*400/span).toFixed(1)+' '+(94-y*88/peak).toFixed(1)+' '
    drawing=true
  })
  return {path,span,peak,count:values.filter(v=>v!=null).length}
})
</script>
<template>
<template v-if="graph.count>1">
<svg class="trend" role="img" aria-label="最近一小时内的采样趋势" viewBox="0 0 400 100" preserveAspectRatio="none">
  <path :d="graph.path" fill="none" stroke="currentColor" stroke-width="2" vector-effect="non-scaling-stroke"/>
</svg>
<div class="flex justify-between"><small>{{Math.ceil(graph.span/60)}} 分钟前</small><small>峰值 {{index===2?(graph.peak/1024).toFixed(1)+' MiB':([1,3].includes(index)?graph.peak.toFixed(1)+'%':graph.peak)}}</small><small>现在</small></div>
</template>
<small v-else>等待更多有效样本</small>
</template>

<script setup lang="ts">
import {computed,onMounted,onBeforeUnmount,ref,watch} from 'vue'
import {init,use,type ECharts} from 'echarts/core'
import {LineChart} from 'echarts/charts'
import {GridComponent,TooltipComponent} from 'echarts/components'
import {CanvasRenderer} from 'echarts/renderers'
import type {History} from '../api'
use([LineChart,GridComponent,TooltipComponent,CanvasRenderer])
const props=defineProps<{data:NonNullable<History['Master']>,index:1|2|3|4|5,minutes:number}>()
const labels=['','CPU','内存','模拟速度','实体数','在线玩家']
const unit=computed(()=>['','%',' MiB','%','',' 人'][props.index])
const graph=computed(()=>{
  const points:[number,number|null][]=[]
  let last:number|undefined,peak:number|null=null
  for(const p of props.data){
    if(p[0]>props.minutes*60)continue
    if(last!=null&&last-p[0]>16)points.push([-(last+p[0])/2,null])
    const raw=p[props.index]
    const value=raw==null?null:props.index===2?+(raw/1024).toFixed(1):raw
    if(value!=null)peak=Math.max(peak??value,value)
    points.push([-p[0],value])
    last=p[0]
  }
  return {points,peak}
})
const host=ref<HTMLDivElement>()
let chart:ECharts|undefined,observer:ResizeObserver|undefined,theme:MutationObserver|undefined
function draw(){
  if(!chart||!host.value)return
  const css=getComputedStyle(host.value)
  const color=(v:string)=>css.getPropertyValue(v).trim()
  chart.setOption({
    animation:false,grid:{left:8,right:14,top:18,bottom:6,containLabel:true},
    tooltip:{trigger:'axis',renderMode:'richText',confine:true,
      valueFormatter:(v:number|null)=>v==null?'无数据':v+unit.value},
    xAxis:{type:'value',min:-props.minutes*60,max:0,interval:props.minutes===5?60:props.minutes===15?300:props.minutes*10,
      axisLabel:{color:color('--sub'),hideOverlap:true,formatter:(v:number)=>v===0?'现在':-v/60+' 分前'},
      axisPointer:{label:{formatter:(p:{value:number})=>Math.round(-p.value)+' 秒前'}},
      splitLine:{show:false},axisLine:{lineStyle:{color:color('--line')}}},
    yAxis:{type:'value',min:0,minInterval:props.index>=4?1:0.1,splitNumber:3,
      axisLabel:{color:color('--sub')},splitLine:{lineStyle:{color:color('--line')}}},
    series:[{name:labels[props.index],type:'line',data:graph.value.points,connectNulls:false,
      symbol:'circle',symbolSize:graph.value.points.length>90?2:4,showSymbol:true,itemStyle:{color:color('--accent')},areaStyle:{opacity:0.07}}]
  },true)
}
onMounted(()=>{
  chart=init(host.value!)
  observer=new ResizeObserver(()=>chart?.resize())
  observer.observe(host.value!)
  const shell=host.value!.closest('.shell')
  if(shell){theme=new MutationObserver(draw);theme.observe(shell,{attributes:true,attributeFilter:['class']})}
  draw()
})
watch(graph,draw)
onBeforeUnmount(()=>{observer?.disconnect();theme?.disconnect();chart?.dispose()})
</script>
<template>
<div class="chart">
 <div ref="host" class="plot" role="img" :aria-label="labels[index]+'最近'+minutes+'分钟趋势'"></div>
 <small v-if="graph.peak==null" class="empty">这段时间没有{{labels[index]}}数据</small>
</div>
<small v-if="graph.peak!=null">{{labels[index]}}峰值 {{graph.peak}}{{unit}}</small>
</template>
<style scoped>
.chart{position:relative;margin-top:12px}
.plot{height:178px;width:100%}
.empty{position:absolute;inset:0;display:grid;place-items:center;pointer-events:none}
</style>

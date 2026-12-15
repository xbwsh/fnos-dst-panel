<script setup lang="ts">
import {computed,ref,watch} from 'vue'
import {useRoute,useRouter} from 'vue-router'
import {NButton} from 'naive-ui'
import {usePanel} from '../stores/panel'
import {runtime,postRoom,size,type History} from '../api'
import Device from './Device.vue'
import {Activity,Server} from '@lucide/vue'
import {assess} from '../assess'
import Trend from './Trend.vue'
const panel=usePanel()
const route=useRoute(),router=useRouter()
const tabs=[{id:'device',label:'设备信息',icon:Server},{id:'monitor',label:'实时监控',icon:Activity}]
const tab=computed(()=>route.query.tab==='monitor'||(!route.query.tab&&route.query.room)?'monitor':'device')
const selected=computed({
 get:()=>panel.rooms.find(r=>r.id===Number(route.query.room))?.id??panel.rooms.find(r=>r.phase==='running')?.id??panel.rooms[0]?.id,
 set:(id)=>{void router.replace({path:'/performance',query:{tab:'monitor',room:String(id)}})}
})
const room=computed(()=>panel.rooms.find(r=>r.id===selected.value))
const focusReport=computed(()=>panel.device&&room.value&&assess(panel.device,[room.value]))
const bench=computed(()=>panel.benchmark)
const result=computed(()=>bench.value?.result)
function delta(value:number|null,previous?:number|null){
 if(value==null||!previous)return '—'
 const change=(value/previous-1)*100
 return (change>0?'+':'')+change.toFixed(1)+'%'
}
const history=ref<History>({})
const metric=ref<1|2|3|4>(1)
const historyError=ref(''),error=ref(''),message=ref(''),busy=ref(false)
let seq=0
watch(()=>[room.value?.id,room.value?.rev,room.value?.phase].join('/'),()=>{
  history.value={}
  message.value=''
})
watch(()=>tab.value==='monitor'?room.value:undefined,async r=>{
  const turn=++seq
  historyError.value=''
  if(!r||r.phase!=='running'||document.hidden)return
  try{
    const response=await runtime(r,'history')
    if(turn===seq)history.value=response.history??{}
  }catch{if(turn===seq){history.value={};historyError.value='趋势读取失败，下次刷新会重试。'}}
},{immediate:true})
async function test(lua=false){
 if(busy.value)return
 const target=room.value
 busy.value=true
 message.value=error.value=''
 try{
   if(lua&&target){
     await runtime(target,'lua-test')
     message.value=target.name+' 已提交脚本测试，请等待下一次采样。若仍无结果，当前引擎可能未提供计时接口。'
   }else await postRoom('benchmark')
   await panel.refresh()
 }catch(e){error.value=(e as Error).message}
 finally{busy.value=false}
}
const pct=(n:number|null)=>n==null?'—':n.toFixed(1)+'%'
</script>
<template>
<template v-if="panel.device">
<div class="sections" aria-label="性能中心分区" role="group">
 <RouterLink v-for="t in tabs" :key="t.id" :to="{path:'/performance',query:t.id==='monitor'?{tab:t.id,room:selected}:{}}" :class="{chosen:tab===t.id}" :aria-current="tab===t.id?'page':undefined">
  <component :is="t.icon" :size="17"/>{{t.label}}
 </RouterLink>
</div>
<p v-if="error" class="notice" role="alert">{{error}}</p>
<template v-if="tab==='device'">
<Device/>
<article class="mt-4">
 <div class="flex items-center justify-between gap-3 flex-wrap">
  <h3>硬件快速测试</h3>
  <NButton :disabled="busy||!!bench?.wait||bench?.busy" @click="test()">{{bench?.busy?'测试中…':bench?.wait?'约 '+bench.wait+' 秒后可重测':'一键测试'}}</NButton>
 </div>
 <p>空闲时运行，最多占用 4 个线程并读写 256 KiB 临时数据。CPU 数值越高越好，读写耗时越低越好。仅用于同机对比，不折算为玩家人数。</p>
 <template v-if="result">
  <div class="plan">
   <div><small>单线程 / {{result.workers}} 线程 · 百万次每秒</small><b>{{result.single}} / {{result.workers?result.multi:'—'}}</b></div>
   <div><small>写入并同步 · 毫秒</small><b>{{result.writeUs==null?'失败':(result.writeUs/1000).toFixed(2)}}</b></div>
   <div><small>随机读 · 毫秒</small><b>{{result.readUs==null?'失败':(result.readUs/1000).toFixed(2)}}</b></div>
  </div>
  <p v-if="panel.previous">与上次测试相比，单线程吞吐量 {{delta(result.single,panel.previous.single)}}，写入耗时 {{delta(result.writeUs,panel.previous.writeUs)}}，读取耗时 {{delta(result.readUs,panel.previous.readUs)}}。</p>
  <p v-else>已记录本次结果。在当前页面会话内再次测试可查看变化。</p>
  <small>{{new Date(result.at*1000).toLocaleString()}} · 合成运算和含缓存的文件读写，仅用于同机对比。</small>
 </template>
</article>
</template>
<template v-else>
<div class="flex items-center justify-between gap-3 my-5 flex-wrap">
 <h2>世界实时监控</h2>
 <select v-if="panel.rooms.length" v-model="selected" aria-label="监控房间">
  <option v-for="r in panel.rooms" :key="r.id" :value="r.id">{{r.name}}</option>
 </select>
</div>
<p v-if="!room">请选择房间，或到运行概览新建房间。</p>
<p v-else-if="room.phase!=='running'">等待房间运行并完成世界加载。<RouterLink to="/" class="primary">返回运行概览</RouterLink></p>
<template v-else>
<article v-if="focusReport" class="mb-4">
 <small>{{room.name}} · 在线 {{room.online??'—'}} / {{room.players}}</small>
 <h3>{{focusReport.verdict}}</h3>
 <p v-for="reason in focusReport.reasons" :key="reason" class="warn">{{reason}}</p>
 <p v-if="!focusReport.risk">{{focusReport.explanation}}</p>
</article>
<div class="flex items-center gap-3 mb-3 flex-wrap">
 <select v-model="metric" aria-label="趋势指标"><option :value="1">CPU 趋势</option><option :value="2">内存趋势</option><option :value="3">模拟速度趋势</option><option :value="4">实体趋势</option></select>
 <small>最近一小时 · 当前进程 · 约每 6 秒采样</small>
</div>
<p role="alert" v-if="historyError">{{historyError}}</p>
<div class="rooms">
 <article v-for="s in room.metrics" :key="s.world">
  <h3>{{s.world==='Master'?'地面':'洞穴'}} · {{s.slow>=3?'持续降速':s.speed==null?'等待有效采样':s.samples<5?'采样中 '+s.samples+'/5':'已采样'}}</h3>
  <small>{{room.reverted||!room.jit?'原版 Lua':s.world==='Master'?room.masterVm:room.cavesVm}}</small>
  <div class="detail">进程 CPU / 内存 <b>{{pct(s.cpu)}} / {{size(s.rss)}}</b></div>
  <div class="detail">模拟速度 <b :class="{warn:s.slow>=3}">{{pct(s.speed)}}</b></div>
  <div class="detail">实体数 <b>{{s.entities??'—'}}</b></div>
  <div class="detail">脚本微测 <b>{{s.luaUs==null?'—':s.luaUs===0?'低于计时精度':s.luaUs+' µs'}}</b></div>
  <Trend :data="history[s.world]??[]" :index="metric"/>
 </article>
</div>
<article class="mt-4">
 <NButton :disabled="busy" @click="test(true)">测试当前 Lua 引擎</NButton>
 <p>在此房间各世界执行 5 万次固定算术运算，可能短暂占用游戏线程。不会切换引擎。切换 LuaJIT 前请记录结果，重启后重新测试。</p>
 <p v-if="message">{{message}}</p>
 <small>模拟速度为游戏推进时间与真实时间之比。无人、暂停或缺少有效采样时显示 —。CPU 以一个逻辑核为 100%。</small>
</article>
</template>
</template>
</template>
</template>
<style scoped>
.sections,.sections a{display:flex;align-items:center;gap:8px}
.sections{margin:20px 0;border-bottom:1px solid var(--line);gap:20px}
.sections a{padding:10px 4px;border-bottom:3px solid transparent;color:var(--sub);font-weight:600}
.sections a.chosen{color:var(--accent);border-color:var(--accent)}
.sections a:hover{color:var(--accent)}
.sections a:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
@media(max-width:520px){
 .sections a{flex:1;justify-content:center;font-size:14px}
}
</style>

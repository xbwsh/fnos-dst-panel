<script setup lang="ts">
import {computed,ref,watch} from 'vue'
import {useRoute,useRouter} from 'vue-router'
import {NSelect,NButton} from 'naive-ui'
import {usePanel} from '../stores/panel'
import {usePageRefresh} from '../interactions'
import {runtime,postRoom,size,type History} from '../api'
import {engine,phaseText,separate} from '../roomRuntime'
import Device from './Device.vue'
import {Activity,Server} from '@lucide/vue'
import {assess,simulation} from '../assess'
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
const metric=ref<1|2|3|4|5>(1)
const minutes=ref(15)
const live=computed(()=>['running','starting','unconfirmed'].includes(room.value?.phase??''))
const worlds=computed(()=>[...(room.value?.metrics??[])].sort((a,b)=>Number(a.world==='Caves')-Number(b.world==='Caves')))
const seasons:Record<string,string>={autumn:'秋季',summer:'夏季',winter:'冬季',spring:'春季'}
const periods:Record<string,string>={day:'白天',dusk:'黄昏',night:'夜晚'}
const hints:Record<string,string>={
 initial:'需要两次连续的世界时间读数才能计算模拟速度。',
 empty:'这个世界没有玩家，暂不评估模拟速度。',
 paused:'游戏已暂停，恢复后会继续采样。',
 stalled:'游戏时间没有前进，请检查暂停状态和世界日志。',
 interval:'读数间隔或游戏时钟异常，本次不计入速度。',
 console:'超过 16 秒未收到控制台响应，请查看房间日志和世界加载状态。',
 timer:'游戏计时命令未能返回有效读数，请检查引擎和模组日志。',
 timeout:'控制台有响应，但计时数据缺失或已过期。请查看世界日志。'
}
function age(n:number|null){
 return n==null?'尚未收到':n<60?n+' 秒前':Math.floor(n/60)+' 分钟前'
}
function duration(n:number){
 return n==null?'—':Math.floor(n/3600)+' 小时 '+Math.floor(n%3600/60)+' 分钟'
}
function freshness(n:number|null){
 return n==null?'尚未收到':(n>=16?'超时 · ':'正常 · ')+age(n)
}

const historyError=ref(''),error=ref(''),message=ref(''),busy=ref(false)
let seq=0,trendRequest:Promise<void>|undefined
watch(()=>[room.value?.id,room.value?.rev,room.value?.runtimeRev,room.value?.phase].join('/'),()=>{
  ++seq
  history.value={}
  historyError.value=''
  message.value=''
  error.value=''
})
async function readHistory(){
  const turn=++seq
  const r=room.value
  if(tab.value!=='monitor'||!r||!live.value||document.hidden||panel.roomsStale)return
  try{
    const response=await runtime(r,'history')
    if(turn===seq){
      history.value=response.history??{}
      historyError.value=''
    }
  }catch{if(turn===seq)historyError.value='趋势读取失败，下次刷新会重试。'}
}
watch(()=>tab.value==='monitor'?room.value:undefined,()=>{
  trendRequest=readHistory()
},{immediate:true})
// A fresh room snapshot already starts the matching history read.
usePageRefresh(async panelRead=>{
  await panelRead
  await trendRequest
})
async function test(lua=false){
 if(busy.value||panel.roomsStale||!panel.management||(!lua&&panel.deviceStale))return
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
<div class="sections" aria-label="性能中心分区" role="group">
 <RouterLink v-for="t in tabs" :key="t.id" :to="{path:'/performance',query:t.id==='monitor'?{tab:t.id,room:selected}:{}}" :class="{chosen:tab===t.id}" :aria-current="tab===t.id?'page':undefined">
  <component :is="t.icon" :size="17"/>{{t.label}}
 </RouterLink>
</div>
<p v-if="error" class="notice" role="alert">{{error}}</p>
<template v-if="tab==='device'">
<div class="retry" v-if="panel.deviceStale">
  <span>{{panel.device?'设备信息暂未更新':'暂时无法读取设备信息'}}</span>
  <NButton size="small" :loading="panel.busy" @click="panel.refresh()">重试设备信息</NButton>
</div>
<p v-else-if="!panel.device" role="status">正在读取设备信息…</p>
<Device/>
<article v-if="panel.device" class="mt-4">
 <div class="flex items-center justify-between gap-3 flex-wrap">
  <h3>硬件快速测试</h3>
  <NButton :disabled="busy||!panel.management||panel.roomsStale||panel.deviceStale||!!bench?.wait||bench?.busy" @click="test()">{{bench?.busy?'测试中…':bench?.wait?'约 '+bench.wait+' 秒后可重测':'一键测试'}}</NButton>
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
 <NSelect v-if="panel.rooms.length" v-model:value="selected" aria-label="监控房间" class="room-picker"
   :options="panel.rooms.map(r=>({value:r.id,label:r.name}))"/>
</div>
<div class="retry" v-if="panel.roomsStale">
  <span>{{room?'当前显示上次读取的房间数据':'暂时无法读取房间数据'}}</span>
  <NButton size="small" :loading="panel.busy" @click="panel.refresh()">重试房间数据</NButton>
</div>
<p v-if="!panel.management&&!panel.roomsStale" role="status">正在读取房间数据…</p>
<p v-else-if="!room&&!panel.roomsStale">请选择房间，或到运行概览新建房间。</p>
<template v-if="room">
<p v-if="!live">房间未运行，启动后可查看实时数据。<RouterLink to="/" class="primary">返回运行概览</RouterLink></p>
<template v-else>
<div class="plan summary">
 <div><small>在线玩家</small><b>{{room.online??'—'}} / {{room.players}}</b></div>
 <div><small>进程 CPU 合计</small><b>{{pct(room.cpu)}}</b></div>
 <div><small>内存合计</small><b>{{size(room.rss)}}</b></div>
 <div><small>本次运行</small><b>{{duration(room.uptime)}}</b></div>
</div>
<p v-if="separate(room)&&room.cavesPhase!=='running'">地面{{phaseText(room.masterPhase!)}} · 洞穴{{phaseText(room.cavesPhase!)}}。<RouterLink to="/" class="primary">管理世界</RouterLink></p>
<p v-if="room.phase!=='running'" class="notice">{{room.phase==='starting'?'世界加载中，正在采集进程数据。':'世界响应尚未确认，请检查下方诊断和房间日志。'}}</p>
<article v-else-if="focusReport" class="mb-4 report">
 <h3>{{focusReport.verdict}}</h3>
 <p v-for="reason in focusReport.reasons" :key="reason" class="warn">{{reason}}</p>
 <p v-if="!focusReport.risk">{{focusReport.explanation}}</p>
</article>
<div class="flex items-center gap-3 my-4 flex-wrap">
 <NSelect v-model:value="metric" aria-label="趋势指标" class="trend-picker"
   :options="['CPU 趋势','内存趋势','模拟速度趋势','实体趋势','玩家趋势'].map((label,i)=>({label,value:i+1}))"/>
 <NSelect v-model:value="minutes" aria-label="趋势时间范围" class="trend-picker"
   :options="[5,15,30,60].map(value=>({value,label:'最近 '+value+' 分钟'}))"/>
 <small>每个世界约 6 秒采集一次 · 仅保留本次运行的数据</small>
</div>
<div class="retry" role="alert" v-if="historyError">{{historyError}}
  <NButton size="small" :disabled="panel.roomsStale" @click="readHistory">重试趋势</NButton>
</div>
<div class="worlds">
 <article v-for="s in worlds" :key="s.world">
  <div class="flex items-center justify-between gap-2 flex-wrap">
   <h3>{{s.world==='Master'?'地面':'洞穴'}} · {{s.online??'—'}} 人</h3>
   <span class="badge" :class="{warn:s.slow>=3||['console','timer','timeout','interval','stalled'].includes(s.sampleState),good:s.samples>=5&&s.speed!=null&&s.speed>=95}">{{simulation(s)}}</span>
  </div>
  <p>{{s.day==null?'世界时间暂不可用':'第 '+s.day+' 天 · '+(seasons[s.season]??'季节未知')+' · '+(periods[s.period]??'时段未知')}}</p>
  <small>{{engine(room,s.world)}}</small>
  <p v-if="s.world==='Caves'&&room.cavesFallback" class="notice">洞穴回退原版 · {{room.cavesFallback}}</p>
  <div class="detail">进程 CPU / 内存 <b>{{pct(s.cpu)}} / {{size(s.rss)}}</b></div>
  <div class="detail">模拟速度 <b :class="{warn:s.slow>=3}">{{pct(s.speed)}}</b></div>
  <div class="detail">实体数 <b>{{s.entities??'—'}}</b></div>
  <p class="sample-note">{{s.speed==null?(hints[s.sampleState]??'尚未收到计时数据。'):s.slow>=3?'连续 '+s.slow+' 次降速，建议检查进程负载和近期新增的模组。':'连续有效样本 '+s.samples+' 次，最近一次在 '+age(s.validAge)+'。'}}</p>
  <Trend :data="history[s.world]??[]" :index="metric" :minutes="minutes"/>
  <details class="diagnosis">
   <summary>采样诊断 · {{s.consoleAge==null?'未收到控制台响应':'上次响应在 '+age(s.consoleAge)}}</summary>
   <div class="detail">进程资源 <b>{{s.cpu!=null&&s.rss!=null?'正常':'数据不完整'}}</b></div>
   <div class="detail">控制台响应 <b>{{freshness(s.consoleAge)}}</b></div>
   <div class="detail">游戏计时 <b>{{s.sampleState==='timer'?'计时接口异常':freshness(s.clockAge)}}</b></div>
   <div class="detail">上次有效模拟速度 <b>{{age(s.validAge)}}</b></div>
   <div class="detail">玩家列表 <b>{{freshness(s.rosterAge)}}</b></div>
   <div class="detail">实体采集 <b>{{s.entities==null?'无有效读数':'正常'}}</b></div>
  </details>
 </article>
</div>
<small class="legend">CPU 按单个逻辑核为 100%。模拟速度表示游戏时间相对真实时间的推进比例，不反映网络延迟。</small>
<article class="mt-4">
 <details>
  <summary>高级诊断 · Lua 引擎测试</summary>
  <p>各世界执行 5 万次固定算术运算，可能短暂占用游戏线程。不会切换引擎。</p>
  <div v-for="s in worlds" :key="s.world" class="detail">{{s.world==='Master'?'地面':'洞穴'}}脚本微测 <b>{{s.luaUs==null?'—':s.luaUs===0?'低于计时精度':s.luaUs+' µs'}}</b></div>
  <NButton class="mt-4" :disabled="busy||panel.roomsStale||room.phase!=='running'" @click="test(true)">测试当前 Lua 引擎</NButton>
  <p v-if="message">{{message}}</p>
 </details>
</article>
</template>
</template>
</template>
</template>
<style scoped>
.retry{display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;color:var(--warn);margin-bottom:12px}
.summary{grid-template-columns:repeat(4,minmax(0,1fr))}
.summary div{background:var(--card);border:1px solid var(--line)}
.summary b{font-size:clamp(15px,1.4vw,23px)}
.worlds{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,400px),1fr));gap:16px}
.report,.worlds article{padding:18px}
.report p{margin-top:4px}
.legend{display:block;margin-top:14px}
.sample-note{min-height:1.6em}
.diagnosis{border-top:1px solid var(--line);padding-top:12px}
@media(max-width:1000px){.summary{grid-template-columns:repeat(2,minmax(0,1fr))}}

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

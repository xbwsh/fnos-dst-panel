<script setup lang="ts">
import {computed,nextTick,onBeforeUnmount,ref,watch} from 'vue'
import {useRoute} from 'vue-router'
import {NButton,NInput,NSelect,type InputInst} from 'naive-ui'
import {Globe,Search,Users} from '@lucide/vue'
import {postLobby} from '../api'
import {usePageRefresh} from '../interactions'
import {usePanel} from '../stores/panel'
import {phaseText} from '../roomRuntime'
import LobbyShare from './LobbyShare.vue'

const names:Record<string,string>={
  'ap-east-1':'亚洲东部','ap-southeast-1':'东南亚','us-east-1':'美国东部','eu-central-1':'欧洲中部'
}
const options=[{value:'all',label:'全部区域'},...Object.entries(names).map(([value,label])=>({value,label}))]
const modes:Record<string,string>={survival:'生存',endless:'无尽',wilderness:'荒野',relaxed:'轻松',lightsout:'永夜'}
const seasons:Record<string,string>={spring:'春季',summer:'夏季',autumn:'秋季',winter:'冬季'}
const display=(labels:Record<string,string>,value:string)=>Object.hasOwn(labels,value)?labels[value]:value
interface Region{
  region:string,state:'ok'|'stale'|'error',checkedAt:number,refreshing?:boolean
}
interface Entry{
  name:string,region:string,connected:number|null,maxConnections:number|null,
  password:boolean|null,mods:boolean|null,pvp:boolean|null,dedicated:boolean|null,
  mode:string|null,season:string|null,version:number|null,port:number|null,paused:boolean|null,allowNewPlayers:boolean|null
}
interface Page{protocol:number,results:Entry[],regions:Region[],total:number,page:number,pageSize:number}
type Query={name:string,region:string,page:number}
const route=useRoute(),panel=usePanel()
const term=ref(''),region=ref('all'),input=ref<InputInst>()
const busy=ref(false),error=ref(''),result=ref<Page>(),query=ref<Query>()
const pages=computed(()=>result.value?Math.ceil(result.value.total/result.value.pageSize):0)
const unavailable=computed(()=>result.value?.regions.every(r=>r.state==='error'))
const partial=computed(()=>result.value?.regions.some(r=>r.state!=='ok'))
const updating=computed(()=>result.value?.regions.some(r=>r.refreshing))
const reference=computed(()=>!panel.roomsStale&&query.value?.name===route.query.name
  ?panel.rooms.find(r=>r.name===route.query.name&&String(r.port)===route.query.port):undefined)
const stamp=(time:number)=>new Date(time*1000).toLocaleString('zh-CN',{month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false})
const same=(room:Entry)=>room.name===query.value?.name
const stale=(room:Entry)=>result.value?.regions.find(r=>r.region===room.region)?.state==='stale'

function valid(data:Page,area:string){
  const selected=area==='all'?Object.keys(names):[area]
  return data?.protocol===1&&data.pageSize===20&&Number.isSafeInteger(data.page)&&data.page>=1&&
    Number.isSafeInteger(data.total)&&data.total>=0&&Array.isArray(data.results)&&data.results.length<=data.pageSize&&
    Array.isArray(data.regions)&&data.regions.length===selected.length&&selected.every(id=>data.regions.some(r=>
      r?.region===id&&['ok','stale','error'].includes(r.state)&&Number.isFinite(r.checkedAt)))&&
    data.results.every(r=>typeof r?.name==='string'&&data.regions.some(s=>s.region===r.region&&s.state!=='error'))
}

let serial=0,timer:number|undefined
const heading=ref<HTMLElement>()
async function load(q:Query,force=false,scroll=false,retries=2){
  clearTimeout(timer)
  const turn=++serial
  busy.value=true
  error.value=''
  if(q.name!==query.value?.name||q.region!==query.value.region)result.value=undefined
  query.value=q
  try{
    const data:Page=await postLobby(['search',q.region,q.page,force?'1':'0',q.name].join('\n'))
    if(turn!==serial)return
    if(!valid(data,q.region))throw Error('大厅数据不完整，请稍后再试。')
    result.value=data
    query.value={...q,page:data.page}
    if(updating.value&&retries)timer=window.setTimeout(()=>load(q,false,false,retries-1),3000)
    if(scroll){
      await nextTick()
      heading.value?.scrollIntoView({block:'start'})
    }
  }catch(e){
    if(turn!==serial)return
    error.value=e instanceof Error&&e.name==='Error'?e.message:'大厅查询失败，请检查网络后重试。'
  }finally{if(turn===serial)busy.value=false}
}
function submit(){
  if(busy.value)return
  const name=term.value.trim()
  if(!name||[...name].length>64||/\p{Cc}/u.test(name)){
    error.value='请输入 1 至 64 个字符的房间名。'
    input.value?.focus()
    return
  }
  void load({name,region:region.value,page:1})
}
function pageTo(page:number){
  if(!busy.value&&query.value)void load({...query.value,page},false,true)
}
function reload(force=false){
  if(!busy.value&&query.value)return load(query.value,force)
}
usePageRefresh(()=>reload())
watch(()=>route.fullPath,()=>{
  if(route.path!=='/lobby')return
  clearTimeout(timer)
  serial++
  busy.value=false
  result.value=query.value=undefined
  error.value=''
  term.value=typeof route.query.name==='string'?route.query.name:''
  region.value='all'
  if(term.value)submit()
},{immediate:true})
onBeforeUnmount(()=>{serial++;clearTimeout(timer)})
</script>

<template>
<div class="lobby">
  <div class="intro">
  <article class="lobby-search">
    <h2><Globe :size="21"/>Klei 大厅 · Steam</h2>
    <form @submit.prevent="submit">
      <NInput ref="input" v-model:value="term" clearable :disabled="busy" :input-props="{'aria-label':'房间名'}" placeholder="输入房间名或关键词"/>
      <NSelect v-model:value="region" :options="options" :disabled="busy" aria-label="大厅区域"/>
      <NButton attr-type="submit" type="primary" :loading="busy" :disabled="busy">
        <template #icon><Search :size="16"/></template>查询
      </NButton>
    </form>
    <small>大厅列表有延迟，实际连接以游戏为准。</small>
    <p v-if="error" class="warn" role="alert">{{error}}{{result?' 下方保留上次查询结果。':''}}</p>
  </article>
  <LobbyShare/>
  </div>
  <section v-if="query" class="results" :aria-busy="busy">
    <div ref="heading" class="result-head">
      <h2><bdi>{{query.name}}</bdi><small v-if="result&&!unavailable">{{partial?'已返回':'共'}} {{result.total}} 个房间</small></h2>
      <div class="actions">
        <template v-if="result&&(pages>1||result.page>1)">
          <NButton size="small" :disabled="busy||result.page<=1" @click="pageTo(result.page-1)">上一页</NButton>
          <span>{{result.page}} / {{pages||1}}</span>
          <NButton size="small" :disabled="busy||result.page>=pages" @click="pageTo(result.page+1)">下一页</NButton>
        </template>
        <NButton size="small" :disabled="busy" @click="reload(true)">刷新大厅</NButton>
      </div>
    </div>
    <p v-if="reference" class="reference">本机地面 {{phaseText(reference.masterPhase??reference.phase)}} · 端口 {{reference.port}}。同名同端口也可能来自其他服务器。</p>
    <div v-if="result" class="region-stamps">
      <small v-for="area in result.regions" :key="area.region" :class="{warn:area.state!=='ok'}">
        {{names[area.region]}} · {{area.refreshing?'刷新中':area.state==='error'?'查询失败':area.state==='stale'?'旧缓存':'已查询'}}
        <time v-if="area.checkedAt>0" :title="stamp(area.checkedAt)">{{stamp(area.checkedAt)}}</time>
      </small>
    </div>
    <p v-if="busy||updating" role="status">{{busy?'正在查询大厅…':'部分区域仍在更新，可稍后刷新。'}}</p>
    <p v-else-if="unavailable" role="alert" class="warn">暂时无法获取大厅列表，无法判断房间是否已开服。请检查 NAS 网络后重试。</p>
    <template v-else-if="result">
      <p v-if="partial" role="status" class="warn">部分区域查询失败或使用旧缓存，结果可能不完整。</p>
      <p v-if="!result.results.length" role="status">{{result.total?'大厅列表有变化，请重新查询。':'暂未搜到匹配房间。请确认名称、区域或稍后刷新，不代表服务器已关闭。'}}</p>
    </template>
    <div v-if="result?.results.length" class="lobby-grid">
      <article v-for="(room,i) in result.results" :key="i" class="lobby-room">
        <div class="identity">
          <h3 dir="auto">{{room.name}}</h3>
          <strong aria-label="在线人数"><Users :size="16"/>{{room.connected??'—'}} / {{room.maxConnections??'—'}}</strong>
        </div>
        <div class="flags">
          <span v-if="stale(room)" class="badge warn">旧缓存</span>
          <span v-if="same(room)" class="badge good">{{reference&&room.port===reference.port?'同名同端口':'同名'}}</span>
          <span v-if="room.password!=null" class="badge">{{room.password?'需密码':'无密码'}}</span>
          <span v-if="room.allowNewPlayers===false" class="badge warn">限制新玩家</span>
          <span v-if="room.paused" class="badge">已暂停</span>
          <span v-if="room.dedicated" class="badge">专服</span>
          <span v-if="room.mods" class="badge">含模组</span>
          <span v-if="room.pvp" class="badge">PvP</span>
        </div>
        <div class="details">
          <small>{{names[room.region]}}</small>
          <small v-if="room.mode">{{display(modes,room.mode)}}</small>
          <small v-if="room.season">{{display(seasons,room.season)}}</small>
          <small v-if="room.port">端口 {{room.port}}</small>
          <small v-if="room.version">版本 {{room.version}}</small>
        </div>
      </article>
    </div>
  </section>
</div>
</template>

<style scoped>
.lobby,.results,.intro{display:grid;gap:16px;grid-template-columns:minmax(0,1fr);overflow-wrap:anywhere}
.lobby{container-type:inline-size}
@container(min-width:1140px){.intro{grid-template-columns:minmax(0,1.25fr) minmax(0,1fr)}}
.lobby-search{container-type:inline-size}
h2,.result-head,.actions,.identity,strong,.flags,.details,.region-stamps{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
h2{min-width:0}
svg,strong{color:var(--accent)}
form{display:grid;gap:10px;grid-template-columns:minmax(0,1fr) 150px auto;margin:14px 0 8px}
form>*{min-width:0}
@container(max-width:540px){
  form{grid-template-columns:minmax(0,1fr) auto}
  form>:first-child{grid-column:1/-1}
}
.result-head,.identity{justify-content:space-between;align-items:flex-start}
.result-head{scroll-margin-top:12px;align-items:center}
.actions{margin-left:auto;font-size:13px}
.results{gap:12px}
p{font-size:14px}
h2 small{font-weight:400}
.region-stamps{gap:4px 20px}
.region-stamps time{margin-left:4px;font-variant-numeric:tabular-nums}
.lobby-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,385px),1fr));gap:14px}
.lobby-room{display:flex;flex-direction:column;gap:12px}
h3{flex:1 1 125px;font-size:16px}
strong{gap:6px;font-variant-numeric:tabular-nums}
.flags,.details{gap:6px}
.flags:empty{display:none}
.details{border-top:1px solid var(--line);padding-top:10px;margin-top:auto;gap:5px 12px}
@media(max-width:820px){.lobby article{padding:14px}}
@media(max-width:540px){
  .lobby,.intro,.results{gap:10px}
  form{margin:8px 0 4px;gap:8px}
  .region-stamps{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:4px 10px}
  .region-stamps time{display:block;margin-left:0}
}
</style>

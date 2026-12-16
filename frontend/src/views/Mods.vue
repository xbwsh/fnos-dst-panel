<script lang="ts">
// Keep only preview URLs for the open panel. Version checks always use fresh data.
const coverCache=new Map<string,{url:string,expires:number}>()
</script>

<script setup lang="ts">
import {computed,inject,ref,onBeforeUnmount,watch} from 'vue'
import ModDetail from './ModDetail.vue'
import {useRoute,useRouter} from 'vue-router'
import {NTabs,NTab,NSelect,NButton,NInput} from 'naive-ui'
import {Download,Puzzle} from '@lucide/vue'
import {controlsKey} from '../management/context'
import {usePanel} from '../stores/panel'
import {postRoom,type Workshop} from '../api'

const controls=inject(controlsKey)!
const panel=usePanel()
const router=useRouter()
const draft=controls.hasDraft()
const hasKey=ref<boolean>()
void postRoom('catalog\nsettings').then(data=>{hasKey.value=data.hasKey}).catch(()=>{hasKey.value=undefined})
const roomId=ref(panel.rooms.find(r=>!r.phase||r.phase==='failed')?.id??panel.rooms[0]?.id)
const target=computed(()=>panel.rooms.find(r=>r.id===roomId.value&&(!r.phase||r.phase==='failed')))
function configure(){
  if(!draft&&!target.value)return
  controls.openMods(target.value)
  router.push('/')
}
const route=useRoute()
const tab=ref(route.query.tab==='library'?'library':'workshop')
const detailId=ref('')
watch(()=>route.query.tab,value=>{tab.value=value==='library'?'library':'workshop'})
function locate(id:string){
  detailId.value=''
  search.value=id
  tab.value='library'
}
function download(id:string){
  detailId.value=''
  void run('add',id)
}
const localDetail=computed(()=>library.value.items.find(m=>m.id===detailId.value))
const remoteDetail=computed(()=>results.value.find(m=>m.id===detailId.value)??records.value[detailId.value])
const search=ref(''),error=ref(''),busy=ref(false)
const library=computed<Workshop>(()=>panel.management?.workshop??{steam:false,items:[],job:null})
const job=computed(()=>library.value.job)
const locked=computed(()=>busy.value||job.value?.stage==='running')
const rows=computed(()=>library.value.items.filter(m=>
  [m.id,m.name,m.author].join(' ').toLowerCase().includes(search.value.trim().toLowerCase())
).map(m=>({...m,rooms:panel.rooms.filter(r=>r.modsM?.includes(m.id)||r.modsC?.includes(m.id)).map(r=>r.name)})))

interface Remote {id:string,name:string,author:string,description:string,image:string,manifest:string,bytes:number,updated:number,legacy:boolean}
const sort=ref('trend'),term=ref(''),query=ref(''),results=ref<Remote[]>([]),page=ref(0),pages=ref(0)
const checking=ref(false),loading=ref(false),updating=ref(false),stop=ref(false)
const records=ref<Record<string,Remote>>({}),checked=ref(false)
const clientIds=ref(new Set<string>())
const clientNotice='该模组仅供客户端使用，请在游戏客户端订阅，专服无需安装。'
const clientOnly=(id:string)=>clientIds.value.has(id)||library.value.items.some(m=>m.id===id&&m.client)
const installed=(id:string)=>library.value.items.some(m=>m.id===id)
const status=(m:Workshop['items'][number])=>{
  if(clientOnly(m.id))return '仅客户端'
  const data=records.value[m.id]
  if(!data?.manifest||m.manifest==='0'||!m.manifest||data.manifest==='0')return checked.value?'无法确认':'待检查'
  return m.manifest===data.manifest?'已是最新':'可更新'
}
const pending=computed(()=>library.value.items.filter(m=>status(m)==='可更新'))
const size=(v:number)=>!v?'':v<1048576?Math.ceil(v/1024)+' KiB':(v/1048576).toFixed(2)+' MiB'
const total=computed(()=>job.value&&records.value[job.value.id]?.bytes||0)
const delay=(ms:number)=>new Promise(resolve=>setTimeout(resolve,ms))
let gone=false
onBeforeUnmount(()=>{gone=true;stop.value=true})
const summary=ref('')
function routeInfo(data:{source:string,route:string,ms:number,retried:boolean,cacheAge?:number,notice?:string}){
  if(!data.source)return ''
  const time=data.cacheAge==null?data.ms+' ms':Math.ceil(data.cacheAge/60)+' 分钟内的缓存'
  return [data.source,data.route,time,data.retried&&data.cacheAge==null?'已重试':'',data.notice].filter(Boolean).join(' · ')
}
const covers=ref<Record<string,string>>({})
function rememberCover(item:Remote){
  if(!item.image||!installed(item.id))return
  covers.value[item.id]=item.image
  coverCache.set(item.id,{url:item.image,expires:Date.now()+30*60_000})
}
function coverFailed(id:string){
  delete covers.value[id]
  coverCache.delete(id)
}
async function queryWorkshop(args:string[]){
  const {ticket}=await postRoom(['catalog',...args].join('\n'))
  const until=Date.now()+119000
  for(let i=0;!gone&&Date.now()<until;i++){
    await delay(i<6?500:1200)
    const data=await postRoom('catalog\npoll\n'+ticket)
    if(data.pending)continue
    if(gone)throw Error('页面已关闭')
    for(const item of data.rows??[])rememberCover(item)
    return data
  }
  throw Error('查询超时，请重试')
}
async function catalog(args:string[],remember=true){
    const data=await queryWorkshop(args)
    for(const id of data.clientIds??[])clientIds.value.add(id)
    if(remember&&data.cacheAge==null)for(const item of data.rows){
      clientIds.value.delete(item.id)
      records.value[item.id]=item
    }
    return data
}
// Background previews must not change update badges or interrupt foreground actions.
let fetchingCovers=false
const queued=new Set<string>()
async function loadCovers(){
  if(fetchingCovers)return
  fetchingCovers=true
  try{
    while(!gone&&queued.size){
      const ids=Array.from(queued).slice(0,40)
      for(const id of ids)queued.delete(id)
      try{await queryWorkshop(['check',ids.join(',')])}
      catch{break} // Offline libraries remain usable with placeholders.
    }
  }finally{fetchingCovers=false}
}
watch(()=>library.value.items.map(m=>m.id).join(','),(_,previous)=>{
  const known=new Set(previous?.split(','))
  const ids=new Set(library.value.items.map(m=>m.id))
  for(const id of coverCache.keys())if(!ids.has(id))coverCache.delete(id)
  for(const id of known)if(!ids.has(id)){
    queued.delete(id)
    delete covers.value[id]
  }
  for(const id of ids){
    if(known.has(id))continue
    const cached=coverCache.get(id)
    if(cached)covers.value[id]=cached.url
    if(!cached||cached.expires<=Date.now()){
      const record=records.value[id]
      if(record?.image)rememberCover(record)
      else queued.add(id)
    }
  }
  void loadCovers()
},{immediate:true})
async function browse(n=1){
  if(loading.value)return
  loading.value=true;error.value='';summary.value=''
  if(n===1)query.value=term.value.trim()
  try{
    const id=parseId(query.value)
    if(!id&&hasKey.value===false)return
    const data=await catalog(id?['check',id]:[sort.value,String(n),query.value])
    if(id&&clientOnly(id))throw Error(clientNotice)
    summary.value=routeInfo(data)
    results.value=data.rows.filter((m:Remote)=>!clientOnly(m.id));page.value=n;pages.value=data.pages
  }catch(e){error.value=(e as Error).message;page.value=0;results.value=[]}
  finally{loading.value=false}
}
async function scan(){
  checking.value=true;error.value='';checked.value=false
  const ids=library.value.items.filter(m=>!m.client).map(m=>m.id)
  for(const id of ids)delete records.value[id]
  try{
    for(let i=0;i<ids.length;i+=40)await catalog(['check',ids.slice(i,i+40).join(',')])
    checked.value=true
  }catch(e){error.value=(e as Error).message}
  finally{checking.value=false}
}
type PlanItem={id:string,name:string,installed:boolean}
const planning=ref(''),notice=ref('')
const label=(id:string)=>library.value.items.find(m=>m.id===id)?.name||records.value[id]?.name||id
async function review(id:string,mode:'add'|'repair'|'update'){
  const repair=mode==='repair',upgrade=mode==='update'
  if(clientOnly(id))throw Error(clientNotice)
  if(mode==='add'&&installed(id))throw Error('模组已在库中，可在模组库检查前置')
  notice.value=''
  planning.value=id
  let plan
  try{
    plan=hasKey.value===false?{unavailable:'未配置 Steam Web API Key'}:await catalog(['plan',id],false)
  }finally{planning.value=''}
  if(gone)return false
  if(plan.unavailable){
    if(repair)throw Error(plan.unavailable+'，无法检查前置模组')
    const action=upgrade?'更新':'下载'
    if(!await controls.requestConfirm('未能检查前置模组',plan.unavailable+'。仅'+action+'模组 '+id+' 可能导致缺少前置。请确认来源可信，并手动核对依赖。','仅'+action+'此项')||gone)return false
    await postRoom(['workshop',mode,id].join('\n'))
    return true
  }
  const list:PlanItem[]=plan.items
  const main=list.at(-1)
  if(!main||main.id!==id||!plan.plan)throw Error('前置清单无效，请重试')
  if(main.installed!==(mode!=='add'))throw Error('模组库已变更，请刷新后重试')
  const deps=list.slice(0,-1)
  const missing=deps.filter(m=>!m.installed)
  const title=missing.length?'需要下载 '+missing.length+' 个前置模组':repair?'前置检查完成':'下载模组'
  const lines=[(main.name||'工坊模组')+' · '+id,
    ...deps.map(m=>(m.installed?'已安装':'待下载')+' · '+(m.name||'工坊模组')+'（'+m.id+'）')]
  if(!deps.length)lines.push('Steam 未列出前置模组。')
  if(repair&&!missing.length){
    notice.value=lines.join(' · ')
  }else if(!upgrade||missing.length){
    lines.push(upgrade?'先安装缺少的前置，再更新此模组。':'按上列顺序下载，已安装的前置会跳过。不会自动修改房间。')
    lines.push('请确认信任这些模组的来源，启用后专服会执行其代码。')
    if(!await controls.requestConfirm(title,lines.join('\n'),missing.length?(upgrade?'补齐并更新':repair?'下载前置':'一起下载'):'开始下载')||gone)return false
  }
  await postRoom(['workshop',upgrade?'upgrade':'bundle',plan.plan].join('\n'))
  return true
}
async function update(ids:string[]){
  if(locked.value||updating.value||!await controls.requestConfirm('更新 '+ids.length+' 个模组','请先停止所有房间并备份存档。新文件将供所有引用房间使用，请确认信任模组作者。离开页面会停止排队。','开始更新'))return
  updating.value=true;stop.value=false;error.value=''
  try{
    for(const id of ids){
      if(stop.value||gone)break
      if(!await review(id,'update'))return
      while(!gone){
        await delay(1000)
        await panel.refresh()
        if(panel.error)throw Error('刷新失败，已停止后续更新')
        const j=job.value
        if(j?.rootId!==id||!j.update)throw Error('任务已更换，已停止后续更新')
        if(j.stage==='done')break
        if(j.stage!=='running')return
      }
    }
  }catch(e){error.value=(e as Error).message}
  finally{updating.value=false}
}
function parseId(raw:string){
  let id=raw.trim()
  if(!/^\d+$/.test(id)){
    try{
      const url=new URL(id)
      if(!/^https?:$/.test(url.protocol)||url.hostname!=='steamcommunity.com'||!/^\/(sharedfiles|workshop)\/filedetails\/?$/.test(url.pathname))return ''
      id=url.searchParams.get('id')??''
    }catch{return ''}
  }
  return /^[1-9]\d{0,19}$/.test(id)?id:''
}
async function run(action:'add'|'repair'|'remove'|'cancel',value:string){
  if(busy.value)return
  error.value=''
  busy.value=true
  try{
    if(action==='cancel'){
      stop.value=true
      const response=await fetch('/app/dstpanel/api/task/cancel',{method:'POST',redirect:'manual',signal:AbortSignal.timeout(12000),headers:{'X-DST-Action':'steamcmd','X-DST-Task':value}})
      const data=await response.json()
      if(!response.ok||!data.accepted)throw Error(data.error||'任务已结束或更换，请刷新')
    }else{
      const id=parseId(value)
      if(!id)throw Error('请输入数字 ID 或 Steam 创意工坊物品链接')
      if(action==='remove'){
        if(!await controls.requestConfirm('移除模组 '+id,'将删除此模组的本地文件。下次使用需要重新下载。','移除','error'))return
        await postRoom('workshop\nremove\n'+id)
      }else{
        if(!await review(id,action))return
      }
    }
    await panel.refresh()
  }catch(e){error.value=e instanceof Error?e.message:'请求失败，请刷新重试'}
  finally{busy.value=false}
}
</script>

<template>
  <NTabs v-model:value="tab" class="mod-tabs" type="line" aria-label="模组管理">
    <NTab name="workshop">创意工坊</NTab>
    <NTab name="library">模组库 · {{library.items.length}}</NTab>
  </NTabs>
  <ModDetail v-if="detailId" :key="detailId" :id="detailId" :name="localDetail?.name||remoteDetail?.name||'工坊模组 '+detailId"
    :image="covers[detailId]||remoteDetail?.image" :author="remoteDetail?.author" :description="remoteDetail?.description"
    :legacy="remoteDetail?.legacy" :locked="locked||updating||clientOnly(detailId)" :library="library" :query="queryWorkshop"
    @close="detailId=''" @locate="locate" @download="download"/>
  <div v-if="job||error||planning||notice" class="feedback">
    <div v-if="job" class="task" role="status" :class="{warn:job.stage==='failed'}">
      <div class="flex flex-wrap justify-between items-center gap-2">
        <span><template v-if="job.count>1">{{job.position}} / {{job.count}} · </template>{{job.id}} · {{job.message}} <template v-if="job.stage==='running'"> · {{job.elapsed}} 秒</template></span>
        <NButton v-if="job.control" size="small" :disabled="busy||!job.control.canCancel" @click="run('cancel',job.control.id)">{{job.control.cancelling?'正在取消':'取消下载'}}</NButton>
        <NButton v-else-if="(job.stage==='failed'||job.stage==='cancelled')&&!clientOnly(job.id)&&!job.message.includes('仅供客户端')" size="small" :disabled="locked" @click="job.update?update([job.rootId]):run(installed(job.rootId)?'repair':'add',job.rootId)">重新下载</NButton>
      </div>
      <template v-if="job.stage==='running'">
        <small v-if="job.bytes">已写入 {{size(job.bytes)}} <template v-if="total"> / {{size(total)}} · 约 {{Math.min(99,Math.floor(job.bytes*100/total))}}%</template></small>
        <progress :value="total?Math.min(job.bytes,total):undefined" :max="total||1" aria-label="正在下载"/>
      </template>
    </div>
    <p v-if="planning" role="status">正在检查 {{label(planning)}} 的前置模组…</p>
    <p v-if="notice" role="status">{{notice}}</p>
    <p v-if="error" role="alert" class="warn">{{error}}</p>
  </div>
  <article v-show="tab==='workshop'" class="workshop">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2>发现模组</h2>
      <RouterLink to="/network">网络设置与诊断</RouterLink>
    </div>
    <p v-if="hasKey===false">按名称搜索或查看排行，请先<RouterLink to="/network">配置 Steam Web API Key</RouterLink>。也可以直接输入工坊 ID 或物品链接。</p>
    <form @submit.prevent="browse()">
      <NInput v-model:value="term" :placeholder="hasKey===false?'输入工坊 ID 或物品链接':'输入模组名称、工坊 ID 或链接'" clearable/>
      <NSelect v-if="hasKey!==false" v-model:value="sort" :disabled="loading" aria-label="工坊排序" class="sort-picker"
        :options="[{value:'trend',label:'热门排行'},{value:'mostrecent',label:'最新发布'},{value:'lastupdated',label:'最近更新'}]"
        @update:value="browse()"/>
      <NButton attr-type="submit" type="primary" :disabled="hasKey===false&&!parseId(term)" :loading="loading">{{hasKey===false?'查询详情':term.trim()?'搜索':'浏览热门'}}</NButton>
      <NButton v-if="parseId(term)&&!clientOnly(parseId(term))" :disabled="loading||locked||updating||!library.steam" @click="run('add',term)"><Download :size="16"/> 下载模组</NButton>
    </form>
    <small v-if="loading" role="status">正在连接 Steam，遇到网络故障会自动重试…</small>
    <small v-else-if="summary">{{summary}}</small>
    <p v-if="panel.management&&!library.steam">需要先到 <RouterLink to="/tools">安装与更新</RouterLink> 安装 SteamCMD。</p>
    <p v-else>下载前会检查 Steam 声明的前置模组，过滤仅客户端模组。点击封面或名称查看详情。</p>
    <template v-if="page">
      <div class="flex items-center flex-wrap gap-3">
        <NButton size="small" :disabled="loading||page<=1" @click="browse(page-1)">上一页</NButton>
        <span>{{page}} / {{pages||1}}</span>
        <NButton size="small" :disabled="loading||page>=pages" @click="browse(page+1)">下一页</NButton>
        <NButton size="small" quaternary @click="page=0">收起结果</NButton>
      </div>
      <p v-if="!results.length">没有找到匹配的饥荒联机版模组。</p>
      <div class="catalog">
        <section v-for="m in results" :key="m.id">
          <button type="button" class="catalog-open" @click="detailId=m.id">
            <img v-if="m.image" :src="m.image" alt="" loading="lazy" referrerpolicy="no-referrer" @error="($event.target as HTMLImageElement).hidden=true"/>
            <span><strong>{{m.name||m.id}}</strong><small>{{m.author||m.id}}</small></span>
          </button>
          <p :title="m.description">{{m.description}}</p>
          <div class="flex items-center justify-between gap-2">
            <small>{{size(m.bytes)}} · {{new Date(m.updated*1000).toLocaleDateString()}}</small>
            <NButton size="small" :disabled="locked||updating||installed(m.id)||m.legacy||!library.steam" @click="run('add',m.id)">{{installed(m.id)?'已下载':m.legacy?'旧版暂不支持':'下载'}}</NButton>
          </div>
        </section>
      </div>
    </template>
  </article>
  <article v-show="tab==='library'" class="workshop mod-library">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2>已安装模组</h2>
      <NButton v-if="library.items.length" :loading="checking" :disabled="locked||updating" @click="scan">检查更新</NButton>
      <NButton v-if="pending.length" type="primary" :disabled="locked||checking||updating" @click="update(pending.map(m=>m.id))">更新全部 · {{pending.length}}</NButton>
      <NInput v-if="library.items.length" v-model:value="search" class="filter-mods" placeholder="搜索名称、作者或 ID" clearable/>
    </div>
    <div v-if="draft||panel.rooms.length" class="flex items-center flex-wrap gap-3">
      <NSelect v-if="!draft" v-model:value="roomId" aria-label="选择房间" placeholder="选择房间" class="room-picker"
        :options="panel.rooms.map(r=>({value:r.id,label:r.name+(r.phase&&r.phase!=='failed'?' · 请先停服':''),disabled:!!r.phase&&r.phase!=='failed'}))"/>
      <NButton type="primary" :disabled="!draft&&!target" @click="configure">{{draft?'继续配置房间模组':'配置房间模组'}}</NButton>
    </div>
    <p v-if="!rows.length">{{library.items.length?'没有匹配的模组':'模组库为空，添加后可在多个房间共用。'}}</p>
    <div v-for="item in rows" :key="item.id" class="mod-row">
      <div class="mod-identity">
        <button type="button" class="mod-cover" :aria-label="'查看模组详情 '+item.id" @click="detailId=item.id">
          <img v-if="covers[item.id]" :key="covers[item.id]" :src="covers[item.id]" alt="" width="72" height="72"
            loading="lazy" decoding="async" referrerpolicy="no-referrer" @error="coverFailed(item.id)"/>
          <Puzzle v-else :size="26" :stroke-width="1.6"/>
        </button>
        <div>
          <button type="button" class="mod-name" @click="detailId=item.id"><strong>{{item.name||records[item.id]?.name||'工坊模组 '+item.id}}</strong></button>
          <p>{{[item.id,item.author,item.version,item.bytes!=null?(item.bytes/1048576).toFixed(2)+' MiB':''].filter(Boolean).join(' · ')}}</p>
          <p v-if="item.requires?.length">前置 · {{item.requires.map(id=>label(id)+(installed(id)?'':'（缺失）')).join('、')}}</p>
          <span v-if="clientOnly(item.id)" class="warn">仅客户端模组，请取消房间引用后移除。</span>
          <span v-else-if="!item.ready" class="warn">文件不完整，请停用后移除并重新下载</span>
        </div>
      </div>
      <span class="mod-usage">{{item.rooms.length?'已引用 · '+item.rooms.join('、'):'未被房间引用'}}</span>
      <small class="mod-status">{{status(item)}}</small>
      <div class="mod-actions">
        <NButton v-if="item.ready&&!clientOnly(item.id)" class="check-requires" size="small" :loading="planning===item.id" :disabled="locked||checking||updating" @click="run('repair',item.id)">检查前置</NButton>
        <NButton v-if="!clientOnly(item.id)" size="small" :disabled="locked||checking||updating" @click="update([item.id])">{{status(item)==='可更新'?'更新':'重新下载'}}</NButton>
        <NButton size="small" :disabled="locked||updating||!!item.rooms.length" @click="run('remove',item.id)">移除</NButton>
      </div>
    </div>
  </article>
</template>

<style scoped>
.workshop{display:grid;gap:16px;margin-bottom:18px;overflow-wrap:anywhere}
form{display:flex;gap:12px;align-items:center}
form .n-input{min-width:0;flex:1}
.filter-mods{width:min(100%,260px)}
.mod-library{container-type:inline-size;grid-template-columns:minmax(0,1fr)}
.mod-row{display:grid;grid-template-columns:minmax(0,1fr) clamp(120px,18%,240px) 78px 260px;align-items:center;gap:12px;border-top:1px solid var(--line);padding-top:16px}
.mod-usage,.mod-status{color:var(--sub);font-size:14px;line-height:22px}
.mod-usage{text-align:right}
.mod-status{text-align:center}
.mod-actions{display:flex;align-items:center;justify-content:flex-end;flex-wrap:wrap;gap:12px}
.mod-actions .n-button:not(:last-child){min-width:80px}
.mod-actions .n-button.check-requires{min-width:104px}
@container (max-width:800px){
  .mod-row{grid-template-columns:minmax(0,1fr) 78px 260px}
  .mod-identity{grid-column:1/-1}
  .mod-usage{text-align:left}
}
@container (max-width:500px){
  .mod-row{grid-template-columns:minmax(0,1fr) auto;gap:8px}
  .mod-actions{grid-column:1/-1;gap:8px}
}
.mod-identity{display:flex;align-items:center;gap:14px;min-width:0}
.mod-identity>div{min-width:0;display:grid;gap:4px}
.mod-identity p{margin:0}
.mod-cover{flex:none;display:grid;place-items:center;width:72px;height:72px;overflow:hidden;background:var(--bg);color:var(--sub);border-radius:var(--dst-radius-detail);outline:1px solid var(--line);outline-offset:-1px}
.mod-cover img{width:100%;height:100%;object-fit:cover}
@media(max-width:560px){.mod-cover{width:56px;height:56px}.mod-identity{gap:10px}}
p{color:var(--sub);font-size:14px}
a{color:var(--accent);font-weight:600}
a svg{display:inline}
.task{background:var(--bg);padding:12px 16px;border-radius:var(--dst-radius-group)}
.warn{color:var(--warn)}
progress{width:100%;height:6px;accent-color:var(--accent)}
.catalog{display:grid;gap:14px;grid-template-columns:repeat(auto-fill,minmax(min(100%,310px),1fr))}
.catalog section{display:grid;grid-template-columns:auto 1fr;gap:12px;align-items:center;padding:16px;border:1px solid var(--line);border-radius:var(--dst-radius-group)}
.mod-tabs{margin-bottom:18px}
.feedback{margin-bottom:16px;display:grid;gap:8px}
.feedback .task{background:var(--card);border:1px solid var(--line)}
.catalog-open{grid-column:1/-1;display:flex;align-items:center;gap:12px}
.catalog-open img{flex:none}
.catalog-open,.mod-cover,.mod-name{text-align:left;cursor:pointer}
.mod-name{justify-self:start;max-width:100%;overflow-wrap:anywhere}
.catalog-open:hover strong,.mod-name:hover{color:var(--accent);text-decoration:underline}
.mod-cover:hover{outline:2px solid var(--accent)}
.catalog-open:focus-visible,.mod-cover:focus-visible,.mod-name:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
.catalog img{width:64px;height:64px;object-fit:cover;border-radius:var(--dst-radius-control)}
.catalog p,.catalog div:last-child{grid-column:1/-1}
.catalog p:empty{display:none}
.catalog p{margin:0;display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;overflow:hidden;min-height:4.8em}
.catalog small{display:block;color:var(--sub)}
@media(max-width:560px){form{flex-wrap:wrap}form .n-input{flex-basis:100%}}
</style>

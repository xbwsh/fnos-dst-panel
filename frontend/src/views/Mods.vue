<script setup lang="ts">
import {panelFetch} from '../gateway'
import {computed,inject,ref,onBeforeUnmount,watch,nextTick} from 'vue'
import {fetchCatalog,type Preview} from '../management/catalog'
import {activeTask,confirmTask,sendTask,stateText} from '../management/tasks'
import type {ModTask} from '../api'
import ModTransfer from './ModTransfer.vue'
import ModDetail from './ModDetail.vue'
import {useRoute,useRouter} from 'vue-router'
import {closure,usage,planChange,type Side} from '../management/library'
import {NCheckbox,NTabs,NTab,NSelect,NButton,NInput} from 'naive-ui'
import {Download,Puzzle} from '@lucide/vue'
import {controlsKey} from '../management/context'
import {usePanel} from '../stores/panel'
import {postRoom,type Workshop} from '../api'

const controls=inject(controlsKey)!
const panel=usePanel()
const router=useRouter()
const draftRoom=controls.modDraft()
const draft=!!draftRoom
const hasKey=ref<boolean>()
void postRoom('catalog\nsettings').then(data=>{hasKey.value=data.hasKey}).catch(()=>{hasKey.value=undefined})
const roomId=ref(draftRoom?.id??panel.rooms.find(r=>!r.phase||r.phase==='failed')?.id??panel.rooms[0]?.id)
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
  filter.value='all'
  search.value=id
  tab.value='library'
}
function download(id:string){
  detailId.value=''
  void run('add',id)
}
const localDetail=computed(()=>library.value.items.find(m=>m.id===detailId.value))
const remoteDetail=computed(()=>results.value.find(m=>m.id===detailId.value)??records.value[detailId.value]??metadata.value[detailId.value])
const search=ref(''),error=ref(''),busy=ref(false)
const library=computed<Workshop>(()=>panel.management?.workshop??{steam:false,items:[],job:null})
const job=computed(()=>{
  const current=library.value.job
  if(current?.taskKey&&!library.value.tasks?.some(t=>t.key===current.taskKey&&t.id===current.rootId))return null
  if(current&&current.stage!=='running'&&queued(current.rootId))return null
  return current
})
const queueFault=computed(()=>library.value.queueError)
const locked=computed(()=>busy.value)
interface Remote {id:string,name:string,author:string,description:string,image:string,manifest:string,bytes:number,updated:number,legacy:boolean}
const sort=ref('trend'),term=ref(''),query=ref(''),results=ref<Remote[]>([]),page=ref(0),pages=ref(0)
const checking=ref(false),loading=ref(false),updating=ref(false)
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
let gone=false
onBeforeUnmount(()=>{gone=true})
const summary=ref('')
function routeInfo(data:{source:string,route:string,ms:number,retried:boolean,cacheAge?:number,notice?:string}){
  if(!data.source)return ''
  const time=data.cacheAge==null?data.ms+' ms':Math.ceil(data.cacheAge/60)+' 分钟内的缓存'
  return [data.source,data.route,time,data.retried&&data.cacheAge==null?'已重试':'',data.notice].filter(Boolean).join(' · ')
}
// Display data never populates records, which is reserved for version checks.
const metadata=ref<Record<string,Remote>>({})
const covers=ref<Record<string,string>>({})
const libraryNote=ref('')
function rememberCover(item:Remote){
  if(!installed(item.id))return
  metadata.value[item.id]=item
  if(item.image)covers.value[item.id]=item.image
}
function coverFailed(id:string){delete covers.value[id]}
function queryWorkshop(args:string[],preview?:Preview){
  return fetchCatalog(args,()=>!gone,rememberCover,preview)
}
async function catalog(args:string[],remember=true,preview?:Preview){
  const data=await queryWorkshop(args,preview)
  for(const id of data.clientIds??[])clientIds.value.add(id)
  if(remember&&args[0]==='check'&&data.cacheAge==null)for(const item of data.rows){
    clientIds.value.delete(item.id)
    records.value[item.id]=item
  }
  return data
}

// Fetch local summaries only when the library is visible. The daemon narrows
// each batch to missing/expired IDs before going online.
const seen=new Map<string,string>()
let loadingLibrary=false
async function hydrate(){
  if(loadingLibrary||tab.value!=='library')return
  loadingLibrary=true
  let failed=false,oldest=0
  const missing:string[]=[]
  const visible=new Set(library.value.items.map(m=>m.id))
  for(const id of seen.keys())if(!visible.has(id)){
    seen.delete(id);delete metadata.value[id];delete covers.value[id];delete records.value[id]
  }
  try{
    while(!gone&&tab.value==='library'){
      const batch=library.value.items.filter(m=>seen.get(m.id)!==(m.manifest||'')).slice(0,40)
      if(!batch.length)break
      for(const m of batch)seen.set(m.id,m.manifest||'')
      try{
        const local=await queryWorkshop(['local',batch.map(m=>m.id).join(',')])
        oldest=Math.max(oldest,local.cacheAge||0)
        missing.push(...(local.missing||[]))
      }catch{failed=true}
    }
    // Finish local reads before waiting on any Steam request.
    if(missing.length)libraryNote.value='正在后台同步 '+missing.length+' 个模组的工坊资料…'
    while(!gone&&tab.value==='library'&&missing.length){
      const ids=missing.splice(0,40)
      try{
        const result=await queryWorkshop(['library',ids.join(',')])
        if(result.notice||result.rows.length<ids.length)failed=true
      }catch{failed=true}
    }
    for(const id of missing)seen.delete(id)
    if(failed)libraryNote.value='部分工坊资料暂时无法刷新，仍可使用本地模组。'
    else if(oldest)libraryNote.value='工坊资料来自本地缓存 · 最早读取的记录同步于 '+new Date(Date.now()-oldest*1000).toLocaleString()
    else libraryNote.value=''
  }finally{
    loadingLibrary=false
    if(!gone&&tab.value==='library'&&library.value.items.some(m=>seen.get(m.id)!==(m.manifest||'')))void hydrate()
  }
}
watch([tab,()=>library.value.items.map(m=>m.id+':'+m.manifest).join(',')],()=>void hydrate(),{immediate:true})
const refreshTimer=setInterval(()=>{if(!document.hidden&&tab.value==='library'){seen.clear();void hydrate()}},15*60_000)
onBeforeUnmount(()=>clearInterval(refreshTimer))
let browsed=false,sequence=0
const trending=ref(false)
watch([tab,hasKey],([view,key])=>{
  if(view==='workshop'&&key&&!browsed&&!term.value.trim())void browse(1,true)
},{immediate:true})
async function browse(n=1,automatic=false,flipping=false){
  if(loading.value)return
  const attempt=++sequence
  browsed=true
  trending.value=automatic
  loading.value=!automatic
  error.value='';summary.value=''
  if(!flipping)query.value=term.value.trim()
  let painted=false
  function show(data:any){
    if(gone||attempt!==sequence)return
    if(flipping&&!painted)void nextTick(()=>catalogTop.value?.scrollIntoView({block:'start'}))
    painted=true
    summary.value=routeInfo(data)+(data.ticket?' · 正在后台刷新':'')
    results.value=data.rows.filter((m:Remote)=>!clientOnly(m.id));page.value=n;pages.value=data.pages
    loading.value=trending.value=false
  }
  try{
    const id=parseId(query.value)
    if(!id&&hasKey.value===false)return
    const data=await catalog(id?['check',id]:[sort.value,String(n),query.value],true,show)
    if(id&&clientOnly(id))throw Error(clientNotice)
    show(data)
  }catch(e){
    if(gone||attempt!==sequence)return
    if(painted)summary.value=summary.value.replace('正在后台刷新','刷新失败，保留缓存结果')
    else{error.value=(e as Error).message;if(!flipping){page.value=0;results.value=[]}}
  }finally{if(attempt===sequence)loading.value=trending.value=false}
}
async function scan(){
  checking.value=true;error.value='';checked.value=false
  const ids=library.value.items.filter(m=>!m.client).map(m=>m.id)
  for(const id of ids)delete records.value[id]
  try{
    for(let i=0;i<ids.length;i+=40)await catalog(['check',ids.slice(i,i+40).join(',')])
    checked.value=true;libraryNote.value="工坊版本已检查 · "+new Date().toLocaleString()
  }catch(e){error.value=(e as Error).message}
  finally{checking.value=false}
}
const notice=ref('')
const label=(id:string)=>library.value.items.find(m=>m.id===id)?.name||metadata.value[id]?.name||records.value[id]?.name||id
const currentRoom=computed(()=>panel.rooms.find(r=>r.id===roomId.value))
watch(currentRoom,room=>{
  if(!draft&&!room)roomId.value=panel.rooms[0]?.id
})
const viewRoom=computed(()=>draftRoom??currentRoom.value)
const editable=computed(()=>!!viewRoom.value&&(!viewRoom.value.id||!!target.value&&(!draftRoom||draftRoom.rev===target.value.rev)))
const scope=ref<'both'|Side>('both')
const worlds=computed(()=>[
  ...(viewRoom.value?.caves?[{label:'地面 + 洞穴',value:'both'}]:[]),
  {label:'地面',value:'M'},{label:viewRoom.value?.caves?'洞穴':'洞穴（已关闭）',value:'C'}
])
const categories=[
  ['all','全部'],['on','已启用'],['off','未启用'],['unused','未使用'],['updates','可更新'],['missing','缺少前置']
] as const
type Filter=typeof categories[number][0]
const filter=ref<Filter>('all')
const picked=ref(new Set<string>())
const working=computed(()=>locked.value||checking.value||updating.value)
const index=computed(()=>new Map(library.value.items.map(m=>[m.id,{...m,client:clientOnly(m.id)}])))
const inventory=computed(()=>library.value.items.map(m=>{
  const room=viewRoom.value
  const state=room?usage(room,m.id):undefined
  const references=panel.rooms.filter(r=>r.modsM?.includes(m.id)||r.modsC?.includes(m.id)).map(r=>r.name)
  const used=!!references.length||!!(draftRoom&&(state?.master||state?.cave))
  const deps=closure([m.id],index.value).slice(1)
  const missing=deps.filter(id=>!index.value.get(id)?.ready||index.value.get(id)?.client)
  const inactive=deps.filter(id=>!missing.includes(id)&&(
    state?.master&&!room?.modsM?.includes(id)||room?.caves&&state?.cave&&!room.modsC?.includes(id)))
  const flags={all:true,on:!!state?.enabled,off:!!state&&!state.enabled,unused:!used,updates:status(m)==='可更新',missing:!!(missing.length||inactive.length)}
  return {...m,state,references,used,missing,inactive,flags}
}))
const counts=computed(()=>categories.map(([key,text])=>({key,text,count:inventory.value.filter(m=>m.flags[key]).length})))
const rows=computed(()=>inventory.value.filter(m=>m.flags[filter.value]&&
  [m.id,m.name,m.author,metadata.value[m.id]?.name,metadata.value[m.id]?.author,records.value[m.id]?.name,records.value[m.id]?.author].join(' ').toLowerCase().includes(search.value.trim().toLowerCase())))
const selected=computed(()=>rows.value.filter(m=>picked.value.has(m.id)))
const selectedIds=computed(()=>selected.value.map(m=>m.id))
const upgrades=computed(()=>selected.value.filter(m=>m.flags.updates).map(m=>m.id))
const removable=computed(()=>selected.value.filter(m=>!m.used))
function toggle(id:string,checked:boolean){
  if(checked)picked.value.add(id)
  else picked.value.delete(id)
}
function selectVisible(checked:boolean){
  picked.value=new Set(checked?rows.value.map(m=>m.id):[])
}
watch([roomId,filter,search],()=>picked.value.clear())
watch(rows,items=>{
  const visible=new Set(items.map(m=>m.id))
  for(const id of picked.value)if(!visible.has(id))picked.value.delete(id)
})
watch([roomId,()=>viewRoom.value?.caves],()=>{scope.value=viewRoom.value?.caves?'both':'M'},{immediate:true})
function resetFilter(){
  filter.value='all'
  search.value=''
}
function describe(ids:string[]){
  return ids.map(id=>label(id)+'（'+id+'）').join('、')
}
async function changeMods(enable:boolean){
  const room=viewRoom.value
  if(!room||!editable.value||working.value||!selected.value.length)return
  error.value=notice.value=''
  const action=enable?'启用':'停用'
  try{
    const sides:Side[]=scope.value==='both'?['M','C']:[scope.value]
    const plan=planChange(room,selectedIds.value,index.value,sides,enable)
    const lines=['房间 · '+room.name,...plan.lines,'将打开房间配置供核对，保存后才生效。']
    if(!enable)lines.push('停用会清除对应世界中这些模组的自定义参数，请先备份存档。')
    if(!await controls.requestConfirm('批量'+action+'模组',lines.join('\n'),'带入房间配置')||gone)return
    if(!editable.value||viewRoom.value?.rev!==room.rev||viewRoom.value?.id!==room.id)throw Error('房间已变化，请重新选择')
    controls.openMods(target.value,plan)
    await router.push('/')
  }catch(e){error.value=(e as Error).message}
}
const progress=ref('')
async function removeSelected(){
  if(working.value||!removable.value.length)return
  const ids=removable.value.map(m=>m.id)
  const skipped=selected.value.length-ids.length
  const message=['将删除本地文件，使用时需重新下载。',describe(ids)]
  const dependents=library.value.items.filter(m=>!ids.includes(m.id)&&m.requires?.some(id=>ids.includes(id)))
  if(dependents.length)message.push('以下模组依赖这些文件，移除后再启用时需要补齐前置。\n'+describe(dependents.map(m=>m.id)))
  if(skipped)message.push('跳过 '+skipped+' 个已由房间或草稿引用的模组。')
  if(!await controls.requestConfirm('移除 '+ids.length+' 个模组',message.join('\n'),'确认移除','error')||gone)return
  busy.value=true
  error.value=notice.value=''
  let done=0
  try{
    for(const id of ids){
      if(gone)return
      progress.value='正在移除 '+(done+1)+' / '+ids.length+' · '+label(id)
      await postRoom('workshop\nremove\n'+id)
      picked.value.delete(id)
      done++
    }
    notice.value='已移除 '+done+' 个模组'+(skipped?'，跳过 '+skipped+' 个已引用模组':'')
  }catch(e){error.value='已移除 '+done+' 个，后续已停止。'+(e as Error).message}
  finally{progress.value='';await panel.refresh();busy.value=false}
}
// Attach the whole queue to the selected mod, including its prerequisites.
const visibleIds=computed(()=>new Set((tab.value==='library'?rows.value:page.value?results.value:[]).map(m=>m.id)))
const owner=computed(()=>{
  const j=job.value
  if(!j||j.stage==='done')return ''
  return [j.rootId,j.id].find(id=>visibleIds.value.has(id))??''
})
const transfer=computed(()=>{
  const j=job.value
  if(!j||j.stage==='done')return null
  const current=results.value.find(m=>m.id===j.id)??records.value[j.id]
  return {
    job:j,total:current?.bytes||0,name:current?.name||label(j.id),
    busy:busy.value||updating.value&&j.stage!=='running',
    canRetry:!queueFault.value&&!clientOnly(j.id)&&!j.message.includes('仅供客户端'),
    onCancel:(id:string)=>run('cancel',id),
    onRetry:()=>j.update?update([j.rootId]):run(installed(j.rootId)?'repair':'add',j.rootId)
  }
})
const tasks=computed(()=>(library.value.tasks||[]).filter(activeTask))
const queued=(id:string)=>tasks.value.find(t=>t.id===id)
const awaiting=computed(()=>tasks.value.filter(t=>t.state==='waiting').length)
const promptIds=new Set<string>()
let prompting=false
async function showConfirmation(){
  if(prompting||gone||document.hidden||queueFault.value)return
  const item=tasks.value.find(t=>t.state==='waiting'&&promptIds.has(t.id))
  if(!item)return
  prompting=true
  promptIds.delete(item.id)
  try{
    await confirmTask(item,controls.requestConfirm,()=>!gone)
    await panel.refresh()
  }catch(e){error.value=(e as Error).message;await panel.refresh()}
  finally{prompting=false}
}
watch(tasks,()=>void showConfirmation())
async function enqueue(ids:string[],mode:'add'|'repair'|'update'){
  if(!ids.length)return
  if(queueFault.value)throw Error(queueFault.value)
  if(ids.some(clientOnly))throw Error(clientNotice)
  const jobs=ids.filter(id=>!queued(id))
  if(!jobs.length)throw Error('模组已在任务中心')
  const response=await sendTask('submit',mode,jobs.join(','))
  if(gone)return
  if(jobs.length===1)promptIds.add(jobs[0])
  notice.value='已提交 '+jobs.length+' 项后台任务，可离开页面。'
  await panel.refresh()
  if(gone)return
  const first=response.workshop?.tasks?.find((t:ModTask)=>t.id===jobs[0]&&activeTask(t))
  if(first?.state==='waiting')await showConfirmation()
}
async function update(ids:string[],repair=false){
  if(!ids.length||working.value)return
  const title=repair?'检查前置':'更新'
  const hint=repair?'发现缺失的前置时，请在任务中心确认下载。':'请先停止所有房间并备份存档。新文件将供所有引用房间使用。'
  if(!await controls.requestConfirm(title+' · '+ids.length+' 个模组',[describe(ids),hint,'后台逐项执行，离开页面后仍会继续。'].join('\n'),repair?'开始检查':'开始更新')||gone)return
  updating.value=true;error.value=notice.value=''
  try{await enqueue(ids,repair?'repair':'update')}
  catch(e){error.value=(e as Error).message}
  finally{updating.value=false}
}
const catalogTop=ref<HTMLElement>()
const pageNumbers=computed(()=>{
  const first=Math.min(Math.max(1,page.value-2),Math.max(1,pages.value-4))
  return Array.from({length:Math.min(5,pages.value)},(_,i)=>first+i)
})
async function flip(n:number){
  if(loading.value||n<1||n>pages.value||n===page.value)return
  await browse(n,false,true)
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
      const response=await panelFetch('/app/dstpanel/api/task/cancel',{method:'POST',redirect:'manual',signal:AbortSignal.timeout(12000),headers:{'X-DST-Action':'steamcmd','X-DST-Task':value}})
      const data=await response.json()
      if(!response.ok||!data.accepted)throw Error(data.error||'任务已结束或更换，请刷新')
    }else{
      const id=parseId(value)
      if(!id)throw Error('请输入数字 ID 或 Steam 创意工坊物品链接')
      if(action==='remove'){
        if(!await controls.requestConfirm('移除模组 '+id,'将删除此模组的本地文件。下次使用需要重新下载。','移除','error'))return
        await postRoom('workshop\nremove\n'+id)
      }else{
        await enqueue([id],action);return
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
  <div class="task-link">
    <small v-if="queueFault" role="alert" class="notice">{{queueFault}}</small>
    <small v-else>{{tasks.length?'后台任务 '+tasks.length+' 项'+(awaiting?' · '+awaiting+' 项待确认':''):'下载与更新会在后台继续执行'}}</small>
    <RouterLink to="/tasks">任务中心 →</RouterLink>
  </div>
  <ModDetail v-if="detailId" :key="detailId" :id="detailId" :name="localDetail?.name||remoteDetail?.name||'工坊模组 '+detailId"
    :image="covers[detailId]||remoteDetail?.image" :author="remoteDetail?.author" :description="remoteDetail?.description"
    :legacy="remoteDetail?.legacy" :locked="!!queueFault||locked||updating||clientOnly(detailId)||!!queued(detailId)" :library="library" :query="queryWorkshop"
    @close="detailId=''" @locate="locate" @download="download"/>
  <div v-if="(transfer&&!owner)||error||notice||progress" class="feedback">
    <ModTransfer v-if="transfer&&!owner" v-bind="transfer" fallback/>
    <div v-if="progress" role="status" class="flex gap-2 flex-wrap items-center">{{progress}}
    </div>
    <p v-if="notice" role="status">{{notice}}</p>
    <p v-if="error" role="alert" class="warn">{{error}}</p>
  </div>
  <article ref="catalogTop" v-show="tab==='workshop'" class="workshop">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2>发现模组</h2>
      <div class="flex items-center gap-3 flex-wrap">
        <NButton v-if="page" size="small" quaternary @click="page=0">收起结果</NButton>
        <RouterLink to="/network">网络设置与诊断</RouterLink>
      </div>
    </div>
    <p v-if="hasKey===false">按名称搜索或查看排行，请先<RouterLink to="/network">配置 Steam Web API Key</RouterLink>。也可以直接输入工坊 ID 或物品链接。</p>
    <form @submit.prevent="browse()">
      <NInput v-model:value="term" :placeholder="hasKey===false?'输入工坊 ID 或物品链接':'输入模组名称、工坊 ID 或链接'" clearable/>
      <NSelect v-if="hasKey!==false" v-model:value="sort" :disabled="loading" aria-label="工坊排序" class="sort-picker"
        :options="[{value:'trend',label:'热门排行'},{value:'mostrecent',label:'最新发布'},{value:'lastupdated',label:'最近更新'}]"
        @update:value="browse()"/>
      <NButton attr-type="submit" type="primary" :disabled="hasKey===false&&!parseId(term)||trending&&!term.trim()" :loading="loading">{{hasKey===false?'查询详情':term.trim()?'搜索':sort==='trend'?'浏览热门':'浏览排行'}}</NButton>
      <NButton v-if="parseId(term)&&!clientOnly(parseId(term))" :disabled="loading||!!queueFault||locked||updating||!!queued(parseId(term))||!library.steam" @click="run('add',term)"><Download :size="16"/> 下载模组</NButton>
    </form>
    <small v-if="trending" role="status">正在加载热门模组…</small>
    <small v-else-if="!loading && summary">{{summary}}</small>
    <p v-if="panel.management&&!library.steam">需要先到 <RouterLink to="/tools">安装与更新</RouterLink> 安装 SteamCMD。</p>
    <template v-if="page">
      <p v-if="!results.length">没有找到匹配的饥荒联机版模组。</p>
      <div class="catalog">
        <section v-for="m in results" :key="m.id" :class="{downloading:owner===m.id&&job?.stage==='running'}">
          <button type="button" class="catalog-open" @click="detailId=m.id">
            <img v-if="m.image" :src="m.image" alt="" loading="lazy" referrerpolicy="no-referrer" @error="($event.target as HTMLImageElement).hidden=true"/>
            <span><strong>{{m.name||m.id}}</strong><small>{{m.author||m.id}}</small></span>
          </button>
          <ModTransfer v-if="transfer&&owner===m.id" v-bind="transfer"/>
          <template v-else>
            <p :title="m.description">{{m.description}}</p>
            <div class="flex items-center justify-between gap-2">
              <small>{{size(m.bytes)}} · {{new Date(m.updated*1000).toLocaleDateString()}}</small>
              <NButton size="small" :loading="queued(m.id)?.state==='checking'" :disabled="!!queueFault||locked||updating||!!queued(m.id)||installed(m.id)||m.legacy||!library.steam" @click="run('add',m.id)">{{queued(m.id)?stateText[queued(m.id)!.state]:installed(m.id)?'已下载':m.legacy?'旧版暂不支持':'下载'}}</NButton>
            </div>
          </template>
        </section>
      </div>
      <div class="pager" aria-label="工坊翻页">
        <NButton size="small" :disabled="loading||page<=1" @click="flip(page-1)">上一页</NButton>
        <div class="page-numbers" v-if="pages>2">
          <NButton v-if="pageNumbers[0]>1" size="small" :disabled="loading" @click="flip(1)">1</NButton>
          <span v-if="pageNumbers[0]>2">…</span>
          <NButton v-for="n in pageNumbers" :key="n" size="small" :aria-current="n===page?'page':undefined" :type="n===page?'primary':'default'" :disabled="loading" @click="flip(n)">{{n}}</NButton>
          <span v-if="(pageNumbers.at(-1)??0) < pages-1">…</span>
          <NButton v-if="(pageNumbers.at(-1)??0) < pages" size="small" :disabled="loading" @click="flip(pages)">{{pages}}</NButton>
        </div>
        <span :class="{'compact-page':pages>2}" aria-live="polite">第 {{page}} / {{pages||1}} 页</span>
        <NButton size="small" type="primary" :disabled="loading||page>=pages" @click="flip(page+1)">下一页</NButton>

      </div>
    </template>
  </article>
  <article v-show="tab==='library'" class="workshop mod-library">
    <div class="library-head">
      <h2>已安装模组</h2>
      <NInput v-if="library.items.length" v-model:value="search" class="filter-mods" placeholder="搜索名称、作者或 ID" clearable/>
      <NButton v-if="library.items.length" :loading="checking" :disabled="locked||updating" @click="scan">检查更新</NButton>
      <NButton v-if="pending.length" type="primary" :disabled="working||!!queueFault" @click="update(pending.map(m=>m.id))">更新全部 · {{pending.length}}</NButton>
    </div>
    <small v-if="libraryNote">{{libraryNote}}</small>
    <div v-if="draft||panel.rooms.length" class="room-context">
      <span>{{draft?'编辑草稿':'当前房间'}}</span>
      <strong v-if="draft">{{draftRoom?.name}}</strong>
      <NSelect v-else v-model:value="roomId" aria-label="选择房间" placeholder="选择房间" class="room-picker"
        :options="panel.rooms.map(r=>({value:r.id,label:r.name}))"/>
      <NButton type="primary" :disabled="!draft&&!target||working" @click="configure">{{draft?'继续配置房间模组':'配置房间模组'}}</NButton>
      <span v-if="!editable" class="warn">{{draft?'请先核对房间草稿':'停服后可修改配置'}}</span>
      <small>{{draft?'显示尚未保存的勾选状态':'按已保存配置显示，实际加载情况请查看日志'}}。未使用指所有房间及当前草稿均未引用。</small>
    </div>
    <div v-if="library.items.length" class="filter-list"  role="group" aria-label="筛选模组">
      <button v-for="f in counts" :key="f.key" type="button" :aria-pressed="filter===f.key"
        :disabled="!viewRoom&&(f.key==='on'||f.key==='off')" @click="filter=f.key">{{f.text}} <span>{{f.key==='updates'&&!f.count&&!checked?(checking?'检查中':'待检查'):f.count}}</span></button>
    </div>
    <small v-if="filter==='updates'&&!checked&&!pending.length">{{checking?'正在查询工坊版本…':'点击「检查更新」获取可更新的模组。'}}</small>
    <div v-if="rows.length" class="bulk">
      <NCheckbox :checked="selected.length===rows.length" :indeterminate="selected.length>0&&selected.length<rows.length" @update:checked="selectVisible">全选当前结果 · {{rows.length}}</NCheckbox>
      <template v-if="selected.length">
        <strong>已选 {{selected.length}} 项</strong>
        <NSelect v-if="viewRoom" v-model:value="scope" aria-label="操作世界" class="world-scope" :options="worlds" :disabled="working||!editable"/>
        <NButton size="small" :disabled="working||!editable||scope==='C'&&!viewRoom?.caves" @click="changeMods(true)">批量启用</NButton>
        <NButton size="small" :disabled="working||!editable" @click="changeMods(false)">批量停用</NButton>
        <NButton size="small" :disabled="working||!!queueFault||!hasKey||selected.some(m=>!m.ready||clientOnly(m.id))" @click="update(selectedIds,true)">检查前置</NButton>
        <NButton size="small" :disabled="working||!!queueFault||!upgrades.length" @click="update(upgrades)">批量更新 · {{upgrades.length}}</NButton>
        <NButton size="small" type="error" secondary :disabled="working||!removable.length" @click="removeSelected">批量移除 · {{removable.length}}</NButton>
        <NButton size="small" text @click="selectVisible(false)">取消选择</NButton>
        <small v-if="!hasKey">检查前置需要 Steam Web API Key</small>
      </template>
      <small v-else>勾选模组可批量操作</small>
    </div>
    <div v-if="!rows.length&&!(filter==='updates'&&!checked&&!pending.length)">{{library.items.length?'没有匹配的模组':'模组库为空，添加后可在多个房间共用。'}}
      <NButton text type="primary" @click="library.items.length?resetFilter():tab='workshop'">{{library.items.length?'清除筛选':'浏览创意工坊'}}</NButton>
    </div>
    <div v-for="item in rows" :key="item.id" class="mod-row">
      <div class="mod-identity">
        <NCheckbox :checked="picked.has(item.id)" :aria-label="'选择模组 '+item.id" @update:checked="v=>toggle(item.id,v)"/>
        <button type="button" class="mod-cover" :aria-label="'查看模组详情 '+item.id" @click="detailId=item.id">
          <img v-if="covers[item.id]" :key="covers[item.id]" :src="covers[item.id]" alt="" width="72" height="72"
            loading="lazy" decoding="async" referrerpolicy="no-referrer" @error="coverFailed(item.id)"/>
          <Puzzle v-else :size="26" :stroke-width="1.6"/>
        </button>
        <div>
          <button type="button" class="mod-name" @click="detailId=item.id"><strong>{{item.name||metadata[item.id]?.name||records[item.id]?.name||'工坊模组 '+item.id}}</strong></button>
          <p>{{[item.id,item.author||metadata[item.id]?.author,item.version,item.bytes!=null?(item.bytes/1048576).toFixed(2)+' MiB':''].filter(Boolean).join(' · ')}}</p>
          <p v-if="item.requires?.length">前置 · {{item.requires.map(id=>label(id)+(installed(id)?'':'（缺失）')).join('、')}}</p>
          <span v-if="item.missing.length" class="warn">前置缺失或不可用 · {{item.missing.map(label).join('、')}}</span>
          <span v-if="item.inactive.length" class="warn">前置未启用 · {{item.inactive.map(label).join('、')}}</span>
          <span v-if="clientOnly(item.id)" class="warn">仅客户端模组，请取消房间引用后移除。</span>
          <span v-else-if="!item.ready" class="warn">文件不完整，请停用后移除并重新下载</span>
        </div>
      </div>
      <div class="mod-usage">
        <strong v-if="item.state" :class="{enabled:item.state.enabled}">{{item.state.text}}</strong>
        <small v-if="item.state?.cave&&!viewRoom?.caves">洞穴已关闭，保留勾选</small>
        <small>{{item.references.length?'已引用 · '+item.references.join('、'):item.used?'草稿已勾选':'未被房间引用'}}</small>
      </div>
      <small class="mod-status">{{queued(item.id)?stateText[queued(item.id)!.state]:status(item)}}</small>
      <div class="mod-actions">
        <NButton v-if="item.ready&&!clientOnly(item.id)" class="check-requires" size="small" :loading="queued(item.id)?.state==='checking'" :disabled="!!queueFault||locked||checking||updating||!!queued(item.id)" @click="run('repair',item.id)">检查前置</NButton>
        <NButton v-if="!clientOnly(item.id)" size="small" :disabled="!!queueFault||locked||checking||updating||!!queued(item.id)" @click="update([item.id])">{{status(item)==='可更新'?'更新':'重新下载'}}</NButton>
        <NButton size="small" :disabled="working||item.used||!!queued(item.id)" @click="run('remove',item.id)">移除</NButton>
      </div>
      <ModTransfer v-if="transfer&&owner===item.id" v-bind="transfer"/>
    </div>
  </article>
</template>

<style scoped>
.task-link,.pager{display:flex;align-items:center;gap:12px;flex-wrap:wrap}
.task-link{justify-content:space-between;margin:0 0 14px;color:var(--sub)}
.task-link a{font-weight:600;color:var(--accent)}
.pager{justify-content:center;padding-top:17px;border-top:1px solid var(--line);font-size:14px}
.pager span{font-variant-numeric:tabular-nums;color:var(--sub)}
.pager{container-type:inline-size}
.page-numbers{display:flex;gap:6px;align-items:center}
.compact-page{display:none}
@container(max-width:660px){.page-numbers{display:none}.pager .compact-page{display:inline}}
@media(max-width:540px){.pager{gap:8px}}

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
.mod-identity>div:last-child{min-width:0;display:grid;gap:4px;flex:1}
.mod-identity p{margin:0}
.mod-cover{flex:none;display:grid;place-items:center;width:72px;height:72px;overflow:hidden;background:var(--bg);color:var(--sub);border-radius:var(--dst-radius-detail);outline:1px solid var(--line);outline-offset:-1px}
.mod-cover img{width:100%;height:100%;object-fit:cover}
@media(max-width:560px){.mod-cover{width:56px;height:56px}.mod-identity{gap:10px}}
p{color:var(--sub);font-size:14px}
a{color:var(--accent);font-weight:600}
a svg{display:inline}
.warn{color:var(--warn)}
.catalog{display:grid;gap:14px;grid-template-columns:repeat(auto-fill,minmax(min(100%,310px),1fr))}
.catalog section{display:grid;grid-template-columns:auto 1fr;gap:12px;align-items:center;padding:16px;border:1px solid var(--line);border-radius:var(--dst-radius-group)}
.mod-tabs{margin-bottom:18px}
.feedback{margin-bottom:16px;display:grid;gap:8px}
.catalog section.downloading{border-color:color-mix(in srgb,var(--accent) 55%,var(--line));background:color-mix(in srgb,var(--accent) 4%,var(--card))}
.catalog .transfer{align-self:stretch;align-content:center;min-height:109px}
.catalog-open{grid-column:1/-1;display:flex;align-items:center;gap:12px}
.catalog-open img{flex:none}
.catalog-open,.mod-cover,.mod-name{text-align:left;cursor:pointer}
.mod-name{justify-self:start;max-width:100%;overflow-wrap:anywhere}
.catalog-open:hover strong,.mod-name:hover{color:var(--accent);text-decoration:underline}
.mod-cover:hover{outline:2px solid var(--accent)}
.catalog-open:focus-visible,.mod-cover:focus-visible,.mod-name:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
.catalog img{width:64px;height:64px;object-fit:cover;border-radius:var(--dst-radius-control)}
.catalog p,.catalog section>div:last-child{grid-column:1/-1}
.catalog p:empty{display:none}
.catalog p{margin:0;display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical;overflow:hidden;overflow-wrap:anywhere;line-height:1.6;min-height:3.2em}
.catalog small{display:block;color:var(--sub)}
@media(max-width:560px){form{flex-wrap:wrap}form .n-input{flex-basis:100%}}
.library-head,.room-context,.filter-list,.bulk{display:flex;gap:10px;align-items:center;flex-wrap:wrap}
.library-head h2{margin-right:auto}
.room-context,.bulk{font-size:14px}
.room-context small{flex:1 1 310px}
.filter-list{gap:6px}
.filter-list button{cursor:pointer;border:1px solid var(--line);border-radius:var(--dst-radius-pill);padding:5px 12px;font-size:14px}
.filter-list button span{font-size:13px;margin-left:4px;font-variant-numeric:tabular-nums}
.filter-list button:hover:not(:disabled),.filter-list button[aria-pressed=true]{background:color-mix(in srgb,var(--accent) 10%,transparent);color:var(--accent);border-color:var(--accent)}
.filter-list button:disabled{cursor:default;opacity:.55}
.bulk{background:var(--bg);border-radius:var(--dst-radius-group);padding:11px 14px}
.bulk strong,.mod-usage .enabled{color:var(--accent)}
.bulk .world-scope{width:min(100%,160px)}
.mod-usage{display:grid;gap:2px}
.mod-usage small{line-height:1.5}
.mod-identity .n-checkbox{flex:none}
@container(max-width:500px){.library-head .filter-mods{order:4;width:100%}.bulk{gap:8px}.mod-identity .n-checkbox{margin-right:2px}}
</style>

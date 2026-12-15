<script setup lang="ts">
import {computed,inject,ref,onBeforeUnmount} from 'vue'
import {useRouter} from 'vue-router'
import {NButton,NInput} from 'naive-ui'
import {ArrowUpRight,Download} from '@lucide/vue'
import {controlsKey} from '../management/context'
import {usePanel} from '../stores/panel'
import {postRoom,type Workshop} from '../api'

const controls=inject(controlsKey)!
const panel=usePanel()
const router=useRouter()
const draft=controls.hasDraft()
const roomId=ref(panel.rooms.find(r=>!r.phase||r.phase==='failed')?.id??panel.rooms[0]?.id)
const target=computed(()=>panel.rooms.find(r=>r.id===roomId.value&&(!r.phase||r.phase==='failed')))
function configure(){
  if(!draft&&!target.value)return
  controls.openMods(target.value)
  router.push('/')
}
const search=ref(''),error=ref(''),busy=ref(false)
const library=computed<Workshop>(()=>panel.management?.workshop??{steam:false,items:[],job:null})
const job=computed(()=>library.value.job)
const locked=computed(()=>busy.value||job.value?.stage==='running')
const rows=computed(()=>library.value.items.filter(m=>
  [m.id,m.name,m.author].join(' ').toLowerCase().includes(search.value.trim().toLowerCase())
).map(m=>({...m,rooms:panel.rooms.filter(r=>r.modsM?.includes(m.id)||r.modsC?.includes(m.id)).map(r=>r.name)})))

interface Remote {id:string,name:string,author:string,description:string,image:string,manifest:string,bytes:number,updated:number,client:boolean,legacy:boolean}
const sort=ref('trend'),term=ref(''),query=ref(''),results=ref<Remote[]>([]),page=ref(0),pages=ref(0)
const checking=ref(false),loading=ref(false),updating=ref(false),stop=ref(false)
const records=ref<Record<string,Remote>>({}),checked=ref(false)
const installed=(id:string)=>library.value.items.some(m=>m.id===id)
const status=(m:Workshop['items'][number])=>{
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
const configOpen=ref(false),hasKey=ref(false),proxy=ref(''),key=ref(''),clearKey=ref(false)
const networkBusy=ref(false),networkNote=ref(''),summary=ref(''),diagnostics=ref<{name:string,message:string,bad:boolean}[]>([])
function routeInfo(data:{source:string,route:string,ms:number,retried:boolean,cacheAge?:number,notice?:string}){
  if(!data.source)return ''
  const time=data.cacheAge==null?data.ms+' ms':Math.ceil(data.cacheAge/60)+' 分钟内的缓存'
  return [data.source,data.route,time,data.retried&&data.cacheAge==null?'已重试':'',data.notice].filter(Boolean).join(' · ')
}
async function settings(save=false){
  if(networkBusy.value)return
  networkBusy.value=true;networkNote.value='';diagnostics.value=[]
  try{
    if(save&&/[\r\n]/.test(proxy.value+key.value))throw Error('配置不能含换行')
    const result=await postRoom(save?['catalog','save',proxy.value.trim(),clearKey.value?'':key.value.trim()||'keep'].join('\n'):'catalog\nsettings')
    proxy.value=result.proxy;hasKey.value=result.hasKey
    key.value='';clearKey.value=false
    if(save){networkNote.value='已保存，线路和搜索缓存已清空。';summary.value=''}
    configOpen.value=true
  }catch(e){error.value=(e as Error).message}
  finally{networkBusy.value=false}
}
async function diagnose(){
  networkBusy.value=true;networkNote.value='使用已保存的配置，从 NAS 发起请求。'
  const probes=[['test-web','工坊网页'],['test-details','物品详情 API']]
  if(hasKey.value)probes.push(['test-search','关键词 API'])
  diagnostics.value=probes.map(([,name])=>({name,message:'检测中…',bad:false}))
  try{
    await Promise.all(probes.map(async ([op],i)=>{
      const row=diagnostics.value[i]
      try{row.message=routeInfo(await catalog([op],false))}
      catch(e){row.bad=true;row.message=(e as Error).message}
    }))
  }finally{networkBusy.value=false}
}
async function catalog(args:string[],remember=true){
  const {ticket}=await postRoom(['catalog',...args].join('\n'))
  const until=Date.now()+119000
  for(let i=0;!gone&&Date.now()<until;i++){
    await delay(i<6?500:1200)
    const data=await postRoom('catalog\npoll\n'+ticket)
    if(data.pending)continue
    if(remember&&data.cacheAge==null)for(const item of data.rows)records.value[item.id]=item
    return data
  }
  throw Error('查询超时，请重试')
}
async function browse(n=1){
  if(loading.value)return
  loading.value=true;error.value='';summary.value=''
  if(n===1)query.value=term.value.trim()
  try{
    const id=parseId(query.value)
    const data=await catalog(id?['check',id]:[sort.value,String(n),query.value])
    summary.value=routeInfo(data)
    results.value=data.rows;page.value=n;pages.value=data.pages
  }catch(e){error.value=(e as Error).message;page.value=0;results.value=[]}
  finally{loading.value=false}
}
async function scan(){
  checking.value=true;error.value='';checked.value=false
  const ids=library.value.items.map(m=>m.id)
  for(const id of ids)delete records.value[id]
  try{
    for(let i=0;i<ids.length;i+=40)await catalog(['check',ids.slice(i,i+40).join(',')])
    checked.value=true
  }catch(e){error.value=(e as Error).message}
  finally{checking.value=false}
}
async function update(ids:string[]){
  if(locked.value||updating.value||!await controls.requestConfirm('更新 '+ids.length+' 个模组','请先停止所有房间并备份存档。新文件将供所有引用房间使用，请确认信任模组作者。离开页面会停止排队。','开始更新'))return
  updating.value=true;stop.value=false;error.value=''
  try{
    for(const id of ids){
      if(stop.value)break
      await postRoom('workshop\nupdate\n'+id)
      while(!gone){
        await delay(1000)
        await panel.refresh()
        if(panel.error)throw Error('刷新失败，已停止后续更新')
        const j=job.value
        if(j?.id!==id||!j.update)throw Error('任务已更换，已停止后续更新')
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
async function run(action:'add'|'remove'|'cancel',value:string){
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
      if(action==='add'){
        if(library.value.items.some(m=>m.id===id))throw Error('模组已在库中，请到房间配置中启用')
        if(!await controls.requestConfirm('下载模组 '+id,'启用后，专服会执行模组作者提供的代码。请确认你信任该来源。','开始下载'))return
      }else if(!await controls.requestConfirm('移除模组 '+id,'将删除此模组的本地文件。下次使用需要重新下载。','移除','error'))return
      await postRoom(['workshop',action,id].join('\n'))
      if(action==='add'){search.value='';if(!records.value[id])void catalog(['check',id]).catch(()=>{})}
    }
    await panel.refresh()
  }catch(e){error.value=e instanceof Error?e.message:'请求失败，请刷新重试'}
  finally{busy.value=false}
}
</script>

<template>
  <article class="workshop">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2>创意工坊</h2>
      <div class="flex flex-wrap items-center gap-3">
      <NButton size="small" :disabled="networkBusy" @click="configOpen?(configOpen=false,key=''):settings()">{{configOpen?'收起网络设置':'网络设置与诊断'}}</NButton>
      <a href="https://steamcommunity.com/app/322330/workshop/" target="_blank" rel="noopener noreferrer">Steam 原站 <ArrowUpRight :size="16"/></a></div>
    </div>
    <section v-if="configOpen" class="task net">
      <div class="flex items-center justify-between flex-wrap gap-2">
        <strong>Steam 网络优化 · 自动选路</strong>
        <NButton size="small" type="primary" :disabled="networkBusy||loading||checking" @click="diagnose">检测 NAS 网络</NButton>
      </div>
      <p>仅影响工坊查询。直连失败时会尝试其他地址，优选线路保留 10 分钟。SteamCMD 的下载线路保持原样。</p>
      <small role="status">{{networkNote}}</small>
      <div v-for="row in diagnostics" :key="row.name" :class="{warn:row.bad}"><b>{{row.name}}</b>　{{row.message}}</div>
      <div class="net-fields">
        <label>代理地址（选填）
          <NInput v-model:value="proxy" :disabled="networkBusy" placeholder="留空自动直连"/>
          <small>支持 http://主机:端口 或 socks5h://主机:端口。使用 NAS 能访问的代理，不支持账号密码。</small>
        </label>
        <label>Steam Web API Key · {{hasKey?'已设置':'选填'}}
          <NInput type="password" autocomplete="off" v-model:value="key" :disabled="networkBusy||clearKey" :placeholder="hasKey?'留空保留已保存的密钥':'留空使用公开工坊'"/>
          <small>用于按名称搜索，失败时自动改用工坊网页。密钥保存在应用私有目录，请通过 HTTPS 填写。</small>
        </label>
      </div>
      <div class="flex items-center gap-3 flex-wrap">
        <NButton size="small" :disabled="networkBusy||loading||checking" @click="settings(true)">保存网络设置</NButton>
        <label v-if="hasKey"><input type="checkbox" v-model="clearKey" :disabled="networkBusy"/> 移除已保存的密钥</label>
      </div>
    </section>
    <form @submit.prevent="browse()">
      <NInput v-model:value="term" placeholder="输入模组名称、工坊 ID 或链接" clearable/>
      <select v-model="sort" :disabled="loading" aria-label="工坊排序" @change="browse()">
        <option value="trend">热门排行</option><option value="mostrecent">最新发布</option><option value="lastupdated">最近更新</option>
      </select>
      <NButton attr-type="submit" type="primary" :loading="loading">{{term.trim()?'搜索':'浏览热门'}}</NButton>
      <NButton v-if="parseId(term)" :disabled="locked||updating||!library.steam" @click="run('add',term)"><Download :size="16"/> 下载模组</NButton>
    </form>
    <small v-if="loading" role="status">正在连接 Steam，遇到网络故障会自动重试…</small>
    <small v-else-if="summary">{{summary}}</small>
    <p v-if="panel.management&&!library.steam">需要先到 <RouterLink to="/tools">安装与更新</RouterLink> 安装 SteamCMD。</p>
    <p v-else>支持可匿名下载的公开 UGC 模组。下载后在模组库选择房间，勾选并保存，下次开服生效。</p>
    <div v-if="job" class="task" role="status" :class="{warn:job.stage==='failed'}">
      <div class="flex flex-wrap justify-between items-center gap-2">
        <span>{{job.id}} · {{job.message}} <template v-if="job.stage==='running'"> · {{job.elapsed}} 秒</template></span>
        <NButton v-if="job.control" size="small" :disabled="busy||!job.control.canCancel" @click="run('cancel',job.control.id)">{{job.control.cancelling?'正在取消':'取消下载'}}</NButton>
        <NButton v-else-if="job.stage==='failed'||job.stage==='cancelled'" size="small" :disabled="locked" @click="job.update?update([job.id]):run('add',job.id)">重新下载</NButton>
      </div>
      <template v-if="job.stage==='running'">
        <small v-if="job.bytes">已写入 {{size(job.bytes)}} <template v-if="total"> / {{size(total)}} · 约 {{Math.min(99,Math.floor(job.bytes*100/total))}}%</template></small>
        <progress :value="total?Math.min(job.bytes,total):undefined" :max="total||1" aria-label="正在下载"/>
      </template>
    </div>
    <div v-if="error" class="warn" role="alert">{{error}}</div>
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
          <img v-if="m.image" :src="m.image" alt="" loading="lazy" referrerpolicy="no-referrer" @error="($event.target as HTMLImageElement).hidden=true"/>
          <div class="workshop-title"><strong>{{m.name}}</strong><small>{{m.author||m.id}}</small></div>
          <p :title="m.description">{{m.description}}</p>
          <div class="flex items-center justify-between gap-2">
            <small>{{size(m.bytes)}} · {{new Date(m.updated*1000).toLocaleDateString()}}</small>
            <NButton size="small" :disabled="locked||updating||installed(m.id)||m.client||m.legacy||!library.steam" @click="run('add',m.id)">{{installed(m.id)?'已下载':m.client?'仅客户端':m.legacy?'旧版暂不支持':'下载'}}</NButton>
          </div>
        </section>
      </div>
    </template>
  </article>
  <article class="workshop">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2>模组库 · {{library.items.length}}</h2>
      <NButton v-if="library.items.length" :loading="checking" :disabled="locked||updating" @click="scan">检查更新</NButton>
      <NButton v-if="pending.length" type="primary" :disabled="locked||checking||updating" @click="update(pending.map(m=>m.id))">更新全部 · {{pending.length}}</NButton>
      <NInput v-if="library.items.length" v-model:value="search" class="filter-mods" placeholder="搜索名称、作者或 ID" clearable/>
    </div>
    <div v-if="draft||panel.rooms.length" class="flex items-center flex-wrap gap-3">
      <select v-if="!draft" v-model="roomId" aria-label="选择房间">
        <option v-for="room in panel.rooms" :key="room.id" :value="room.id" :disabled="!!room.phase&&room.phase!=='failed'">{{room.name}}{{room.phase&&room.phase!=='failed'?' · 请先停服':''}}</option>
      </select>
      <NButton type="primary" :disabled="!draft&&!target" @click="configure">{{draft?'继续配置房间模组':'配置房间模组'}}</NButton>
    </div>
    <p v-if="!rows.length">{{library.items.length?'没有匹配的模组':'模组库为空，添加后可在多个房间共用。'}}</p>
    <div v-for="item in rows" :key="item.id" class="mod-row">
      <div>
        <a :href="'https://steamcommunity.com/sharedfiles/filedetails/?id='+item.id" target="_blank" rel="noopener noreferrer">{{item.name||records[item.id]?.name||'工坊模组 '+item.id}} <ArrowUpRight :size="15"/></a>
        <p>{{[item.id,item.author,item.version,item.bytes!=null?(item.bytes/1048576).toFixed(2)+' MiB':''].filter(Boolean).join(' · ')}}</p>
        <span v-if="!item.ready" class="warn">文件不完整，请停用后移除并重新下载</span>
      </div>
      <p>{{item.rooms.length?'已引用 · '+item.rooms.join('、'):'未被房间引用'}}</p>
      <small>{{status(item)}}</small>
      <NButton size="small" :disabled="locked||checking||updating" @click="update([item.id])">{{status(item)==='可更新'?'更新':'重新下载'}}</NButton>
      <NButton size="small" :disabled="locked||updating||!!item.rooms.length" @click="run('remove',item.id)">移除</NButton>
    </div>
  </article>
</template>

<style scoped>
.workshop{display:grid;gap:16px;margin-bottom:18px;overflow-wrap:anywhere}
form,.mod-row{display:flex;gap:12px;align-items:center}
form .n-input{min-width:0;flex:1}
.filter-mods{width:min(100%,260px)}
.mod-row{flex-wrap:wrap;border-top:1px solid var(--line);padding-top:16px}
.mod-row>div{flex:1 1 240px}
p{color:var(--sub);font-size:14px}
a{color:var(--accent);font-weight:600}
a svg{display:inline}
.task{background:var(--bg);padding:12px 16px;border-radius:var(--dst-radius-group)}
.net{display:grid;gap:10px}
.net p{margin:0}
.net-fields{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,280px),1fr));gap:14px}
.net-fields label{display:grid;gap:6px;min-width:0}
.net small{color:var(--sub)}
.warn{color:var(--warn)}
progress{width:100%;height:6px;accent-color:var(--accent)}
select{max-width:100%;padding:5px;background:var(--card);border:1px solid var(--line);border-radius:var(--dst-radius-control)}
.catalog{display:grid;gap:14px;grid-template-columns:repeat(auto-fill,minmax(min(100%,310px),1fr))}
.catalog section{display:grid;grid-template-columns:auto 1fr;gap:12px;align-items:center;padding:16px;border:1px solid var(--line);border-radius:var(--dst-radius-group)}
.catalog section:not(:has(img:not([hidden]))) .workshop-title{grid-column:1/-1}
.catalog img{width:64px;height:64px;object-fit:cover;border-radius:var(--dst-radius-control)}
.catalog p,.catalog div:last-child{grid-column:1/-1}
.catalog p:empty{display:none}
.catalog p{margin:0;display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;overflow:hidden;min-height:4.8em}
.catalog small{display:block;color:var(--sub)}
@media(max-width:560px){form{flex-wrap:wrap}form .n-input{flex-basis:100%}}
</style>

<script setup lang="ts">
import {computed,ref,watch} from 'vue'
import {NButton,NDrawer,NDrawerContent,NImage,NTag} from 'naive-ui'
import {ArrowUpRight,Puzzle} from '@lucide/vue'
import type {Workshop} from '../api'

interface Detail{
  name:string,author:string,creator:string,description:string,image:string,bytes:number,created:number,updated:number,
  subscriptions:number|null,score:number|null,up:number|null,down:number|null,requires:string[],complete:boolean,
  tags:string[],client:boolean,legacy:boolean,truncated:boolean
}
const props=defineProps<{
  id:string,name:string,author?:string,image?:string,description?:string,legacy?:boolean,
  library:Workshop,locked:boolean,query:(args:string[],preview?:(data:any)=>void)=>Promise<any>
}>()
const emit=defineEmits<{close:[],download:[id:string],locate:[id:string]}>()
function escape(){
  // The image viewer handles Escape first and keeps the underlying details open.
  if(!document.querySelector('.n-image-preview-container'))emit('close')
}
const detail=ref<Detail>(),loading=ref(false),error=ref(''),notice=ref(''),retry=ref(0)
const names=ref<Record<string,string>>({})
const find=(id:string)=>props.library.items.find(m=>m.id===id)
const local=computed(()=>find(props.id))
const image=computed(()=>detail.value?.image||props.image)
const title=computed(()=>detail.value?.name||props.name)
const bytes=computed(()=>detail.value?.bytes||local.value?.bytes)
const author=computed(()=>detail.value?.author||props.author||local.value?.author||(/^\d{1,20}$/.test(detail.value?.creator||'')?'Steam ID '+detail.value!.creator:'未提供'))
const requires=computed(()=>detail.value?.complete?detail.value.requires:[...new Set([...(detail.value?.requires||[]),...(local.value?.requires||[])])])
const percent=computed(()=>{
  const d=detail.value
  return d&&d.up!=null&&d.down!=null&&d.up+d.down>0?(100*d.up/(d.up+d.down)).toFixed(1)+'%':'—'
})
const tagName=(t:string)=>({server_only_mod:'仅服务端',all_clients_require_mod:'所有玩家需安装',client_only_mod:'仅客户端'}[t]||t)
const date=(v?:number)=>v?new Date(v*1000).toLocaleDateString('zh-CN'):'—'
const url=(id:string)=>'https://steamcommunity.com/sharedfiles/filedetails/?id='+id
// Treat workshop text as untrusted. Only embed images already permitted by the panel CSP.
const blocks=computed(()=>{
  const text=detail.value?.description||props.description||''
  const parts=text.replace(/\[\*\]/g,'\n• ').replace(/\[\/?(?:b|i|u|strike|list|olist|h[1-3]|quote|url|code|spoiler|table|tr|td|th)(?:=[^\]\n]{0,1024})?\]/gi,'')
    .split(/\[img\](https:\/\/(?:images\.steamusercontent\.com|steamuserimages-a\.akamaihd\.net)\/[^\s\[]{1,1024})\[\/img\]/gi)
  return parts.map((part,i)=>({text:part.trim(),image:i%2===1&&i<25})).filter(b=>b.text)
})
watch([()=>props.id,retry],async ([id],_,onCleanup)=>{
  let active=true
  onCleanup(()=>{active=false})
  loading.value=true
  error.value=''
  if(!retry.value){detail.value=undefined;notice.value='';names.value={}}
  function show(result:any){
    if(!active||result.detail?.id!==id)return
    detail.value=result.detail
    notice.value=[result.cacheAge!=null?'本地缓存 · '+new Date(Date.now()-result.cacheAge*1000).toLocaleString():'',result.notice,result.ticket?'正在后台刷新':''].filter(Boolean).join(' · ')
  }
  try{
    const result=await props.query([retry.value?'refresh-profile':'profile',id],show)
    if(!active)return
    if(result.detail?.id!==id)throw Error('未取得此模组的详情')
    show(result)
    const missing=requires.value.filter(dep=>!find(dep)?.name)
    if(missing.length){
      const merge=(data:any)=>{if(active)for(const item of data.rows)names.value[item.id]=item.name}
      try{merge(await props.query(['library',missing.slice(0,40).join(',')],merge))}catch{/* Keep IDs visible offline. */}
    }
  }catch(e){
    if(active){
      if(detail.value)notice.value=notice.value.replace('正在后台刷新','')+' 刷新失败，保留上次资料。'
      else error.value=(e as Error).message
    }
  }
  finally{if(active)loading.value=false}
},{immediate:true})
</script>

<template>
  <NDrawer :show="true" :close-on-esc="false" @esc="escape" width="min(560px, 100vw)" @update:show="v=>{if(!v)emit('close')}">
    <NDrawerContent title="模组详情" closable :native-scrollbar="true">
      <div class="profile">
        <div class="identity">
          <NImage v-if="image" :src="image" :alt="title" :width="104" :height="104" object-fit="cover"
            :img-props="{referrerpolicy:'no-referrer'}" :previewed-img-props="{referrerpolicy:'no-referrer'}">
            <template #error><Puzzle :size="40"/></template>
          </NImage>
          <Puzzle v-else :size="44"/>
          <div>
            <h2>{{title}}</h2>
            <p>作者 · {{author}}</p>
            <p>工坊 ID · {{id}}</p>
          </div>
        </div>
        <div class="tags">
          <NTag :type="local?.ready?'success':'default'" size="small" :bordered="false">{{local?(local.ready?'已安装':'文件不完整'):'未安装'}}</NTag>
          <NTag v-if="local?.version" size="small">本地版本 {{local.version}}</NTag>
          <NTag v-for="t in detail?.tags" :key="t" size="small" :bordered="false">{{tagName(t)}}</NTag>
        </div>
        <div v-if="error" role="alert">{{error}} <NButton size="small" @click="retry++">重试</NButton></div>
        <p v-else-if="loading&&!detail" role="status">正在查询 Steam 工坊…</p>
        <div v-else-if="detail" class="tags"><small>{{notice||'已获取工坊资料'}}</small>
          <NButton size="small" text type="primary" :disabled="loading" @click="retry++">刷新资料</NButton>
        </div>
        <dl>
          <div><dt>Steam 评分</dt><dd>{{detail?.score==null?'—':(detail.score*5).toFixed(2)+' / 5'}}</dd></div>
          <div><dt>好评率</dt><dd>{{percent}}</dd></div>
          <div><dt>订阅人数</dt><dd>{{detail?.subscriptions?.toLocaleString('zh-CN')??'—'}}</dd></div>
        </dl>
        <p v-if="detail?.up!=null&&detail.down!=null">好评 {{detail.up}}　差评 {{detail.down}}</p>
        <div class="dates">
          <span>发布 {{date(detail?.created)}}</span><span>更新 {{date(detail?.updated)}}</span>
          <span v-if="bytes">{{bytes<1048576?Math.ceil(bytes/1024)+' KiB':(bytes/1048576).toFixed(2)+' MiB'}}</span>
        </div>
        <section>
          <h3>前置模组</h3>
          <p v-if="!detail?.complete">{{loading&&!detail?'正在查询…':requires.length?'在线清单不完整，已合并本地记录。':'暂时无法确认，请核对工坊说明。'}}</p>
          <p v-else-if="!requires.length">Steam 未列出前置模组。</p>
          <div v-for="dep in requires" :key="dep" class="dependency">
            <a :href="url(dep)" target="_blank" rel="noopener noreferrer">{{find(dep)?.name||names[dep]||'工坊模组 '+dep}} ↗</a>
            <NTag size="small" :bordered="false" :type="find(dep)?.ready?'success':'warning'">{{find(dep)?.ready?'已安装':find(dep)?'文件不完整':'待下载'}}</NTag>
          </div>
        </section>
        <section>
          <h3>模组介绍</h3>
          <p v-if="!blocks.length&&!loading">暂无介绍，可前往创意工坊查看。</p>
          <template v-for="(b,i) in blocks" :key="i">
            <NImage v-if="b.image" :src="b.text" lazy :img-props="{referrerpolicy:'no-referrer'}" :previewed-img-props="{referrerpolicy:'no-referrer'}"/>
            <div v-else class="description">{{b.text}}</div>
          </template>
          <p v-if="detail?.truncated">介绍过长，请到创意工坊查看余下内容。</p>
        </section>
      </div>
      <template #footer>
        <div class="actions">
          <a :href="url(id)" target="_blank" rel="noopener noreferrer">查看创意工坊 <ArrowUpRight :size="16"/></a>
          <NButton v-if="local" type="primary" @click="emit('locate',id)">在模组库查看</NButton>
          <NButton v-else type="primary" :disabled="locked||!library.steam||detail?.client||detail?.legacy||legacy" @click="emit('download',id)">{{detail?.client?'仅客户端':detail?.legacy||legacy?'旧版暂不支持':'下载模组'}}</NButton>
        </div>
      </template>
    </NDrawerContent>
  </NDrawer>
</template>

<style scoped>
.profile{display:grid;grid-template-columns:minmax(0,1fr);gap:16px;overflow-wrap:anywhere;line-height:1.7}
.identity,.tags,.dates,.actions,.dependency,a{display:flex;align-items:center;gap:10px}
.identity{gap:18px}
.identity :deep(.n-image){flex:none;border-radius:var(--dst-radius-group);overflow:hidden}
.tags,.dates,.actions{flex-wrap:wrap}
.actions,.dependency,.dates{width:100%;justify-content:space-between}
.actions a,.dependency a{color:var(--n-title-text-color,currentColor);font-weight:600}
a:hover{text-decoration:underline}
h2,h3{font-weight:700;font-size:19px}
h3{font-size:16px;margin-bottom:8px}
p,dt,.dates{opacity:.8;font-size:13px}
dl{display:grid;grid-template-columns:repeat(3,1fr);border-radius:var(--dst-radius-group);background:color-mix(in srgb,currentColor 5%,transparent);padding:14px 0;text-align:center}
dd{margin:0;text-align:center;font-size:17px;font-weight:700;font-variant-numeric:tabular-nums}
section{border-top:1px solid color-mix(in srgb,currentColor 14%,transparent);padding-top:16px}
.dependency{padding:5px 0}
.description{white-space:pre-wrap;margin:8px 0;line-height:1.85}
section :deep(img){max-width:100%;height:auto}
@media(max-width:420px){dd{font-size:14px}.identity{gap:12px}h2{font-size:17px}}
</style>

<script setup lang="ts">
import {computed,inject,ref} from 'vue'
import {NButton,NInput} from 'naive-ui'
import {ArrowUpRight,Download} from '@lucide/vue'
import {controlsKey} from '../management/context'
import {usePanel} from '../stores/panel'
import {postRoom,type Workshop} from '../api'

const controls=inject(controlsKey)!
const panel=usePanel()
const source=ref(''),search=ref(''),error=ref(''),busy=ref(false)
const library=computed<Workshop>(()=>panel.management?.workshop??{steam:false,items:[],job:null})
const job=computed(()=>library.value.job)
const locked=computed(()=>busy.value||job.value?.stage==='running')
const rows=computed(()=>library.value.items.filter(m=>
  [m.id,m.name,m.author].join(' ').toLowerCase().includes(search.value.trim().toLowerCase())
).map(m=>({...m,rooms:panel.rooms.filter(r=>r.modsM?.includes(m.id)||r.modsC?.includes(m.id)).map(r=>r.name)})))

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
      if(action==='add'){source.value='';search.value=''}
    }
    await panel.refresh()
  }catch(e){error.value=e instanceof Error?e.message:'请求失败，请刷新重试'}
  finally{busy.value=false}
}
</script>

<template>
  <article class="workshop">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2>从创意工坊添加</h2>
      <a href="https://steamcommunity.com/app/322330/workshop/" target="_blank" rel="noopener noreferrer">浏览创意工坊 <ArrowUpRight :size="16"/></a>
    </div>
    <form @submit.prevent="run('add',source)">
      <NInput v-model:value="source" aria-label="创意工坊链接或 ID" placeholder="粘贴创意工坊物品链接或数字 ID" :disabled="locked"/>
      <NButton attr-type="submit" type="primary" :disabled="locked||!library.steam||!source.trim()"><Download :size="16"/> 下载模组</NButton>
    </form>
    <p v-if="panel.management&&!library.steam">需要先到 <RouterLink to="/tools">安装与更新</RouterLink> 安装 SteamCMD。</p>
    <p v-else>支持可匿名下载的公开 UGC 模组。下载后，在「运行概览 → 编辑房间 → 模组设置」中启用，下次开服生效。</p>
    <div v-if="job" class="task" role="status" :class="{warn:job.stage==='failed'}">
      <div class="flex flex-wrap justify-between items-center gap-2">
        <span>{{job.id}} · {{job.message}} <template v-if="job.stage==='running'"> · {{job.elapsed}} 秒</template></span>
        <NButton v-if="job.control" size="small" :disabled="busy||!job.control.canCancel" @click="run('cancel',job.control.id)">{{job.control.cancelling?'正在取消':'取消下载'}}</NButton>
        <NButton v-else-if="job.stage==='failed'||job.stage==='cancelled'" size="small" :disabled="locked" @click="run('add',job.id)">重新下载</NButton>
      </div>
      <progress v-if="job.stage==='running'" aria-label="正在下载"/>
    </div>
    <div v-if="error" class="warn" role="alert">{{error}}</div>
  </article>
  <article class="workshop">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2>模组库 · {{library.items.length}}</h2>
      <NInput v-if="library.items.length" v-model:value="search" class="filter-mods" placeholder="搜索名称、作者或 ID" clearable/>
    </div>
    <p v-if="!rows.length">{{library.items.length?'没有匹配的模组':'模组库为空，添加后可在多个房间共用。'}}</p>
    <div v-for="item in rows" :key="item.id" class="mod-row">
      <div>
        <a :href="'https://steamcommunity.com/sharedfiles/filedetails/?id='+item.id" target="_blank" rel="noopener noreferrer">{{item.name||'工坊模组 '+item.id}} <ArrowUpRight :size="15"/></a>
        <p>{{[item.id,item.author,item.version,item.bytes!=null?(item.bytes/1048576).toFixed(2)+' MiB':''].filter(Boolean).join(' · ')}}</p>
        <span v-if="!item.ready" class="warn">文件不完整，请停用后移除并重新下载</span>
      </div>
      <p>{{item.rooms.length?'已引用 · '+item.rooms.join('、'):'未被房间引用'}}</p>
      <NButton size="small" :disabled="locked||!!item.rooms.length" @click="run('remove',item.id)">移除</NButton>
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
.warn{color:var(--warn)}
progress{width:100%;height:6px;accent-color:var(--accent)}
</style>

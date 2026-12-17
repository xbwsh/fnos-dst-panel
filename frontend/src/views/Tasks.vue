<script setup lang="ts">
import {computed,inject,onBeforeUnmount,ref} from 'vue'
import {NButton,NTab,NTabs} from 'naive-ui'
import {ListChecks,ArrowRight,LoaderCircle} from '@lucide/vue'
import {usePanel} from '../stores/panel'
import {controlsKey} from '../management/context'
import {activeTask,confirmTask,sendTask,modeText,stateText,targetsMod} from '../management/tasks'
import {useRemovals} from '../management/removals'
import RemovalReport from './RemovalReport.vue'
import type {ModTask,Workshop} from '../api'
const panel=usePanel(),controls=inject(controlsKey)!
const tab=ref('all'),pending=ref(''),error=ref(''),notice=ref('')
const {submit,retryRows,retryLabel}=useRemovals(error,notice)
const workshop=computed<Workshop|undefined>(()=>panel.management?.workshop)
const fault=computed(()=>workshop.value?.queueError)
const all=computed(()=>workshop.value?.tasks||[])
const live=computed(()=>all.value.filter(activeTask))
const waiting=computed(()=>live.value.filter(t=>t.state==='waiting'))
const finished=computed(()=>all.value.filter(t=>!activeTask(t)).reverse())
const display=computed(()=>{
 const current=live.value.filter(v=>v.state!=='waiting').sort((a,b)=>Number(b.state==='running')-Number(a.state==='running'))
 if(tab.value==='active')return current
 if(tab.value==='waiting')return waiting.value
 if(tab.value==='history')return finished.value
 return [...current,...waiting.value,...finished.value]
})
function name(task:ModTask){
 if(task.mode==='remove'){
   if(task.entries&&task.entries.length>1)return '批量移除 · '+task.entries.length+' 个模组'
   return '移除 · '+(task.entries?.[0]?.name||task.id)
 }
 return task.name||workshop.value?.items.find(i=>i.id===task.id)?.name||'工坊模组 '+task.id
}
const removing=(task:ModTask)=>task.mode==='remove'&&activeTask(task)&&task.entries?.some(e=>e.state!=='pending')
const job=computed(()=>workshop.value?.job)
const running=(t:ModTask)=>t.state==='running'&&job.value?.taskKey===t.key&&job.value.rootId===t.id
const stamp=(at:number)=>new Date(at*1000).toLocaleString('zh-CN',{hour12:false})
let gone=false
onBeforeUnmount(()=>{gone=true})
async function act(action:'approve'|'cancel'|'retry'|'clear',task?:ModTask){
 if(pending.value)return
 error.value=notice.value='';pending.value=task?.key||'clear'
 try{
   if(action==='clear'){
     if(tab.value!=='history'||!finished.value.length||fault.value)return
     const keys=finished.value.map(v=>v.key).join(',')
     const scope=finished.value.length+' 条已结束的模组任务记录'
     if(!await controls.requestConfirm('清理已结束记录','将清理 '+scope+'。未完成的任务和下载文件会保留。','确认清理','error')||gone)return
     if(fault.value||tab.value!=='history'||keys!==finished.value.map(v=>v.key).join(','))throw Error('已结束的任务记录有变化，请重新确认。')
     await sendTask('clear',keys)
   }else if(task){
     if(action==='approve')await confirmTask(task,controls.requestConfirm,()=>!gone)
     else if(action==='retry'){
       if(task.mode==='remove'){
         if(await submit(retryRows(task),false,task))tab.value='all'
         return
       }
       if(task.mode==='update'&&!await controls.requestConfirm('重试模组更新','请先停止所有房间并备份存档。将重新检查 '+name(task)+' 的前置并更新共享文件。','重新排队'))return
       await sendTask(action,task.key);tab.value='all'
     }else await sendTask(action,task.key)
   }
   await panel.refresh()
 }catch(e){error.value=(e as Error).message;await panel.refresh()}
 finally{pending.value=''}
}
</script>
<template>
<div class="tasks">
  <article class="summary">
    <div><h2><ListChecks :size="21"/>模组任务</h2>
      <p v-if="fault" role="alert" class="warn">{{fault}}</p>
      <p v-else>{{live.length?'未完成 '+live.length+' 项，其中 '+waiting.length+' 项待确认。':'暂无进行中的模组任务。'}}关闭页面后，NAS 会继续按顺序处理。待确认的任务不阻塞其他模组。</p>
    </div>
    <RouterLink to="/mods">模组管理 <ArrowRight :size="16"/></RouterLink>
  </article>
  <NTabs v-model:value="tab" type="line">
    <NTab name="all">全部</NTab>
    <NTab name="active">进行中 · {{live.length-waiting.length}}</NTab>
    <NTab name="waiting">待确认 · {{waiting.length}}</NTab>
    <NTab name="history">已结束 · {{finished.length}}</NTab>
  </NTabs>
  <p v-if="error" role="alert" class="warn">{{error}}</p>
  <p v-if="notice" role="status">{{notice}}</p>
  <article>
    <div class="line"><h2>任务列表</h2>
      <NButton v-if="tab==='history'&&finished.length" size="small" :disabled="!!pending||!!fault" @click="act('clear')">清理已结束记录（{{finished.length}}）</NButton>
    </div>
    <div v-if="!display.length&&!fault" class="empty">此处暂无任务</div>
    <div v-for="item in display" :key="item.key" class="entry" :data-mode="item.mode" :data-task="item.key">
      <span class="state" :class="removing(item)?'running':item.state"><LoaderCircle v-if="removing(item)||['checking','running'].includes(item.state)" :size="15"/>{{removing(item)?'移除中':stateText[item.state]}}</span>
      <div class="details">
        <strong>{{name(item)}}</strong>
        <small v-if="item.mode==='remove'">{{item.entries?.length===1?'ID '+item.id+' · ':''}}{{stamp(item.created)}}</small>
        <small v-else>{{modeText[item.mode]}} · ID {{item.id}} · {{stamp(item.created)}}</small>
        <RemovalReport v-if="item.mode==='remove'&&item.entries?.length" :task="item"/>
        <p v-else-if="running(item)&&job">{{job.message}} · {{job.position}} / {{job.count}} · 已用 {{job.elapsed}} 秒<span v-if="job.bytes"> · {{(job.bytes/1048576).toFixed(1)}} MiB</span></p>
        <p v-else :class="{warn:item.state==='failed'}">{{item.message}}</p>
        <div v-if="running(item)&&job" class="meter" role="progressbar" aria-label="模组下载进度"><i/></div>
      </div>
      <div class="actions">
        <NButton v-if="activeTask(item)" size="small" :disabled="!!pending||(!running(item)&&!!fault)||(running(item)&&!job?.control?.canCancel)" @click="act('cancel',item)">{{running(item)&&job?.control?.cancelling?'正在取消':'取消任务'}}</NButton>
        <NButton v-if="item.state==='waiting'" size="small" type="primary" :disabled="!!pending||!!fault" @click="act('approve',item)">查看并确认</NButton>
        <NButton v-if="item.mode==='remove'&&retryLabel(item)" size="small" :disabled="!!pending||!!fault" @click="act('retry',item)">{{retryLabel(item)}}</NButton>
        <NButton v-else-if="item.mode!=='remove'&&(item.state==='failed'||item.state==='cancelled')" size="small" :disabled="!!pending||!!fault||live.some(t=>targetsMod(t,item.id))" @click="act('retry',item)">重试</NButton>
      </div>
    </div>
    <small v-if="tab==='history'">保留最近 60 条结束记录。清理记录不会移除模组。</small>
  </article>
</div>
</template>
<style scoped>
.tasks{display:grid;grid-template-columns:minmax(0,1fr);gap:16px;container-type:inline-size}
.summary,.line,.actions,.state,h2,a{display:flex;gap:9px;align-items:center;flex-wrap:wrap}
.summary,.line{justify-content:space-between}
.summary{background:color-mix(in srgb,var(--accent) 5%,var(--card))}
.summary>div{flex:1 1 280px}
a{font-weight:600;color:var(--accent)}
.line{padding-bottom:14px}
.actions{justify-content:flex-end;margin-left:auto}
.entry{display:grid;grid-template-columns:110px minmax(0,1fr) auto;align-items:center;gap:16px;padding:18px 0;border-top:1px solid var(--line)}
.details{overflow-wrap:anywhere}
.removal-report{margin-top:6px}
small,p{color:var(--sub);display:block;margin-top:5px}
.meter{margin-top:10px;height:5px;border-radius:var(--dst-radius-pill);background:var(--line);overflow:hidden}
.meter i{display:block;width:40%;height:100%;background:var(--accent);border-radius:var(--dst-radius-pill)}
@media(prefers-reduced-motion:no-preference){.meter i{animation:slide 1.4s ease-in-out infinite alternate}}
@keyframes slide{to{transform:translateX(150%)}}
.state{background:var(--bg);border-radius:var(--dst-radius-pill);padding:5px 11px;width:fit-content;font-size:13px}
.waiting,.blocked,.failed,.warn{color:var(--warn)}
.done,.checking,.running{color:var(--accent);background:color-mix(in srgb,var(--accent) 9%,var(--card))}
.empty{text-align:center;color:var(--sub);padding:38px 0}
@media(prefers-reduced-motion:no-preference){.state svg{animation:turn 1.4s linear infinite}}
@keyframes turn{to{transform:rotate(360deg)}}
@container(max-width:620px){.entry{display:flex;flex-wrap:wrap;gap:9px}.details{width:100%}.actions:empty{display:none}}
</style>

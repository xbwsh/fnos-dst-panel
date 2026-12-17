<script setup lang="ts">
import {computed, watch,provide,ref,onMounted} from 'vue'
import {useStorage,usePreferredDark,useIntervalFn,useDocumentVisibility,useMediaQuery} from '@vueuse/core'
import {NConfigProvider,NButton,NSelect,darkTheme,type GlobalThemeOverrides} from 'naive-ui'
import {Menu,X,ListChecks,Archive,ArrowUpRight,CodeXml,Activity,LayoutDashboard,PanelLeft,Puzzle,Network,Package,RefreshCw,Globe} from '@lucide/vue'
import {usePanel} from './stores/panel'
import {providePageRefresh,useUnsavedChanges} from './interactions'
import {useRoute} from 'vue-router'
import {controlsKey} from './management/context'
import ControlSelects from './management/ControlSelects.vue'
import PanelConfirm from './views/PanelConfirm.vue'
import WorldPresets from './views/WorldPresets.vue'
import {readRoomPassword,type WorldPreview} from './api'
import {bindControls} from './management/controls.js'
import controlsHtml from './management/controls.html?raw'
import './scrollbars.css'
import scrollbarStyle from './scrollbars.css?raw'
import controlsStyle from './management/controls.css?raw'
import catalog from '../../web/world.tsv?raw'

const themeOverrides:GlobalThemeOverrides={
  common:{borderRadius:'var(--dst-radius-control)',borderRadiusSmall:'var(--dst-radius-detail)'},
  Dialog:{borderRadius:'var(--dst-radius-surface)'},
  Card:{borderRadius:'var(--dst-radius-surface)'}
}
const credit='v0.24.1 · 关东'
const repository='https://github.com/xbwsh/fnos-dst-panel'
const panel=usePanel()
const unread=computed(()=>panel.rooms.reduce((n,r)=>n+(r.alertCount??0),0))
const alertHint=computed(()=>unread.value?unread.value+' 条未读告警':'')
const route=useRoute()
const host=ref<HTMLElement>()
const content=ref<HTMLElement>()
const preview=ref<WorldPreview|null>(null)
const editing=ref(false)
const editorVisible=computed(()=>editing.value&&route.path==='/')
const toolsVisible=computed(()=>route.path==='/tools')
const root=document.createElement('div').attachShadow({mode:'open'})
// Only static bundled controls are parsed as HTML. Server values use textContent.
root.innerHTML='<style>'+scrollbarStyle+controlsStyle+'</style>'+controlsHtml
const confirmation=ref<InstanceType<typeof PanelConfirm>>()
const requestConfirm=(...args:Parameters<InstanceType<typeof PanelConfirm>['ask']>)=>confirmation.value?.ask(...args)??Promise.resolve(false)
watch(()=>panel.roomsStale,stale=>{if(stale)confirmation.value?.dismiss()})
// The same navigation moves into a native modal on small fnOS windows.
const compact=useMediaQuery('(max-width: 820px), (orientation: portrait) and (max-width: 1100px)')
const drawer=ref<HTMLDialogElement>()
const drawerOpen=ref(false)
function openDrawer(){
  if(!compact.value||!drawer.value||drawer.value.open)return
  drawer.value.showModal()
  drawerOpen.value=true
  drawer.value.querySelector('[aria-current="page"]')?.scrollIntoView({block:'nearest'})
}
function closeDrawer(){
  drawer.value?.close()
  drawerOpen.value=false
}
function onNavClick(event:MouseEvent){
  // Re-selecting the current page does not trigger a route change.
  if(drawerOpen.value && event.target instanceof Element && event.target.closest('a'))closeDrawer()
}
watch(compact,closeDrawer)
watch(()=>route.fullPath,()=>{
  confirmation.value?.dismiss()
  closeDrawer()
})
watch([()=>route.path,()=>route.query.tab,editorVisible],()=>{
  if(content.value)content.value.scrollTop=0
},{flush:'post'})
const commands=bindControls(root,catalog,(active:boolean)=>{editing.value=active},panel.refresh,requestConfirm,readRoomPassword,(p:WorldPreview|null)=>{preview.value=p},(title:string)=>confirmation.value?.dismiss(title))
provide(controlsKey,commands)
useUnsavedChanges(()=>!panel.sessionExpired&&commands.editorDirty())
const refreshPage=providePageRefresh()
onMounted(()=>host.value!.appendChild(root.host))
watch(()=>panel.management,data=>{if(data)commands.sync(data)})
watch(editorVisible,visible=>commands.editorVisibility(visible),{flush:'sync'})
watch(toolsVisible,visible=>{
  root.getElementById('toolsPage')!.hidden=!visible
  if(visible)commands.openTools()
},{immediate:true})
function reload(){
  if(panel.sessionExpired)return
  return Promise.all([refreshPage(Promise.resolve(panel.refresh())),toolsVisible.value?commands.loadSteam():undefined])
}
const manualRefresh=ref(false)
async function refreshFromButton(){
  if(manualRefresh.value)return
  manualRefresh.value=true
  try{await reload()}finally{manualRefresh.value=false}
}
const theme=useStorage('dstpanel.appearance','system')
const collapsed=useStorage('dstpanel.sidebar',false)
const systemDark=usePreferredDark()
const dark=computed(()=>theme.value==='dark'||(theme.value==='system'&&systemDark.value))
watch(dark,value=>root.host.classList.toggle('night',value),{immediate:true})
const choices=[{label:'跟随系统',value:'system'},{label:'浅色模式',value:'light'},{label:'深色模式',value:'dark'}]
const visibility=useDocumentVisibility()
useIntervalFn(panel.refresh,5000,{immediateCallback:true})
watch(visibility,v=>{if(v==='visible')reload()})
</script>
<template>
<p v-if="panel.sessionExpired" role="alert" class="session-expired">登录已失效，请从飞牛管理员桌面重新打开应用。</p>
<NConfigProvider v-else :theme-overrides="themeOverrides" :theme="dark?darkTheme:null">
<PanelConfirm ref="confirmation"/>
<ControlSelects :root="root"/>
<Teleport :to="root.host">
  <div v-if="editorVisible&&preview" slot="preset-bar">
    <WorldPresets :key="preview.draftId" :preview="preview" />
  </div>
</Teleport>
<div class="shell" :class="{dark,compact,collapsed:collapsed&&!compact,editing:editorVisible}">
  <dialog id="nav-drawer" class="nav-drawer" ref="drawer" aria-label="主菜单"
    @click.self="closeDrawer" @cancel.prevent="closeDrawer" @close="drawerOpen=!!drawer?.open"></dialog>
  <Teleport defer to="#nav-drawer" :disabled="!compact">
  <aside>
    <div class="brand"><img :src="'/app/dstpanel/icon.png'"  alt=""><b>饥荒联机版<br>开服管理</b>
      <button v-if="compact" type="button" class="drawer-close" aria-label="关闭导航" @click="closeDrawer"><X :size="21"/></button>
    </div>
    <nav id="panel-nav" aria-label="主导航" @click="onNavClick">
      <RouterLink to="/" class="overview-link" :title="alertHint?'运行概览 · '+alertHint:'运行概览'" :aria-description="alertHint">
        <LayoutDashboard/> <span>运行概览</span>
        <b v-if="unread" class="nav-alert" aria-hidden="true">{{unread>99?'99+':unread}}</b>
      </RouterLink>
      <RouterLink to="/lobby" title="大厅查询"><Globe/> <span>大厅查询</span></RouterLink>
      <RouterLink to="/performance" title="性能中心"><Activity/> <span>性能中心</span></RouterLink>
      <RouterLink to="/mods" title="模组管理"><Puzzle/> <span>模组管理</span></RouterLink>
      <RouterLink to="/tasks" title="任务中心 · 模组任务"><ListChecks/> <span>任务中心</span></RouterLink>
      <RouterLink to="/archives" title="存档管理"><Archive/> <span>存档管理</span></RouterLink>
      <RouterLink to="/tools" title="安装与更新"><Package/> <span>安装与更新</span></RouterLink>
      <RouterLink to="/network" title="网络优化"><Network/> <span>网络优化</span></RouterLink>
    </nav>
    <button v-if="!compact" class="nav-toggle" aria-controls="panel-nav" :aria-expanded="!collapsed" :title="collapsed?'展开导航':'收起导航'" @click="collapsed=!collapsed" :aria-label="collapsed?'展开导航':'收起导航'"><PanelLeft/> <span>收起导航</span></button>
    <div class="sidebar-meta">
      <a class="project-link" :href="repository" target="_blank" rel="noopener noreferrer" title="在 GitHub 查看项目" aria-label="在 GitHub 查看项目"><CodeXml :size="18"/><span>GitHub<ArrowUpRight :size="14"/></span></a>
      <small class="app-credit">{{credit}}</small>
    </div>
  </aside>
  </Teleport>
  <main>
    <header class="flex items-center justify-between gap-3 flex-wrap">
      <div class="page-heading">
        <button v-if="compact" type="button" class="drawer-trigger" aria-label="打开导航"
          aria-controls="nav-drawer" aria-haspopup="dialog" :aria-expanded="drawerOpen" @click="openDrawer"><Menu :size="22"/></button>
        <h1>{{ editorVisible?'房间配置':$route.meta.title }}</h1>
      </div>
      <div class="flex items-center gap-2">
        <span class="theme-label">主题</span>
        <NSelect v-model:value="theme" :options="choices" :consistent-menu-width="false" class="theme-picker" aria-label="主题"/>
        <NButton :aria-busy="manualRefresh" @click="refreshFromButton" aria-label="刷新">
          <RefreshCw :size="16" :class="{'refresh-pending':manualRefresh}"/>
        </NButton>
      </div>
    </header>
    <div v-if="panel.error" role="alert" class="refresh-warning">{{ panel.error }} 将自动重试。</div>
    <div class="page-content" ref="content" :inert="panel.roomsStale && !['/network','/performance','/lobby'].includes(route.path) && !toolsVisible">
      <div class="management-host" ref="host"></div>
      <RouterView v-if="!editorVisible && (panel.management || ['/network','/performance','/lobby'].includes(route.path))"/>
      <p v-else-if="!panel.error && !panel.management" role="status">正在连接管理服务…</p>
    </div>
  </main>
</div>
</NConfigProvider>
</template>

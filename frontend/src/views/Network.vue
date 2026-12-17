<script setup lang="ts">
import {inject,computed,watch,onMounted,onBeforeUnmount,ref,nextTick} from 'vue'
import {onBeforeRouteLeave} from 'vue-router'
import {confirmDiscard,usePageRefresh,useUnsavedChanges} from '../interactions'
import {NSelect,NButton,NInput,NSwitch,NCheckbox} from 'naive-ui'
import {Activity,Globe,Server,KeyRound,ArrowRight,SlidersHorizontal,ShieldCheck} from '@lucide/vue'
import {postRoom} from '../api'
import {controlsKey} from '../management/context'
const controls=inject(controlsKey)!
const conflict=ref(false)
interface NodeInfo{ip:string,dns:string,ms:number,failed:boolean}
interface Service{label:string,host:string,route:string,ms:number,error:string,at:number,nodes:NodeInfo[]}
interface Config{rev:string;proxy:string,proxyUser?:string,hasProxyPassword?:boolean,hasKey:boolean,enabled:boolean,dns:string,interval:number,failover:boolean}
const defaults:Config={rev:'',proxy:'',hasKey:false,enabled:true,dns:'smart',interval:30,failover:true}
const cfg=ref({...defaults}),saved=ref({...defaults}),key=ref(''),clearKey=ref(false)
const rows=ref<Service[]>([]),ready=ref(false),busy=ref(false),running=ref(false),error=ref(''),note=ref('')
const dns=ref('smart'),custom=ref('')
const modes=['smart','system','ali','tencent','cloudflare']
const displayDNS=(s:string)=>({smart:'智能多源',system:'系统 DNS',ali:'阿里 DNS',tencent:'腾讯 DNSPod',cloudflare:'Cloudflare'}[s]||s)
const state=computed(()=>saved.value.proxy?'指定代理':saved.value.enabled?'智能直连':'系统直连')
const schemes=['http','socks5','socks5h']
const scheme=ref('http'),host=ref(''),port=ref(''),auth=ref(false),user=ref(''),password=ref('')
const testing=ref(false),result=ref(''),problem=ref('')
const readError=ref(''),saving=ref(false),form=ref<HTMLElement>()
const invalid=ref<'dns'|'proxy'|'key'>()
const proxy=computed(()=>{
  const h=host.value.trim(),p=port.value.trim()
  if(!h&&!p)return ''
  return scheme.value+'://'+(h.includes(':')&&!h.startsWith('[')?'['+h+']':h)+':'+p
})
const reuse=computed(()=>saved.value.hasProxyPassword&&saved.value.proxy===proxy.value&&saved.value.proxyUser===user.value)
const credentials=computed(()=>JSON.stringify({user:auth.value?user.value:'',password:auth.value&&password.value?password.value:null}))
watch([proxy,user,auth],()=>{password.value='';result.value='';problem.value=''},{flush:'sync'})
watch(password,()=>{result.value='';problem.value=''})
function fillProxy(value:string){
  const match=/^(http|socks5h?):\/\/(?:([^:@/]*):([^@/]*)@)?(\[[^\]]+\]|[^:@/?#\s]+):(\d+)\/?$/i.exec(value)
  if(!match)throw Error('请填写完整代理地址，包含协议、主机和端口')
  const name=decodeURIComponent(match[2]??''),pass=decodeURIComponent(match[3]??'')
  scheme.value=match[1].toLowerCase()
  host.value=match[4];port.value=match[5]
  auth.value=match[2]!==undefined
  user.value=name;password.value=pass
}
function pasteProxy(e:ClipboardEvent){
  const text=e.clipboardData?.getData('text/plain').trim()
  if(!text||(!text.includes('://')&&!text.includes('@')&&!/^[^:]+:\d+$/.test(text)))return
  e.preventDefault()
  result.value='';problem.value=''
  try{fillProxy(text.includes('://')?text:scheme.value+'://'+text)}
  catch{problem.value='地址无法识别，请分栏填写。完整地址中的特殊字符需使用 URL 编码。'}
}
function validateProxy(){
  if(!proxy.value&&!auth.value)return
  if(!host.value.trim()||/[@/?#\s\\]/.test(host.value.trim())||!/^\d{1,5}$/.test(port.value.trim())||Number(port.value)<1||Number(port.value)>65535)
    throw Error('请填写代理主机和有效端口（1–65535）')
  if(auth.value&&(!user.value.trim()||(!password.value&&!reuse.value)))throw Error('请填写代理用户名和密码')
}
function validIP(text:string){
  if(text.includes(':')&&/^[\da-f:.]+$/i.test(text)){
    try{return !!new URL('http://['+text+']/').hostname}catch{return false}
  }
  const parts=text.split('.')
  return parts.length===4&&parts.every(p=>/^(0|[1-9]\d{0,2})$/.test(p)&&Number(p)<=255)
}
function activeDNS(){
  // Inactive fields must not block a save or replace a working resolver
  // with an incomplete custom address.
  if(proxy.value||!cfg.value.enabled)return saved.value.dns||'smart'
  if(dns.value!=='custom')return dns.value
  const address=custom.value.trim()
  if(!validIP(address))throw Error('自定义 DNS 需要 IPv4 或 IPv6 地址')
  return address
}
async function locateError(message:string){
  invalid.value=message.includes('DNS')?'dns':/密钥|API Key/.test(message)?'key':/代理/.test(message)?'proxy':undefined
  if(!invalid.value)return
  await nextTick()
  const area=form.value?.querySelector<HTMLElement>('[data-field="'+invalid.value+'"]')
  const inputs=Array.from(area?.querySelectorAll<HTMLInputElement>('input:not(:disabled):not([readonly])')??[])
  const target=inputs.find(e=>!e.value)||inputs[0]
  target?.focus({preventScroll:true})
  const anchor=target??area
  anchor?.scrollIntoView({block:'center'})
}
async function testProxy(){
  if(testing.value||busy.value||!proxy.value)return
  result.value='';problem.value='';testing.value=true
  try{
    validateProxy()
    const {ticket}=await postRoom(['catalog','test-proxy',proxy.value,credentials.value].join('\n'))
    for(let i=0;i<42&&!disposed;i++){
      await new Promise(resolve=>setTimeout(resolve,500))
      if(disposed)return
      const data=await postRoom('catalog\npoll\n'+ticket)
      if(data.pending)continue
      result.value='Steam 物品详情 API 连接成功 · '+data.ms+' ms'
      return
    }
    throw Error('测试超时，请重试')
  }catch(e){problem.value=(e as Error).message}
  finally{testing.value=false}
}
const dirty=computed(()=>password.value!==''||auth.value!==!!saved.value.hasProxyPassword||
  (auth.value&&user.value!==saved.value.proxyUser)||proxy.value!==saved.value.proxy||
  cfg.value.enabled!==saved.value.enabled||cfg.value.interval!==saved.value.interval||cfg.value.failover!==saved.value.failover||
  (dns.value==='custom'?custom.value.trim():dns.value)!==saved.value.dns||key.value!==''||clearKey.value)
watch([proxy,user,auth,password,key,clearKey,dns,custom,()=>cfg.value.enabled],()=>{
  if(invalid.value){invalid.value=undefined;error.value=''}
})
let timer:ReturnType<typeof setTimeout>|undefined,disposed=false,revision=0
let pending:Promise<void>|undefined,submission:Promise<void>|undefined
function schedule(delay:number){
  clearTimeout(timer)
  if(!disposed)timer=setTimeout(()=>load(),delay)
}
function apply(v:Config){
  saved.value={...v};cfg.value={...v};key.value='';clearKey.value=false
  dns.value=modes.includes(v.dns)?v.dns:'custom'
  custom.value=dns.value==='custom'?v.dns:''
  if(v.proxy)fillProxy(v.proxy)
  else {scheme.value='http';host.value='';port.value=''}
  auth.value=!!v.hasProxyPassword;user.value=v.proxyUser??'';password.value=''
  result.value='';problem.value=''
  ready.value=true
  conflict.value=false
  invalid.value=undefined
  error.value=note.value=''
}
function monitor(v:{services:Service[],running:boolean}){
  rows.value=v.services;running.value=v.running
  readError.value=''
  schedule(v.running?1200:15000)
}
function load(){
  if(disposed||busy.value)return
  return pending??=read(false).finally(()=>{pending=undefined})
}
async function read(reset:boolean){
  const turn=++revision
  clearTimeout(timer)
  try{
    const v=await postRoom('catalog\nnetwork')
    if(disposed||turn!==revision)return
    if(reset||!ready.value)apply(v.config)
    else if(v.config.rev!==saved.value.rev){
      if(dirty.value||testing.value)conflict.value=true
      else apply(v.config)
    }
    monitor(v)
  }catch{
    if(disposed||turn!==revision)return
    readError.value='网络状态暂时不可用，'+(ready.value?'保留上次结果，':'')+'稍后自动重试。'
    schedule(5000)
  }
}
async function reloadSettings(){
  if(busy.value||testing.value)return
  if(dirty.value&&!await controls.requestConfirm('重新载入网络设置','此页未保存的修改将被舍弃，已保存的设置不受影响。','重新载入'))return
  if(disposed)return
  busy.value=true
  try{await read(true)}finally{busy.value=false}
}
async function discard(){
  if(!dirty.value||busy.value||testing.value)return
  if(conflict.value)return reloadSettings()
  if(await confirmDiscard(controls.requestConfirm,'网络设置')&&!disposed)apply(saved.value)
}
function saveSettings(){
  if(!submission)submission=run(true).finally(()=>{submission=undefined})
  return submission
}
async function run(save:boolean){
  if(busy.value||testing.value||running.value||!ready.value||conflict.value||dirty.value!==save)return
  busy.value=true;saving.value=save;error.value='';note.value=''
  revision++
  clearTimeout(timer)
  try{
    if(save){
      const d=activeDNS()
      validateProxy()
      if(key.value&&!/^[\da-f]{32}$/i.test(key.value.trim()))throw Error('Steam Web API Key 应为 32 位十六进制字符')
      const v=await postRoom(['catalog','configure',saved.value.rev,proxy.value,clearKey.value?'':key.value.trim()||'keep',cfg.value.enabled?'1':'0',d,String(cfg.value.interval),cfg.value.failover?'1':'0',credentials.value].join('\n'))
      apply(v.config);monitor(v);note.value='已保存。下一次查询会重新选择线路。'
    }else{
      monitor(await postRoom('catalog\ndiagnose'))
    }
  }catch(e){
    error.value=(e as Error).message
    if(error.value.includes('网络设置已被其他页面修改'))conflict.value=true
    else if(save)void locateError(error.value)
    schedule(5000)
  }finally{busy.value=false;saving.value=false}
}
usePageRefresh(load)
useUnsavedChanges(()=>dirty.value)
onBeforeRouteLeave(async()=>{
  if(submission){
    await submission
    if(error.value||dirty.value)return false
  }
  return !dirty.value||confirmDiscard(controls.requestConfirm,'网络设置')
})
onMounted(load)
onBeforeUnmount(()=>{disposed=true;clearTimeout(timer)})
</script>
<template>
  <div class="network">
    <article class="summary">
      <div>
        <h2><Activity :size="21"/> {{state}}</h2>
        <p>{{saved.proxy?(saved.proxy.startsWith('socks5://')?'NAS 解析 · SOCKS5':'由指定代理解析并连接'):saved.enabled?displayDNS(saved.dns):'系统 DNS'}} · {{saved.interval?'每 '+saved.interval+' 分钟检测':'仅手动检测'}}</p>
      </div>
      <NButton type="primary" :disabled="!ready||busy||dirty||testing||conflict" :loading="running" @click="run(false)">{{running?'正在检测':'检测 NAS 网络'}}</NButton>
    </article>
    <div v-if="readError" role="alert" class="line warn">{{readError}} <NButton size="small" :disabled="busy" @click="load()">重试网络状态</NButton></div>
    <p v-if="error&&!dirty&&!conflict" role="alert" class="warn">{{error}}</p>
    <div v-if="conflict" class="line warn" role="alert">
      其他页面已修改网络设置，本页草稿已保留。请重新载入最新设置后再编辑。
      <NButton size="small" :disabled="busy||testing" @click="reloadSettings">重新载入设置</NButton>
    </div>
    <p v-else-if="dirty">请先保存设置，再按新配置检测。</p>
    <div class="services">
      <article v-for="(row,i) in rows" :key="row.label">
        <div class="line">
          <h3><component :is="[Globe,Server,KeyRound][i]" :size="19"/>{{row.label}}</h3>
          <b :class="{warn:row.error}">{{running?'检测中':!row.at?'待检测':row.error?'连接异常':'正常'}}</b>
        </div>
        <p>{{row.host}}</p>
        <div v-if="row.error" class="warn">{{row.error}}</div>
        <strong v-else-if="row.at">{{row.ms}} ms <small> · {{row.route}}</small></strong>
        <p v-else>点击「检测 NAS 网络」查看连接结果</p>
        <details v-if="row.nodes.length">
          <summary>候选节点 · {{row.nodes.length}}</summary>
          <div v-for="n in row.nodes" :key="n.ip" class="line node">
            <span>{{n.ip}}<small>{{n.dns}}</small></span>
            <small>{{n.failed?'暂时停用':n.ms+' ms'}}</small>
          </div>
        </details>
        <small v-if="row.at">上次检测 {{new Date(row.at*1000).toLocaleString()}}</small>
      </article>
    </div>
    <article v-if="ready" ref="form" class="settings">
      <h2>工坊连接设置</h2>
      <small>仅用于创意工坊查询，不影响 SteamCMD 下载、浏览器图片加载或 NAS 系统网络。</small>
      <div class="groups">
        <section aria-label="连接策略">
          <h3><SlidersHorizontal :size="18"/>连接策略</h3>
          <div class="setting">
            <div>智能网络优化<small>{{proxy?'使用代理时暂停直连优化':cfg.enabled?'优先使用响应快的可用节点':'使用系统默认线路'}}</small></div>
            <NSwitch aria-label="智能网络优化" v-model:value="cfg.enabled" :disabled="!!proxy||busy"/>
          </div>
          <div class="setting">
            <div>自动故障切换<small>{{proxy?'失败时仅通过代理重试':'连接失败时尝试其他可用线路'}}</small></div>
            <NSwitch aria-label="自动故障切换" v-model:value="cfg.failover" :disabled="busy"/>
          </div>
          <div class="setting">
            <div>DNS 解析方式<small>{{proxy?(scheme==='socks5'?'由 NAS 解析域名':'由代理解析域名'):!cfg.enabled?'优化关闭时使用系统 DNS':dns==='smart'?'系统、阿里、腾讯和 Cloudflare':'用于解析 Steam 域名'}}</small></div>
            <NSelect v-model:value="dns" aria-label="DNS 解析方式" class="network-picker" :disabled="!!proxy||!cfg.enabled||busy"
              :options="[...modes.map(value=>({value,label:displayDNS(value)})),{label:'自定义 DNS',value:'custom'}]"/>
          </div>
          <label v-if="dns==='custom'" class="custom-dns" data-field="dns">DNS 服务器 IP
            <NInput v-model:value="custom" placeholder="IPv4 或 IPv6" :disabled="!!proxy||!cfg.enabled||busy"/>
            <small v-if="invalid==='dns'" class="warn" role="alert">{{error}}</small>
          </label>
          <div class="setting">
            <div>定期健康检查<small>{{saved.hasKey?'检测物品详情和关键词 API':'检测物品详情 API'}}</small></div>
            <NSelect v-model:value="cfg.interval" aria-label="定期健康检查" class="network-picker" :disabled="busy"
              :options="[0,15,30,60,120].map(value=>({value,label:value?'每 '+value+' 分钟':'关闭'}))"/>
          </div>
        </section>
        <section aria-label="代理与密钥">
          <h3><ShieldCheck :size="19"/>代理与密钥</h3>
          <div class="credential proxy-fields" data-field="proxy">
            <div class="line"><span>代理地址</span>
              <NButton size="small" :disabled="busy||testing||!proxy" @click="host='';port='';auth=false;user=''">清空代理</NButton>
            </div>
            <div class="endpoint" @paste="pasteProxy">
              <NSelect aria-label="代理协议" v-model:value="scheme" :disabled="busy||testing"
                :options="schemes.map(value=>({value,label:value.toUpperCase()}))"/>
              <NInput v-model:value="host" :input-props="{'aria-label':'代理主机'}" placeholder="主机或粘贴完整地址" :disabled="busy||testing"/>
              <NInput v-model:value="port" :input-props="{'aria-label':'代理端口',inputmode:'numeric'}" placeholder="端口" :disabled="busy||testing"/>
            </div>
            <small>{{!proxy?'留空时直连。支持粘贴含用户名和密码的完整代理地址。':scheme==='socks5'?'仅通过代理连接，由 NAS 解析 Steam 域名。':'仅通过代理连接，由代理解析 Steam 域名。'}}</small>
            <div class="line">身份认证 <NSwitch aria-label="代理身份认证" v-model:value="auth" :disabled="busy||testing"/></div>
            <template v-if="auth">
              <div class="login-fields">
                <NInput v-model:value="user" :input-props="{'aria-label':'代理用户名'}" autocomplete="off" placeholder="用户名" :disabled="busy||testing"/>
                <NInput type="password" v-model:value="password" :input-props="{'aria-label':'代理密码'}" autocomplete="new-password" show-password-on="click" :placeholder="reuse?'留空保留原密码':'密码'" :disabled="busy||testing"/>
              </div>
              <small>请通过 HTTPS 填写，仅使用可信代理。更换地址或用户名需重新输入密码。</small>
            </template>
            <small v-else-if="saved.hasProxyPassword" class="warn">保存后将移除代理凭据。</small>
            <small v-if="invalid==='proxy'" class="warn" role="alert">{{error}}</small>
            <div class="line">
              <NButton size="small" :loading="testing" :disabled="busy||!proxy" @click="testProxy">测试连接</NButton>
              <small v-if="problem" role="alert" class="warn">{{problem}}</small>
              <small v-else role="status">{{result||'使用当前填写的代理，不保存设置'}}</small>
            </div>
          </div>
          <div class="credential" data-field="key">
            <label><span>Steam Web API Key <small class="badge" :class="{active:saved.hasKey&&!clearKey}">{{clearKey?'待移除':saved.hasKey?'已配置':'未配置'}}</small></span>
              <NInput type="password" autocomplete="off" :disabled="busy||clearKey" v-model:value="key" :placeholder="clearKey?'保存后移除密钥':saved.hasKey?'留空保留原密钥':'输入 32 位密钥'"/>
            </label>
            <small v-if="invalid==='key'" class="warn" role="alert">{{error}}</small>
            <small>名称搜索和热门排行需要密钥。请通过 HTTPS 填写，密钥保存在应用私有目录。</small>
            <NCheckbox v-if="saved.hasKey" v-model:checked="clearKey" :disabled="busy||!!key.trim()">移除已保存的密钥</NCheckbox>
          </div>
        </section>
      </div>
      <div class="line foot" :class="{changed:dirty}">
        <RouterLink to="/mods">返回模组管理 <ArrowRight :size="16"/></RouterLink>
        <div class="line actions">
          <small v-if="conflict" class="warn">设置已变化，请重新载入</small>
          <small v-else-if="error&&dirty" role="status" class="warn">{{invalid?'保存失败，请检查标记的字段':error}}</small>
          <small v-else-if="dirty" role="status" :class="{warn:clearKey}">{{saving?'正在保存…':clearKey?'保存后将无法按名称搜索或查看排行':'有未保存的更改'}}</small>
          <small v-else-if="note" role="status">{{note}}</small>
          <NButton :disabled="!dirty||busy||testing" @click="discard">取消修改</NButton>
          <NButton type="primary" :loading="saving" :disabled="busy||testing||!dirty||running||conflict" @click="saveSettings">保存网络设置</NButton>
        </div>
      </div>
    </article>
  </div>
</template>
<style scoped>
.network,.services,.groups{display:grid;gap:16px;min-width:0;overflow-wrap:anywhere}
.services{grid-template-columns:repeat(auto-fit,minmax(min(100%,300px),1fr))}
.summary,.line,h2,h3,a{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
.summary,.line{justify-content:space-between}
.summary{background:color-mix(in srgb,var(--accent) 6%,var(--card))}
.settings{container-type:inline-size}
.settings>small{margin-top:4px}
.groups{grid-template-columns:repeat(2,minmax(0,1fr));margin:18px 0}
.groups section{min-width:0;background:color-mix(in srgb,var(--bg) 70%,var(--card));border:1px solid var(--line);border-radius:var(--dst-radius-group);padding:16px 20px 4px}
.groups h3{color:var(--accent);padding-bottom:10px}
.setting,.credential{padding:13px 0;border-top:1px solid var(--line)}
.setting{display:flex;align-items:center;justify-content:space-between;gap:12px}
.setting small{margin-top:2px}
.setting>:last-child{flex-shrink:0}
.credential,.credential label,.custom-dns{display:grid;gap:8px;grid-template-columns:minmax(0,1fr)}
.custom-dns{padding-bottom:14px}
.credential label>span{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
.badge{font-size:12px;padding:1px 9px;border-radius:var(--dst-radius-pill);color:var(--sub);background:var(--card)}
.badge.active{color:var(--accent);background:color-mix(in srgb,var(--accent) 10%,transparent)}
.endpoint,.login-fields{display:grid;gap:8px;grid-template-columns:126px minmax(0,1fr) 84px}
.login-fields{grid-template-columns:repeat(2,minmax(0,1fr))}
.groups .warn,.foot .warn{margin:0}
.proxy-fields{container-type:inline-size}
@container (max-width:420px){
  .endpoint{grid-template-columns:minmax(0,1fr) 84px}
  .endpoint>:first-child{grid-column:1/-1}
  .login-fields{grid-template-columns:1fr}
}
.credential .n-checkbox{justify-self:start}
@container (max-width:850px){.groups{grid-template-columns:1fr}}
@container (max-width:410px){
  .groups section{padding:14px 14px 2px}
  .setting:has(.network-picker){align-items:stretch;flex-direction:column;gap:6px}
  .settings .setting .network-picker{width:100%}
  .foot>.line{max-width:100%}
  .foot .actions small{width:100%}
  .foot .actions :deep(.n-button){padding-inline:10px}
}
label{min-width:0}
p,small{color:var(--sub)}
small{display:block;font-size:13px}
h3{font-weight:650;font-size:16px}
a,b,summary{color:var(--accent);cursor:pointer}
b{font-size:13px;cursor:default}
strong,.warn{display:block;margin:14px 0}
strong{font-size:22px;font-variant-numeric:tabular-nums}
strong small{display:inline;font-weight:400}
.warn{color:var(--warn)}
.node,.foot{border-top:1px solid var(--line);padding-top:12px;margin-top:12px}
.foot .actions{justify-content:flex-end;flex:1 1 auto}
.foot.changed{position:sticky;bottom:0;background:var(--card);padding-block:10px;z-index:2}
.foot a{min-height:34px}
@container(max-width:620px){
  .foot.changed>a{display:none}
  .foot.changed .actions{width:100%}
}
details{margin-bottom:12px}
@media(max-width:820px){.network article{padding:16px}}
</style>

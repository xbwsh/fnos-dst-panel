<script setup lang="ts">
import {inject,computed,watch,onMounted,onBeforeUnmount,ref} from 'vue'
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
const dirty=computed(()=>password.value!==''||auth.value!==!!saved.value.hasProxyPassword||(auth.value&&user.value!==saved.value.proxyUser)||JSON.stringify({...cfg.value,proxy:proxy.value,dns:dns.value==='custom'?custom.value.trim():dns.value})!==JSON.stringify(saved.value)||key.value!==''||clearKey.value)
let timer:ReturnType<typeof setTimeout>|undefined,disposed=false
function apply(v:Config){
  saved.value={...v};cfg.value={...v};key.value='';clearKey.value=false
  dns.value=modes.includes(v.dns)?v.dns:'custom'
  custom.value=dns.value==='custom'?v.dns:''
  if(v.proxy)fillProxy(v.proxy)
  else {host.value='';port.value=''}
  auth.value=!!v.hasProxyPassword;user.value=v.proxyUser??'';password.value=''
  result.value='';problem.value=''
  ready.value=true
  conflict.value=false
}
function monitor(v:{services:Service[],running:boolean}){
  rows.value=v.services;running.value=v.running
  clearTimeout(timer)
  if(!disposed)timer=setTimeout(()=>load(false),v.running?1200:15000)
}
async function load(first:boolean){
  if(busy.value)return
  try{
    const v=await postRoom('catalog\nnetwork')
    if(disposed||busy.value)return
    if(first){
      apply(v.config)
      error.value=note.value=''
    }else if(v.config.rev!==saved.value.rev){
      if(dirty.value||testing.value)conflict.value=true
      else apply(v.config)
    }
    monitor(v)
  }catch(e){error.value=(e as Error).message;running.value=false}
}
async function reloadSettings(){
  if(dirty.value&&!await controls.requestConfirm('重新载入网络设置','此页未保存的修改将被舍弃，已保存的设置不受影响。','重新载入'))return
  if(!disposed)await load(true)
}
async function run(save:boolean){
  if(busy.value)return
  busy.value=true;error.value='';note.value=''
  clearTimeout(timer)
  try{
    if(save){
      validateProxy()
      const d=dns.value==='custom'?custom.value.trim():dns.value
      if(!d||/[\r\n]/.test(d+proxy.value+key.value))throw Error('请检查 DNS、代理和密钥格式')
      const v=await postRoom(['catalog','configure',saved.value.rev,proxy.value,clearKey.value?'':key.value.trim()||'keep',cfg.value.enabled?'1':'0',d,String(cfg.value.interval),cfg.value.failover?'1':'0',credentials.value].join('\n'))
      apply(v.config);monitor(v);note.value='已保存。下一次查询会重新选择线路。'
    }else{
      monitor(await postRoom('catalog\ndiagnose'))
    }
  }catch(e){
    error.value=(e as Error).message
    if(error.value.includes('网络设置已被其他页面修改'))conflict.value=true
    if(!disposed)timer=setTimeout(()=>load(false),5000)
  }finally{busy.value=false}
}
onMounted(()=>load(true))
onBeforeUnmount(()=>{disposed=true;clearTimeout(timer)})
</script>
<template>
  <div class="network">
    <article class="summary">
      <div>
        <h2><Activity :size="21"/> {{state}}</h2>
        <p>{{saved.proxy?(saved.proxy.startsWith('socks5://')?'NAS 解析 · SOCKS5':'由指定代理解析并连接'):saved.enabled?displayDNS(saved.dns):'系统 DNS'}} · {{saved.interval?'每 '+saved.interval+' 分钟检测':'仅手动检测'}}</p>
      </div>
      <NButton type="primary" :disabled="!ready||busy||dirty" :loading="running" @click="run(false)">{{running?'正在检测':'检测 NAS 网络'}}</NButton>
    </article>
    <p v-if="error&&!conflict" role="alert" class="warn">{{error}} <button v-if="!ready" @click="load(true)">重试</button></p>
    <div v-if="conflict" class="line warn" role="alert">
      其他页面已修改网络设置，本页草稿已保留。请重新载入最新设置后再编辑。
      <NButton size="small" :disabled="busy||testing" @click="reloadSettings">重新载入设置</NButton>
    </div>
    <p v-else-if="dirty">请先保存设置，再按新配置检测。</p>
    <p v-else-if="note" role="status">{{note}}</p>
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
    <article v-if="ready" class="settings">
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
          <label v-if="dns==='custom'" class="custom-dns">DNS 服务器 IP
            <NInput v-model:value="custom" placeholder="IPv4 或 IPv6" :disabled="!!proxy||!cfg.enabled||busy"/>
          </label>
          <div class="setting">
            <div>定期健康检查<small>{{saved.hasKey?'检测物品详情和关键词 API':'检测物品详情 API'}}</small></div>
            <NSelect v-model:value="cfg.interval" aria-label="定期健康检查" class="network-picker" :disabled="busy"
              :options="[0,15,30,60,120].map(value=>({value,label:value?'每 '+value+' 分钟':'关闭'}))"/>
          </div>
        </section>
        <section aria-label="代理与密钥">
          <h3><ShieldCheck :size="19"/>代理与密钥</h3>
          <div class="credential proxy-fields">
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
            <div class="line">
              <NButton size="small" :loading="testing" :disabled="busy||!proxy" @click="testProxy">测试连接</NButton>
              <small v-if="problem" role="alert" class="warn">{{problem}}</small>
              <small v-else role="status">{{result||'使用当前填写的代理，不保存设置'}}</small>
            </div>
          </div>
          <div class="credential">
            <label><span>Steam Web API Key <small class="badge" :class="{active:saved.hasKey&&!clearKey}">{{clearKey?'待移除':saved.hasKey?'已配置':'未配置'}}</small></span>
              <NInput type="password" autocomplete="off" :disabled="busy||clearKey" v-model:value="key" :placeholder="clearKey?'保存后移除密钥':saved.hasKey?'留空保留原密钥':'输入 32 位密钥'"/>
            </label>
            <small>名称搜索和热门排行需要密钥。请通过 HTTPS 填写，密钥保存在应用私有目录。</small>
            <NCheckbox v-if="saved.hasKey" v-model:checked="clearKey" :disabled="busy||!!key.trim()">移除已保存的密钥</NCheckbox>
          </div>
        </section>
      </div>
      <div class="line foot">
        <RouterLink to="/mods">返回模组管理 <ArrowRight :size="16"/></RouterLink>
        <div class="line">
          <small v-if="dirty" role="status" :class="{warn:clearKey}">{{clearKey?'保存后将无法按名称搜索或查看排行':'有未保存的更改'}}</small>
          <NButton type="primary" :disabled="busy||testing||!dirty||running||conflict" @click="run(true)">保存网络设置</NButton>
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
.proxy-fields .warn{margin:0}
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
  .foot>.line{justify-content:flex-end;flex:1 0 auto;max-width:100%}
}
label{min-width:0}
p,small{color:var(--sub)}
small{display:block;font-size:13px}
h3{font-weight:650;font-size:16px}
a,b,summary,button{color:var(--accent);cursor:pointer}
b{font-size:13px;cursor:default}
strong,.warn{display:block;margin:14px 0}
strong{font-size:22px;font-variant-numeric:tabular-nums}
strong small{display:inline;font-weight:400}
.warn{color:var(--warn)}
.node,.foot{border-top:1px solid var(--line);padding-top:12px;margin-top:12px}
details{margin-bottom:12px}
@media(max-width:820px){.network article{padding:16px}}
</style>

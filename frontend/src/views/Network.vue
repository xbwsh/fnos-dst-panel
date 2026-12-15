<script setup lang="ts">
import {computed,onMounted,onBeforeUnmount,ref} from 'vue'
import {NButton,NInput,NSwitch} from 'naive-ui'
import {Activity,Globe,Server,KeyRound,ArrowRight} from '@lucide/vue'
import {postRoom} from '../api'
interface NodeInfo{ip:string,dns:string,ms:number,failed:boolean}
interface Service{label:string,host:string,route:string,ms:number,error:string,at:number,nodes:NodeInfo[]}
interface Config{proxy:string,hasKey:boolean,enabled:boolean,dns:string,interval:number,failover:boolean}
const defaults:Config={proxy:'',hasKey:false,enabled:true,dns:'smart',interval:30,failover:true}
const cfg=ref({...defaults}),saved=ref({...defaults}),key=ref(''),clearKey=ref(false)
const rows=ref<Service[]>([]),ready=ref(false),busy=ref(false),running=ref(false),error=ref(''),note=ref('')
const dns=ref('smart'),custom=ref('')
const modes=['smart','system','ali','tencent','cloudflare']
const displayDNS=(s:string)=>({smart:'智能多源',system:'系统 DNS',ali:'阿里 DNS',tencent:'腾讯 DNSPod',cloudflare:'Cloudflare'}[s]||s)
const state=computed(()=>saved.value.proxy?'指定代理':saved.value.enabled?'智能直连':'系统直连')
const dirty=computed(()=>JSON.stringify({...cfg.value,dns:dns.value==='custom'?custom.value.trim():dns.value})!==JSON.stringify(saved.value)||key.value!==''||clearKey.value)
let timer:ReturnType<typeof setTimeout>|undefined,disposed=false
function apply(v:Config){
  saved.value={...v};cfg.value={...v};key.value='';clearKey.value=false
  dns.value=modes.includes(v.dns)?v.dns:'custom'
  custom.value=dns.value==='custom'?v.dns:''
  ready.value=true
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
    if(first)apply(v.config)
    monitor(v)
  }catch(e){error.value=(e as Error).message;running.value=false}
}
async function run(save:boolean){
  if(busy.value)return
  busy.value=true;error.value='';note.value=''
  clearTimeout(timer)
  try{
    if(save){
      const d=dns.value==='custom'?custom.value.trim():dns.value
      if(!d||/[\r\n]/.test(d+cfg.value.proxy+key.value))throw Error('请检查 DNS、代理和密钥格式')
      const v=await postRoom(['catalog','configure',cfg.value.proxy.trim(),clearKey.value?'':key.value.trim()||'keep',cfg.value.enabled?'1':'0',d,String(cfg.value.interval),cfg.value.failover?'1':'0'].join('\n'))
      apply(v.config);monitor(v);note.value='已保存。下一次查询会重新选择线路。'
    }else{
      monitor(await postRoom('catalog\ndiagnose'))
    }
  }catch(e){
    error.value=(e as Error).message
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
        <p>{{saved.proxy?'由指定代理解析并连接':saved.enabled?displayDNS(saved.dns):'系统 DNS'}} · {{saved.interval?'每 '+saved.interval+' 分钟检测':'仅手动检测'}}</p>
      </div>
      <NButton type="primary" :disabled="!ready||busy||dirty" :loading="running" @click="run(false)">{{running?'正在检测':'检测 NAS 网络'}}</NButton>
    </article>
    <p v-if="error" role="alert" class="warn">{{error}} <button v-if="!ready" @click="load(true)">重试</button></p>
    <p v-if="dirty">请先保存设置，再按新配置检测。</p>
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
    <article v-if="ready">
      <h2>工坊连接设置</h2>
      <div class="fields">
        <label>智能网络优化 <NSwitch aria-label="智能网络优化" v-model:value="cfg.enabled" :disabled="!!cfg.proxy||busy"/></label>
        <label>自动故障切换 <NSwitch aria-label="自动故障切换" v-model:value="cfg.failover" :disabled="busy"/></label>
        <label>DNS 解析方式
          <select v-model="dns" :disabled="!!cfg.proxy||!cfg.enabled||busy">
            <option v-for="m in modes" :key="m" :value="m">{{displayDNS(m)}}</option>
            <option value="custom">自定义 DNS</option>
          </select>
        </label>
        <label>定期健康检查
          <select v-model="cfg.interval" :disabled="busy">
            <option :value="0">关闭</option><option v-for="m in [15,30,60,120]" :key="m" :value="m">每 {{m}} 分钟</option>
          </select>
        </label>
        <label v-if="dns==='custom'">DNS 服务器 IP
          <NInput v-model:value="custom" placeholder="IPv4 或 IPv6" :disabled="!!cfg.proxy||!cfg.enabled||busy"/>
        </label>
        <label>代理地址
          <NInput v-model:value="cfg.proxy" placeholder="http://主机:端口 或 socks5h://主机:端口" :disabled="busy"/>
        </label>
        <label>Steam Web API Key · {{saved.hasKey?'已配置':'名称搜索和排行必填'}}
          <NInput type="password" autocomplete="off" :disabled="busy||clearKey" v-model:value="key" :placeholder="saved.hasKey?'留空保留原密钥':'输入 32 位密钥'"/>
        </label>
        <label v-if="saved.hasKey"><input type="checkbox" v-model="clearKey" :disabled="busy"/> 移除已保存的密钥</label>
      </div>
      <p>智能多源会向系统、阿里、腾讯和 Cloudflare 查询 Steam 域名。配置代理后只走代理。密钥保存在应用私有目录，请通过 HTTPS 填写。</p>
      <p>仅优化工坊查询，不改变 SteamCMD 下载、浏览器图片或系统网络。默认检测物品详情 API，保存密钥后也会检测关键词 API。</p>
      <div class="line foot"><RouterLink to="/mods">返回模组管理 <ArrowRight :size="16"/></RouterLink><NButton type="primary" :disabled="busy||!dirty||running" @click="run(true)">保存网络设置</NButton></div>
    </article>
  </div>
</template>
<style scoped>
.network,.services,.fields{display:grid;gap:16px;min-width:0;overflow-wrap:anywhere}
.services{grid-template-columns:repeat(auto-fit,minmax(min(100%,300px),1fr))}
.summary,.line,label,h2,h3,a{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
.summary,.line,label{justify-content:space-between}
.summary{background:color-mix(in srgb,var(--accent) 6%,var(--card))}
.fields{grid-template-columns:repeat(2,minmax(0,1fr));margin:20px 0;gap:16px 36px}
label,select{min-width:0}
select{padding:6px 10px;border-radius:var(--dst-radius-control);border:1px solid var(--line);background:var(--card);color:var(--fg)}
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
@media(max-width:820px){.fields{grid-template-columns:1fr}.network article{padding:16px}}
</style>

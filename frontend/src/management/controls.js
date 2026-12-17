import {fetchCatalog} from './catalog'
import {XUANER_ID,XUANER_CONFLICT} from './library'
import {panelFetch,sessionExpired} from '../gateway'
import {confirmDiscard} from '../interactions'

export function bindControls(root,catalogText,showEditor,refresh,requestConfirm,readRoomPassword,presentPreview,dismissConfirm){
const el=id=>root.getElementById(id),put=(id,v)=>el(id).textContent=v
let editing=null,roomSeq=0,saving=false
let globalRev='',openedRev='',sharedCount=0
let logTimer,logSeq=0
const roomPhases={starting:'开启中',running:'运行中',unconfirmed:'状态待确认',stopping:'关闭中',restarting:'重启中',timeout:'退出超时',failed:'异常退出'}
roomPhases.backoff='等待重启'
const phaseText=p=>roomPhases[p]||(p?'状态未知':'已关闭')
const cpuText=v=>v==null?'—':v.toFixed(1)+'%'
const rssText=v=>v==null?'—':v>=1048576?(v/1048576).toFixed(2)+' GiB':Math.round(v/1024)+' MiB'
const shardName=v=>v==='Master'?'地面':'洞穴'
let monitorSeq=0,monitorTimer
el('closeMonitor').onclick=()=>el('monitor').close()
el('monitor').onclose=()=>{++monitorSeq;clearTimeout(monitorTimer);el('roster').replaceChildren()}
function viewMonitor(r){
 const turn=++monitorSeq
 put('monitorTitle',r.name+' · 玩家与资源')
 put('onlineTitle','在线玩家')
 put('playerStatus','等待游戏返回列表…')
 put('playerNotice','')
 el('shards').replaceChildren()
 el('roster').replaceChildren()
 el('monitor').showModal()
 const row=()=>{const node=document.createElement('div');node.className='entry row';return node}
 let latest,confirming='',pending='',submittedAt=0,checking=false,signature='',reading
 const buttons=new Map()
 const active=()=>turn===monitorSeq&&el('monitor').open
 function reason(id){
   if(!latest?.complete)return '玩家名单尚未同步，请稍后重试。'
   if(!latest.roster.some(p=>p.id===id))return '该玩家已离开，无需踢出。'
   return ''
 }
 function syncButtons(){
   for(const [id,kick] of buttons){
     kick.disabled=!!(!latest?.complete||checking||pending)
     kick.textContent=pending===id?'等待同步':'踢出'
   }
   if(confirming&&reason(confirming)){
     put('playerNotice',reason(confirming))
     confirming=''
     dismissConfirm?.('踢出玩家')
   }
 }
 async function kickPlayer(p){
   if(!active()||confirming||checking||pending||reason(p.id))return
   confirming=p.id
   const confirmed=await requestConfirm('踢出玩家','「'+r.name+'」中的 '+p.name+'（'+p.id+'）将断开连接。','踢出玩家','error')
   if(!active()||confirming!==p.id)return
   confirming=''
   if(!confirmed)return
   checking=true
   syncButtons()
   try{
     // A confirmation can outlive a roster. Re-read the same room revision
     // before submitting, even if the next periodic refresh is not due yet.
     await update()
     if(!active())return
     if(reason(p.id))return put('playerNotice',reason(p.id))
     await runtimeRequest(r,'kick:'+p.id)
     if(!active())return
     pending=p.id
     submittedAt=Date.now()
     put('playerNotice','已提交踢出请求，请等待列表同步。')
   }catch(e){if(active())put('playerNotice',e.message)}
   finally{checking=false;if(active())syncButtons()}
 }
 function update(){
   if(reading)return reading
   clearTimeout(monitorTimer)
   return reading=readRoster().finally(()=>{
     reading=null
     if(active())monitorTimer=setTimeout(update,2200)
   })
 }
 async function readRoster(){
   try{
     const data=await roomsApi(['runtime',r.id,r.rev,'players'].join('\n'),'players')
     if(!active())return
     latest=data
     if(pending&&data.complete&&(reason(pending)||Date.now()-submittedAt>12000)){
       put('playerNotice',reason(pending)?'该玩家已离开。':'该玩家仍在名单中，请核对后再操作。')
       pending=''
     }
     el('shards').replaceChildren(...data.shards.map(x=>{
       const node=row()
       node.textContent=shardName(x.world)+' · CPU '+cpuText(x.cpu)+' · 内存 '+rssText(x.rss)
       if(r.jit){const vm=document.createElement('small');vm.textContent=x.vm||'等待检测';node.append(vm);node.style.display='block'}
       return node
     }))
     put('onlineTitle','在线玩家'+(data.complete?'  '+data.roster.length+' / '+r.players:''))
     put('playerStatus',!data.shards.length?'暂无运行中的分片':!data.complete?'等待同步 · '+data.shards.filter(x=>!x.fresh).map(x=>shardName(x.world)).join('、'):data.roster.length?'已同步':'当前无人在线')
     const next=JSON.stringify(data.roster)
     if(signature===next)return
     signature=next
     buttons.clear()
     el('roster').replaceChildren(...data.roster.map(p=>{
       const node=row(),info=document.createElement('div'),desc=document.createElement('small'),kick=document.createElement('button')
       info.textContent=p.name||p.id
       desc.textContent=[shardName(p.world),p.role||'未知角色',p.id].join(' · ')
       info.append(desc)
       kick.className='sub'
       buttons.set(p.id,kick)
       kick.onclick=()=>kickPlayer(p)
       node.append(info,kick)
       return node
     }))
   }catch(e){
     latest=null
     if(active())put('playerStatus',e.message+' 名单暂不可用，将自动重试。')
   }finally{if(active())syncButtons()}
 }
 update()
}
function runtimeRequest(r,op){return roomsApi(['runtime',r.id,r.rev,op].join('\n'),op==='logs')}
function viewLog(r){
 const turn=++logSeq
 const pre=el('output'),follow=el('follow'),resume=el('resumeLog')
 let latest=[],unread=0,changed=false
 put('logTitle',r.name+' · 实时日志')
 put('logState','正在读取…')
 put('output','')
 follow.checked=true
 resume.hidden=true
 el('live').showModal()
 function draw(){
   resume.hidden=follow.checked
   if(!follow.checked){
     resume.textContent=(changed?'日志已更新 · ':unread?'新增 '+unread+' 行 · ':'')+'回到最新'
     return
   }
   changed=false
   unread=0
   const text=latest.join('\n')||'暂无本次启动日志'
   if(pre.textContent!==text)pre.textContent=text
   pre.scrollTop=pre.scrollHeight
 }
 follow.onchange=draw
 resume.onclick=()=>{follow.checked=true;draw();pre.focus()}
 async function update(){
   try{
     const data=await runtimeRequest(r,'logs')
     if(turn!==logSeq)return
     put('logState',phaseText(data.phase)+' · Master 地面 / Caves 洞穴')
     if(!follow.checked&&!pre.textContent){
       pre.textContent=data.logs.join('\n')||'暂无本次启动日志'
     }else if(!follow.checked){
       // Only the tail is available. Count overlapping windows, otherwise
       // report a change without guessing how many lines rolled out.
       let overlap=Math.min(latest.length,data.logs.length)
       while(overlap&&!latest.slice(-overlap).every((line,i)=>line===data.logs[i]))overlap--
       if(!overlap&&latest.length)changed=true
       unread+=data.logs.length-overlap
     }
     latest=data.logs
     draw()
   }catch(e){if(turn===logSeq)put('logState',e.message)}
   if(turn===logSeq)logTimer=setTimeout(update,2000)
 }
 update()
}
el('closeLive').onclick=()=>el('live').close()
el('live').onclose=()=>{
 ++logSeq;clearTimeout(logTimer);put('output','')
 el('follow').onchange=el('resumeLog').onclick=null
}
let steamData,scanning='',steamFailures=0,steamStamp='',steamRequest
function showUpdates(){
 const d=steamData,g=d?.game,j=engines.jit.data,s=engines.star.data,u=d?.updates||{}
 const checks=[]
 const waiting=scanning||u.busy||j.checking||s.checking
 function show(key,badge,ready,local,remote,at,checking,failed,busy,repair=false){
   checking=!!(checking||scanning==='all'||scanning===key)
   const engine=engines[key]
   const format=n=>n?(engine?'v':'')+n:'—'
   const stale=at&&Date.now()/1000-at>=86400
   const newer=ready&&local&&remote&&(engine?engine.data.updateAvailable:Number(remote)>Number(local))
   let state='unknown',label=ready?'未检查':'未安装'
   if(checking){label='检查中';state='checking'}
   else if(failed){label='检查失败';state='warn'}
   else if(repair){label='需要修复';state='warn'}
   else if(ready&&at&&remote){
     if(!local)label='本地版本未知'
     else if(stale)label='需重新检查'
     else if(newer){label='有更新';state='new'}
     else if(String(remote)===String(local)){label='已是最新';state='ok'}
     else {label='本地版本较新';state='local'}
   }
   if(ready||failed||repair)checks.push(state)
   put(key+'Local',ready?format(local):'未安装')
   put(key+'Remote',at?format(remote):'—')
   const when=at?new Date(at*1000).toLocaleString('zh-CN',{month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'}):''
   const hint=checking?'正在查询上游版本…':failed?(remote&&at?'检查失败 · 显示上次成功结果 '+when:'未能获取版本，请稍后重试'):at?(stale?'结果已超过 24 小时 · ':'上次检查 ')+when:'尚未联网检查'
   put(key+'Stamp',hint)
   const check=el(key+'Refresh')
   const install=el(key==='steam'?'install':key+'Install')
   const manual=el(key+'Manual')
   check.disabled=!!(scanning||checking||busy||(engine?engine.pending:posting||steamFailures))
   check.setAttribute('aria-busy',String(checking))
   check.textContent=checking?'检查中…':failed?'重新检查':'检查更新'
   manual.hidden=!ready||(engine&&state==='new')
   manual.disabled=install.disabled||checking
   install.hidden=!!(checking||busy||(ready&&state!=='new'))
   install.className=''
   if(ready)install.textContent='立即更新'
   if(!engine&&steamFailures){
     put(badge,'状态过期')
     el(badge).setAttribute('data-state','warn')
   }else if(!busy||checking){
     put(badge,label)
     el(badge).setAttribute('data-state',state)
   }else el(badge).setAttribute('data-state','busy')
 }
 if(g){
   const at=u.gameAt??u.checkedAt
   show('game','gameBadge',gameReady,g.build,u.game,at,u.gameBusy??u.busy,u.gameFailedAt||at&&!u.game,g.task.startsWith('running'),gameReady&&!g.ready)
   put('gameVersion',g.version?'游戏版本 '+g.version+' · 按 Build ID 对比':'')
 }
 if(d){
   const at=u.steamAt??u.checkedAt
   show('steam','badge',d.installed,d.version,u.steam,at,u.steamBusy??u.busy,u.steamFailedAt||at&&!u.steam,d.status.startsWith('running'))
 }
 for(const [key,{data:e,pending:postingEngine}] of Object.entries(engines)){
   if(e.version)show(key,key+'Badge',e.installed,e.installed,e.version,e.checkedAt,e.checking,e.checkFailed,e.busy||postingEngine)
 }
 const count=checks.filter(v=>v==='new').length
 const pending=checks.filter(v=>v==='unknown').length
 const issues=checks.filter(v=>v==='warn').length
 const summary=[count&&count+' 项可更新',pending&&pending+' 项待检查',issues&&issues+' 项需处理'].filter(Boolean)
 put('updateSummary',waiting?'正在检查更新…':!d||!j.version?'正在读取组件信息':summary.join(' · ')||(checks.length?(checks.includes('local')?'未发现可用更新':'已安装组件均为最新'):'尚未安装组件'))
 put('scanHint',waiting?'正在查询公开版本，不影响运行中的房间。':count?'建议先保存并停止房间，再更新对应组件。':!checks.length?'先安装 SteamCMD，再安装专服。LuaJIT 为可选组件。':'同时检查专服、SteamCMD、JIT2 和 StarveJIT，检查不会启动安装任务。')
 if(steamFailures)put('updateSummary','无法读取组件状态')
 el('scanAll').disabled=!!(steamFailures||waiting||j.busy||s.busy||engines.jit.pending||engines.star.pending||posting||!j.version)
 put('scanText',waiting?'检查中…':'检查全部更新')
}
async function scan(key){
 if(scanning||el(key==='all'?'scanAll':key+'Refresh').disabled)return
 scanning=key
 showUpdates()
 try{
   await Promise.all([
     !engines[key]&&loadSteam('scan',key),
     ...Object.entries(engines).filter(([id,e])=>(key==='all'||key===id)&&e.data.version).map(([,e])=>e.action('refresh'))
   ])
 }finally{scanning='';showUpdates()}
}
el('scanAll').onclick=()=>scan('all')
for(const key of ['game','steam','jit','star'])el(key+'Refresh').onclick=()=>scan(key)
el('gameManual').onclick=()=>loadSteam('game/update')
el('steamManual').onclick=()=>loadSteam('update')
function bindEngine(key,title){
 const star=key==='star'
 el(key+'Manual').onclick=()=>engineAction('reinstall')
 let data={},pending=false,upload=null
 function drawEngine(engine){
  data=engine
  const locked=engine.busy||pending
  put(key+'Badge',locked?'处理中':engine.installed?'已安装 v'+engine.installed:'未安装')
  put(key+'Install',engine.installed?(engine.version===engine.installed?'重新安装':'更新引擎'):'在线安装')
  el(key+'Auto').checked=!!engine.autoUpdate
  el(key+'Auto').disabled=locked||!engine.installed
  el(key+'Progress').max=engine.size||1
  put(key+'Version',(engine.updateAvailable?'有新版本':'安装目标')+' v'+engine.version+' · '+(engine.checkedAt?'上次检查 '+new Date(engine.checkedAt*1000).toLocaleString():'内置版本信息，尚未联网检查'))
  el(key+'Link').href=star?'https://github.com/f1sherb0y/StarveJIT/releases/download/v'+engine.version+'/StarveJIT-v'+engine.version+'-linux-x64-dst-server.tar.gz':'https://github.com/fesily/DontStarveLuaJIT2/releases/download/v'+engine.version+'/linux_Mod.zip'
  for(const id of [key+'Refresh',key+'Install',key+'Import',key+'Check',key+'Remove'])el(id).disabled=locked
  el(key+'Check').hidden=el(key+'Remove').hidden=!engine.installed
  const cancel=el(key+'Cancel'),control=engine.control
  cancel.hidden=!upload&&(engine.checking||!engine.busy||!control?.id)
  cancel.disabled=!upload&&(pending||!control?.canCancel)
  cancel.textContent=upload?'取消上传':control?.cancelling?'正在取消…':control?.canCancel?'取消任务':'正在收尾…'
  cancel.onclick=upload?()=>upload?.abort():()=>{if(!cancel.disabled&&control?.canCancel)return engineAction('cancel\n'+control.id)}
  el(key+'Progress').hidden=!engine.busy||!engine.bytes
  el(key+'Progress').value=engine.bytes||0
  showUpdates()
  el(key+'Msg').className=engine.checkFailed?'warn':''
  if(engine.checking)put(key+'Msg','')
  else if(!pending)put(key+'Msg',(['已检查正式版','发现新版本，安装前请停止全部房间'].includes(engine.message)?'':engine.message||'')+(engine.changed?' 专服构建已变化，将在启动时重新检查依赖。':'')+(engine.bytes?' · '+(engine.bytes/1048576).toFixed(1)+' MiB':''))
 }
 async function engineAction(op,file){
  if(pending)return
  if(op==='remove'&&!await requestConfirm('卸载 '+title,'所有房间将无法再加载此引擎。房间配置和存档会保留，自动更新将关闭。','卸载引擎','error'))return
  const reinstall=op==='reinstall'
  if(reinstall)op='install'
  if(op==='install'||op==='import'){
    const {version,sha256}=data
    if(!version||!/^[0-9a-f]{64}$/.test(sha256))return put(key+'Msg','缺少引擎校验信息，请刷新页面。')
    const action=reinstall?'重新安装':op==='import'?'导入并安装':el(key+'Install').textContent
    if(!await requestConfirm(action+' '+title,'将安装 '+title+' v'+version+'，所有房间共用此版本。该组件会在专服进程中运行，请确认你信任此来源。',action))return
    if(version!==data.version||sha256!==data.sha256)return put(key+'Msg','引擎版本或校验信息已变化，请重新确认安装。')
    op+='\n'+version+'\n'+sha256
  }
  pending=true
  ++roomSeq
  if(file)upload=new AbortController()
  drawEngine(data)
  if(op!=='refresh')put(key+'Msg',file?'正在上传离线包…':'正在提交…')
  let result
  try{
    if(file){
      if(file.size!==data.size)throw Error('包大小不符，请下载上方链接对应版本')
      const res=await panelFetch('/app/dstpanel/api/steam/import',{method:'POST',redirect:'manual',credentials:'same-origin',headers:{'X-DST-Action':'steamcmd','X-DST-Slot':star?'starvejit.tar.gz':'linux_Mod.zip'},body:file,signal:upload.signal})
      upload.signal.throwIfAborted()
      if(!res.ok)throw Error('上传失败，请检查房间状态和网关上传限制')
      upload=null
      drawEngine(data)
    }
    result=await roomsApi('engine\n'+(star?'starvejit\n':'')+op)
  }catch(e){put(key+'Msg',e.name==='AbortError'?'已取消上传':e.message)}
  finally{
    pending=false;upload=null
    if(result)drawRooms(result)
    else{const msg=el(key+'Msg').textContent;drawEngine(data);put(key+'Msg',msg)}
  }
 }
 el(key+'Auto').onchange=async()=>{
  const enabled=el(key+'Auto').checked
  el(key+'Auto').checked=!!data.autoUpdate
  if(enabled&&!await requestConfirm('开启 '+title+' 自动更新','每天检查一次 '+title+' 正式版。所有房间停服且没有维护任务时，将自动下载并安装第三方原生组件。请确认你信任该项目。','开启自动更新'))return
  return engineAction(enabled?'auto-on':'auto-off')
 }
 for(const op of ['Install','Check','Remove'])el(key+op).onclick=()=>engineAction(op.toLowerCase())
 el(key+'Import').onclick=()=>el(key+'File').click()
 el(key+'File').onchange=e=>{const f=e.target.files[0];e.target.value='';if(f)engineAction('import',f)}
 return {draw:drawEngine,action:engineAction,get data(){return data},get pending(){return pending}}
}
const engines={jit:bindEngine('jit','DontStarveLuaJIT2'),star:bindEngine('star','StarveJIT')}
let removing=null,nextPort
function askDelete(r){
 if(saving||r.phase&&r.phase!=='failed')return
 removing=r
 put('deleteSummary','房间 '+r.id+'「'+r.name+'」 · UDP '+r.port+' / '+(r.port+1))
 put('deleteError','')
 el('deleteName').value=''
 el('deleteConfirm').disabled=true
 el('deleteRoom').showModal()
}
el('deleteName').oninput=()=>{el('deleteConfirm').disabled=el('deleteName').value!==removing?.name}
el('deleteCancel').onclick=()=>el('deleteRoom').close()
el('deleteRoom').oncancel=e=>{if(saving)e.preventDefault()}
el('deleteRoom').onclose=()=>{removing=null;el('deleteName').value=''}
el('deleteForm').onsubmit=async e=>{
 e.preventDefault()
 const r=removing,name=el('deleteName').value
 if(saving||!r||name!==r.name)return
 saving=true
 ++roomSeq
 for(const k of ['deleteConfirm','deleteCancel','deleteName'])el(k).disabled=true
 put('deleteError','正在删除…')
 try{
   drawRooms(await roomsApi(['delete',r.id,r.rev,name].join('\n')))
   el('deleteRoom').close()
 }catch(e){put('deleteError',e.message)}
 finally{
   saving=false
   for(const k of ['deleteCancel','deleteName'])el(k).disabled=false
   el('deleteName').oninput()
   loadRooms()
 }
}
function drawRooms(data){sync(data);refresh()}
let modLibrary=[],modSelection=new Set()
function refreshChoices(saved){
 for(const [id,value,label,installed] of [['optionJit','jit','JIT2',engines.jit.data.installed],['optionStar','starvejit','StarveJIT',engines.star.data.installed]]){
   el(id).disabled=!installed&&saved!==value
   put(id,label+(installed?'':' · 未安装'))
 }
}
function sync({rooms:list,globalRev:rev,engine,starEngine,nextPort:port,workshop}){
 if(workshop&&JSON.stringify(modLibrary)!==JSON.stringify(workshop.items)){
   modLibrary=workshop.items
   if(!el('editor').hidden&&!el('modPanel').hidden)drawMods()
 }
 nextPort=port
 const previous=[engines.jit.data.installed,engines.star.data.installed]
 if(engine)engines.jit.draw(engine)
 if(starEngine)engines.star.draw(starEngine)
 const selector=el('runtimeEngine')
 if(selector.onchange&&(previous[0]!==engines.jit.data.installed||previous[1]!==engines.star.data.installed)){
   refreshChoices(selector.value)
   selector.onchange()
 }
 globalRev=rev||''
 sharedCount=list.filter(r=>r.shared).length
}
async function roomsApi(body,logs=false){
 const opts={credentials:'same-origin',redirect:'manual',cache:'no-store'}
 if(logs===true||logs==='players')opts.signal=AbortSignal.timeout(12000)
 if(body!==undefined)Object.assign(opts,{method:'POST',headers:{'X-DST-Action':'rooms','Content-Type':'text/plain;charset=UTF-8'},body})
 const resp=await panelFetch('/app/dstpanel/api/rooms',opts)
 if(!resp.headers.get('content-type')?.includes('application/json'))throw Error('请重新登录飞牛管理员账号')
 const d=await resp.json()
 if(!resp.ok||d.error||(logs==='commit'?d.saved!==true:!Array.isArray(logs==='schema'?d.fields:logs==='players'?d.roster:logs?d.logs:d.rooms)))throw Error(d.error||'房间服务暂不可用')
 return d
}
async function loadRooms(){
 if(saving||document.hidden)return
 const n=++roomSeq
 try{const list=await roomsApi();if(n===roomSeq)drawRooms(list)}
 catch(e){if(n===roomSeq)put('note',e.message)}
}
function showGuide(container,open){
 el(container).append(el('tokenGuide'))
 el('tokenGuide').open=open
 el('tokenSteps').scrollTop=0
}
function manageToken(){
 openedRev=globalRev
 showGuide('globalHelp',!globalRev)
 put('globalState',globalRev?'已配置 · 未验证':'未配置')
 put('globalUsage',sharedCount?'替换后，'+sharedCount+' 个房间将同步使用新令牌。如需清除，请先将这些房间改为独立令牌或稍后填写。':'目前没有房间引用全局令牌。')
 el('clearGlobal').hidden=!globalRev||sharedCount>0
 put('globalError','')
 put('saveGlobal',globalRev?'替换令牌':'保存令牌')
 el('globalDialog').showModal()
}
el('globalDialog').onclose=()=>el('globalForm').reset()
async function closeGlobal(){
 if(saving)return
 if(el('globalValue').value&&!await confirmDiscard(requestConfirm,'全局令牌'))return
 el('globalDialog').close()
}
el('globalDialog').oncancel=e=>{e.preventDefault();void closeGlobal()}
el('cancelGlobal').onclick=closeGlobal
el('clearGlobal').onclick=()=>saveDefault(true)
el('globalForm').onsubmit=e=>{e.preventDefault();return saveDefault(false)}
async function saveDefault(clear){
 if(saving)return
 const value=clear?'':el('globalValue').value.trim()
 if(!clear&&!value)return put('globalError','请粘贴完整令牌')
 if(clear&&!await requestConfirm('清除全局令牌','清除后需要重新填写令牌才能供房间使用。','清除令牌','error'))return
 if(!clear&&sharedCount&&!await requestConfirm('替换全局令牌','将同步更新 '+sharedCount+' 个房间的联网凭据。','替换令牌'))return
 saving=true
 ++roomSeq
 const ids=['globalFields','clearGlobal','saveGlobal','cancelGlobal']
 for(const id of ids)el(id).disabled=true
 try{
   drawRooms(await roomsApi(['global',openedRev,clear?'clear':'set',value].join('\n')))
   el('globalDialog').close()
 }catch(err){put('globalError',err.message)}
 finally{saving=false;for(const id of ids)el(id).disabled=false}
}
const catalog=catalogText.trim().split(/\r?\n/).map(line=>{
 const [kind,group,mask,key,label,base,...choices]=line.split('\t')
 return {kind,group,mask,key,label,base,choices:new Map(choices.map(item=>item.split(':')))}
})
let tab,kind,world
const applicable=(o,w)=>o.mask.includes(w)||(w==='M'&&o.mask==='S')
const locked=(w,o)=>o.kind==='gen'&&editing?.['lock'+w]
const worldTitle=w=>w==='M'?'地面':'洞穴'
const decodeWorld=s=>Object.fromEntries(s?s.split(',').map(x=>x.split('=')):[])
// PC 765779: the descriptions and choice order come from map/customize.lua.
// These are the mode-specific defaults applied to a dedicated server by
// ApplyPlaystyleOverridesForGameMode. All other values use the catalog base.
const modeDefaults={
 endless:{basicresource_regrowth:'always',ghostsanitydrain:'none',portalresurection:'always',resettime:'none'},
 wilderness:{spawnmode:'scatter',basicresource_regrowth:'always',ghostenabled:'none',ghostsanitydrain:'none',resettime:'none'}
}
const official=(w,o,mode=el('roomMode').value)=>w==='M'&&modeDefaults[mode]?.[o.key]||o.base
const modified=(w,o)=>Object.hasOwn(world[w],o.key)&&world[w][o.key]!==official(w,o)
const encodeWorld=map=>Object.entries(map).map(pair=>pair.join('=')).join(',')
function changes(w){
 return Object.fromEntries(catalog.filter(o=>applicable(o,w)&&modified(w,o)).map(o=>[o.key,world[w][o.key]]))
}
let draftId=0
function publishPreview(){
 if(tab!=='Review')return
 const m=changes('M'),c=changes('C')
 presentPreview?.({draftId,worldM:encodeWorld(m),worldC:encodeWorld(c),
   count:Object.keys(m).length+Object.keys(c).length,locked:!!(editing?.lockM||editing?.lockC)})
}
function valuesToSave(w){
 const next=changes(w)
 if(!editing)return next
 // Locked generation data must round-trip exactly, including explicit defaults.
 for(const o of catalog)if(locked(w,o)&&Object.hasOwn(world[w],o.key))next[o.key]=world[w][o.key]
 const old=decodeWorld(editing['world'+w])
 for(const o of catalog){
   if(!applicable(o,w)||o.kind!=='rule')continue
   // A running save may still contain the previous explicit override.
   // Send an explicit reset for previously edited rules, but keep these
   // transport-only values out of the portable preset and preview.
   const live=editing['lock'+w]||(o.mask==='S'&&editing.lockC)
   if(live&&!Object.hasOwn(next,o.key)&&Object.hasOwn(old,o.key))next[o.key]=official(w,o)
 }
 return next
}
function worldPrefix(){
 const m=encodeWorld(valuesToSave('M')),c=encodeWorld(valuesToSave('C'))
 return m||c||editing?.worldM||editing?.worldC?'world\n'+m+'\n'+c+'\n':''
}
function applyPreset(preset,expected){
 if(saving||draftId!==expected||tab!=='Review'||el('editor').hidden)throw Error('房间草稿已变化，请重新选择预设')
 importWorld({version:1,Master:decodeWorld(preset.worldM),Caves:decodeWorld(preset.worldC)},true)
}
let modOptions={},mergeNotice=''
const legacyModNotes=new Map()
function initMods(r){
 // Do not mutate the live room. Merge only into this editor's draft.
 const master=new Set(r?.modsM),caves=new Set(r?.modsC)
 modSelection=new Set([...master,...caves])
 legacyModNotes.clear()
 modOptions={}
 let differing=0,conflicts=0
 for(const id of modSelection){
   const opts=r?.modOptions
   const m=(master.has(id)&&(opts?.shared??opts?.M)?.[id])||{}
   const c=(caves.has(id)&&(opts?.shared??opts?.C)?.[id])||{}
   const keys=new Set([...Object.keys(m),...Object.keys(c)])
   if(keys.size)modOptions[id]={...c,...m}
   if(master.has(id)&&caves.has(id)){
     let changed=false
     for(const key of keys){
       if(m[key]===c[key])continue
       changed=true
       if(Object.hasOwn(m,key)&&Object.hasOwn(c,key))conflicts++
     }
     if(changed){
       differing++
       legacyModNotes.set(id,'原配置中两个世界的参数不同')
     }
   }else legacyModNotes.set(id,master.has(id)?'原配置仅在地面启用':'原配置仅在洞穴启用')
 }
 const differences=[]
 if(modSelection.size>caves.size)differences.push('仅地面启用 '+(modSelection.size-caves.size)+' 个')
 if(modSelection.size>master.size)differences.push('仅洞穴启用 '+(modSelection.size-master.size)+' 个')
 if(differing)differences.push(differing+' 个模组参数不同')
 mergeNotice=differences.length?'原配置中'+differences.join('，')+'。已将两边的模组和参数合并到草稿。'+(conflicts?conflicts+' 项冲突参数采用地面值。':''):''
 el('modMerge').hidden=!mergeNotice
 put('modMerge',mergeNotice+'请核对后保存。')
}
function modFields(container,id,fields){
 container.replaceChildren()
 if(!modSelection.has(id)||!fields.length)return
 const head=document.createElement('div'),reset=document.createElement('button')
 reset.type='button';reset.className='sub';reset.textContent='恢复默认'
 reset.disabled=!Object.keys(modOptions[id]||{}).length
 reset.onclick=async()=>{
   const draft=draftId
   if(!await requestConfirm('恢复模组默认参数',modLabel(id)+' 的自定义参数将从草稿中移除，保存房间后生效。','恢复默认'))return
   if(draft!==draftId||!draftOpen||saving||!modSelection.has(id))return
   delete modOptions[id]
   modFields(container,id,fields)
 }
 head.className='row'
 head.append('模组参数',reset)
 container.append(head)
 const grid=document.createElement('div')
 grid.className='optionGrid'
 for(const f of fields){
   const label=document.createElement('label'),select=document.createElement('select')
   const values=modOptions[id]||{}
   const current=Object.hasOwn(values,f.key)?values[f.key]:undefined
   const initial=f.options.find(o=>o.value===f.default)
   label.append(f.label||f.key)
   label.title=f.hint||f.key
   select.add(new Option('默认'+(initial?' · '+(initial.label||String(initial.value)):''),''))
   f.options.forEach((o,i)=>select.add(new Option(o.label||String(o.value),String(i))))
   const index=f.options.findIndex(o=>o.value===current)
   if(index>=0)select.value=String(index)
   else if(current!==undefined)select.add(new Option('原值 · '+current,'old',true,true))
   select.onchange=()=>{
     const opts=modOptions[id]??={}
     if(!select.value)delete opts[f.key]
     else opts[f.key]=select.value==='old'?current:f.options[Number(select.value)].value
     reset.disabled=!Object.keys(opts).length
   }
   label.append(select);grid.append(label)
 }
 container.append(grid)
}
function missingMods(){
 const byId=new Map(modLibrary.map(m=>[m.id,m]))
 const missing=[],all=new Set(modSelection)
 for(const id of all)for(const dep of byId.get(id)?.requires||[])all.add(dep)
 for(const id of all)if(!modSelection.has(id)){
   const item=byId.get(id)
   missing.push({id,ready:item?.ready&&!item.client,label:(item?.name||id)+(item?.ready?'':'（请到模组库检查前置）')})
 }
 return missing
}
function showMissingMods(){
 if(!modSelection.has(XUANER_ID)&&el('formError').textContent===XUANER_CONFLICT)put('formError','')
 const missing=missingMods()
 put('modCount','已启用 '+modSelection.size+' 个模组')
 el('modRequirements').hidden=!missing.length
 put('missingMods',missing.length?'缺少前置 · '+missing.map(m=>m.label).join('、'):'')
 el('includeMods').hidden=!missing.some(m=>m.ready)
}
el('includeMods').onclick=()=>{
 for(const m of missingMods())if(m.ready)modSelection.add(m.id)
 drawMods()
}
function modsPrefix(){
 if(el('runtimeEngine').value==='jit'&&modSelection.has(XUANER_ID)){
   if(tab!=='Room')showTab('Room')
   el('jitConflict').scrollIntoView?.({block:'nearest'})
   throw Error(XUANER_CONFLICT)
 }
 const missing=missingMods()
 if(missing.length||modSelection.size>128){
   if(tab!=='Mods')showTab('Mods')
   el('tabMods').scrollIntoView?.({inline:'nearest',block:'nearest'})
   el('modPanel').scrollTop=0
   throw Error(missing.length?'请在模组设置中补齐前置 · '+missing[0].label:'每个房间最多选择 128 个模组，请在模组设置中减少勾选。')
 }
 if(!modSelection.size&&!editing?.modsM?.length&&!editing?.modsC?.length)return ''
 const ids=[...modSelection]
 const shared=Object.fromEntries(ids.filter(id=>Object.keys(modOptions[id]||{}).length).map(id=>[id,modOptions[id]]))
 const list=ids.join(',')
 return 'modopts\n'+JSON.stringify({shared})+'\nmodset\n'+list+'\n'+list+'\n'
}
function modLabel(id){
 const name=modInfo.get(id)?.name?.trim()||modLibrary.find(m=>m.id===id)?.name?.trim()
 return name&&name!==id?name+'（'+id+'）':'工坊 ID '+id
}
async function confirmModChanges(){
 const cleared=Object.keys(modOptions).filter(id=>!modSelection.has(id)&&Object.keys(modOptions[id]).length)
 const merge=mergeNotice?mergeNotice+'保存后两个世界将使用当前勾选和参数，原有的分开设置将被替换。':''
 if(cleared.length){
   const warning='停用后，以下 '+cleared.length+' 个模组的自定义参数将被清除。取消并重新启用可保留参数。\n'+cleared.map(modLabel).join('\n')
   return requestConfirm('停用模组并清除参数',[warning,merge].filter(Boolean).join('\n\n'),'清除并保存','error')
 }
 return !merge||requestConfirm('合并地面和洞穴模组',merge,'合并并保存')
}
// Keep option controls mounted while Workshop names and thumbnails arrive.
const modCards=new Map(),modInfo=new Map()
let modQuery=0,modSignature=''
function resetModQuery(){
 ++modQuery
 modSignature=''
 modCards.clear()
}
function updateIdentity(id){
 const card=modCards.get(id)
 if(!card)return
 const data=modInfo.get(id)
 const name=data?.name?.trim()||card.local?.trim()
 card.title.textContent=name&&name!==id?name:'未命名模组'
 card.fallback.textContent=name&&name!==id?Array.from(name)[0]:'模'
 if(!data?.image||data.image===card.url)return
 card.url=data.image
 const img=document.createElement('img')
 img.alt='';img.loading='lazy';img.decoding='async';img.referrerPolicy='no-referrer'
 img.onerror=()=>img.remove()
 img.src=data.image
 card.cover.replaceChildren(card.fallback,img)
}
function editorVisibility(visible){
 el('editor').hidden=!visible
 if(!visible){++modQuery;modSignature=''}
 else if(!el('modPanel').hidden)void loadModCards([...modCards.keys()])
}
async function loadModCards(ids){
 if(el('editor').hidden)return
 const signature=JSON.stringify([ids,modLibrary.map(m=>m.manifest)])
 if(modSignature===signature)return
 modSignature=signature
 const seq=++modQuery,missing=[]
 const active=()=>seq===modQuery&&!el('modPanel').hidden&&!el('editor').hidden
 function accept(item){
   if(!modCards.has(item.id))return
   modInfo.set(item.id,item)
   updateIdentity(item.id)
 }
 for(let i=0;active()&&i<ids.length;i+=40){
   try{
     const local=await fetchCatalog(['local',ids.slice(i,i+40).join(',')],active,accept)
     missing.push(...(local.missing||[]))
   }catch{/* Local mod names and controls remain usable. */}
 }
 while(active()&&missing.length){
   try{await fetchCatalog(['library',missing.splice(0,40).join(',')],active,accept)}
   catch{/* Keep the last available summary when Steam is unavailable. */}
 }
}
function drawMods(){
 showMissingMods()
 modCards.clear()
 const rows=el('modRows')
 const items=new Map(modLibrary.filter(m=>!m.client||modSelection.has(m.id)).map(m=>[m.id,m]))
 for(const id of modSelection)if(!items.has(id))items.set(id,{id,ready:false})
 rows.replaceChildren()
 if(!items.size)rows.textContent='还没有模组。请先前往模组库添加，返回运行概览后可继续编辑。'
 for(const {id,name,ready,client,requiresError} of items.values()){
   const row=document.createElement('div'),identity=document.createElement('div')
   const cover=document.createElement('div'),fallback=document.createElement('b')
   const copy=document.createElement('div'),title=document.createElement('strong'),meta=document.createElement('small')
   identity.className='roomModIdentity';cover.className='roomModCover'
   cover.setAttribute('aria-hidden','true')
   meta.textContent='工坊 ID · '+id
   cover.append(fallback);copy.append(title,meta)
   const warnings=[]
   if(legacyModNotes.has(id))warnings.push(legacyModNotes.get(id))
   if(client)warnings.push('仅客户端，请取消勾选')
   else if(requiresError)warnings.push(requiresError)
   else if(!ready)warnings.push('文件缺失，请取消勾选')
   if(id===XUANER_ID&&el('runtimeEngine').value==='jit')warnings.push('不能与 JIT2 同时启用')
   if(warnings.length){
     const notice=document.createElement('small')
     notice.className='roomModWarning';notice.textContent=warnings.join(' · ');copy.append(notice)
   }
   identity.append(cover,copy);row.append(identity)
   modCards.set(id,{title,cover,fallback,local:name})
   updateIdentity(id)
   const settings=document.createElement('div'),button=document.createElement('button')
   settings.className='modFields';settings.hidden=true
   button.type='button';button.className='sub';button.textContent='配置'
   const updateButton=()=>{button.disabled=!ready||client||!modSelection.has(id)}
   updateButton()
   button.onclick=async()=>{
     if(!settings.hidden){settings.hidden=true;button.textContent='配置';return}
     button.textContent='收起';settings.hidden=false;settings.textContent='正在读取配置…'
     try{
       const {fields,skipped}=await roomsApi('schema\n'+id,'schema')
       if(!row.isConnected||settings.hidden)return
       modFields(settings,id,fields)
       if(!fields.length)settings.append('该模组没有可显示的参数。')
       if(skipped)settings.append('部分复杂参数未显示，沿用默认值。')
     }catch(err){settings.textContent=err.message}
   }
   row.append(button)

   const label=document.createElement('label'),box=document.createElement('input')
   label.className='toggle roomModEnable'
   box.type='checkbox'
   box.checked=modSelection.has(id)
   box.disabled=(!ready||!!client)&&!box.checked
   box.setAttribute('aria-label','启用模组 '+id)
   box.onchange=()=>{
     if(box.checked)modSelection.add(id)
     else modSelection.delete(id)
     if(!ready||client)box.disabled=true
     showMissingMods();updateButton();settings.hidden=true;button.textContent='配置'
   }
   label.append(box,'启用')
   row.append(label)
   row.append(settings);rows.append(row)
 }
 for(const id of modInfo.keys())if(!items.has(id))modInfo.delete(id)
 void loadModCards([...items.keys()])
}
function normalizeDefaults(){
 for(const w of ['M','C'])for(const o of catalog){
   if(applicable(o,w)&&!locked(w,o)&&world[w][o.key]===official(w,o))delete world[w][o.key]
 }
}
// A mode switch changes the effective defaults only. Retain explicit draft
// values so a round trip through another mode cannot discard custom rules.
el('roomMode').onchange=()=>{
 if(tab==='Review'||tab==='M'||tab==='C')renderWorld()
}
function initWorld(r){
 ++draftId
 initMods(r)
 world={M:decodeWorld(r?.worldM),C:decodeWorld(r?.worldC)}
 normalizeDefaults()
 el('tabC').disabled=!el('caves').checked
 showTab('Room')
}
function addChoice(select,value,label){
 const node=document.createElement('option')
 node.value=value
 node.textContent=label
 select.append(node)
}
function showTab(next,category='rule'){
 tab=next
 kind=category
 for(const t of ['Room','M','C','Mods','Review'])el('tab'+t).className=tab===t?'current':''
 el('roomFields').hidden=tab!=='Room'
 el('modPanel').hidden=tab!=='Mods'
 el('worldPanel').hidden=tab==='Room'||tab==='Mods'
 el('editor').scrollTop=0
 put('worldFeedback','')
 el('worldPresetBar').hidden=tab!=='Review'
 if(tab!=='Review')presentPreview?.(null)
 if(tab==='Mods')return drawMods()
 resetModQuery()
 if(tab==='Room')return
 const review=tab==='Review'
 put('presetTitle',review?'配置预览':worldTitle(tab)+(kind==='gen'?' · 地图生成':' · 世界设置'))
 el('gotoReview').hidden=el('worldFilters').hidden=el('worldReset').hidden=review
 el('rules').className=kind==='rule'?'':'sub'
 el('generation').className=kind==='gen'?'':'sub'
 el('worldSearch').value=''
 const groups=el('worldGroup')
 groups.replaceChildren()
 addChoice(groups,'','全部分类')
 for(const group of new Set(catalog.filter(o=>o.kind===kind&&applicable(o,tab)).map(o=>o.group)))addChoice(groups,group,group)
 groups.value=''
 put('worldHint',review?'仅显示与当前模式官方默认值不同的选项。预设保存两个世界的改动，不含模组、密码或令牌。'+(el('caves').checked?'':'洞穴已停用，保留设置。'):
 kind==='gen'?(editing?.['lock'+tab]?'已有存档，地图生成选项已锁定。请新建房间生成新地图。':'仅首次生成地图时生效。保存配置不会重建地图。'):
 '保存后下次启动时加载。'+(tab==='M'?'标有“同步”的规则也应用到洞穴。':'共享生存规则请在地面世界设置。'))
 renderWorld()
}
function renderWorld(){
 const review=tab==='Review',grid=el('worldGrid'),q=el('worldSearch').value.trim().toLowerCase()
 grid.replaceChildren()
 const jumps=el('worldJumps')
 jumps.replaceChildren()
 grid.scrollTop=0
 for(const w of review?['M','C']:[tab]){
   const options=catalog.filter(o=>applicable(o,w)&&(review?modified(w,o):o.kind===kind))
   const group=el('worldGroup').value
   const visible=options.filter(o=>review||(!group||o.group===group)&&(o.key.includes(q)||o.label.toLowerCase().includes(q)))
   let previous=''
   put('worldCount',visible.length+' / '+options.length+' 项')
   for(const o of visible){
     const section=review?worldTitle(w)+' · '+(o.kind==='gen'?'地图生成':'世界设置')+' · '+o.group:o.group
     if(section!==previous){
       const heading=document.createElement('h3')
       heading.className='worldGroupTitle'
       heading.textContent=section
       grid.append(heading)
       const jump=document.createElement('button')
       jump.type='button'
       jump.textContent=section
       jump.onclick=()=>heading.scrollIntoView({block:'start',inline:'nearest'})
       jumps.append(jump)
       previous=section
     }
     const label=document.createElement('div')
     const title=document.createElement('strong')
     const img=document.createElement('img')
     img.alt=''
     img.loading='lazy'
     img.src='/app/dstpanel/world-icons/'+o.key+'.png?v=17'
     img.onerror=()=>{img.hidden=true}
     label.title=o.key
     title.textContent=o.label+(o.mask==='S'?' · 同步':'')
     const step=document.createElement('div')
     step.className='worldStep'
     const select=document.createElement('select')
     select.ariaLabel=title.textContent
     const values=[...o.choices.keys()],base=official(w,o)
     for(const [v,name] of o.choices)addChoice(select,v,name)
     select.value=world[w][o.key]??base
     select.disabled=!!locked(w,o)
     function arrow(dir){
       const b=document.createElement('button')
       b.type='button'
       b.textContent=dir<0?'‹':'›'
       b.ariaLabel=title.textContent+(dir<0?' 上一个值':' 下一个值')
       b.onclick=()=>{
         if(select.disabled||b.disabled)return
         const next=values[values.indexOf(select.value)+dir]
         if(next!==undefined){select.value=next;select.onchange()}
       }
       return b
     }
     const prev=arrow(-1),next=arrow(1)
     const refresh=()=>{
       const changed=select.value!==base
       label.className='worldCard'+(changed?' changed':'')
       select.title=o.choices.get(select.value)+(select.disabled?' · 已有存档，生成设置已锁定':changed?' · 默认值为'+o.choices.get(base):' · 官方默认值')
       prev.disabled=select.disabled||select.value===values[0]
       next.disabled=select.disabled||select.value===values.at(-1)
     }
     refresh()
     select.onchange=()=>{
       if(select.disabled||!o.choices.has(select.value))return
       if(select.value===base)delete world[w][o.key]
       else world[w][o.key]=select.value
       refresh()
       if(review&&select.value===base)renderWorld()
       else if(review)publishPreview()
     }
     label.append(img)
     label.append(title)
     step.append(prev)
     step.append(select)
     step.append(next)
     label.append(step)
     grid.append(label)
   }
 }
 if(!grid.children.length){
   const msg=document.createElement('p')
   msg.className='wide'
   msg.textContent=review?'当前使用官方默认设置，修改选项后可保存为预设。':'没有匹配的选项'
   grid.append(msg)
 }
 el('worldReset').disabled=!!editing?.['lock'+tab]&&kind==='gen'
 put('worldReset','恢复'+(kind==='gen'?'地图生成':'世界设置')+'默认值')
 if(review)publishPreview()
}
for(const t of ['Room','M','C','Mods','Review'])el('tab'+t).onclick=()=>showTab(t)
el('caves').onchange=()=>{el('tabC').disabled=!el('caves').checked}
const requiredFields=['roomName','roomToken']
function clearInvalid(id){
 el(id).removeAttribute('aria-invalid')
 put(id+'Error','')
}
for(const id of requiredFields)el(id).oninput=()=>clearInvalid(id)
function validateRoom(){
 // Native validation cannot focus a field in another tab. Check constraints
 // before submission, reveal the first invalid field, then move focus to it.
 let first
 for(const id of requiredFields){
   clearInvalid(id)
   const input=el(id)
   if(input.disabled||input.value.trim()||id==='roomToken'&&!input.required)continue
   input.setAttribute('aria-invalid','true')
   put(id+'Error',id==='roomName'?'请填写房间名称。':'请填写独立令牌，或改选其他令牌方式。')
   first??=input
 }
 if(!first){
   first=el('roomForm').querySelector?.('input:invalid,select:invalid,textarea:invalid')
   if(!first)return true
   put('formError',first.validationMessage)
 }
 if(tab!=='Room')showTab('Room')
 el('tabRoom').scrollIntoView?.({inline:'nearest',block:'nearest'})
 first.focus({preventScroll:true})
 first.scrollIntoView?.({block:'center',inline:'nearest'})
 return false
}
el('generation').onclick=()=>showTab(tab,'gen')
el('rules').onclick=()=>showTab(tab)
el('worldSearch').oninput=el('worldGroup').onchange=renderWorld
el('worldSearch').onkeydown=e=>{if(e.key==='Enter')e.preventDefault()}
el('gotoReview').onclick=()=>showTab('Review')
el('worldReset').onclick=async()=>{
 if(!await requestConfirm('恢复默认设置',worldTitle(tab)+'当前类别的全部选项都将恢复默认值，包括搜索结果之外的选项。','恢复默认值'))return
 for(const o of catalog)if(o.kind===kind&&!locked(tab,o))delete world[tab][o.key]
 renderWorld()
}
el('worldExport').onclick=()=>{
 const link=document.createElement('a')
 link.href=URL.createObjectURL(new Blob([JSON.stringify({version:1,Master:world.M,Caves:world.C},null,2)],{type:'application/json'}))
 link.download='dst-world.json'
 link.click()
 setTimeout(()=>URL.revokeObjectURL(link.href),1000)
}
function importWorld(data,fromPreset=false){
 if(data?.version!==1)throw Error('仅支持本面板导出的世界配置')
 const next={M:data.Master,C:data.Caves}
 for(const w of ['M','C']){
   const obj=next[w]
   if(!obj||typeof obj!=='object'||Array.isArray(obj))throw Error('缺少世界配置')
   for(const [key,v] of Object.entries(obj)){
     if(!catalog.some(o=>o.key===key&&applicable(o,w)&&o.choices.has(v)))throw Error('文件中有不支持的选项或取值')
   }
   for(const o of catalog)if(locked(w,o)&&obj[o.key]!==world[w][o.key]){
     if(!fromPreset)throw Error(worldTitle(w)+'已有存档，导入文件的地图生成设置不一致')
     if(Object.hasOwn(world[w],o.key))obj[o.key]=world[w][o.key]
     else delete obj[o.key]
   }
 }
 world=next
 normalizeDefaults()
 showTab('Review')
}
el('worldImport').onclick=()=>el('worldFile').click()
el('worldFile').onchange=async e=>{
 const file=e.target.files[0],before=world
 e.target.value=''
 if(!file)return
 try{
   if(file.size>65536)throw Error('文件不能超过 64 KB')
   const data=JSON.parse(await file.text())
   if(before!==world||saving||el('editor').hidden||!await requestConfirm('导入世界配置','文件将替换地面和洞穴的当前配置。保存房间后才会生效。','导入配置'))return
   importWorld(data)
 }catch(e){put('worldFeedback',e instanceof SyntaxError?'JSON 格式错误':e.message)}
}
let passwordSeq=0,originalPassword=''
function revealPassword(visible){
 el('roomPass').type=visible?'text':'password'
 const eye=el('passEye')
 eye.title=visible?'隐藏房间密码':'显示房间密码'
 eye.setAttribute('aria-label',eye.title)
}
el('passEye').onclick=()=>revealPassword(el('roomPass').type==='password')
async function fillPassword(r){
 const seq=++passwordSeq,input=el('roomPass')
 revealPassword(true)
 originalPassword=input.value=''
 input.placeholder=r?.locked?'正在读取密码…':'选填，留空公开'
 input.disabled=el('saveRoom').disabled=!!r?.locked
 if(!r?.locked)return
 try{
   const value=await readRoomPassword(r)
   if(seq!==passwordSeq)return
   originalPassword=input.value=value
   input.placeholder='保存后免密加入'
   input.disabled=el('saveRoom').disabled=false
 }catch{
   if(seq!==passwordSeq)return
   input.placeholder='密码读取失败'
   put('formError','房间密码读取失败，请关闭编辑页并刷新后重试。')
 }
}
let draftOpen=false,baseline=''
// The baseline only lives as long as the open editor. Never persist the
// password or token, or include view-only search and filter fields.
function roomSnapshot(){
 const options=Object.entries(modOptions).filter(([,values])=>Object.keys(values).length)
   .map(([id,values])=>[id,Object.entries(values).sort(([a],[b])=>a.localeCompare(b))])
 return JSON.stringify([
   ...['roomName','roomDesc','roomMode','players','tokenMode','runtimeEngine'].map(id=>el(id).value),
   ...['caves','pause','pvp','autoRestart','jitFallback'].map(id=>el(id).checked),
   changes('M'),changes('C'),[...modSelection].sort(),options
 ])
}
function editorDirty(){
 return !!(el('globalDialog').open&&el('globalValue').value)||draftOpen&&(
   !!el('roomToken').value||el('roomPass').value!==originalPassword||baseline!==roomSnapshot())
}
function modDraft(){
 if(!draftOpen)return null
 const engine=el('runtimeEngine').value
 return {id:editing?.id,rev:editing?.rev,name:el('roomName').value||'新建房间',caves:el('caves').checked,
   jit:engine!=='lua',starvejit:engine==='starvejit',modsM:[...modSelection],modsC:[...modSelection]}
}
/** @param {ReturnType<typeof import('./library').planChange>} [plan] */
function openMods(r,plan){
 if(saving)return
 if(!draftOpen)editRoom(r)
 if(plan){
   for(const id of plan.changes.M){
     if(plan.enable)modSelection.add(id)
     else modSelection.delete(id)
   }
 }
 showTab('Mods')
}
function editRoom(r){
 draftOpen=true
 editing=r
 el('roomForm').reset()
 requiredFields.forEach(clearInvalid)
 put('formError','')
 put('roomTitle',r?'编辑房间':'新建房间')
 el('roomName').value=r?.name||''
 el('roomDesc').value=r?.desc||''
 el('roomMode').value=r?.mode||'survival'
 el('players').value=String(r?.players||6)
 el('autoRestart').checked=!!r?.auto
 const selector=el('runtimeEngine')
 const saved=r?.starvejit?'starvejit':r?.jit?'jit':'lua'
 refreshChoices(saved)
 selector.value=saved
 el('jitFallback').checked=r?.fallback!==false
 selector.onchange=()=>{
   const {value}=selector
   el('jitConflict').hidden=value!=='jit'
   put('jitConflict',value==='jit'?XUANER_CONFLICT:'')
   if(value!=='jit'&&el('formError').textContent===XUANER_CONFLICT)put('formError','')
   el('fallbackLabel').hidden=value==='lua'
   const installed=(value==='jit'?engines.jit:engines.star).data.installed
   put('engineNote',value==='lua'?(engines.jit.data.installed&&engines.star.data.installed?'地面和洞穴使用原版 Lua。':'在「安装与更新」安装引擎后即可选择。'):!installed?'组件未安装，请重新安装或选择原版 Lua。':'地面和洞穴均使用引擎默认配置。'+(value==='starvejit'?'故障上报已关闭。':''))
 }
 selector.onchange()
 for(const k of ['caves','pause','pvp'])el(k).checked=r?r[k]:k!=='pvp'
 showGuide('roomHelp',false)
 const own=r?.token&&!r.shared
 const mode=el('tokenMode'),inputToken=el('roomToken')
 el('globalOption').disabled=!globalRev
 put('globalOption',globalRev?'全局令牌':'全局令牌（未配置）')
 mode.value=own?'own':globalRev&&(!r||r.shared)?'global':'later'
 mode.onchange=()=>{
   clearInvalid('roomToken')
   const active=mode.value==='own'
   el('ownLabel').hidden=!active
   inputToken.disabled=!active
   inputToken.required=active&&!own
   inputToken.placeholder=own?'留空保留，填写替换':'粘贴 Klei 令牌'
   put('tokenWarning',own&&!active?'保存后将删除此房间原来的独立令牌。':mode.value==='global'?'以后更换全局令牌时，此房间会同步更新。':mode.value==='later'?'保存后此房间将不使用令牌。可在「我的房间」旁设置全局令牌。':'')
 }
 mode.onchange()
 fillPassword(r)
 put('portNote',r?'地面端口 '+r.port+'，预留洞穴端口 '+(r.port+1)+'。修改名称不改变端口。' :nextPort?'预计分配 UDP 地面 '+nextPort+'、洞穴 '+(nextPort+1)+'。关闭洞穴也会预留端口，最终以保存结果为准。':'当前没有可用的房间编号。')
 el('roomFields').scrollTop=0
 initWorld(r)
 baseline=roomSnapshot()
 showEditor(true)
 el('roomName').focus()
}
async function openEditor(r,configure=false){
 if(saving||draftOpen&&!await closeEditor())return
 editRoom(r)
 if(!configure)return
 const mode=el('tokenMode')
 mode.value=globalRev?'global':'own'
 mode.onchange()
 const draft=draftId
 requestAnimationFrame(()=>{
   if(draft!==draftId||el('editor').hidden)return
   const target=mode.value==='own'?el('roomToken'):root.host.querySelector('[data-field="tokenMode"] [tabindex]')
   target?.focus({preventScroll:true})
   target?.scrollIntoView({block:'center',inline:'nearest'})
 })
}
function resetEditor(){
 presentPreview?.(null)
 resetModQuery()
 draftOpen=false
 ++passwordSeq
 baseline=originalPassword=el('roomPass').value=el('roomToken').value=''
 showEditor(false)
 el('roomForm').reset()
 editing=null
}
async function closeEditor(){
 if(saving)return false
 const draft=draftId
 if(editorDirty()&&!await confirmDiscard(requestConfirm,'房间配置'))return false
 if(draft!==draftId||saving)return false
 resetEditor()
 return true
}
el('close').onclick=el('discard').onclick=closeEditor
root.addEventListener('keydown',e=>{
 if(e.key!=='Escape'||e.repeat||e.isComposing||e.defaultPrevented||el('editor').hidden||saving||e.target.type==='search'||e.target.tagName==='SELECT')return
 // The same key must not trigger the browser's cancel event on the newly
 // opened confirmation dialog.
 e.preventDefault()
 void closeEditor()
})
el('roomForm').onsubmit=async e=>{
 e.preventDefault()
 if(saving||el('roomPass').disabled)return
 put('formError','')
 if(!validateRoom())return
 const mode=el('tokenMode').value
 const token=mode==='own'?el('roomToken').value.trim():''
 if(editing?.token&&!editing.shared&&mode!=='own'&&!await requestConfirm('移除独立令牌','保存后将删除此房间原有的独立令牌。','移除并保存','error'))return
 const pass=el('roomPass').value
 const fields=[editing?.id||0,editing?.rev||'',el('roomName').value.trim(),el('roomDesc').value.trim(),el('roomMode').value,el('players').value,...['pvp','pause','caves'].map(k=>el(k).checked),pass?'set':editing?.locked?'clear':'keep',pass,mode==='global'?'global':mode==='later'?'clear':token?'set':'keep',token]
 saving=true
 ++roomSeq
 for(const id of ['saveRoom','roomFields','worldPanel','modPanel','discard','close'])el(id).disabled=true
 put('saveRoom','正在保存…')
 try{
   const selected=el('runtimeEngine').value
   const strict=!el('jitFallback').checked
   const engine=selected==='starvejit'?(strict?'starvejit-strict\n':'starvejit\n'):selected==='jit'?(strict?'strict\n':'jit\n'):''
   const body=modsPrefix()+worldPrefix()+engine+(el('autoRestart').checked?'auto\n':'')+fields.join('\n')
   if(!await confirmModChanges())return
   await roomsApi('commit\n'+body,'commit')
   resetEditor()
   void refresh()
 }catch(err){put('formError',err.message)}
 finally{
   saving=false
   for(const id of ['saveRoom','roomFields','worldPanel','modPanel','discard','close'])el(id).disabled=false
   put('saveRoom','保存配置')
 }
}

const size=k=>k==null?'未知':(k/1048576).toFixed(1)+' GiB'
function rows(id,items){
 el(id).replaceChildren(...items.map(([k,v,c])=>{let row=document.createElement('div');row.className='line'
 for(const t of [k,v]){let s=document.createElement('span');s.textContent=t;row.append(s)}
 row.lastChild.className=c||'';return row}))
}
let timer, running=false, posting=false, installed=false, seq=0
const phases={check:'检查依赖',download:'下载启动包',extract:'校验并解压',copy:'复制安装目录',deps:'检查共享库',bootstrap:'等待 SteamCMD 自更新',publish:'切换安装目录'}
phases.probe='检查缓存与下载线路'
phases.prefetch='并行下载并校验'
el('route').onchange=()=>{
 const mode=el('route').value
 el('proxy').hidden=mode!=='proxy'
 el('files').hidden=mode!=='import'
 put('hint',({
 smart:'由 NAS 实测线路，优先使用最快的节点。下载失败时自动回退到官方更新。',
 china:'优先使用测速可用的 ECCDN，失败时尝试其他线路。启动包和清单来自 Valve。',
 official:'直接由 SteamCMD 执行自更新，跳过应用测速和预取。',
 proxy:'支持 http://IPv4:端口 或 socks5h://IPv4:端口，无需账号密码。仅应用下载走代理，SteamCMD 启动验证仍直连。',
 import:'选择 Linux 与 SteamRT64 两轮更新的七个 .zip.* 文件，可附带 steamcmd_linux.tar.gz。清单校验和首次启动仍需联网。'
 })[mode])
}
const logLine=line=>line.replace(/^(\d+) /,(_,ts)=>new Date(+ts*1000).toLocaleTimeString()+'  ')
let gameReady=false
function renderCancel(kind,active,control){
 const button=el(kind+'Cancel')
 button.hidden=!active||!control?.id.startsWith(kind+'-')
 if(button.hidden){button.onclick=null;return}
 button.disabled=posting||!control.canCancel
 button.textContent=control.cancelling?'正在取消…':control.canCancel?'取消任务':'正在收尾…'
 if(control.cancelling){
   put(kind==='game'?'gameBadge':'badge','正在取消')
   put(kind==='game'?'gameActivity':'activity','正在停止任务并保留可复用文件，请稍候。')
 }
 button.onclick=()=>{
   if(button.disabled||posting||steamFailures||steamData?.control?.id!==control.id)return
   button.disabled=true
   button.textContent='正在取消…'
   return loadSteam('cancel',control.id)
 }
}
// Treat stage changes, retries and repeated errors as the same task. A user
// who closed the log should only see it expand again for a new task.
const logTasks=new Map()
function autoOpenLog(id,active,failed,task){
 const last=logTasks.get(id)
 if(active&&(!last||last==='error'||(task&&last!==true&&last!==task))||failed&&last===undefined)el(id).open=true
 logTasks.set(id,active?task||true:failed?'error':false)
}
el('region').onchange=()=>put('regionNote',el('region').value==='auto'?'由 Steam 按网络环境选择下载地区。':'向 Steam 请求中国大陆下载地区，实际节点由 Steam 分配。失败后自动切换一次。')
function renderGame(g){
 if(!g)return
 gameReady=g.present??g.ready
 const active=g.task.startsWith('running'),error=['failed','interrupted'].includes(g.task)
 el('game').hidden=false
 put('gameBadge',active?'执行中':g.ready?'已安装':gameReady?'需要修复':'未安装')
 rows('gameFacts',[['安装目录','应用数据 / installs / vanilla'],['本地版本',g.version||'—'],['Steam Build ID',g.build||'—'],['运行依赖',g.deps||'安装后检查',g.deps?'good':''],['最近记录的内容节点',g.host||'暂无记录']])
 put('gameInstall',gameReady?'手动更新':error?'重试安装':'安装专服')
 el('repair').hidden=!gameReady
 el('gameInstall').disabled=el('repair').disabled=posting||running||!installed
 el('region').disabled=posting||running
 const latest=(g.logs.at(-1)||'').replace(/^\d+ /,'')
 const match=latest.match(/([\d.]+)%/)
 const bar=el('gameProgress')
 bar.hidden=!active
 if(active&&match){bar.max=100;bar.value=Number(match[1])}else bar.removeAttribute('value')
 el('gameActivity').className=error?'warn':''
 put('gameActivity',active||error?latest||'正在准备专服目录':!installed?'请先在下方安装 SteamCMD。':g.ready?'':'首次安装建议预留至少 6 GiB，无需 Steam 账号。')
 if(g.task==='cancelled'){
   put('gameActivity',latest||'任务已取消，可重新发起。')
   if(!gameReady)put('gameInstall','重试安装')
 }
 put('gameHistory',g.logs.map(logLine).join('\n')||'暂无任务')
 autoOpenLog('gameLog',active,error,steamData.control?.id)
}
function renderSteam(d){
 const wasRunning=running
 steamData=d
 installed=d.installed
 const steamActive=d.status.startsWith('running')
 running=steamActive||!!d.game?.task.startsWith('running')
 renderGame(d.game)
 const missing=[!d.ld32&&'32 位动态加载器',d.missing].filter(Boolean).join('、')
 el('steam').hidden=false
 put('badge',steamActive?'执行中':installed?'已安装':'未安装')
 rows('facts',[['运行依赖',missing?'缺少 '+missing:'基础工具和加载器已找到',missing?'warn':'good'],
 ['安装位置','应用数据 / steamcmd'],['安装时版本',installed?(d.version||'尚未记录'):'—'],
 ['安装验证时间',installed&&d.checked?new Date(d.checked*1000).toLocaleString():'—']])
 put('install',installed?'手动更新':d.status==='failed'?'重新安装':'安装 SteamCMD')
 el('install').disabled=posting||running||!!missing
 for(const id of ['route','files','proxy'])el(id).disabled=posting||running
 el('verify').hidden=!installed
 el('verify').disabled=posting||running||!!missing||!installed
 el('progress').hidden=!steamActive
 const stage=d.status.split(':')[1]
 let download=stage==='download'&&d.bytes?' · 已下载 '+(d.bytes/1048576).toFixed(2)+' MiB':''
 const latest=d.logs.at(-1)||''
 const match=stage==='bootstrap'&&latest.match(/\[\s*(\d+)%\]\s*Downloading update\s*\(([\d,]+)/)
 if(stage==='prefetch'&&/预取 (\d+)%/.test(latest)){
   el('progress').max=100
   el('progress').value=Number(latest.match(/预取 (\d+)%/)[1])
   download=' · '+latest.slice(latest.indexOf('预取 ')+3)
 }else if(match){
   el('progress').max=100
   el('progress').value=Number(match[1])
   download=' · '+match[1]+'% · '+match[2]+' KB'
 }else el('progress').removeAttribute('value')
 const error=['failed','interrupted'].includes(d.status)
 el('activity').className=error?'warn':''
 put('activity',steamActive?(phases[stage]||'正在准备')+download+'，可以关闭页面，任务会继续。':
   error?(d.logs.at(-1)||'任务中断，请重试').replace(/^\d+ /,''):
   missing?'请先检查飞牛运行环境。应用不会修改系统依赖。':
   installed?'':'安装前请确认数据卷有足够的可用空间。')
 put('history',d.logs.map(logLine).join('\n')||'暂无任务')
 if(d.status==='cancelled'){
   put('activity',latest.replace(/^\d+ /,'')||'任务已取消，可重新发起。')
   if(!installed)put('install','重试安装')
 }
 renderCancel('steam',steamActive,d.control)
 renderCancel('game',d.game?.task.startsWith('running'),d.control)
 autoOpenLog('logbox',steamActive,error,d.control?.id)
 showUpdates()
 if(wasRunning&&!running)refresh()
}
function dueForCheck(d,now=Math.floor(Date.now()/1000)){
 const u=d.updates
 if(!u||u.busy)return ''
 const due=key=>{
   const success=u[key+'At']??u.checkedAt
   const failed=u[key+'FailedAt']
   if(failed)return now-failed>=900
   return !success||now-success>=86400
 }
 const game=(d.game?.present??d.game?.ready)&&due('game')
 const steam=d.installed&&due('steam')
 return game&&steam?'all':game?'game':steam?'steam':''
}
function openTools(){return loadSteam('','',true)}
function loadSteam(action='',taskId='',checkMissing=false){
 if(posting||(!action&&steamRequest))return steamRequest
 if(action&&steamFailures)return
 const request=readSteam(action,taskId,checkMissing).finally(()=>{
   if(steamRequest===request)steamRequest=null
 })
 return steamRequest=request
}
async function readSteam(action,taskId,checkMissing){
 const turn=++seq
 clearTimeout(timer)
 posting=!!action
 let requested=false
 const actions=['gameInstall','repair','install','verify','gameManual','steamManual','gameCancel','steamCancel']
 if(posting)for(const id of actions)el(id).disabled=true
 try{
   const call=async(suffix='',opts={})=>{
     requested=true
     const r=await panelFetch('/app/dstpanel/api/'+(suffix.startsWith('game/')||suffix==='task/cancel'?suffix:'steam'+suffix),{credentials:'same-origin',cache:'no-store',redirect:'manual',signal:AbortSignal.timeout(opts.body?120000:12000),...opts})
     if(!r.headers.get('content-type')?.includes('application/json'))throw Error('守护进程暂不可用。')
     const data=await r.json()
     if(!r.ok)throw Error(data.error||'守护进程暂不可用。')
     return data
   }
   if(action==='scan'){
     await call('/scan',{method:'POST',headers:{'X-DST-Action':'steamcmd','X-DST-Component':taskId||'all'}})
   }else if(action==='cancel'){
     await call('task/cancel',{method:'POST',headers:{'X-DST-Action':'steamcmd','X-DST-Task':taskId}})
   }else if(action.startsWith('game/')){
     await call(action,{method:'POST',headers:{'X-DST-Action':'steamcmd','X-DST-Region':el('region').value||'china'}})
     running=true
   }else if(action){
     const mode=action==='verify'?'official':el('route').value||'smart'
     const route=mode==='proxy'?el('proxy').value.trim():mode
     const headers={'X-DST-Action':'steamcmd'}
     if(mode==='proxy'&&!/^(http|socks5h):\/\/[0-9.]+:\d+$/.test(route))throw Error('请填写有效代理地址。')
     if(mode==='import'){
       const parts=new Map()
       for(const file of el('files').files){
         const slot=file.name==='steamcmd_linux.tar.gz'?'bootstrap':file.name.match(/^(steamcmd_(?:public_all|(?:bins_|siteserverui_)?(?:linux|steamrt64)))\.zip\./)?.[1]
         if(!slot||parts.has(slot)||!file.size||file.size>96*1024*1024)throw Error('文件名称、大小不符或存在重复文件。')
         parts.set(slot,file)
       }
       if(parts.size-(parts.has('bootstrap')?1:0)!==7)throw Error('请一次选择七个更新文件。')
       for(const [slot,file] of parts){
         put('activity','正在上传 '+slot)
         await call('/import',{method:'POST',headers:{...headers,'X-DST-Slot':slot},body:file})
       }
     }
     await call('/'+action,{method:'POST',headers:{...headers,'X-DST-Route':route}});running=true
   }
   const d=await call()
   if(turn!==seq)return
   if(typeof d.status!=='string'||!Array.isArray(d.logs)||d.game&&(typeof d.game.task!=='string'||!Array.isArray(d.game.logs)))throw Error('组件状态不完整。')
   posting=false
   steamFailures=0
   steamStamp=new Date().toLocaleTimeString('zh-CN',{hour12:false})
   put('note','')
   const finished=running&&!d.status.startsWith('running')&&!d.game?.task.startsWith('running')
   renderSteam(d)
   if((checkMissing||finished)&&!running&&!el('toolsPage').hidden){
     const scope=dueForCheck(d)
     if(scope)return loadSteam('scan',scope)
   }
   if(running||d.updates?.busy)timer=setTimeout(()=>loadSteam(),d.control?.cancelling?350:1500)
 }catch(err){
   if(turn!==seq)return
   posting=false
   if(sessionExpired.value){
     steamData=null
     el('game').hidden=el('steam').hidden=true
     return
   }
   if(!requested){
     if(steamData)renderSteam(steamData)
     put('note',err.message)
     return
   }
   // We may have lost the receipt for a write. Retry reads only, retaining
   // the last progress and locking stale task IDs until we get a fresh reply.
   steamFailures++
   const delay=Math.min(30,2**steamFailures)
   for(const id of actions)el(id).disabled=true
   showUpdates()
   const message=err.name==='TimeoutError'?'请求超时':err.message
   put('note',[message,steamStamp&&'保留 '+steamStamp+' 的进度，相关操作已暂停',delay+' 秒后自动重试，也可点击页头刷新。'].filter(Boolean).join(' · '))
   timer=setTimeout(()=>{
     if(!el('toolsPage').hidden||running)return loadSteam()
   },delay*1000)
 }
}
el('install').onclick=()=>loadSteam(installed?'update':'install')
el('gameInstall').onclick=()=>loadSteam(gameReady?'game/update':'game/install')
el('repair').onclick=()=>loadSteam('game/validate')
el('verify').onclick=()=>loadSteam('verify')
 return {sync,applyPreset,editorVisibility,editorDirty,editRoom:openEditor,configureToken:r=>openEditor(r,true),openMods,modDraft,hasDraft:()=>draftOpen,manageToken,askDelete,viewLog,viewMonitor,loadSteam,openTools,closeEditor,requestConfirm}
}

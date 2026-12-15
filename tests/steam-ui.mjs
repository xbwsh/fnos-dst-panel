// Test the embedded page against deterministic gateway responses without a browser.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import vm from 'node:vm'
const html=readFileSync(new URL('../frontend/src/management/controls.html', import.meta.url),'utf8')
const ids=[...html.matchAll(/\sid="([^"]+)"/g)].map(m=>m[1])
assert.equal(ids.length,new Set(ids).size,'Duplicate HTML id')
const make = () => ({children:[],setAttribute(k,v){this[k]=v},focus(){},removeAttribute(k){delete this[k]},replaceChildren(...values){this.children=values},append(el){this.children.push(el)},get lastChild(){return this.children.at(-1)}})
const nodes=Object.fromEntries([...html.matchAll(/id="([^"]+)"/g)].map(m=>[m[1],make()]))
const calls=[]
let poll
let response={installed:false,missing:'',ld32:true,status:'',logs:[]}
const context=vm.createContext({
  document:{getElementById:id=>nodes[id],createElement:make,addEventListener(){}},
  window:{
    scrollTo(){},addEventListener(){},
    get frameElement(){assert.fail('面板不应访问飞牛宿主窗口控件')}
  },clearTimeout(){poll=null},setTimeout(fn){poll=fn},
  fetch:async(url,opts)=>{
    calls.push([url,opts])
    return {status:200,ok:true,headers:{get:()=> 'application/json'},json:async()=>response}
  }
})
context.root=context.document
context.refresh=()=>{}
context.showEditor=active=>nodes.editor.hidden=!active
context.catalogText=readFileSync(new URL('../web/world.tsv',import.meta.url),'utf8')
vm.runInContext(readFileSync(new URL('../frontend/src/management/controls.js',import.meta.url),'utf8').split('\n').slice(1).join('\n').split(' return {sync,editRoom')[0],context)
await vm.runInContext('loadSteam()',context)
assert.equal(nodes.install.disabled,false)
response.status='running:download'
response.bytes=1048576
await nodes.install.onclick()
const install=calls.find(([url])=>url.endsWith('/install'))
assert.equal(install[1].method,'POST')
assert.equal(install[1].headers['X-DST-Action'],'steamcmd')
assert.equal(nodes.install.disabled,true)
assert.match(nodes.activity.textContent,/1.00 MiB/)
assert.equal(install[1].headers['X-DST-Route'],'smart')
response={...response,status:'running:prefetch',logs:['1234 预取 57% · 57 / 100 KiB · 18 KiB/s']}
await poll()
assert.equal(nodes.progress.value,57)
assert.match(nodes.activity.textContent,/18 KiB\/s/)
response.control={id:'steam-1',canCancel:true}
await poll()
assert.equal(nodes.steamCancel.hidden,false)
assert.equal(nodes.gameCancel.hidden,true)
response.control={id:'steam-1',canCancel:false,cancelling:true}
await nodes.steamCancel.onclick()
assert.equal(calls.findLast(([url])=>url.endsWith('/task/cancel'))[1].headers['X-DST-Task'],'steam-1')
assert.equal(nodes.steamCancel.disabled,true)
assert.equal(nodes.badge.textContent,'正在取消')
response={...response,status:'cancelled',control:null,logs:['123 已取消 SteamCMD 任务']}
await poll()
assert.equal(nodes.steamCancel.hidden,true)
assert.equal(nodes.install.disabled,false)
assert.match(nodes.activity.textContent,/已取消/)
response={...response,status:'running:bootstrap',logs:['1234 [ 65%] Downloading update (28,077 of 42,739 KB)...']}
await vm.runInContext('loadSteam()',context)
assert.equal(nodes.progress.value,65)
assert.match(nodes.activity.textContent,/28,077 KB/)
response={...response,status:'ok',installed:true,version:'1234'}
await poll()
assert.equal(nodes.install.hidden,true)
assert.equal(nodes.steamRefresh.textContent,'检查更新')
assert.equal(nodes.verify.disabled,false)
response={...response,status:'failed',logs:['1234 失败：校验不匹配']}
await nodes.verify.onclick()
assert.match(nodes.activity.textContent,/校验不匹配/)
assert.equal(nodes.install.disabled,false)
nodes.route.value='proxy'
nodes.route.onchange()
nodes.proxy.value='http://192.168.1.2:7890'
await nodes.steamManual.onclick()
assert.equal(calls.findLast(([url])=>url.endsWith('/update'))[1].headers['X-DST-Route'],nodes.proxy.value)
nodes.route.value='import'
nodes.route.onchange()
nodes.files.files=['public_all','bins_linux','siteserverui_linux','linux','steamrt64','siteserverui_steamrt64','bins_steamrt64'].map(k=>({name:'steamcmd_'+k+'.zip.test',size:4}))
await nodes.install.onclick()
assert.equal(calls.filter(([url])=>url.endsWith('/import')).length,7)
assert.equal(calls.findLast(([url])=>url.endsWith('/update'))[1].headers['X-DST-Route'],'import')
response={...response,game:{ready:false,task:'running:connect',logs:['123 下载 18.5% · 20 MiB']}}
await nodes.gameInstall.onclick()
assert.equal(calls.findLast(([url])=>url.endsWith('/game/install'))[1].headers['X-DST-Region'],'china')
assert.equal(nodes.gameProgress.value,18.5)
assert.equal(nodes.verify.disabled,true)
response.control={id:'game-2',canCancel:true}
await poll()
assert.equal(nodes.gameCancel.hidden,false)
assert.equal(nodes.steamCancel.hidden,true)
response.control={id:'game-2',canCancel:false,cancelling:true}
await nodes.gameCancel.onclick()
assert.equal(calls.findLast(([url])=>url.endsWith('/task/cancel'))[1].headers['X-DST-Task'],'game-2')
assert.equal(nodes.gameCancel.disabled,true)
response.control=null
response.game={ready:true,task:'ok',logs:[],version:'123',build:'987'}
await poll()
assert.equal(nodes.gameInstall.hidden,true)
assert.equal(nodes.gameRefresh.textContent,'检查更新')
assert.equal(nodes.repair.disabled,false)
nodes.region.value='auto'
await nodes.repair.onclick()
assert.equal(calls.findLast(([url])=>url.endsWith('/game/validate'))[1].headers['X-DST-Region'],'auto')
response.missing='curl'
await vm.runInContext('loadSteam()',context)
assert.equal(nodes.install.disabled,true)
for(const id of ['globalDialog'])Object.assign(nodes[id],{showModal(){},close(){this.onclose()}})
nodes.globalForm.reset=()=>{nodes.globalValue.value=''}
nodes.roomForm.reset=()=>{nodes.roomPass.value=nodes.roomToken.value=''}
response={rooms:[],globalRev:''}
await vm.runInContext('loadRooms()',context)
vm.runInContext('manageToken()',context)
assert.equal(nodes.tokenGuide.open,true)
nodes.globalValue.value=' demo-token '
response.globalRev='revision1'
await nodes.globalForm.onsubmit({preventDefault(){}})
assert.equal(calls.at(-1)[1].body,'global\n\nset\ndemo-token')
assert.equal(nodes.globalValue.value,'')
vm.runInContext('editRoom(null)',context)
assert.equal(nodes.tokenMode.value,'global')
assert.equal(nodes.optionJit.disabled,true)
assert.equal(nodes.runtimeEngine.value,'lua')
assert.equal(nodes.fallbackLabel.hidden,true)
nodes.roomName.value='测试'
nodes.autoRestart.checked=true
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('auto\n0\n'))
assert.equal(calls.at(-1)[1].body.split('\n').slice(-2).join('\n'),'global\n')
vm.runInContext('editRoom({id:1,rev:"abc",name:"旧房间",token:true,shared:false})',context)
assert.equal(nodes.tokenMode.value,'own')
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.equal(calls.at(-1)[1].body.split('\n').slice(-2).join('\n'),'keep\n')
console.log('Token UI OK')
const editLocked=()=>vm.runInContext('editRoom({id:1,rev:"abc",name:"有密码",locked:true})',context)
context.readRoomPassword=async()=>{throw Error('offline')}
editLocked()
await Promise.resolve()
const beforeFailure=calls.length
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.equal(calls.length,beforeFailure)
assert.equal(nodes.saveRoom.disabled,true)
context.readRoomPassword=async()=>'old'
editLocked()
await new Promise(resolve=>setImmediate(resolve))
assert.equal(nodes.roomPass.value,'old')
nodes.passEye.onclick()
assert.equal(nodes.roomPass.type,'password')
vm.runInContext('closeEditor()',context)
assert.equal(nodes.roomPass.value,'')
editLocked()
await new Promise(resolve=>setImmediate(resolve))
assert.equal(nodes.roomPass.type,'text')
assert.equal(nodes.roomPass.value,'old')
nodes.roomPass.value=''
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.deepEqual(calls.at(-1)[1].body.split('\n').slice(-4,-2),['clear',''])
console.log('Password UI OK')
response.starEngine={checkedAt:Date.now()/1000,version:'1.2.2',installed:'1.2.2',busy:false}
response.engine={version:'3.4.3',installed:'3.4.3',busy:false}
await vm.runInContext("loadRooms()",context)
vm.runInContext('editRoom(null)',context)
assert.equal(nodes.runtimeEngine.value,'lua')
assert.equal(nodes.optionJit.disabled,false)
nodes.runtimeEngine.value='jit'
nodes.runtimeEngine.onchange()
assert.equal(nodes.fallbackLabel.hidden,false)
nodes.roomName.value='LuaJIT'
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('jit\n0\n'))
nodes.runtimeEngine.value='starvejit'
nodes.runtimeEngine.onchange()
assert.equal(nodes.jitOptions,undefined)
assert.equal(nodes.fallbackLabel.hidden,false)
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('starvejit\n0\n'))
nodes.runtimeEngine.value='jit'
nodes.runtimeEngine.onchange()
nodes.jitFallback.checked=false
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('strict\n0\n'))
vm.runInContext('editRoom({id:1,rev:"abc",name:"已有房间",jit:true,fallback:false,jitOptions:"00101"})',context)
assert.equal(nodes.runtimeEngine.value,'jit')
assert.equal(nodes.jitFallback.checked,false)
assert.equal(nodes.jitCompile,undefined)
assert.match(nodes.engineNote.textContent,/引擎默认配置/)
nodes.runtimeEngine.value='lua'
nodes.runtimeEngine.onchange()
assert.equal(nodes.fallbackLabel.hidden,true)
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('1\nabc\n'))
console.log('Engine UI OK')
const room={id:1,rev:'abc',phase:'running',name:'松林小屋',token:true}
response={rooms:[room],globalRev:'revision1'}
context.requestConfirm=async()=>true
context.room=room
response={logs:['Master · ready','Caves · ready'],phase:'running'}
assert.deepEqual((await vm.runInContext("runtimeRequest(room,'logs')",context)).logs,response.logs)
assert.equal(calls.at(-1)[1].body,'runtime\n1\nabc\nlogs')
console.log('Room controls OK')
Object.assign(nodes.monitor,{showModal(){this.open=true},close(){this.open=false;this.onclose()}})
response={complete:true,roster:[{id:'KU_demo',world:'Master',role:'wilson',name:'松果'}],shards:[{world:'Master',cpu:23.4,rss:4096,fresh:true}]}
vm.runInContext('viewMonitor(room)',context)
await new Promise(resolve=>setImmediate(resolve))
assert.equal(nodes.monitor.open,true)
assert.match(nodes.shards.children[0].textContent,/23.4%.*4 MiB/)
assert.equal(nodes.roster.children[0].children[0].textContent,'松果')
assert.equal(calls.at(-1)[1].body,'runtime\n1\nabc\nplayers')
nodes.closeMonitor.onclick()
assert.equal(nodes.roster.children.length,0)
console.log('Player monitor OK')
const run=src=>vm.runInContext(src,context)
run("modLibrary=[{id:'1',requires:['2','3']},{id:'2',requires:['3'],ready:true},{id:'3',ready:true}];modSelection={M:new Set(['1']),C:new Set(['2'])}")
assert.equal(run("missingMods().map(m=>m.side+m.id).join(',')"),'M2,M3,C3')
assert.throws(()=>run('modsPrefix()'),/补齐前置/)
run("modLibrary=[];modSelection={M:new Set(),C:new Set()}")
console.log('Workshop dependencies OK')
run("editRoom({...room,phase:'',lockM:true,caves:true,worldM:'world_size=huge'})")
nodes.tabM.onclick()
assert.equal(nodes.worldJumps.children[0].textContent,'全局')
assert.equal(nodes.worldGrid.children[1].title,'specialevent')
assert.equal(nodes.worldGrid.children[2].title,'autumn')
nodes.generation.onclick()
assert.equal(nodes.worldGrid.children[1].title,'season_start')
assert.equal(nodes.worldGrid.children[0].textContent,'全局')
assert.equal(nodes.worldGrid.children.filter(n=>n.className?.includes('worldCard')).every(n=>n.lastChild.children.every(b=>b.disabled)),true)
nodes.tabC.onclick()
nodes.worldSearch.value='地震'
nodes.worldSearch.oninput()
assert.equal(nodes.worldGrid.children.length,2)
const tile=nodes.worldGrid.children[1]
assert.match(tile.children[0].src,/earthquakes\.png/)
const [prev,quake,next]=tile.lastChild.children
next.onclick()
assert.equal(quake.value,'never')
prev.onclick()
assert.equal(quake.value,'')
prev.onclick()
assert.equal(quake.value,'always')
quake.value='never'
quake.onchange()
assert.equal(run('worldPrefix()'),'world\nworld_size=huge\nearthquakes=never\n')
assert.throws(()=>run("importWorld({version:1,Master:{},Caves:{}})"),/存档/)
assert.throws(()=>run("importWorld({version:1,Master:{day:'xxx'},Caves:{}})"),/取值/)
run("importWorld({version:1,Master:{world_size:'huge'},Caves:{}})")
assert.equal(nodes.worldGrid.children.length,2)
assert.equal(run("phaseText('')"),'已关闭')
Object.assign(nodes.deleteRoom,{showModal(){this.open=true},close(){this.open=false;this.onclose()}})
run("askDelete(room)")
assert.ok(!nodes.deleteRoom.open)
run("askDelete({...room,phase:'',port:10999})")
nodes.deleteName.value='错误'
nodes.deleteName.oninput()
assert.equal(nodes.deleteConfirm.disabled,true)
nodes.deleteName.value=room.name
nodes.deleteName.oninput()
assert.equal(nodes.deleteConfirm.disabled,false)
response={rooms:[],globalRev:'',nextPort:10999}
await nodes.deleteForm.onsubmit({preventDefault(){}})
assert.equal(calls.findLast(([url,o])=>url.endsWith('rooms')&&o.method==='POST')[1].body,'delete\n1\nabc\n松林小屋')
assert.equal(nodes.deleteRoom.open,false)
run('editRoom(null)')
assert.match(nodes.portNote.textContent,/10999.*11000/)
nodes.roomName.value='未保存的房间'
nodes.roomDesc.value='未保存的描述'
for(const id of ['tabM','tabC','tabReview','tabRoom']){
  nodes[id].onclick()
  assert.equal(nodes.roomFields.hidden,id!=='tabRoom')
  assert.equal(nodes.worldPanel.hidden,id==='tabRoom')
  assert.equal(nodes.roomName.value,'未保存的房间')
  assert.equal(nodes.roomDesc.value,'未保存的描述')
}
nodes.tabM.onclick()
nodes.discard.onclick()
assert.equal(nodes.editor.hidden,true)
console.log('Delete, ports and tab switching OK')
const now=Math.floor(Date.now()/1000)
const data={installed:true,version:'1234',status:'ok',logs:[],ld32:true,game:{ready:true,version:'777',build:'98',task:'ok',logs:[]},updates:{game:103,steam:1234,checkedAt:now}}
context.data=data
run('renderSteam(data)')
run('engines.jit.draw({installed:"3.4.3",version:"3.5.0",checkedAt:data.updates.checkedAt,updateAvailable:true})')
assert.equal(nodes.updateSummary.textContent,'2 项可更新')
assert.equal(nodes.gameBadge.textContent,'有更新')
assert.equal(nodes.badge.textContent,'已是最新')
assert.equal(nodes.jitBadge.textContent,'有更新')
assert.equal(nodes.jitInstall.textContent,'立即更新')
assert.equal(nodes.gameInstall.textContent,'立即更新')
data.updates.busy=true
data.updates.steamBusy=false
data.updates.gameBusy=true
run('renderSteam(data)')
assert.equal(nodes.gameBadge.textContent,'检查中')
assert.equal(nodes.badge.textContent,'已是最新')
assert.equal(nodes.gameRefresh.disabled,true)
data.updates.busy=data.updates.gameBusy=false
run('engines.jit.draw({...engines.jit.data,busy:true,checking:true})')
assert.equal(nodes.jitBadge.textContent,'检查中')
assert.equal(nodes.jitRefresh.textContent,'检查中…')
data.updates.gameFailedAt=now
run('renderSteam(data)')
assert.equal(nodes.gameBadge.textContent,'检查失败')
assert.equal(nodes.gameRemote.textContent,'103')
assert.match(nodes.gameStamp.textContent,/上次成功/)
assert.equal(run('dueForCheck(data)'),'')
delete data.updates.gameFailedAt
data.updates.gameAt=now-90000
assert.equal(run('dueForCheck(data)'),'game')
data.updates.steamAt=0
assert.equal(run('dueForCheck(data)'),'all')
delete data.updates.gameAt
delete data.updates.steamAt
data.updates.game=null
run('renderSteam(data)')
assert.equal(nodes.gameBadge.textContent,'检查失败')
data.updates.checkedAt-=90000
run('renderSteam(data)')
assert.equal(nodes.badge.textContent,'需重新检查')
context.fetch=async()=>({status:403})
await vm.runInContext('loadSteam()',context)
assert.equal(nodes.steam.hidden,true)
console.log('SteamCMD UI OK')

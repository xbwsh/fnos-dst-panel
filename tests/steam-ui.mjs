// Test the embedded page against deterministic gateway responses without a browser.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import {createRequire} from 'node:module'
import {fileURLToPath,pathToFileURL} from 'node:url'
const frontend=createRequire(new URL('../frontend/package.json',import.meta.url))
const {createServer}=await import(pathToFileURL(frontend.resolve('vite')))
const server=await createServer({
  root:fileURLToPath(new URL('../frontend/',import.meta.url)),configFile:false,appType:'custom',
  server:{middlewareMode:true,watch:null,hmr:false},optimizeDeps:{noDiscovery:true}
})
// Load the real module and its TS imports. Drive private state through the
// exported controller and the same form events as the embedded panel.
const {bindControls}=await server.ssrLoadModule('/src/management/controls.js').finally(()=>server.close())
const html=readFileSync(new URL('../frontend/src/management/controls.html', import.meta.url),'utf8')
const ids=[...html.matchAll(/\sid="([^"]+)"/g)].map(m=>m[1])
assert.equal(ids.length,new Set(ids).size,'Duplicate HTML id')
const make = () => ({value:'',hidden:false,showModal(){this.open=true},close(){this.open=false;this.onclose?.()},children:[],setAttribute(k,v){this[k]=v},focus(){},removeAttribute(k){delete this[k]},replaceChildren(...values){this.children=values},append(el){this.children.push(el)},get lastChild(){return this.children.at(-1)}})
const nodes=Object.fromEntries([...html.matchAll(/id="([^"]+)"/g)].map(m=>[m[1],make()]))
const calls=[]
let poll
let response={installed:false,missing:'',ld32:true,status:'',logs:[]}
const context={
  document:{getElementById:id=>nodes[id],createElement:make,addEventListener(){}},
  window:{
    scrollTo(){},addEventListener(){},
    get frameElement(){assert.fail('面板不应访问飞牛宿主窗口控件')}
  },clearTimeout(){poll=null},setTimeout(fn){poll=fn},
  fetch:async(url,opts)=>{
    calls.push([url,opts])
    if(opts?.body?.startsWith?.('commit\n'))return {status:200,ok:true,headers:{get:()=> 'application/json'},json:async()=>({protocol:1,saved:true})}
    return {status:200,ok:true,headers:{get:()=> 'application/json'},json:async()=>response}
  }
}
Object.assign(globalThis,context)
let passwordReader=async()=>{throw Error('offline')}
let preview
let confirm=async()=>true
nodes.toolsPage.hidden=true
nodes.editor.hidden=true
const catalogText=readFileSync(new URL('../web/world.tsv',import.meta.url),'utf8')
const controls=bindControls(context.document,catalogText,active=>{nodes.editor.hidden=!active},()=>{},
  (...args)=>confirm(...args),(...args)=>passwordReader(...args),p=>{preview=p})
const settle=()=>new Promise(resolve=>setImmediate(resolve))
await controls.loadSteam()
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
await controls.loadSteam()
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
await controls.loadSteam()
assert.equal(nodes.install.disabled,true)
for(const id of ['globalDialog'])Object.assign(nodes[id],{showModal(){},close(){this.onclose()}})
nodes.globalForm.reset=()=>{nodes.globalValue.value=''}
nodes.roomForm.reset=()=>{nodes.roomPass.value=nodes.roomToken.value=''}
response={rooms:[],globalRev:''}
controls.sync(response)
controls.manageToken()
assert.equal(nodes.tokenGuide.open,true)
nodes.globalValue.value=' demo-token '
response.globalRev='revision1'
await nodes.globalForm.onsubmit({preventDefault(){}})
assert.equal(calls.at(-1)[1].body,'global\n\nset\ndemo-token')
assert.equal(nodes.globalValue.value,'')
await controls.editRoom(null)
assert.equal(nodes.tokenMode.value,'global')
assert.equal(nodes.optionJit.disabled,true)
assert.equal(nodes.runtimeEngine.value,'lua')
assert.equal(nodes.fallbackLabel.hidden,true)
nodes.roomName.value='测试'
nodes.autoRestart.checked=true
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('commit\nauto\n0\n'))
assert.equal(calls.at(-1)[1].body.split('\n').slice(-2).join('\n'),'global\n')
await controls.editRoom({id:1,rev:"abc",name:"旧房间",token:true,shared:false})
assert.equal(nodes.tokenMode.value,'own')
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.equal(calls.at(-1)[1].body.split('\n').slice(-2).join('\n'),'keep\n')
console.log('Token UI OK')
const editLocked=()=>controls.editRoom({id:1,rev:"abc",name:"有密码",locked:true})
passwordReader=async()=>{throw Error('offline')}
await editLocked()
await Promise.resolve()
const beforeFailure=calls.length
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.equal(calls.length,beforeFailure)
assert.equal(nodes.saveRoom.disabled,true)
passwordReader=async()=>'old'
await editLocked()
await new Promise(resolve=>setImmediate(resolve))
assert.equal(nodes.roomPass.value,'old')
nodes.passEye.onclick()
assert.equal(nodes.roomPass.type,'password')
controls.closeEditor()
assert.equal(nodes.roomPass.value,'')
await editLocked()
await new Promise(resolve=>setImmediate(resolve))
assert.equal(nodes.roomPass.type,'text')
assert.equal(nodes.roomPass.value,'old')
nodes.roomPass.value=''
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.deepEqual(calls.at(-1)[1].body.split('\n').slice(-4,-2),['clear',''])
console.log('Password UI OK')
response.starEngine={checkedAt:Date.now()/1000,version:'1.2.2',installed:'1.2.2',busy:false}
response.engine={version:'3.4.3',installed:'3.4.3',busy:false}
controls.sync(response)
await controls.editRoom(null)
assert.equal(nodes.runtimeEngine.value,'lua')
assert.equal(nodes.optionJit.disabled,false)
nodes.runtimeEngine.value='jit'
nodes.runtimeEngine.onchange()
assert.equal(nodes.fallbackLabel.hidden,false)
nodes.roomName.value='LuaJIT'
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('commit\njit\n0\n'))
nodes.runtimeEngine.value='starvejit'
nodes.runtimeEngine.onchange()
assert.equal(nodes.jitOptions,undefined)
assert.equal(nodes.fallbackLabel.hidden,false)
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('commit\nstarvejit\n0\n'))
nodes.runtimeEngine.value='jit'
nodes.runtimeEngine.onchange()
nodes.jitFallback.checked=false
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('commit\nstrict\n0\n'))
await controls.editRoom({id:1,rev:"abc",name:"已有房间",jit:true,fallback:false,jitOptions:"00101"})
assert.equal(nodes.runtimeEngine.value,'jit')
assert.equal(nodes.jitFallback.checked,false)
assert.equal(nodes.jitCompile,undefined)
assert.match(nodes.engineNote.textContent,/引擎默认配置/)
nodes.runtimeEngine.value='lua'
nodes.runtimeEngine.onchange()
assert.equal(nodes.fallbackLabel.hidden,true)
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.ok(calls.at(-1)[1].body.startsWith('commit\n1\nabc\n'))
const xuaner='3014076942'
controls.sync({...response,workshop:{items:[{id:xuaner,name:'璇儿',ready:true}]}})
await controls.editRoom({id:1,rev:'abc',name:'兼容性测试',jit:true,starvejit:true,
  modsM:[xuaner],modsC:[xuaner],modOptions:{shared:{[xuaner]:{value:2}}}})
assert.equal(nodes.jitConflict.hidden,true)
assert.equal(controls.modDraft().starvejit,true)
nodes.runtimeEngine.value='jit'
nodes.runtimeEngine.onchange()
assert.equal(controls.modDraft().starvejit,false)
assert.equal(nodes.jitConflict.hidden,false)
const beforeConflict=calls.length
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.equal(calls.length,beforeConflict)
assert.match(nodes.formError.textContent,/璇儿.*JIT2/)
nodes.runtimeEngine.value='starvejit'
nodes.runtimeEngine.onchange()
assert.equal(nodes.formError.textContent,'')
assert.equal(nodes.jitConflict.hidden,true)
assert.deepEqual(controls.modDraft().modsM,[xuaner])
await nodes.roomForm.onsubmit({preventDefault(){}})
const saved=calls.at(-1)[1].body.split('\n')
assert.deepEqual(saved.slice(3,7),['modset',xuaner,xuaner,'starvejit'])
assert.deepEqual(JSON.parse(saved[2]),{shared:{[xuaner]:{value:2}}})
console.log('Engine UI OK')
const room={id:1,rev:'abc',phase:'running',name:'松林小屋',token:true}
response={rooms:[room],globalRev:'revision1'}
response={logs:['Master · ready','Caves · ready'],phase:'running'}
controls.viewLog(room)
await settle()
assert.equal(nodes.output.textContent,response.logs.join('\n'))
nodes.closeLive.onclick()
assert.equal(calls.at(-1)[1].body,'runtime\n1\nabc\nlogs')
console.log('Room controls OK')
Object.assign(nodes.monitor,{showModal(){this.open=true},close(){this.open=false;this.onclose()}})
response={complete:true,roster:[{id:'KU_demo',world:'Master',role:'wilson',name:'松果'}],shards:[{world:'Master',cpu:23.4,rss:4096,fresh:true}]}
controls.viewMonitor(room)
await new Promise(resolve=>setImmediate(resolve))
assert.equal(nodes.monitor.open,true)
assert.match(nodes.shards.children[0].textContent,/23.4%.*4 MiB/)
assert.equal(nodes.roster.children[0].children[0].textContent,'松果')
assert.equal(calls.at(-1)[1].body,'runtime\n1\nabc\nplayers')
nodes.closeMonitor.onclick()
assert.equal(nodes.roster.children.length,0)
console.log('Player monitor OK')
controls.sync({rooms:[room],workshop:{items:[{id:'1',requires:['2','3']},{id:'2',requires:['3'],ready:true},{id:'3',ready:true}]}})
await controls.editRoom({...room,phase:'',caves:true,modsM:['1'],modsC:['2']})
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.match(nodes.formError.textContent,/补齐前置/)
console.log('Workshop dependencies OK')
// Render every catalog option on both applicable shards and exercise both
// ends of each spinner, including the mode overrides used for new worlds.
const catalogRows=catalogText.trim().split(/\r?\n/).map(line=>line.split('\t'))
const modeOverrides={
 survival:{},
 endless:{basicresource_regrowth:'always',ghostsanitydrain:'none',portalresurection:'always',resettime:'none'},
 wilderness:{spawnmode:'scatter',basicresource_regrowth:'always',ghostenabled:'none',ghostsanitydrain:'none',resettime:'none'}
}
for(const [mode,overrides] of Object.entries(modeOverrides)){
 await controls.editRoom({...room,phase:'',mode,caves:true})
 const checked=new Set()
 for(const shard of ['M','C'])for(const page of ['rule','gen']){
   nodes['tab'+shard].onclick()
   if(page==='gen')nodes.generation.onclick()
   const expected=catalogRows.filter(([kind,,mask])=>page===kind&&(mask.includes(shard)||shard==='M'&&mask==='S'))
   const cards=nodes.worldGrid.children.filter(n=>n.className?.includes('worldCard'))
   assert.equal(expected.length,cards.length)
   for(const [index,card] of cards.entries()){
     const [,,,key,,base,...choices]=expected[index]
     checked.add(key)
     const [left,field,right]=card.lastChild.children
     const options=choices.map(c=>c.split(':')[0])
     const start=(shard==='M'?overrides[key]:undefined)??base
     assert.equal(card.title,key)
     assert.equal(field.value,start,key)
     assert.ok(options.includes(start),key)
     assert.deepEqual(field.children.map(n=>n.value),options,key)
     for(let i=options.indexOf(start);i>0;i--)left.onclick()
     assert.ok(left.disabled,key)
     left.onclick()
     assert.equal(field.value,options[0],key)
     for(const value of options.slice(1)){
       right.onclick()
       assert.equal(field.value,value,key)
     }
     assert.ok(right.disabled,key)
     right.onclick()
     assert.equal(field.value,options.at(-1),key)
     field.value=start
     field.onchange()
     assert.equal(card.className,'worldCard')
   }
 }
 assert.equal(checked.size,catalogRows.length)
 nodes.tabReview.onclick()
 assert.equal(preview.count,0)
 console.log(mode,checked.size,'world defaults and spinner bounds OK')
}
for(const lockM of [true,false]){
  for(const [initial,other,custom] of [
    ['survival','endless','portalresurection=always,resettime=none'],
    ['endless','survival','portalresurection=none,resettime=default'],
    ['survival','wilderness','spawnmode=scatter,ghostenabled=none'],
    ['wilderness','survival','spawnmode=fixed,ghostenabled=always'],
    ['endless','wilderness','spawnmode=scatter'],
    ['wilderness','endless','spawnmode=fixed']
  ]){
    await controls.editRoom({...room,phase:'',mode:initial,lockM,caves:true,worldM:custom})
    nodes.tabReview.onclick()
    const before=preview.worldM
    assert.equal(before.split(',').length,custom.split(',').length)
    for(const mode of [other,initial]){
      nodes.tabRoom.onclick()
      nodes.roomMode.value=mode
      nodes.roomMode.onchange()
      nodes.tabReview.onclick()
    }
    assert.equal(preview.worldM,before)
    await nodes.roomForm.onsubmit({preventDefault(){}})
    assert.equal(calls.at(-1)[1].body.split('\n')[2],before)
  }
}
controls.sync({rooms:[room],workshop:{items:[{id:'42',ready:true}]}})
await controls.editRoom({...room,phase:'',modsM:['42'],modsC:['42'],modOptions:{shared:{42:{count:3}}}})
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.deepEqual(JSON.parse(calls.at(-1)[1].body.split('\n')[2]),{shared:{42:{count:3}}})
console.log('Mode round trips and compact mod options OK')
const worldRoom={...room,phase:'',lockM:true,caves:true,worldM:'world_size=huge'}
await controls.editRoom(worldRoom)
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
assert.equal(quake.value,'default')
assert.deepEqual(quake.children.map(n=>n.value),['never','rare','default','often','always'])
for(const value of ['often','always','always']){
 next.onclick()
 assert.equal(quake.value,value)
}
assert.equal(next.disabled,true)
for(const value of ['often','default','rare','never','never']){
 prev.onclick()
 assert.equal(quake.value,value)
}
assert.equal(prev.disabled,true)
nodes.gotoReview.onclick()
assert.equal(preview.worldM,'world_size=huge')
assert.equal(preview.worldC,'earthquakes=never')
assert.equal(preview.count,2)
assert.equal(preview.locked,true)
assert.throws(()=>controls.applyPreset({worldM:'',worldC:''},preview.draftId-1),/草稿/)
controls.applyPreset({worldM:'',worldC:'earthquakes=never'},preview.draftId)
assert.equal(preview.worldM,'world_size=huge')
const uploadWorld=Master=>nodes.worldFile.onchange({target:{files:[{size:100,text:async()=>JSON.stringify({version:1,Master,Caves:{}})}]}})
await uploadWorld({})
assert.match(nodes.worldFeedback.textContent,/存档/)
await uploadWorld({day:'xxx'})
assert.match(nodes.worldFeedback.textContent,/取值/)
response={rooms:[room],nextPort:10999}
await nodes.roomForm.onsubmit({preventDefault(){}})
assert(calls.at(-1)[1].body.startsWith('commit\nworld\nworld_size=huge\nearthquakes=never\n'))
await controls.editRoom({...worldRoom,worldM:'world_size=huge,autumn=shortseason',mode:'endless'})
nodes.tabM.onclick()
const rule=key=>nodes.worldGrid.children.find(n=>n.title===key).lastChild.children[1].value
assert.equal(rule('portalresurection'),'always')
assert.equal(rule('autumn'),'shortseason')
nodes.tabReview.onclick()
controls.applyPreset({worldM:'',worldC:''},preview.draftId)
assert.equal(preview.worldM,'world_size=huge')
await nodes.roomForm.onsubmit({preventDefault(){}})
assert.match(calls.at(-1)[1].body,/world_size=huge,autumn=default/)
await controls.editRoom(worldRoom)
await uploadWorld({world_size:'huge'})
assert.doesNotMatch(nodes.worldFeedback.textContent,/取值/)
Object.assign(nodes.deleteRoom,{showModal(){this.open=true},close(){this.open=false;this.onclose()}})
controls.askDelete(room)
assert.ok(!nodes.deleteRoom.open)
controls.askDelete({...room,phase:'',port:10999})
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
await controls.editRoom(null)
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
await nodes.discard.onclick()
assert.equal(nodes.editor.hidden,true)
console.log('Delete, ports and tab switching OK')
const now=Math.floor(Date.now()/1000)
const data={installed:true,version:'1234',status:'ok',logs:[],ld32:true,game:{ready:true,version:'777',build:'98',task:'ok',logs:[]},updates:{game:103,steam:1234,checkedAt:now}}
response=data
await controls.loadSteam()
const jit={installed:'3.4.3',version:'3.5.0',sha256:'a'.repeat(64),checkedAt:now,updateAvailable:true}
const draw=engine=>controls.sync({rooms:[],engine})
draw(jit)
assert.equal(nodes.updateSummary.textContent,'2 项可更新')
assert.equal(nodes.gameBadge.textContent,'有更新')
assert.equal(nodes.badge.textContent,'已是最新')
assert.equal(nodes.jitBadge.textContent,'有更新')
assert.equal(nodes.jitInstall.textContent,'立即更新')
assert.equal(nodes.gameInstall.textContent,'立即更新')
data.updates.busy=true
data.updates.steamBusy=false
data.updates.gameBusy=true
await controls.loadSteam()
assert.equal(nodes.gameBadge.textContent,'检查中')
assert.equal(nodes.badge.textContent,'已是最新')
assert.equal(nodes.gameRefresh.disabled,true)
data.updates.busy=data.updates.gameBusy=false
draw({...jit,busy:true,checking:true})
assert.equal(nodes.jitBadge.textContent,'检查中')
assert.equal(nodes.jitRefresh.textContent,'检查中…')
data.updates.gameFailedAt=now
await controls.loadSteam()
assert.equal(nodes.gameBadge.textContent,'检查失败')
assert.equal(nodes.gameRemote.textContent,'103')
assert.match(nodes.gameStamp.textContent,/上次成功/)
async function checkScope(expected){
  nodes.toolsPage.hidden=false
  const before=calls.length
  await controls.openTools()
  const scan=calls.slice(before).find(([url])=>url.endsWith('/scan'))
  assert.equal(scan?.[1].headers['X-DST-Component']||'',expected)
  nodes.toolsPage.hidden=true
}
await checkScope('')
delete data.updates.gameFailedAt
data.updates.gameAt=now-90000
await checkScope('game')
data.updates.steamAt=0
await checkScope('all')
delete data.updates.gameAt
delete data.updates.steamAt
data.updates.game=null
await controls.loadSteam()
assert.equal(nodes.gameBadge.textContent,'检查失败')
data.updates.checkedAt-=90000
await controls.loadSteam()
assert.equal(nodes.badge.textContent,'需重新检查')
draw(jit)
confirm=async()=>{draw({...jit,sha256:'b'.repeat(64)});return true}
const count=calls.length
await nodes.jitInstall.onclick()
assert.equal(calls.length,count)
assert.match(nodes.jitMsg.textContent,/重新确认/)
confirm=async()=>true
draw(jit)
response={rooms:[],engine:jit}
await nodes.jitInstall.onclick()
assert.equal(calls.at(-1)[1].body,'engine\ninstall\n3.5.0\n'+jit.sha256)
draw({...jit,busy:true,control:{id:'jit-1',canCancel:true}})
await nodes.jitCancel.onclick()
assert.equal(calls.at(-1)[1].body,'engine\ncancel\njit-1')
draw({...jit,busy:true,control:{id:'jit-2',canCancel:false}})
assert.equal(nodes.jitCancel.disabled,true)
globalThis.fetch=async()=>({status:403})
await controls.loadSteam()
assert.equal(nodes.steam.hidden,true)
console.log('SteamCMD UI OK')

// Run after the Vue production build with Playwright on NODE_PATH.
const {chromium}=require('playwright')
const fs=require('node:fs'),assert=require('node:assert/strict')
async function test(browser,scenario){
 const page=await browser.newPage({viewport:{width:390,height:810}})
 page.setDefaultTimeout(3500)
 const errors=[],posts=[]
 let worldPresets=[],presetRev=0
 let backupTasks=[],roomIssues=[],queueError=""
 let backupPlan={hours:0,keep:7,next:0,rev:'plan1'},backupLocked=false,backupMessage='',backupDamaged=false
 const planSubmissions=[]
 let snapshotStatus=200,roomsStatus=200
 let batchFixture=false,batchJob=null,cardJob=null
 const batchItems=[{id:'123',ready:true,name:'测试模组',manifest:'1',requires:['777']},{id:'777',ready:true,manifest:'1',name:'前置库'},{id:'999',ready:true,name:'临时模组',manifest:'1'}]
 let coverRequests=0,roomCache=true
 let clientQuery=false
 let keyConfigured=false
 let trendRequests=0
 let delayTrend=false
 let tasks=[],downloadCase='offline'
 let proxyTestBody='',savedProxy='',networkRev=0
 let scanned=false,score=null,scanCount=0
 page.on('dialog',async d=>{errors.push(d.message());await d.dismiss()})
 page.on('pageerror',e=>{console.log(e.message);errors.push(e.message)})
 page.on('console',m=>{
   const expected=/\/api\/(rooms|snapshot|steam)$/.test(m.location().url)&&/Failed to load resource.*(503|401|403)/.test(m.text())
   if(m.type()==='error'&&!expected)errors.push(m.text())
 })
 const room={id:1,rev:'abc',name:'松林小屋',phase:'',token:true,players:6,caves:true,port:10999,mode:'survival',jit:true,metrics:[]}
 const rooms=[room]
 const password='松"林\\123'
 let reads=0
 const csp=fs.readFileSync('crates/panel/src/main.rs','utf8').match(/Content-Security-Policy: ([^\\]+)/)[1]
 let holdSnapshot
 await page.route('**/*',async route=>{
  if(route.request().url()==='https://images.steamusercontent.com/fixture.png')
    return route.fulfill({contentType:'image/png',body:fs.readFileSync('packaging/fnos/ICON_256.PNG')})
  if(route.request().url()==='https://images.steamusercontent.com/broken.png')
    return route.fulfill({contentType:'image/png',body:'invalid'})
  const path=new URL(route.request().url()).pathname.slice('/app/dstpanel/'.length)
  const status=path==='api/snapshot'?snapshotStatus:path==='api/rooms'&&route.request().method()==='GET'?roomsStatus:200
  if(status!==200)return route.fulfill({status,contentType:'text/html',body:'Gateway unavailable'})
  if(path==='api/archive/upload')return route.fulfill({json:{key:'c'.repeat(32)}})
  if(path==='api/rooms'&&route.request().postData()?.startsWith('archive\n')){
    const [,id,,op,arg]=route.request().postData().split('\n')
    if(op!=='list')backupTasks.push(op)
    if(['lock','unlock','check'].includes(op)){
      assert.equal(arg,'a'.repeat(32))
      if(op==='check')backupMessage=backupDamaged?'备份校验未通过':'已检查，请查看备份记录中的导入状态'
      else backupLocked=op==='lock'
    }
    if(op==='schedule'||op==='repair'){
      planSubmissions.push(arg)
      const [hours,keep,rev]=arg.split(':')
      if(backupPlan.rev!==rev)return route.fulfill({json:{error:'计划版本已变化'}})
      backupPlan={hours:Number(hours),keep:Number(keep),rev:'saved'+planSubmissions.length,next:1700086400}
    }
    const schedule=id==='1'?backupPlan:{hours:3,keep:24,next:1700010800,rev:'new-room'}
    const importIssue=backupDamaged?'备份文件校验值不符，请勿恢复':'洞穴缺少有效索引或数字快照'
    return route.fulfill({json:{schedule,snapshots:[{number:'0000123',at:1700000000,bytes:1024}],items:[{id:'a'.repeat(32),at:1700000000,bytes:1024,caves:true,master:true,locked:backupLocked,damaged:backupDamaged,importIssue}],task:'',message:backupMessage,failed:backupDamaged}})
  }
  if(path==='api/rooms'&&route.request().postData()?.endsWith('\nhistory')){
    const points=Array.from({length:145},(_,i)=>[(144-i)*6,+(26+6*Math.sin(i/7)+i%4).toFixed(1),730112,99,1234,2])
    return route.fulfill({json:{history:{Master:points,Caves:points.map(p=>[p[0],+(p[1]/6).toFixed(1),480000,null,650,0])}}})
  }
  if(path==='api/steam/scan'){scanned=true;scanCount++;return route.fulfill({json:{busy:true}})}
  const checkedAt=scanned?Math.floor(Date.now()/1000):0
  if(path==='api/rooms'&&['password\n1\nabc','password\n2\nabc'].includes(route.request().postData())){
    reads++
    return route.fulfill({json:{password}})
  }
  const body=route.request().postData()
  if(path==='api/rooms'&&body?.startsWith('preset\n')){
    const [,op,...fields]=body.split('\n')
    if(op==='update'||op==='delete'){
      const [id,rev]=fields.splice(0,2)
      assert.equal(worldPresets.find(p=>p.id===id)?.rev,rev)
      worldPresets=worldPresets.filter(p=>p.id!==id)
    }
    if(op==='create'||op==='update'){
      assert.equal(fields.length,3)
      const [name,worldM,worldC]=fields
      worldPresets.unshift({id:'one',rev:String(++presetRev),name,worldM,worldC})
    }
    return route.fulfill({json:{protocol:1,presets:worldPresets}})
  }
  if(body==='schema\n123')return route.fulfill({json:{fields:[{key:'amount',label:'数量',default:1,options:[{label:'一',value:1},{label:'二',value:2}]}]}})
  if(body?.startsWith('tasks\n')){
    const [,action,mode,ids]=body.split('\n')
    if(action==='inspect')return route.fulfill({json:{row:tasks.find(t=>t.key===mode)}})
    posts.push(body)
    if(action==='submit'&&mode==='remove'){
      const entries=ids.split(',').map(part=>{
        const [id,manifest]=part.split(':')
        const pos=batchItems.findIndex(m=>m.id===id&&m.manifest===manifest)
        assert.notEqual(pos,-1,'移除前应绑定已确认的本地版本')
        const [item]=batchItems.splice(pos,1)
        return {id,manifest,name:item.name,state:'done',message:'已移除'}
      })
      const key='batch-remove'
      tasks.push({mode,key,id:entries[0].id,entries,state:'done',created:1700000001,message:'移除完成'})
      return route.fulfill({json:{protocol:1,accepted:true,key}})
    }
    if(action==='submit'){
      tasks=ids.split(',').map(id=>({key:'job'+id,id,mode,created:1700000000,message:'等待处理',state:'queued'}))
      if(batchFixture){
        for(const t of tasks){
          t.state=t.id==='777'?'failed':'done'
          t.message=t.id==='777'?'模拟下载失败':'已完成'
          if(t.state==='done')batchItems.find(m=>m.id===t.id).manifest='2'
        }
      }else if(downloadCase==='empty'||downloadCase==='installed')tasks=[]
      else Object.assign(tasks[0],{state:'waiting',approval:'approve'+ids,direct:downloadCase==='offline',dependencies:[{id:'777',name:'前置库',installed:true},{id:'888',name:'新前置',installed:false}]})
    }else if(action==='approve'||action==='clear'||action==='cancel')tasks=[]
    return route.fulfill({json:{workshop:{tasks}}})
  }
  if(batchFixture){
    if(body?.startsWith('catalog\ncheck\n'))return route.fulfill({json:{ticket:'batch-check'}})
    if(body==='catalog\npoll\nbatch-check')return route.fulfill({json:{rows:batchItems.map(m=>({...m,manifest:'2'}))}})
    if(body?.startsWith('catalog\nplan\n'))return route.fulfill({json:{ticket:'batch-'+body.split('\n')[2]}})
    if(body?.startsWith('catalog\npoll\nbatch-')){
      const id=body.split('-')[1]
      return route.fulfill({json:{plan:id,items:[{id,installed:true}]}})
    }
    if(body?.startsWith('workshop\nupgrade\n')){
      const id=body.split('\n')[2]
      batchJob={id,rootId:id,stage:id==='777'?'failed':'done',message:id==='777'?'模拟下载失败':'完成',update:true}
      if(batchJob.stage==='done')batchItems.find(m=>m.id===id).manifest='2'
    }
  }
  if(body==='catalog\ntrend\n1\n'){
    trendRequests++
    if(delayTrend)return route.fulfill({json:{ticket:'slow-hot'}})
  }
  if(body==='catalog\npoll\nslow-hot'){
    await new Promise(resolve=>setTimeout(resolve,900))
    return route.fulfill({json:{rows:[{id:'9999',name:'延迟热门'}],pages:1}})
  }
  if(body==='catalog\nsettings')return route.fulfill({json:{hasKey:keyConfigured}})
  if(body?.startsWith('catalog\ntest-proxy\n')){
    proxyTestBody=body
    return route.fulfill({json:{ticket:'proxy-test'}})
  }
  if(body==='catalog\npoll\nproxy-test')return route.fulfill({json:{ms:167}})
  if(body==='catalog\nnetwork'||body==='catalog\ndiagnose'||body?.startsWith('catalog\nconfigure\n')){
    if(body.startsWith('catalog\nconfigure\n')){
      const fields=body.split('\n')
      if(fields[2]!==String(networkRev))return route.fulfill({status:409,json:{error:'网络设置已被其他页面修改，请重新载入后再保存'}})
      savedProxy=fields[3]
      networkRev++
    }
    const done=body==='catalog\ndiagnose'
    return route.fulfill({json:{config:{rev:String(networkRev),proxy:savedProxy,proxyUser:savedProxy?'tester':'',hasProxyPassword:!!savedProxy,enabled:true,hasKey:true,interval:30,failover:true,dns:'smart'},running:false,services:[
      {label:'关键词 API',host:'api.steampowered.com',error:done?'DNS 域名解析失败':'',at:done?1788888888:0,nodes:[]},
      {label:'物品详情 API',host:'api.steampowered.com',route:'优选直连',ms:123,at:done?1788888888:0,nodes:[{ip:'192.0.2.1',ms:36,dns:'系统 DNS'}]}
    ]}})
  }
  if(body==='catalog\nprofile\n777')return route.fulfill({json:{cacheAge:23000,detail:{id:'777',description:'离线资料',tags:[],requires:[],complete:false},ticket:'offline777'}})
  if(body==='catalog\npoll\noffline777')return route.fulfill({status:409,json:{error:'网络不可用'}})
  if(body==='catalog\nrefresh-profile\n777')return route.fulfill({json:{ticket:'public777'}})
  if(body==='catalog\npoll\npublic777')return route.fulfill({json:{notice:'配置 Steam Web API Key 可查询评分和前置关系。',detail:{id:'777',description:'公开介绍',tags:[],complete:false,requires:[],subscriptions:0}}})
  if(body==='catalog\nprofile\n123'||body==='catalog\nprofile\n456')return route.fulfill({json:{ticket:'profile-'+body.split('\n')[2]}})
  if(body?.startsWith('catalog\npoll\nprofile-')){
    const id=body.split('-')[1]
    return route.fulfill({json:{detail:{id,name:id==='123'?'测试模组':'在线测试模组',image:'https://images.steamusercontent.com/fixture.png',author:'测试作者',created:1672360000,updated:1788888888,bytes:3145728,up:98,down:2,score:0.93,subscriptions:12568,tags:['all_clients_require_mod'],description:'[h1]模组说明[/h1]\n支持地面与洞穴。\n[list][*]启用前置模组[*]保存房间设置[/list]\n'+(id==='456'?'<img id="untrusted">':''),requires:['777'],complete:true}}})
  }
  if(body?.startsWith('catalog\nlocal\n')){
    if(roomCache)return route.fulfill({json:{cacheAge:60,rows:[
      {id:'123',name:'工坊名称 · 松林',image:'https://images.steamusercontent.com/fixture.png'},
      {id:'777',name:'离线前置',image:'https://images.steamusercontent.com/broken.png'}
    ],missing:[]}})
    return route.fulfill({json:{cacheAge:60,rows:[],missing:body.split('\n')[2].split(',')}})
  }
  if(body==='catalog\nlibrary\n123,777'){
    coverRequests++
    return route.fulfill({json:{ticket:'57'}})
  }
  if(body==='catalog\npoll\n57')return route.fulfill({json:{rows:[
    {id:'123',image:'https://images.steamusercontent.com/fixture.png',manifest:'123'},
    {id:'777',image:'https://images.steamusercontent.com/broken.png'}
  ]}})
  if(body==='catalog\nplan\n456')return route.fulfill({json:{ticket:downloadCase==='missing'?'55':downloadCase}})
  if(body==='catalog\npoll\nempty'||body==='catalog\npoll\ninstalled'){
    const deps=body.endsWith('installed')?[{id:'777',name:'前置库',installed:true}]:[]
    return route.fulfill({json:{plan:deps.length?'59':'58',items:[...deps,{id:'456',name:'在线测试模组',installed:false}]}})
  }
  if(body==='catalog\npoll\n55')return route.fulfill({json:{plan:'55',items:[{id:'777',name:'前置库',installed:true},{id:'888',name:'新前置',installed:false},{id:'456',name:'在线测试模组',installed:false}]}})
  if(body==='catalog\nplan\n123')return route.fulfill({json:{ticket:'56'}})
  if(body==='catalog\npoll\n56')return route.fulfill({json:{plan:'56',items:[{id:'888',name:'新前置',installed:false},{id:'123',name:'测试模组',installed:true}]}})
  if(body?.startsWith('catalog\n')&&!body.includes('poll'))clientQuery=body==='catalog\ncheck\n789'
  if(clientQuery&&body?.startsWith('catalog\npoll'))return route.fulfill({json:{rows:[],clientIds:['789'],pages:1}})
  if(body?.startsWith('catalog\n'))return route.fulfill({json:body.includes('poll')?{rows:[{id:'456',name:'在线测试模组',author:'测试作者',description:'模组介绍与使用说明'.repeat(24),bytes:16777216,updated:1788888888}],pages:2}:{ticket:'1'}})
  if(path==='api/rooms'&&route.request().method()==='POST')posts.push(route.request().postData())
  if(path==='api/rooms'&&body?.startsWith('commit\n'))return route.fulfill({json:{protocol:1,saved:true}})
  const data={'api/rooms':{rooms,workshop:batchFixture?{tasks,items:batchItems,steam:true,job:batchJob}:{tasks,items:[{id:'123',ready:true,name:'测试模组',requires:['777']},{id:'777',ready:true,name:'前置库'}],steam:true,job:cardJob},globalRev:'r1',starEngine:{sha256:'b'.repeat(64),installed:'1.2.2',version:'1.2.2',checkedAt},engine:{sha256:'a'.repeat(64),installed:'3.4.3',checkedAt,version:'3.4.3',autoUpdate:posts.includes('engine\nauto-on')},nextPort:11001,benchmark:{result:score}},'api/snapshot':{writable:true,available:8100000,cores:4,total:16777216,disk:450000000,load1:0.65,system:'1.2',cpu:'示例处理器',arch:'x86_64'},'api/steam':{updates:{checkedAt,steam:1794537082,game:27075230},version:'1794537082',installed:true,status:'',ld32:true,logs:[],game:{ready:true,task:'',logs:[],build:'26971990',version:'719123'}}}
  data['api/rooms'].roomIssues=roomIssues
  data['api/rooms'].workshop.queueError=queueError
  if(path==='api/snapshot' && holdSnapshot)await holdSnapshot
  if(data[path])return route.fulfill({json:data[path]})
  if(path==='icon.png')return route.fulfill({path:'packaging/fnos/ICON.PNG',contentType:'image/png'})
  if(/^world-icons\/[a-zA-Z0-9_]+\.png$/.test(path)&&fs.existsSync('web/'+path))return route.fulfill({path:'web/'+path,contentType:'image/png'})
  if(path.startsWith('world-icons/'))return route.fulfill({status:204})
  return route.fulfill({path:'frontend/dist/'+(path||'index.html'),headers:{'Content-Security-Policy':csp}})
 })
 await page.goto('http://192.0.2.10:5666/app/dstpanel/')
 const pick=async(label,name)=>{
   const field=page.locator('.n-select[aria-label="'+label+'"]:visible').first()
   await field.click()
   const menu=page.locator('.n-base-select-menu:visible').last()
   await menu.getByText(name,{exact:true}).click()
   await menu.waitFor({state:'hidden'})
 }
 const click=text=>page.getByText(text,{exact:true}).first().click()
 const trigger=page.locator('.drawer-trigger')
 const drawer=page.locator('dialog.nav-drawer')
 const nav=page.locator('#panel-nav')
 async function drawerClosed(){
   await drawer.waitFor({state:'hidden'})
   assert.equal(await trigger.getAttribute('aria-expanded'),'false')
   assert(!await nav.isVisible())
 }
 async function openDrawer(){
   await page.getByRole('button',{name:'打开导航'}).click()
   await drawer.waitFor()
   await drawer.evaluate(el=>Promise.allSettled(el.getAnimations({subtree:true}).map(a=>a.finished)))
   assert(await drawer.evaluate(el=>el.matches(':modal')&&el.contains(document.activeElement)))
   assert.equal(await trigger.getAttribute('aria-expanded'),'true')
 }
 async function choosePage(name){
   await openDrawer()
   await nav.getByRole('link',{name,exact:true}).click()
   await drawerClosed()
   await page.getByRole('heading',{level:1,name,exact:true}).waitFor()
 }
 async function checkNarrowHeader(){
   await trigger.waitFor()
   await drawerClosed()
   assert(await page.locator('header').evaluate(el=>{
     const title=el.querySelector('h1'),rect=title.getBoundingClientRect()
     const refresh=el.querySelector('button[aria-label="刷新"]').getBoundingClientRect()
     return el.getBoundingClientRect().top===0 && el.scrollWidth<=el.clientWidth+1 &&
       title.scrollWidth<=title.clientWidth+1 && rect.height<=parseFloat(getComputedStyle(title).lineHeight)+1 &&
       refresh.top<rect.bottom && refresh.bottom>rect.top && document.body.scrollWidth<=innerWidth
   }),'窄屏标题与刷新按钮应同排，页面不应横向溢出')
 }
 async function checkRefreshUI(){
   assert.equal(await page.locator('.page-content > footer').count(),0)
   assert.equal(await page.getByText(/本地状态刷新于|每 5 秒刷新|点击「检查全部更新」查询上游版本/).count(),0)
   assert(await page.locator('header').getByRole('button',{name:'刷新',exact:true}).isVisible())
 }
 await page.getByText(room.name).waitFor()
 await checkRefreshUI()
 if(scenario){
   const actions={page,room,rooms,click,pick,choosePage,refresh:page.getByRole('button',{name:'刷新',exact:true})}
   if(scenario==='archives'){
     rooms.push({...room,id:2,name:'测试二号',port:11001,caves:false})
     backupPlan={hours:3,keep:24,next:1700000800,rev:'plan1'}
     await page.setViewportSize({width:1180,height:820})
     await actions.refresh.click()
     await page.getByText('测试二号',{exact:true}).waitFor()
     await click('存档管理')
     await page.locator('.record').first().waitFor()
   }
   await require('./ux-'+scenario+'.cjs')(actions)
   assert.deepEqual(errors,[])
   await page.close()
   console.log('UX '+scenario+' OK')
   return
 }
 // Check a first launch in a phone-sized window before exercising desktop resizes.
 await checkNarrowHeader()
 await openDrawer()
 assert.equal(await drawer.locator('[aria-current="page"]').innerText(),'运行概览')
 await page.keyboard.press('Escape')
 await drawerClosed()
 await page.setViewportSize({width:1180,height:820})
 await page.locator('.nav-toggle').waitFor()
 roomIssues=[{id:31,message:'世界选项读取失败',active:true,phase:'running',rev:'mock31'}]
 await page.getByLabel('刷新',{exact:true}).click()
 const issue=page.locator('.room-issue')
 await issue.getByText('房间 #31 · 配置异常').waitFor()
 assert(await issue.getByText('世界选项读取失败').isVisible())
 assert(await page.getByText(room.name,{exact:true}).first().isVisible())
 await issue.getByRole('button',{name:'停止房间'}).click()
 await page.locator('.panel-confirm [data-cancel]').click()
 roomIssues=[]
 await page.getByLabel('刷新',{exact:true}).click()
 await issue.waitFor({state:'detached'})
 const project=page.locator('aside .project-link')
 assert.equal(await project.getAttribute('href'),'https://github.com/xbwsh/fnos-dst-panel')
 for(const [width,height] of [[1920,1080],[3840,2160],[2560,1440],[1536,864],[1366,768],[1180,820]]){
   await page.setViewportSize({width,height})
   const layout=await page.evaluate(()=>{
     const box=s=>document.querySelector(s).getBoundingClientRect()
     return [document.documentElement.scrollWidth<=innerWidth,Math.abs(box('header').right-innerWidth)<1,
       Math.abs(box('header').left-box('aside').right)<1,innerWidth-box('.rooms').right<=65,
       Math.abs(box('.app-credit').left+box('.app-credit').width/2-box('aside').width/2)<1]
   })
   assert.ok(layout.every(Boolean),width+' '+layout)
   if(process.env.PREVIEW&&[1920,3840].includes(width))await page.screenshot({path:'dist/overview-'+width+'.png'})
 }
 const toggle=page.locator('.nav-toggle')
 const checkSlide=async(collapsed)=>{
   const widths=await toggle.evaluate(async button=>{
     const aside=document.querySelector('aside'),main=document.querySelector('main')
     const sample=()=>[aside.getBoundingClientRect().width,main.getBoundingClientRect().left,document.documentElement.scrollWidth-innerWidth]
     const samples=[sample()]
     button.click()
     await new Promise(requestAnimationFrame)
     const slide=aside.getAnimations().find(a=>a.transitionProperty==='width')
     if(slide){
       slide.pause()
       slide.currentTime=slide.effect.getTiming().duration/2
       samples.push(sample())
       slide.finish()
     }
     samples.push(sample())
     return samples
   })
   assert.equal(widths.length,3)
   assert.equal(widths[0][0],collapsed?224:80)
   assert.ok(widths[1][0]>80&&widths[1][0]<224)
   assert.equal(widths[2][0],collapsed?80:224)
   assert.ok(widths.every(([w,left,overflow])=>w===left&&overflow===0))
   assert.equal(await toggle.getAttribute('aria-expanded'),String(!collapsed))
   await page.locator('aside').evaluate(el=>Promise.all(el.getAnimations({subtree:true}).map(a=>a.finished)))
 }
 await checkSlide(true)
 assert.ok(await project.isVisible())
 await checkSlide(false)
 await page.emulateMedia({reducedMotion:'reduce'})
 await page.getByLabel('收起导航').click()
 assert.equal((await page.locator('aside').boundingBox()).width,80)
 assert.equal(await page.locator('aside').evaluate(el=>el.getAnimations({subtree:true}).length),0)
 // A compact window should always show full labels, independent of desktop collapse.
 await page.setViewportSize({width:1024,height:1366})
 await checkNarrowHeader()
 await openDrawer()
 assert.equal(await drawer.locator('nav a').count(),8)
 assert(await drawer.locator('nav a span').evaluateAll(labels=>labels.every(el=>el.offsetWidth>0&&getComputedStyle(el).opacity==='1')))
 assert.equal(await drawer.evaluate(el=>el.getAnimations({subtree:true}).length),0)
 assert(await project.isVisible())
 await page.setViewportSize({width:1180,height:820})
 await toggle.waitFor()
 await drawer.waitFor({state:'hidden'})
 assert.equal(await toggle.getAttribute('aria-expanded'),'false')
 assert.equal((await page.locator('aside').boundingBox()).width,80)
 await page.getByLabel('展开导航').click()
 await page.emulateMedia({reducedMotion:'no-preference'})
 await page.setViewportSize({width:320,height:640})
 await checkNarrowHeader()
 await openDrawer()
 assert(await drawer.evaluate(el=>{
   const box=el.getBoundingClientRect()
   return Math.abs(box.left)<1 && box.right<innerWidth && el.scrollWidth<=el.clientWidth+1
 }))
 assert(await project.locator('span').evaluate(el=>el.offsetHeight<=parseFloat(getComputedStyle(el).lineHeight)+1),'GitHub 外链图标应与文字同行')
 await page.keyboard.press('Tab')
 assert(await drawer.evaluate(el=>el.contains(document.activeElement)))
 await page.keyboard.press('Escape')
 await drawerClosed()
 assert(await trigger.evaluate(el=>document.activeElement===el))
 await nav.locator('a').first().evaluate(el=>el.focus())
 assert(await trigger.evaluate(el=>document.activeElement===el),'关闭的抽屉不能获得焦点')
 await choosePage('运行概览')
 await openDrawer()
 await page.mouse.click(318,310)
 await drawerClosed()
 await page.setViewportSize({width:740,height:320})
 await openDrawer()
 const lastLink=nav.getByRole('link',{name:'网络优化'})
 await lastLink.scrollIntoViewIfNeeded()
 assert(await lastLink.evaluate(el=>{
   const rect=el.getBoundingClientRect()
   return rect.top>=0 && rect.bottom<=innerHeight && window.scrollY===0
 }))
 await drawer.getByRole('button',{name:'关闭导航'}).click()
 await drawerClosed()
 await page.setViewportSize({width:1180,height:820})
 await toggle.waitFor()
 async function checkFixedHeader(){
   const result=await page.evaluate(()=>{
     const pane=document.querySelector('.page-content')
     const head=document.querySelector('header')
     const top=head.getBoundingClientRect().top
     pane.scrollTop=pane.scrollHeight
     const bottom=head.getBoundingClientRect().bottom
     const ok=pane.scrollTop>0&&top>=0&&head.getBoundingClientRect().top===top&&window.scrollY===0&&
       bottom<=pane.getBoundingClientRect().top+1&&document.documentElement.scrollHeight<=innerHeight
     pane.scrollTop=0
     return ok
   })
   assert.ok(result,'only content below the header should scroll')
 }
 const playerCount=page.locator('.rooms .detail').filter({hasText:'在线玩家'}).locator('b').first()
 assert.equal(await playerCount.innerText(),'0 / 6')
 assert.equal(await page.locator('.direct code').innerText(),'192.0.2.10:10999')
 await page.evaluate(()=>Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:async text=>window.copiedText=text}}))
 await page.getByLabel('复制直连地址').click()
 assert.equal(await page.evaluate(()=>window.copiedText),'192.0.2.10:10999')
 await click('复制指令')
 assert.equal(await page.evaluate(()=>window.copiedText),'c_connect("192.0.2.10", 10999)')
 await page.evaluate(()=>{
   Object.defineProperty(navigator,'clipboard',{value:undefined})
   document.execCommand=op=>{window.copiedText=document.activeElement.value;return op==='copy'}
 })
 await page.getByLabel('复制直连地址').click()
 assert.equal(await page.evaluate(()=>window.copiedText),'192.0.2.10:10999')
 assert.equal(await page.locator('.copy-source').count(),0)
 assert.equal(await page.locator('.brand img').evaluate(el=>el.offsetWidth),48)
 assert.equal(await page.getByText('原版面板').count(),0)
 const radius=async(selector,px)=>{
   const value=await page.locator(selector).first().evaluate(el=>getComputedStyle(el).borderTopLeftRadius)
   assert.equal(value,px,selector)
 }
 await radius('.rooms article','16px')
 await radius('nav a','8px')
 await radius('.n-button','8px')
 await radius('.n-base-selection','8px')
 await radius('.rooms .badge','9999px')
 // Hold a real polling cycle long enough to see transient spinners and reflow.
 const refresh=page.getByRole('button',{name:'刷新',exact:true})
 const badge=page.locator('.rooms .badge').first()
 const alert=page.locator('.refresh-warning')
 async function refreshWithFailure(which){
   if(which==='rooms')roomsStatus=503
   else snapshotStatus=503
   await refresh.click()
   await alert.filter({hasText:which==='rooms'?/房间状态刷新失败，保留 \d+:\d+:\d+/:/设备信息刷新失败，保留 \d+:\d+:\d+/}).waitFor()
   await page.locator('header button[aria-busy="true"]').waitFor({state:'hidden'})
 }
 async function recoverRefresh(){
   roomsStatus=snapshotStatus=200
   await refresh.click()
   await alert.waitFor({state:'hidden'})
 }
 await refreshWithFailure('rooms')
 assert(await page.locator('.page-content').evaluate(e=>e.inert))
 assert(await page.getByText(room.name,{exact:true}).first().isVisible())
 await recoverRefresh()
 const spinner=badge.locator('.room-spinner')
 for(const [phase,label] of [['starting','开启中'],['failed','异常退出'],['starting','开启中'],['running','运行中'],['','已关闭']]){
   room.phase=phase
   await refresh.click()
   await badge.filter({hasText:label}).waitFor()
   if(phase==='starting'){
     assert.equal(await spinner.evaluate(el=>el.getAnimations()[0]?.playState),'running')
     await page.emulateMedia({reducedMotion:'reduce'})
     assert.equal(await spinner.evaluate(el=>el.getAnimations().length),0)
     await page.emulateMedia({reducedMotion:'no-preference'})
   }else assert.equal(await spinner.count(),0)
 }
 const toolbar=()=>page.locator('header').evaluate(header=>{
   const btn=header.querySelector('button[aria-label="刷新"]')
   return [header.querySelector('.n-base-selection').getBoundingClientRect().x,
           btn.getBoundingClientRect().width,btn.querySelectorAll('svg').length,
           btn.classList.contains('n-button--loading')]
 })
 assert.equal(reads,0)
 room.locked=true
 await refresh.click()
 await click('复制指令（含密码）')
 await page.waitForFunction(()=>window.copiedText.startsWith('c_connect'))
 assert.equal(await page.evaluate(()=>window.copiedText),'c_connect("192.0.2.10", 10999, '+JSON.stringify(password)+')')
 assert.equal(reads,1)
 const idle=await toolbar()
 assert.equal(idle[2],1,'only the refresh icon should be present')
 let release
 holdSnapshot=new Promise(resolve=>{release=resolve})
 await page.waitForRequest('**/api/snapshot',{timeout:8000})
 await page.waitForTimeout(400)
 const polling=await toolbar()
 const completed=page.waitForResponse("**/api/snapshot")
 release()
 assert.deepEqual(polling,idle,'background refresh must not change the toolbar')
 await completed
 await page.waitForLoadState('networkidle')
 holdSnapshot=new Promise(resolve=>{release=resolve})
 await refresh.click()
 await page.locator('header button[aria-busy=true]').waitFor()
 assert.deepEqual(await toolbar(),idle,'manual refresh must not change geometry')
 release()
 holdSnapshot=null
 await page.locator('header button[aria-busy=true]').waitFor({state:'detached'})
 await click('启动')
 await page.getByText('启动房间').first().waitFor()
 await radius('.n-dialog','16px')
 await click('取消')
 await click('编辑')
 await page.waitForFunction(()=>document.querySelector('#roomPass')?.value||Array.from(document.querySelectorAll('*')).some(e=>e.shadowRoot?.querySelector('#roomPass')?.value))
 const pass=page.locator('#roomPass')
 assert.equal(await pass.inputValue(),password)
 assert.equal(await pass.getAttribute('type'),'text')
 await page.getByLabel('隐藏房间密码').click()
 assert.equal(await pass.getAttribute('type'),'password')
 await page.getByLabel('显示房间密码').click()
 assert.equal(await pass.inputValue(),password)
 assert.equal(await page.locator('#removePass').count(),0)
 for(const selector of ['html','#roomFields','#worldGrid','#output','#gameHistory','#history','#globalDialog']){
   const style=await page.locator(selector).evaluate(el=>[getComputedStyle(el).scrollbarWidth,getComputedStyle(el,'::-webkit-scrollbar').display])
   assert.deepEqual(style,['none','none'],selector)
 }
 assert.equal(await page.locator('header small').count(),0)
 assert.match(await page.locator('aside .app-credit').innerText(),/^v[\d.]+ · 关东$/)
 const closeBox=await page.locator('#close').boundingBox()
 const iconBox=await page.locator('#close svg').boundingBox()
 for(const [axis,size] of [['x','width'],['y','height']]){
   assert.ok(Math.abs(closeBox[axis]+closeBox[size]/2-iconBox[axis]-iconBox[size]/2)<0.6)
 }
 await radius('#editor','16px')
 async function checkEditor(width,height){
   await page.setViewportSize({width,height})
   const dimensions=await page.locator('#roomFields').evaluate(el=>({
     page:document.documentElement.scrollHeight-innerHeight,
     form:el.scrollHeight-el.clientHeight,
     bottom:el.form.querySelector('#saveRoom').getBoundingClientRect().bottom,
     height:el.clientHeight
   }))
   console.log('editor',width,height,dimensions)
   assert.ok(dimensions.page<=1&&dimensions.bottom<=height&&dimensions.height>0)
   if(width>=1180)assert.ok(dimensions.form<=1)
   if(width===390)assert.ok(dimensions.form>0)
 }
 for(const [w,h] of [[1920,1080],[1440,900],[1366,768],[390,720],[1180,820]])await checkEditor(w,h)
 if(process.env.PREVIEW)await page.screenshot({path:'dist/editor-0.23.0.png'})
 await radius('.roomSection','12px')
 async function checkGuide(parent){
   await page.locator('#tokenGuideTitle').click()
   const steps=page.locator('#tokenSteps')
   await steps.scrollIntoViewIfNeeded()
   await steps.hover()
   const box=await steps.elementHandle()
   const offsets=async()=>[await page.evaluate(()=>window.scrollY),await page.locator(parent).evaluate(el=>el.scrollTop), (await page.locator('#tokenGuideTitle').boundingBox()).y]
   const before=await offsets()
   await page.mouse.wheel(0,1200)
   await page.waitForFunction(el=>el.scrollTop>0&&el.scrollTop+el.clientHeight>=el.scrollHeight-1,box)
   await page.mouse.wheel(0,500)
   await page.waitForTimeout(200)
   assert.deepEqual(await offsets(),before)
   await steps.focus()
   await page.keyboard.press('Home')
   await page.waitForFunction(el=>el.scrollTop===0,box)
   assert.deepEqual(await offsets(),before)
   await page.locator('#tokenGuideTitle').click()
 }
 await checkGuide('#roomFields')
 await radius('#roomName','8px')
 await radius('[data-field="runtimeEngine"] .n-base-selection','8px')
 assert.equal(await page.locator('select:visible').count(),0)
 await pick('运行引擎','StarveJIT')
 assert(await page.locator('#jitConflict').isHidden())
 assert.doesNotMatch(await page.locator('.jitSetting').innerText(),/璇儿/)
 assert.equal(await page.locator('#jitOptions').count(),0)
 assert(await page.locator('#fallbackLabel').isVisible())
 await pick('运行引擎','JIT2')
 assert.match(await page.locator('#jitConflict').innerText(),/「璇儿」模组与 JIT2 不兼容/)
 assert(await page.locator('#jitConflict').isVisible())
 assert.equal(await page.evaluate(()=>document.documentElement.scrollHeight-innerHeight),0)
 assert.ok(await page.locator('#saveRoom').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight))
 assert.equal(await page.locator('#jitFork,#jitReset,#jitOptions').count(),0)
 assert.match(await page.locator('#engineNote').innerText(),/引擎默认配置/)
 assert.equal(await page.locator('#roomName').inputValue(),room.name)
 await page.locator('#roomDesc').fill('未保存修改')
 await page.locator('#tabMods').click()
 const roomCards=page.locator('#modRows .roomModIdentity')
 await roomCards.first().getByText('工坊名称 · 松林').waitFor()
 await roomCards.first().locator('img').evaluate(img=>img.decode())
 await roomCards.last().locator('img').waitFor({state:'detached'})
 assert.match(await roomCards.last().innerText(),/离线前置/)
 assert.match(await roomCards.first().innerText(),/工坊 ID · 123/)
 roomCache=false
 const enableMod=id=>page.getByLabel('启用模组 '+id,{exact:true})
 assert.equal(await page.locator('#modSync').count(),0)
 assert.equal(await page.locator('#modRows .roomModEnable input').count(),2)
 await enableMod('123').check()
 await page.locator('#modRows button').first().click()
 await pick('数量','二')
 assert.equal(await page.locator('.optionGrid select').count(),1)
 assert.equal(await page.locator('.optionGrid select').inputValue(),'1')
 await enableMod('123').uncheck()
 assert(await page.locator('#includeMods').isHidden())
 await enableMod('123').check()
 if(process.env.WORLD_PREVIEW)await page.screenshot({path:'dist/shared-mods-0.23.0.png'})
 await page.locator('#tabM').click()
 await page.locator('.worldCard').first().waitFor()
 assert.equal(await page.evaluate(()=>document.documentElement.scrollHeight-innerHeight),0)
 const grid=page.locator('#worldGrid')
 const worldPicker=page.locator('.world-picker:visible').first()
 await worldPicker.click()
 await page.locator('.n-base-select-menu:visible').getByText('自动',{exact:true}).waitFor()
 assert.equal(await page.getByText('跟随预设',{exact:true}).count(),0)
 await page.keyboard.press('Escape')
 await page.locator('.n-base-select-menu:visible').waitFor({state:'hidden'})
 const nextValue=grid.locator('.worldStep button').nth(1)
 assert.equal((await worldPicker.innerText()).trim(),'自动')
 assert.ok(await nextValue.isDisabled())
 await grid.locator('.worldStep button').first().click()
 assert.equal((await worldPicker.innerText()).trim(),'无')
 assert.ok(await grid.locator('.worldStep button').first().isDisabled())
 await page.locator('#gotoReview').click()
 const presets=page.locator('.preset-library')
 await presets.getByText('已修改 1 项').waitFor()
 await presets.getByText('保存为预设').click()
 await presets.locator('input[placeholder*="预设名称"]').fill('无活动')
 await presets.getByText('保存预设',{exact:true}).click()
 await presets.getByText(/预设已保存/).waitFor()
 assert.equal(worldPresets[0].worldM,'specialevent=none')
 assert.equal(worldPresets[0].worldC,'')
 await page.locator('#tabM').click()
 await nextValue.click()
 assert.equal((await worldPicker.innerText()).trim(),'自动')
 await page.locator('#tabReview').click()
 await presets.getByText('已修改 0 项').waitFor()
 await pick('选择世界预设','无活动')
 await presets.getByText('应用',{exact:true}).click()
 await click('应用预设')
 await presets.getByText(/已应用到草稿/).waitFor()
 for(const width of [390,1180]){
   await page.setViewportSize({width,height:width===390?720:820})
   await page.waitForTimeout(250)
   assert(await presets.evaluate(el=>el.scrollWidth<=el.clientWidth+1))
   assert(await page.locator('#worldPanel').evaluate(el=>el.scrollWidth<=el.clientWidth+1))
   if(process.env.WORLD_PREVIEW)await page.screenshot({path:'dist/world-presets-0.23.0-'+width+'.png'})
 }
 const presetAction=async label=>{
   await presets.locator('[aria-label="管理所选预设"]').click()
   await page.locator('.n-dropdown-menu:visible').getByText(label,{exact:true}).click()
 }
 await presetAction('重命名')
 await presets.locator('input[placeholder*="预设名称"]').fill('安静世界')
 await click('确认重命名')
 await presets.getByText(/预设已重命名/).waitFor()
 assert.equal(worldPresets[0].name,'安静世界')
 assert.equal(worldPresets[0].worldM,'specialevent=none')
 await presetAction('用当前配置覆盖')
 await click('确认覆盖')
 await presets.getByText(/预设已更新/).waitFor()
 assert.equal(worldPresets[0].rev,'3')
 await presetAction('删除预设')
 await click('确认删除')
 await presets.getByText(/预设已删除/).waitFor()
 assert.equal(worldPresets.length,0)
 assert.equal((await worldPicker.innerText()).trim(),'无')
 await page.locator('#tabM').click()
 await nextValue.click()
 assert.equal((await worldPicker.innerText()).trim(),'自动')
 const checkWorld=async()=>{
   const layout=await grid.evaluate(el=>{
     const cards=Array.from(el.querySelectorAll('.worldCard'))
     const first=cards[0]
     return {
       columns:getComputedStyle(el).gridTemplateColumns.split(' ').length,
       width:first.offsetWidth,overflow:el.scrollWidth-el.clientWidth,
       clipped:cards.some(c=>c.scrollWidth>c.clientWidth+1||c.querySelector('.worldStep').offsetWidth>240)
     }
   })
   assert.equal(layout.overflow,0)
   assert.equal(layout.clipped,false)
   return layout
 }
 for(const [width,height,min] of [[390,720,1],[1366,768,2],[1920,1080,4],[2560,1440,6],[3840,2160,10]]){
   await page.setViewportSize({width,height})
   const layout=await checkWorld()
   console.log('world',width,layout)
   assert.ok(layout.columns>=min&&layout.width<400)
   if(width===1920){
     await page.locator('.worldCard img').first().evaluate(img=>img.decode())
     if(process.env.PREVIEW)await grid.screenshot({path:'dist/world-0.23.0.png'})
     await page.locator('#worldSearch').fill('season_start')
     await page.locator('#generation').click()
     await page.locator('#worldSearch').fill('season_start')
     assert.equal(await grid.locator('.worldCard').count(),1)
     assert.equal((await checkWorld()).width,layout.width)
     await page.locator('#worldSearch').fill('')
     await page.locator('#tabC').click()
     await page.locator('#generation').click()
     assert.equal((await checkWorld()).columns,layout.columns)
     await page.locator('#rules').click()
     assert.equal((await checkWorld()).columns,layout.columns)
     await page.locator('#tabM').click()
     await page.locator('#rules').click()
   }
 }
 await page.setViewportSize({width:1180,height:820})
 assert.ok(await grid.evaluate(el=>el.scrollHeight>el.clientHeight))
 await grid.hover()
 await page.mouse.wheel(0,300)
 await page.waitForFunction(el=>el.scrollTop>0,await grid.elementHandle())
 await grid.evaluate(el=>{el.scrollTop=0;el.querySelector('button:not(:disabled)').focus({preventScroll:true})})
 await page.keyboard.press('PageDown')
 await page.waitForFunction(el=>el.scrollTop>0,await grid.elementHandle())
 await page.keyboard.press('Home')
 await page.waitForFunction(el=>el.scrollTop===0,await grid.elementHandle())
 const cdp=await page.context().newCDPSession(page)
 await cdp.send('Emulation.setTouchEmulationEnabled',{enabled:true})
 const box=await grid.boundingBox()
 const finger={x:box.x+box.width/2,y:box.y+box.height*0.8}
 await cdp.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[finger]})
 for(let n=1;n<=6;n++)await cdp.send('Input.dispatchTouchEvent',{type:'touchMove',touchPoints:[{...finger,y:finger.y-n*15}]})
 await cdp.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
 await page.waitForFunction(el=>el.scrollTop>0,await grid.elementHandle())
 await cdp.send('Emulation.setTouchEmulationEnabled',{enabled:false})
 await cdp.detach()
 await grid.evaluate(el=>el.scrollTop=0)
 await radius('.worldCard','12px')
 await radius('.worldCard img','4px')
 await radius('.worldStep','8px')
 await radius('.worldStep button','0px')
 await page.locator('#worldReset').click()
 await page.locator('#question-title').waitFor()
 await page.keyboard.press('Escape')
 assert.ok(await page.locator('#worldPanel').isVisible())
 assert.equal(posts.length,0)
 await click('安装与更新')
 await page.locator('#steamRefresh').waitFor()
 const upstream=page.locator('#jitPanel .jitCredit a')
 await upstream.waitFor()
 assert.equal((await upstream.innerText()).trim(),'GitHub')
 assert.match(await page.locator('#jitPanel .jitCredit').innerText(),/DontStarveLuaJIT2 · 作者 fesil/)
 assert.equal(await upstream.getAttribute('target'),'_blank')
 await radius('#jitPanel .jitCredit a','8px')
 for(const [width,height] of [[390,720],[1180,820]]){
   await page.setViewportSize({width,height})
   await checkFixedHeader()
   assert.ok(await page.locator('#starPanel').evaluate(el=>el.scrollWidth<=el.clientWidth))
   const card=page.locator('#jitPanel')
   assert.ok(await card.evaluate(el=>el.scrollWidth<=el.clientWidth))
   if(process.env.PREVIEW)await card.screenshot({path:'dist/jit-card-0.23.0-'+width+'.png'})
 }
 assert.equal(await page.locator('#jitPanel .jitCredit a').getAttribute('href'),'https://github.com/fesily/DontStarveLuaJIT2')
 assert.match(await page.locator('#jitPanel .jitWarning').innerText(),/「璇儿」模组与 JIT2 不兼容/)
 assert.doesNotMatch(await page.locator('#starPanel').innerText(),/璇儿/)

 await page.getByText('1 项可更新',{exact:true}).waitFor({timeout:10000})
 await checkRefreshUI()
 assert(await page.getByRole('button',{name:'检查全部更新',exact:true}).isVisible())
 assert.equal(scanCount,1)
 await page.locator('#region').evaluate(el=>el.closest('details').open=true)
 await pick('下载地区','Steam 自动')
 assert.match(await page.locator('#regionNote').innerText(),/由 Steam/)
 await pick('下载地区','国内优先（实验）')
 await page.locator('#region').evaluate(el=>el.closest('details').open=false)

 const auto=page.locator('#jitAuto')
 await auto.click()
 await page.locator('#question-title').waitFor()
 assert.equal(await auto.isChecked(),false)
 assert.ok(await page.locator('[data-cancel]').evaluate(el=>el===document.activeElement))
 await page.keyboard.press('Escape')
 assert.equal(await auto.isChecked(),false)
 assert.ok(await auto.evaluate(el=>el.getRootNode().activeElement===el))
 assert.equal(posts.length,0)
 await auto.click()
 await auto.evaluate(el=>{el.checked=true;el.dispatchEvent(new Event('change'))})
 await click('开启自动更新')
 await page.waitForFunction(()=>document.querySelector('dialog.panel-confirm').open===false)
 assert.deepEqual(posts,['engine\nauto-on'])
 await page.locator('#jitPanel .settings summary').click()
 await page.locator('#jitRemove').click()
 await page.mouse.click(5,5)
 assert.equal(posts.length,1)
 await click('运行概览')
 await page.locator('#tabRoom').click()
 assert.equal(await page.locator('#roomDesc').inputValue(),'未保存修改')
 await page.locator('#discard').click()
 await click('放弃修改')
 await click('新建房间')
 assert.match(await page.locator('#portNote').textContent(),/11001/)
 await page.locator('#discard').click()
 await page.getByRole('button',{name:/全局令牌/}).click()
 await radius('#globalDialog','16px')
 await checkGuide('#globalDialog')
 await page.setViewportSize({width:390,height:720})
 await checkGuide('#globalDialog')
 await page.setViewportSize({width:1180,height:820})
 await page.locator('#clearGlobal').click()
 await page.locator('#question-title').waitFor()
 await page.keyboard.press('Escape')
 assert.ok(await page.locator('#globalDialog').isVisible())
 assert.equal(posts.length,1)
 await page.locator('#cancelGlobal').click()
 await click('安装与更新')
 await page.locator('#steamRefresh').waitFor()
 await page.waitForLoadState('networkidle')
 assert.equal(scanCount,1)
 await page.locator('#scanAll').click()
 await page.getByText('1 项可更新',{exact:true}).waitFor({timeout:10000})
 assert.equal(await page.locator('#gameRemote').innerText(),'27075230')
 assert.equal(await page.locator('#badge').innerText(),'已是最新')
 assert.equal(await page.locator('#gameInstall').innerText(),'立即更新')
 for(const key of ['game','steam','jit','star'])assert.equal(await page.locator('#'+key+'Refresh').innerText(),'检查更新')
 assert(posts.includes('engine\nstarvejit\nrefresh'))
 assert.equal(await page.locator('#jitInstall').isVisible(),false)
 assert.equal(await page.locator('#install').isVisible(),false)
 for(const key of ['steam','game']){
   const sent=page.waitForRequest(req=>req.url().endsWith('/steam/scan')&&req.headers()['x-dst-component']===key)
   await page.locator('#'+key+'Refresh').click()
   await sent
 }
 await page.locator('#jitPanel .settings summary').click()
 assert.equal(await page.locator('nav a').count(),8)
 await click('性能中心')
 await page.getByText('示例处理器').waitFor()
 assert.deepEqual(await page.locator('.sections a').allTextContents(),['设备信息','实时监控'])
 assert.equal(await page.locator('.sections .chosen').textContent(),'设备信息')
 assert.equal(await page.getByText(/开服评估|开服配置模拟器|综合试载建议/).count(),0)
 await radius('.device-stats article','16px')
 assert.equal(await page.locator('aside .app-credit').isVisible(),true)
 score={single:100,multi:390,workers:4,at:100,readUs:200,writeUs:3200}
 await page.getByLabel('刷新',{exact:true}).click()
 await page.getByText(/已记录本次结果/).waitFor()
 score={...score,single:120,at:200}
 await page.getByLabel('刷新',{exact:true}).click()
 await page.getByText(/单线程吞吐量 \+20/).waitFor()
 await page.locator('.sections').getByText('实时监控').click()
 await page.getByLabel('监控房间').waitFor()
 await page.evaluate(()=>location.hash='/device')
 await page.getByText('系统与处理器').waitFor()
 await page.evaluate(()=>location.hash='/performance?tab=assess')
 await page.getByText('系统与处理器').waitFor()
 await page.emulateMedia({colorScheme:'dark'})
 await page.locator('.shell.dark').waitFor()
 await page.setViewportSize({width:390,height:820})
 await checkNarrowHeader()
 await choosePage('运行概览')
 await radius('.rooms article','16px')
 assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
 Object.assign(room,{phase:'running',masterVm:'LuaJIT 已开启',cavesVm:'LuaJIT 已关闭'})
 await page.getByLabel('刷新',{exact:true}).click()
 await page.getByText('LuaJIT 已开启',{exact:true}).waitFor()
 await page.getByText('LuaJIT 已关闭',{exact:true}).waitFor()
 assert.equal(await playerCount.innerText(),'同步中 / 6')
 for(const count of [0,2]){
   room.online=count
   await page.getByLabel('刷新',{exact:true}).click()
   await page.locator('.rooms').getByText(count+' / 6',{exact:true}).waitFor()
 }
 await radius('.rooms .n-button','8px')
 await click('重启')
 assert.ok(await page.locator('.panel-confirm').evaluate(el=>el.scrollWidth<=el.clientWidth&&el.getBoundingClientRect().right<=innerWidth))
 await click('取消')
 await click('停止')
 await click('取消')
 Object.assign(room,{reverted:true,fallbackReason:'洞穴启动失败'})
 await page.getByLabel('刷新',{exact:true}).click()
 await page.getByText(/洞穴启动失败/).waitFor()
 assert.equal(await page.locator('.detail').getByText('原版 Lua',{exact:true}).count(),2)
 await click('性能详情')
 await page.getByLabel('监控房间').waitFor()
 assert.match(await page.getByLabel('监控房间').innerText(),/松林小屋/)
 assert.ok(page.url().includes('tab=monitor'))
 assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
 const main={world:'Master',cpu:32,rss:730112,entities:1234,speed:99,samples:20,slow:0,sampleState:'ok',day:28,season:'winter',period:'dusk',online:2,consoleAge:2,validAge:2,clockAge:2,rosterAge:2}
 const cave={...main,world:'Caves',online:0,speed:null,cpu:5,rss:480000,entities:650,samples:0,sampleState:'empty',validAge:null}
 Object.assign(room,{reverted:false,metrics:[main,cave],uptime:8520,cpu:37,rss:1210112})
 await refresh.click()
 await page.getByText('无人在线',{exact:true}).waitFor()
 await page.getByText('流畅',{exact:true}).waitFor()
 await page.locator('.worlds canvas').first().waitFor()
 await checkFixedHeader()
 assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
 await page.setViewportSize({width:1440,height:1000})
 await page.emulateMedia({colorScheme:'light'})
 await page.locator('.shell:not(.dark)').waitFor()
 await page.waitForTimeout(350)
 await checkFixedHeader()
 if(process.env.PREVIEW)await page.screenshot({path:'dist/monitor-0.23.0.png',fullPage:true})
 for(const n of ['5','15','30','60'])await pick('趋势时间范围','最近 '+n+' 分钟')
 for(const i of ['CPU 趋势','内存趋势','模拟速度趋势','实体趋势','玩家趋势'])await pick('趋势指标',i)
 await page.getByText('玩家峰值 2 人').waitFor()
 await page.locator('.diagnosis summary').last().click()
 for(const [state,text] of [['timer','计时接口异常'],['timeout','计时采样超时'],['console','控制台未响应'],['paused','已暂停'],['stalled','模拟未推进']]){
   cave.sampleState=state
   await refresh.click()
   await page.locator('.worlds .badge').filter({hasText:text}).waitFor()
 }
 await pick('趋势指标','CPU 趋势')
 await page.getByText('CPU峰值 5.8%').waitFor()
 await page.setViewportSize({width:390,height:820})
 rooms.push({...room,id:2,name:'测试二号',port:11001,caves:false})
 await choosePage('运行概览')
 await page.getByLabel('刷新',{exact:true}).click()
 await page.getByText('192.0.2.10:11001',{exact:true}).waitFor()
 assert.deepEqual(await page.locator('.direct code').allTextContents(),['192.0.2.10:10999','192.0.2.10:11001'])
 await choosePage('存档管理')
 const archive=page.locator('.archives')
 await archive.getByText('地面 + 洞穴',{exact:true}).first().waitFor()
 await archive.getByText(/仅打包.*洞穴缺少有效索引或数字快照/).first().waitFor()
 assert.match(await archive.locator('a[download]').getAttribute('href'),/backup\/1\/a{32}$/)
 assert(await archive.getByRole('button',{name:'恢复'}).first().isDisabled())
 await archive.getByText('游戏回档',{exact:true}).first().click()
 await archive.getByText(/地面快照 #0000123/).waitFor()
 await archive.getByRole('button',{name:'游戏回档'}).click()
 await page.getByText('提交回档',{exact:true}).waitFor()
 await page.keyboard.press('Escape')
 await archive.getByText(/本地备份 ·/).first().click()
 room.phase=''
 await page.getByLabel('刷新',{exact:true}).click()
 await archive.getByText('恢复',{exact:true}).first().click()
 await page.getByText('确认恢复',{exact:true}).waitFor()
 await page.keyboard.press('Escape')
 assert.equal(backupTasks.length,0)
 await archive.getByText('立即备份',{exact:true}).click()
 await page.waitForTimeout(250)
 assert.deepEqual(backupTasks,['create'])
 await archive.getByText('按来源查看空间占用',{exact:true}).click()
 await archive.locator('.usage dd').getByText('1 KiB',{exact:true}).waitFor()
 const record=archive.locator('.record').first()
 await record.getByText('锁定',{exact:true}).click()
 await record.getByText('已锁定',{exact:true}).waitFor()
 assert(await record.getByRole('button',{name:'更多备份操作',exact:true}).isDisabled())
 await record.getByText('解锁',{exact:true}).click()
 await page.getByText('确认解锁',{exact:true}).waitFor()
 await page.keyboard.press('Escape')
 assert.equal(backupLocked,true)
 await record.getByText('解锁',{exact:true}).click()
 await click('确认解锁')
 await record.getByText('锁定',{exact:true}).waitFor()
 assert(await record.getByRole('button',{name:'更多备份操作',exact:true}).isEnabled())
 backupDamaged=true
 await record.getByText('校验备份',{exact:true}).click()
 await record.getByText(/备份校验失败/).waitFor()
 assert(await record.getByRole('button',{name:'恢复',exact:true}).isDisabled())
 await archive.locator('[role="status"].warn').filter({hasText:'备份校验未通过'}).waitFor()
 backupDamaged=false
 await record.getByText('校验备份',{exact:true}).click()
 await archive.getByText('已检查，请查看备份记录中的导入状态',{exact:true}).waitFor()
 await archive.getByText('定时备份',{exact:true}).first().click()
 await pick('备份间隔','每 6 小时')
 await pick('保留数量','24 份')
 await archive.getByText('保存计划',{exact:true}).click()
 await archive.getByText('备份计划已保存。',{exact:true}).waitFor()
 assert.deepEqual(planSubmissions,['6:24:plan1'])
 // A poll must not silently move the draft to another administrator's revision.
 await pick('备份间隔','每 1 小时')
 backupPlan={hours:12,keep:30,next:1700000800,rev:'changed'}
 await archive.getByText('刷新列表',{exact:true}).click()
 await archive.getByText(/计划已在其他页面更改/).waitFor()
 assert(await archive.getByRole('button',{name:'保存计划'}).isDisabled())
 await archive.getByText('载入最新计划',{exact:true}).click()
 await click('放弃修改')
 await archive.locator('.settings').getByText('30 份',{exact:true}).waitFor()
 // A concurrent save after the last poll also preserves the local draft.
 await pick('备份间隔','每 3 小时')
 backupPlan={hours:6,keep:30,next:1700000800,rev:'changed-again'}
 await archive.getByText('保存计划',{exact:true}).click()
 await archive.getByText(/计划已在其他页面更改/).waitFor()
 assert.equal(planSubmissions.at(-1),'3:30:changed')
 await archive.getByText('载入最新计划',{exact:true}).click()
 await click('放弃修改')
 backupPlan={hours:3,keep:24,next:0,rev:'unreadable',error:'备份计划无法读取，已暂停定时备份。请检查文件权限或磁盘状态',repairable:false}
 await archive.getByText('刷新列表',{exact:true}).click()
 await archive.getByText(/请检查文件权限或磁盘状态/).waitFor()
 assert.equal(await archive.getByRole('button',{name:'重建计划'}).count(),0)
 backupPlan={hours:3,keep:24,next:0,rev:'damaged',error:'备份计划损坏，已暂停定时备份',repairable:true}
 await archive.getByText('刷新列表',{exact:true}).click()
 await archive.getByText(/备份计划损坏.*已暂停定时备份/).waitFor()
 await archive.getByText('重建计划',{exact:true}).click()
 await page.getByText('确认重建',{exact:true}).waitFor()
 await page.keyboard.press('Escape')
 assert.equal(planSubmissions.length,2)
 await archive.getByText('重建计划',{exact:true}).click()
 await click('确认重建')
 await archive.getByText('备份计划已重建。',{exact:true}).waitFor()
 assert.equal(planSubmissions.at(-1),'3:24:damaged')
 await archive.getByText('每 3 小时 · 保留 24 份',{exact:true}).waitFor()
 const planLayout=()=>archive.locator('.backup-plan').evaluate(panel=>{
  const settings=panel.querySelector('.settings')
  const menu=settings.querySelector('.n-select')
  return settings.clientWidth>panel.clientWidth*.75 && menu.clientWidth>=130 &&
    menu.clientHeight>=24 && menu.clientHeight<=52 && panel.scrollWidth<=panel.clientWidth+1
 })
 assert(await planLayout(),'计划表单应在标题下方单独占一行，选择框使用标准高度')
 if(process.env.BACKUP_PREVIEW){
  const old=page.viewportSize()
  await page.setViewportSize({width:1440,height:1100})
  await page.waitForTimeout(400)
  await archive.screenshot({path:'dist/backup-plan-0.23.0.png',animations:'disabled'})
  await page.setViewportSize(old)
 }
 await pick('保留数量','1 份')
 await archive.getByText('保存计划',{exact:true}).click()
 await page.getByText('确认减少',{exact:true}).waitFor()
 await page.keyboard.press('Escape')
 assert.equal(planSubmissions.length,3)
 await pick('保留数量','24 份')
 await archive.getByText('导入与迁移',{exact:true}).click()
 await pick('来源房间','测试二号')
 await archive.getByText('复制到当前房间',{exact:true}).click()
 await page.getByText('复制备份',{exact:true}).click()
 await archive.getByText('备份记录',{exact:true}).waitFor()
 await archive.getByText('导入与迁移',{exact:true}).click()
 await archive.locator('input[type=file]').setInputFiles({name:'world.zip',mimeType:'application/zip',buffer:Buffer.from('fixture')})
 await archive.getByText('备份记录',{exact:true}).waitFor()
 assert.deepEqual(backupTasks,['create','lock','unlock','check','check','schedule','schedule','repair','migrate','import'])
 await page.setViewportSize({width:390,height:720})
 await page.waitForTimeout(300)
 assert(await archive.evaluate(e=>e.scrollWidth<=e.clientWidth+1))
 await archive.getByText('定时备份',{exact:true}).first().click()
 await archive.locator('.backup-plan').waitFor()
 await page.waitForTimeout(300)
 assert(await planLayout(),'移动端备份设置及下拉框尺寸异常')
 if(process.env.BACKUP_PREVIEW){
  await archive.evaluate(el=>el.scrollIntoView({block:'start'}))
  await page.waitForTimeout(300)
  await page.screenshot({path:'dist/backup-mobile-0.23.0.png',animations:'disabled'})
 }
 if(process.env.DRAWER_PREVIEW){
  backupMessage=''
  backupPlan={hours:3,keep:24,next:Math.floor(Date.now()/1000)+10800,rev:'drawer-preview'}
  await page.setViewportSize({width:390,height:810})
  await archive.getByText('刷新列表',{exact:true}).click()
  await archive.locator('.summary [role=status]').waitFor({state:'hidden'})
  await archive.getByText('每 3 小时 · 保留 24 份',{exact:true}).waitFor()
  await page.locator('.page-content').evaluate(el=>el.scrollTop=0)
  await page.mouse.move(389,0)
  await page.screenshot({path:'dist/drawer-closed-0.23.0.png',animations:'disabled'})
  await openDrawer()
  await drawer.locator('.brand img').evaluate(img=>img.decode())
  await page.screenshot({path:'dist/drawer-open-0.23.0.png',animations:'disabled'})
  await page.keyboard.press('Escape')
  await drawerClosed()
 }
 await page.setViewportSize({width:1180,height:820})
 room.phase='running'
 room.modsM=['123']
 await page.getByLabel('刷新',{exact:true}).click()
 await click('模组管理')
 const libraryTab=()=>page.locator('.mod-tabs').getByText(/模组库 ·/).first().click()
 const workshopTab=()=>page.locator('.mod-tabs').getByText('创意工坊',{exact:true}).click()
 await page.getByText('发现模组',{exact:true}).waitFor()
 assert(!await page.locator('.mod-library').isVisible())
 assert.equal(coverRequests,0)
 await libraryTab()
 await page.getByText('测试模组',{exact:true}).waitFor()
 const cover=page.locator('.mod-row').first().locator('.mod-cover img')
 await cover.waitFor()
 await cover.evaluate(img=>img.decode())
 await page.locator('.mod-cover').last().scrollIntoViewIfNeeded()
 await page.locator('.mod-cover').last().locator('svg').waitFor({state:'attached'})
 assert.equal(await page.locator('.mod-cover img').count(),1)
 assert.equal(await page.locator('.mod-row .mod-status').first().innerText(),'待检查')
 const initialViewport=page.viewportSize()
 for(const width of [390,820,1180,1366,1920,3840]){
   await page.setViewportSize({width,height:820})
   const aligned=await page.locator('.mod-row').evaluateAll(rows=>{
     const center=el=>{const b=el.getBoundingClientRect();return b.y+b.height/2}
     const column=selector=>rows[0].querySelector(selector).getBoundingClientRect().x
     return rows.every((row,i)=>{
       const usage=row.querySelector('.mod-usage'),status=row.querySelector('.mod-status')
       const actions=row.querySelector('.mod-actions'),buttons=actions.querySelectorAll('button')
       const reference=usage.querySelector('small'),original=reference.textContent
       if(i)reference.textContent='已引用 · 松林小屋、地面和洞穴长期生存服务器、临时测试房间'
       const ok=row.scrollWidth<=row.clientWidth+1&&Math.abs(center(usage)-center(status))<=1&&
         status.getBoundingClientRect().x===column('.mod-status')&&
         actions.getBoundingClientRect().x===column('.mod-actions')&&
         [...buttons].every(b=>Math.abs(center(b)-center(actions))<=1)&&
         (row.clientWidth<=500||Math.abs(center(status)-center(actions))<=1)
       reference.textContent=original
       return ok
     })
   })
   assert(aligned,'模组库对齐 '+width)
   const rect=await cover.boundingBox()
   assert.equal(rect.width,width===390?56:72)
   assert.equal(rect.height,rect.width)
   if(width===1366&&process.env.MOD_PREVIEW)await page.locator('.workshop').last().screenshot({path:'dist/mod-library-preview.png'})
 }
 await page.setViewportSize(initialViewport)
 assert.equal(coverRequests,1)
 const filterMods=text=>page.locator('.filter-list button').filter({hasText:text}).click()
 const selectMod=id=>page.locator('.mod-row .n-checkbox[aria-label="选择模组 '+id+'"]').click()
 const modRows=page.locator('.mod-row')
 await filterMods(/^已启用/)
 assert.equal(await modRows.count(),1)
 assert.match(await modRows.first().locator('.mod-usage').innerText(),/已启用[\s\S]+旧配置 · 仅地面/)
 await filterMods(/^缺少前置/)
 assert.equal(await modRows.count(),1)
 await filterMods(/^未使用/)
 assert.equal(await modRows.count(),1)
 await selectMod('777')
 assert.equal(await page.getByLabel('操作世界').count(),0)
 assert(await page.getByRole('button',{name:'批量启用'}).isDisabled())
 await filterMods(/^全部/)
 assert.equal(await page.getByText('已选 1 项',{exact:true}).count(),0)
 await page.locator('.bulk-select .n-checkbox').click()
 await page.getByText('已选 2 项',{exact:true}).waitFor()
 await refreshWithFailure('rooms')
 assert.equal(await page.getByText('已选 2 项',{exact:true}).count(),1)
 await recoverRefresh()
 const batchAction=async name=>{
   const bar=page.locator('.bulk')
   const mobile=bar.getByText('批量操作',{exact:true})
   if(await mobile.isVisible())await mobile.click()
   else if(name.startsWith('批量移除'))await bar.getByText('更多',{exact:true}).click()
   else return bar.getByText(name,{exact:true}).click()
   await page.locator('.n-dropdown-menu:visible').getByText(name,{exact:true}).click()
 }
 await batchAction('批量移除 · 1')
 assert.match(await page.locator('#question-body').innerText(),/跳过 1/)
 assert.equal((await page.locator('#question-body').innerText()).split('\n')[1],'前置库（777）')
 assert.match(await page.locator('#question-body').innerText(),/以下模组依赖[\s\S]+测试模组（123）/)
 await page.keyboard.press('Escape')
 await click('取消选择')
 await page.locator('.mod-name').last().click()
 await page.getByText('离线资料',{exact:true}).waitFor()
 await page.getByText(/刷新失败，保留上次资料/).waitFor()
 assert.match(errors.pop()||'',/409 \(Conflict\)/)
 await click('刷新资料')
 await page.getByText('公开介绍',{exact:true}).waitFor()
 assert.deepEqual(await page.locator('.profile dd').allInnerTexts(),['—','—','0'])
 await page.keyboard.press('Escape')
 await page.locator('.profile').waitFor({state:'hidden'})
 if(process.env.MOD_PREVIEW){
   await page.setViewportSize({width:1366,height:900})
   await page.screenshot({path:'dist/mod-tabs-preview.png'})
 }
 await cover.click()
 const profile=page.locator('.profile')
 await profile.getByText('98.0%',{exact:true}).waitFor()
 assert.match(await profile.innerText(),/4.65/)
 assert.equal(await profile.locator('#untrusted').count(),0)
 assert.match(await profile.locator('.dependency').innerText(),/已安装/)
 assert.match(await profile.innerText(),/支持地面与洞穴/)
 assert.equal(await page.locator('.n-drawer-footer a').getAttribute('href'),'https://steamcommunity.com/sharedfiles/filedetails/?id=123')
 if(process.env.MOD_PREVIEW){
   await page.screenshot({path:'dist/mod-drawer-desktop.png'})
   await page.locator('.n-drawer').screenshot({path:'dist/mod-detail-preview.png'})
   await page.setViewportSize(initialViewport)
 }
 await profile.locator('.identity img').click()
 await page.locator('.n-image-preview-container').waitFor()
 await page.keyboard.press('Escape')
 await page.locator('.n-image-preview-container').waitFor({state:'hidden'})
 await click('在模组库查看')
 await profile.waitFor({state:'hidden'})
 assert.equal(await page.locator('.mod-library .filter-mods input').inputValue(),'123')
 await page.locator('.mod-library .filter-mods input').fill('')
 await workshopTab()
 await page.getByText('配置 Steam Web API Key',{exact:true}).waitFor()
 assert.equal(await page.locator('.workshop .n-select[aria-label="工坊排序"]').count(),0)
 assert(await page.getByRole('button',{name:'查询详情'}).isDisabled())
 await page.locator('.workshop input').first().fill('789')
 await click('查询详情')
 await page.getByText(/该模组仅供客户端使用/).waitFor()
 assert.equal(await page.getByRole('button',{name:'下载模组'}).count(),0)
 await page.locator('.workshop input').first().fill('456')
 await click('查询详情')
 await page.getByText('在线测试模组',{exact:true}).waitFor()
 assert.equal(trendRequests,0)
 keyConfigured=true
 await page.locator('.catalog-open').click()
 await profile.getByText('98.0%',{exact:true}).waitFor()
 await page.locator('.n-drawer-footer button').click()
 await page.locator('#question-title').waitFor()
 assert.match(await page.locator('#question-title').innerText(),/未能检查前置/)
 await page.keyboard.press('Escape')
 tasks=[]
 await click('网络设置与诊断')
 await click('检测 NAS 网络')
 await page.getByText(/DNS 域名解析失败/).waitFor()
 await page.getByText(/优选直连/).waitFor()
 const settings=page.locator('.network .settings')
 const removeKey=settings.getByRole('checkbox',{name:'移除已保存的密钥'})
 const apiKey=settings.locator('input[type="password"]')
 await removeKey.click()
 assert(await apiKey.isDisabled())
 assert(await settings.getByText('待移除',{exact:true}).isVisible())
 await removeKey.click()
 await apiKey.fill('replacement')
 await removeKey.dispatchEvent('click')
 assert.equal(await removeKey.getAttribute('aria-checked'),'false')
 assert.equal(await apiKey.inputValue(),'replacement')
 await apiKey.fill('')
 const proxy=settings.getByLabel('代理主机')
 await proxy.evaluate(e=>{
   const clipboardData=new DataTransfer()
   clipboardData.setData('text/plain','socks5h://tester:p%40%3A%2540@localhost:1080')
   e.dispatchEvent(new ClipboardEvent('paste',{clipboardData,bubbles:true,cancelable:true}))
 })
 assert.equal(await proxy.inputValue(),'localhost')
 assert.equal(await settings.getByLabel('代理端口').inputValue(),'1080')
 const proxyPass=settings.getByLabel('代理密码')
 assert.equal(await proxyPass.inputValue(),'p@:%40')
 assert.equal(await proxyPass.getAttribute('type'),'password')
 await refreshWithFailure('snapshot')
 assert.equal(await proxy.inputValue(),'localhost')
 await recoverRefresh()
 assert.equal(await proxyPass.inputValue(),'p@:%40')
 assert(await settings.getByText('由代理解析域名').isVisible())
 await click('测试连接')
 await settings.getByText(/连接成功 · 167 ms/).waitFor()
 assert.equal(savedProxy,'')
 assert.equal(proxyTestBody.split('\n')[2],'socks5h://localhost:1080')
 assert.deepEqual(JSON.parse(proxyTestBody.split('\n')[3]),{user:'tester',password:'p@:%40'})
 await click('保存网络设置')
 await page.getByText(/已保存。下一次/).waitFor()
 assert.equal(await proxyPass.inputValue(),'')
 await click('测试连接')
 await settings.getByText(/连接成功 · 167 ms/).waitFor()
 assert.equal(JSON.parse(proxyTestBody.split('\n')[3]).password,null)
 // A stale page must not clear another administrator's proxy credentials.
 await proxy.fill('draft.test')
 await proxyPass.fill('unsaved')
 networkRev++
 await click('保存网络设置')
 await page.getByText(/其他页面已修改网络设置/).waitFor()
 assert.match(errors.pop()||'',/409 \(Conflict\)/)
 assert.equal(savedProxy,'socks5h://localhost:1080')
 assert.equal(await proxy.inputValue(),'draft.test')
 assert.equal(await proxyPass.inputValue(),'unsaved')
 assert(await settings.getByRole('button',{name:'保存网络设置'}).isDisabled())
 await click('重新载入设置')
 await page.locator('#question-title').waitFor()
 await page.keyboard.press('Escape')
 assert.equal(await proxyPass.inputValue(),'unsaved')
 await click('重新载入设置')
 await click('重新载入')
 await page.getByText(/其他页面已修改网络设置/).waitFor({state:'hidden'})
 assert.equal(await proxy.inputValue(),'localhost')
 assert.equal(await proxyPass.inputValue(),'')
 for(const width of [390,1280,1920,3840]){
   await page.setViewportSize({width,height:820})
   assert(await page.locator('.network').evaluate(e=>e.scrollWidth<=e.clientWidth+1))
   const groups=await settings.locator('section').evaluateAll(nodes=>nodes.map(e=>e.getBoundingClientRect().top))
   assert.equal(groups[0]===groups[1],width>=1280)
   if(process.env.NET_PREVIEW&&width<=1280){
     await proxy.blur()
     await page.setViewportSize({width,height:width===390?1700:1080})
     await settings.screenshot({path:'dist/proxy-'+width+'.png'})
   }
   if(process.env.PREVIEW&&width===1280)await page.screenshot({path:'dist/network-0.23.0.png'})
 }
 await page.setViewportSize({width:390,height:820})
 await proxy.fill('other.test')
 await click('测试连接')
 await settings.getByText('请填写代理用户名和密码').waitFor()
 await click('清空代理')
 await page.emulateMedia({colorScheme:'dark'})
 await page.locator('.shell.dark').waitFor()
 await pick('定期健康检查','每 60 分钟')
 await pick('定期健康检查','每 30 分钟')
 await page.emulateMedia({colorScheme:'light'})
 await pick('DNS 解析方式','自定义 DNS')
 await page.locator('.network input[placeholder="IPv4 或 IPv6"]').fill('192.0.2.1')
 await click('保存网络设置')
 await page.getByText(/已保存。下一次/).waitFor()
 await click('返回模组管理')
 await page.locator('.catalog-open').first().waitFor()
 assert.equal(trendRequests,1)
 await page.getByLabel('工坊排序').click()
 await page.locator('.n-base-select-menu:visible').getByText('热门排行',{exact:true}).waitFor()
 await page.waitForTimeout(350)
 assert.equal(await page.locator('select:visible').count(),0)
 if(process.env.SELECT_PREVIEW)await page.screenshot({path:'dist/sort-preview.png'})
 await page.keyboard.press('Escape')
 await page.locator('.n-base-select-menu:visible').waitFor({state:'hidden'})
 const sorted=page.waitForRequest(req=>req.postData()?.startsWith('catalog\nmostrecent\n'))
 await pick('工坊排序','最新发布')
 await sorted
 await page.getByText('在线测试模组',{exact:true}).waitFor()
 await page.locator('.pager').getByText('下一页',{exact:true}).click()
 await page.getByText('第 2 / 2 页',{exact:true}).waitFor()
 await refreshWithFailure('snapshot')
 await recoverRefresh()
 assert(await page.getByText('第 2 / 2 页',{exact:true}).isVisible())
 await page.locator('.pager').getByText('上一页',{exact:true}).click()
 await page.getByText('第 1 / 2 页',{exact:true}).waitFor()
 assert(await page.locator('.workshop').first().evaluate(e=>e.scrollWidth<=e.clientWidth+1))
 assert(await page.locator('.catalog section p').first().evaluate(el=>{
   const css=getComputedStyle(el)
   return css.webkitLineClamp==='2' && Math.abs(el.clientHeight-2*parseFloat(css.lineHeight))<1 && el.scrollHeight>el.clientHeight
 }))
 if(process.env.MOD_PREVIEW){
   await page.waitForTimeout(450)
   await page.screenshot({path:'dist/mods-0.23.0.png'})
 }
 await page.locator('.catalog-open').click()
 await profile.getByText('98.0%',{exact:true}).waitFor()
 assert.equal(await profile.locator('#untrusted').count(),0)
 assert.match(await profile.innerText(),/untrusted/)
 assert(await page.locator('.n-drawer').evaluate(el=>el.getBoundingClientRect().width<=innerWidth&&el.scrollWidth<=el.clientWidth+1))
 downloadCase='empty'
 const direct=page.waitForRequest(req=>req.postData()==='tasks\nsubmit\nadd\n456')
 await page.locator('.n-drawer-footer button').click()
 await direct
 assert(!await page.locator('#question-title').isVisible())
 await profile.waitFor({state:'hidden'})
 downloadCase='installed'
 const skip=page.waitForRequest(req=>req.postData()==='tasks\nsubmit\nadd\n456')
 await page.getByRole('button',{name:'下载',exact:true}).click()
 await skip
 assert(!await page.locator('#question-title').isVisible())
 downloadCase='missing'
 cardJob={id:'888',rootId:'456',count:2,position:1,stage:'running',message:'正在连接 Steam 创意工坊',elapsed:3,bytes:0,control:{id:'task-456',canCancel:true}}
 await refresh.click()
 const activeCard=page.locator('.catalog section.downloading')
 await activeCard.locator('.pending').waitFor()
 assert.match(await activeCard.innerText(),/前置 · 888/)
 assert.equal(await page.locator('.feedback .transfer').count(),0)
 await page.emulateMedia({reducedMotion:'reduce'})
 assert.equal(await activeCard.locator('.pending').evaluate(e=>getComputedStyle(e).animationName),'none')
 await page.emulateMedia({reducedMotion:'no-preference'})
 cardJob={...cardJob,id:'456',position:2,bytes:10485760,elapsed:15,message:'正在下载模组文件'}
 await refresh.click()
 await activeCard.getByText('约 62%',{exact:true}).waitFor()
 assert.equal(await activeCard.locator('[role=progressbar]').getAttribute('aria-valuenow'),'62')
 assert(await activeCard.getByText('取消下载',{exact:true}).isVisible())
 await page.waitForTimeout(550)
 if(process.env.TRANSFER_PREVIEW)await activeCard.screenshot({path:'dist/transfer-card.png'})
 await page.setViewportSize({width:390,height:820})
 assert(await activeCard.evaluate(e=>e.scrollWidth<=e.clientWidth+1))
 await page.setViewportSize({width:1366,height:820})
 await libraryTab()
 await page.locator('.feedback .transfer').getByText('取消下载',{exact:true}).waitFor()
 cardJob=null
 await refresh.click()
 await page.locator('.feedback .transfer').waitFor({state:'hidden'})
 await page.locator('.mod-library .filter-mods input').fill('前置库')
 await workshopTab()
 assert(await page.locator('.catalog-open').isVisible())
 assert.equal(trendRequests,1)
 assert(await page.locator('.pager').evaluate(p=>p.previousElementSibling.classList.contains('catalog')))
 await click('下一页')
 await page.getByText('第 2 / 2 页',{exact:true}).waitFor()
 await click('收起结果')
 await page.locator('.workshop input').first().fill('https://steamcommunity.com/sharedfiles/filedetails/?id=456&lang=zh')
 await click('下载模组')
 await page.getByText('需要下载 1 个前置模组',{exact:true}).waitFor()
 assert.match(await page.locator('#question-body').innerText(),/待下载 · 新前置/)
 assert.match(await page.locator('#question-body').innerText(),/已安装 · 前置库/)
 await click('一起下载')
 await page.waitForTimeout(300)
 assert.equal(posts.at(-1),'tasks\napprove\njob456\napprove456')
 await libraryTab()
 assert.equal(await page.locator('.mod-library .filter-mods input').inputValue(),'前置库')
 await page.locator('.mod-library .filter-mods input').fill('')
 await page.setViewportSize({width:1366,height:820})
 const repairButton=page.locator('.mod-row').first().getByRole('button',{name:'检查前置'})
 const buttonLayout=()=>page.locator('.mod-row').first().locator('.mod-actions button').evaluateAll(list=>list.map(b=>{
   const r=b.getBoundingClientRect()
   return [r.x,r.y,r.width]
 }))
 await repairButton.scrollIntoViewIfNeeded()
 const beforeCheck=await buttonLayout()
 await repairButton.click()
 await page.waitForTimeout(300)
 const checkingLayout=await buttonLayout()
 assert.equal(new Set(checkingLayout.map(r=>r[1])).size,1)
 assert.deepEqual(checkingLayout.map(r=>r[0]),beforeCheck.map(r=>r[0]))
 await click('下载前置')
 await page.setViewportSize({width:390,height:820})
 await page.waitForTimeout(300)
 assert.equal(posts.at(-1),'tasks\napprove\njob123\napprove123')
 const configureMods=page.locator('.workshop button').filter({hasText:'配置房间模组'})
 assert(await configureMods.isDisabled())
 rooms[1].phase=''
 await page.getByLabel('刷新',{exact:true}).click()
 await pick('选择房间','测试二号')
 await page.setViewportSize({width:1366,height:880})
 await selectMod('123')
 if(process.env.MOD_PREVIEW){
   await page.waitForTimeout(400)
   await page.screenshot({path:'dist/library-batch.png'})
 }
 await click('批量启用')
 assert.equal((await page.locator('#question-body').innerText()).match(/前置库（前置）/g)?.length,1)
 await click('带入房间配置')
 assert(await enableMod('123').isChecked())
 assert(await enableMod('777').isChecked())
 await page.locator('#modPanel a').click()
 await selectMod('777')
 await click('批量停用')
 await page.getByText(/仍需要/).waitFor()
 await selectMod('123')
 await click('批量停用')
 await click('带入房间配置')
 assert(!await enableMod('123').isChecked())
 assert(!await enableMod('777').isChecked())
 await page.locator('#discard').click()
 if(await page.locator('.panel-confirm[open]').count())await click('放弃修改')
 delayTrend=true
 await click('模组管理')
 await page.getByText('正在加载热门模组…',{exact:true}).waitFor()
 const late=page.waitForResponse(r=>r.request().postData()==='catalog\npoll\nslow-hot')
 await page.locator('.workshop input').first().fill('在线测试')
 await click('搜索')
 await page.getByText('在线测试模组',{exact:true}).waitFor()
 await late
 await page.waitForTimeout(100)
 assert(await page.getByText('在线测试模组',{exact:true}).isVisible())
 delayTrend=false
 await libraryTab()
 await page.setViewportSize({width:390,height:820})
 await configureMods.click()
 await page.locator('#modRows').waitFor()
 await roomCards.first().locator('img').evaluate(img=>img.decode())
 assert(await page.locator('#modPanel').evaluate(el=>el.scrollWidth<=el.clientWidth+1))
 await enableMod('123').check()
 await page.locator('#includeMods').click()
 assert(await enableMod('777').isChecked())
 await page.locator('#modRows button').first().click()
 await pick('数量','二')
 await page.locator('#modPanel a').click()
 await page.getByText('继续配置房间模组',{exact:true}).click()
 await page.locator('#modRows button').first().click()
 assert.equal(await page.locator('.optionGrid select').inputValue(),'1')
 const sentMods=page.waitForRequest(req=>req.postData()?.startsWith('commit\nmodopts\n'))
 await page.locator('#saveRoom').click()
 const savedMods=(await sentMods).postData().split('\n').slice(1)
 assert.deepEqual(JSON.parse(savedMods[1]),{shared:{123:{amount:2}}})
 assert.deepEqual(savedMods.slice(2,5),['modset','123,777','123,777'])
 await page.locator('#modPanel').waitFor({state:'hidden'})
 room.phase=''
 room.modsC=['123','777']
 room.modOptions={M:{123:{amount:2}},C:{123:{amount:1},777:{enabled:true}}}
 await refresh.click()
 await page.locator('.rooms article').filter({hasText:room.name}).getByText('编辑',{exact:true}).click()
 await page.locator('#tabMods').click()
 await page.locator('#modMerge').waitFor()
 assert.match(await page.locator('#modMerge').innerText(),/仅洞穴启用 1 个[\s\S]+1 项冲突参数采用地面值/)
 assert(await enableMod('123').isChecked())
 assert(await enableMod('777').isChecked())
 const beforeMerge=posts.filter(t=>t.startsWith('commit\nmodopts\n')).length
 await page.locator('#saveRoom').click()
 await page.getByText('合并地面和洞穴模组',{exact:true}).waitFor()
 await page.keyboard.press('Escape')
 await page.locator('#question-title').waitFor({state:'hidden'})
 assert(await page.locator('#modPanel').isVisible())
 assert.equal(posts.filter(t=>t.startsWith('commit\nmodopts\n')).length,beforeMerge)
 const mergeRequest=page.waitForRequest(req=>req.postData()?.startsWith('commit\nmodopts\n'))
 await page.locator('#saveRoom').click()
 await click('合并并保存')
 const merged=(await mergeRequest).postData().split('\n').slice(1)
 assert.deepEqual(JSON.parse(merged[1]),{shared:{123:{amount:2},777:{enabled:true}}})
 assert.deepEqual(merged.slice(2,5),['modset','123,777','123,777'])
 await page.locator('#modPanel').waitFor({state:'hidden'})
 delete room.modsC
 delete room.modOptions
 batchFixture=true
 await choosePage('模组管理')
 await libraryTab()
 await page.getByLabel('刷新',{exact:true}).click()
 await page.getByText('临时模组',{exact:true}).waitFor()
 await page.locator('.mod-library').getByRole('button',{name:'检查更新',exact:true}).click()
 await page.getByText('更新全部 · 3',{exact:true}).waitFor()
 await filterMods(/^可更新/)
 await page.locator('.bulk-select .n-checkbox').click()
 await batchAction('批量更新 · 3')
 await click('开始更新')
 await page.getByText(/已提交 3 项后台任务/).waitFor()
 assert.equal(posts.at(-1),'tasks\nsubmit\nupdate\n123,777,999')
 assert.equal(posts.filter(t=>t.startsWith('workshop\nupgrade\n')).length,0)
 await filterMods(/^未使用/)
 await page.locator('.bulk-select .n-checkbox').click()
 assert(await page.locator('.bulk').evaluate(e=>e.scrollWidth<=e.clientWidth+1))
 await batchAction('批量移除 · 2')
 await click('确认移除')
 await page.locator('.removal-report').getByText('已移除 2 个模组',{exact:true}).waitFor()
 assert.deepEqual(posts.filter(t=>t.startsWith('tasks\nsubmit\nremove\n')),['tasks\nsubmit\nremove\n777:1,999:2'])
 assert.equal(posts.filter(t=>t.startsWith('workshop\nremove\n')).length,0)
 await filterMods(/^全部/)
 await selectMod('123')
 await batchAction('检查前置')
 await click('开始检查')
 await page.getByText(/已提交 1 项后台任务/).waitFor()
 assert.equal(posts.at(-1),'tasks\nsubmit\nrepair\n123')
 tasks=[{key:'job777',id:'777',state:'failed',mode:'update',message:'模拟下载失败',created:1700000000},{key:'job123',id:'123',state:'queued',mode:'repair',message:'等待处理',created:1700000000}]
 await choosePage('任务中心')
 await page.getByLabel('刷新',{exact:true}).click()
 await page.locator('.tasks').getByText('模拟下载失败',{exact:true}).waitFor()
 await page.setViewportSize({width:390,height:720})
 await page.waitForTimeout(350)
 assert(await page.locator('.tasks').evaluate(e=>e.scrollWidth<=e.clientWidth+1))
 const clearHistory=page.getByRole('button',{name:/清理已结束记录/})
 for(const filter of ['进行中','待确认','全部']){
   await page.locator('.tasks .n-tabs-tab').filter({hasText:filter}).first().click()
   assert.equal(await clearHistory.count(),0)
 }
 await page.locator('.tasks .n-tabs-tab').filter({hasText:'已结束'}).first().click()
 assert.match(await clearHistory.innerText(),/（1）/)
 await clearHistory.click()
 assert.match(await page.locator('#question-body').innerText(),/1 条已结束的模组任务记录/)
 await page.keyboard.press('Escape')
 await page.locator('.tasks .n-tabs-tab').filter({hasText:'全部'}).first().click()
 await page.locator('.tasks').getByText('取消任务',{exact:true}).click()
 await page.locator('.tasks .entry').first().waitFor({state:'detached'})
 assert.equal(posts.at(-1),'tasks\ncancel\njob123')
 tasks=[{key:'job777',id:'777',state:'failed',mode:'update',message:'模拟下载失败',created:1700000000}]
 queueError='任务记录写入失败，已暂停新下载'
 await page.getByLabel('刷新',{exact:true}).click()
 await page.locator('.tasks').getByText(queueError,{exact:true}).waitFor()
 assert(await page.locator('.tasks').getByRole('button',{name:'重试'}).first().isDisabled())
 await choosePage('模组管理')
 await page.locator('.task-link').getByText(queueError,{exact:true}).waitFor()
 queueError=''
 await page.getByLabel('刷新',{exact:true}).click()
 await page.locator('.task-link [role=alert]').waitFor({state:'detached'})
 tasks=[{key:'new123',id:'123',mode:'update',state:'blocked',message:'请先停服',created:1700000000}]
 batchJob={taskKey:'stale123',stage:'failed',id:'123',rootId:'123',message:'过期的任务记录'}
 await refresh.click()
 await choosePage('任务中心')
 await page.locator('.tasks').getByText('等待停服',{exact:true}).waitFor()
 assert.equal(await page.getByText('过期的任务记录').count(),0)
 await choosePage('运行概览')
 await page.getByRole('button',{name:/全局令牌/}).click()
 await page.locator('#globalValue').fill('mock-test-token')
 roomsStatus=403
 await page.getByText(/登录已失效/).waitFor({timeout:9000})
 assert.equal(await page.locator('.shell,#globalValue,dialog[open]').count(),0)
 assert.deepEqual(errors,[])
 console.log('Vue gateway CSP, navigation, edit, tools, token, mobile OK')
}
chromium.launch({channel:process.env.BROWSER_CHANNEL||'msedge'}).then(async b=>{try{
  const cases=['archives','mods','controls','navigation','shards','lobby','main']
  const selected=process.argv.slice(2)
  for(const scenario of selected.length?selected:cases){
    assert(cases.includes(scenario))
    await test(b,scenario==='main'?undefined:scenario)
  }
 }finally{await b.close()}}).catch(e=>{console.error(e);process.exitCode=1})

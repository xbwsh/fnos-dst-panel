// Run with Playwright on NODE_PATH. All player assets and data are served locally.
const {chromium}=require('playwright')
const assert=require('node:assert/strict'),path=require('node:path')

async function test(browser){
 const page=await browser.newPage({viewport:{width:320,height:640},colorScheme:'dark',serviceWorkers:'block'})
 page.setDefaultTimeout(3500)
 const errors=[],requests=[],key='1'.repeat(64)
 const origin='http://lobby.test'
 const policy="default-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'; style-src 'self'; script-src 'self'; connect-src 'self'"
 let status=200,stale=false,allFailed=false,noMatch=false
 page.on('pageerror',e=>errors.push(String(e)))
 page.on('dialog',async d=>{errors.push(d.message());await d.dismiss()})
 await page.route('**/*',async route=>{
  const req=route.request(),url=new URL(req.url())
  if(url.origin!==origin||url.search||req.url().includes(key)){
   errors.push('Unexpected request destination')
   return route.abort()
  }
  if(url.pathname==='/search'){
   assert.equal(req.method(),'POST')
   assert.equal(req.headers().authorization,'Bearer '+key)
   assert.equal(req.headers().referer,undefined)
   requests.push(req.postData())
   const [,regionCode,pg]=req.postData().split('\n')
   const regions=(regionCode==='all'?['ap-east-1','ap-southeast-1','us-east-1','eu-central-1']:[regionCode])
    .map((region,n)=>({region,state:allFailed?'error':stale?(n?'error':'stale'):'ok',checkedAt:1797420152}))
   const total=allFailed||noMatch?0:21
   const results=total?Array.from({length:pg==='1'?20:1},()=>({
    name:'<img src=x onerror=alert()>'+'长'.repeat(96),region:regions[0].region,connected:0,maxConnections:6,
    password:true,mods:true,pvp:false,season:'spring',version:123,port:10999,mode:'survival',dedicated:true
   })):[]
   return route.fulfill({status,json:{protocol:1,regions,page:Number(pg),pageSize:20,results,total}})
  }
  assert.equal(req.headers().authorization,undefined)
  if(!['/','/lobby.css','/lobby.js'].includes(url.pathname))return route.abort()
  const file=url.pathname==='/'?'index.html':url.pathname.slice(1)
  return route.fulfill({headers:{'Content-Security-Policy':policy},path:path.join(__dirname,'../web/lobby',file)})
 })
 await page.goto(origin+'/')
 assert(await page.locator('#keyword').isDisabled())
 await page.goto(origin+'/#'+key)
 await page.fill('#keyword','松林')
 await page.click('#submit')
 await page.waitForSelector('#rooms .room')
 assert.equal(await page.locator('#rooms .room').count(),20)
 assert.equal(await page.locator('img').count(),0)
 assert.equal(requests[0],'search\nall\n1\n0\n松林')
 for(const width of [280,320,390,768,1024,1920]){
  await page.setViewportSize({width,height:660})
  const dimensions=await page.evaluate(()=>[document.documentElement.scrollWidth,document.documentElement.clientWidth])
  assert.equal(dimensions[0],dimensions[1])
 }
 await page.emulateMedia({colorScheme:'light'})
 await page.click('#next')
 await page.waitForSelector('#rooms .room')
 assert.equal(await page.locator('#rooms .room').count(),1)
 await page.click('#previous')
 await page.waitForSelector('#rooms .room')
 assert.equal(await page.locator('#rooms .room').count(),20)
 stale=true
 await page.click('#refresh')
 await page.waitForSelector('.tags .warn')
 assert.match(await page.locator('#feedback').innerText(),/更新时间/)
 assert.equal(requests.at(-1),'search\nall\n1\n1\n松林')
 allFailed=true
 await page.click('#refresh')
 await page.waitForSelector('#empty')
 assert.match(await page.locator('#summary').innerText(),/暂时不可用/)
 allFailed=stale=false
 noMatch=true
 await page.click('#refresh')
 await page.getByText(/未搜到不代表服务器已关闭/).waitFor()
 await page.click('input[value="ap-east-1"]')
 status=429
 await page.click('#submit')
 await page.waitForSelector('#retry')
 assert.equal(requests.at(-1),'search\nap-east-1\n1\n0\n松林')
 status=403
 await page.click('#retry')
 await page.getByText(/查询链接无效/).waitFor()
 assert(await page.locator('#keyword').isDisabled())
 assert.deepEqual(errors,[])
 console.log('Player lobby CSP, XSS, auth, layout, paging, regions, stale, failed, empty, retry OK')
}

chromium.launch({channel:process.env.BROWSER_CHANNEL||'msedge'}).then(async browser=>{
 try{await test(browser)}finally{await browser.close()}
}).catch(e=>{console.error(e);process.exitCode=1})

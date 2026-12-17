const assert=require('node:assert/strict')

module.exports=async function lobby({page,room,pick,choosePage}){
 const calls=[]
 let key='',offline=false
 const key1='a'.repeat(64),key2='b'.repeat(64)
 await page.route('**/api/lobby',async route=>{
   const request=route.request()
   assert.equal(request.method(),'POST')
   assert.equal(request.headers()['x-dst-action'],'lobby')
   const body=request.postData()
   calls.push(body)
   if(['enable','disable','status','rotate'].includes(body)){
     if(body==='enable')key=key1
     if(body==='rotate')key=key2
     if(body==='disable')key=''
     return route.fulfill({json:{protocol:1,enabled:!!key,active:!!key,port:18977,key}})
   }
   const [op,r,p,,name]=body.split('\n')
   assert.equal(op,'search')
   const page=Number(p),total=offline||name==='没有结果'?0:21
   const regions=(r==='all'?['ap-east-1','us-east-1','ap-southeast-1','eu-central-1']:[r]).map((region,i)=>({
     region,state:offline||i===1?'error':i===2?'stale':'ok',checkedAt:i===1||offline?0:1788888888
   }))
   const results=Array.from({length:total?(page===1?20:1):0},(_,i)=>({region:regions[0].region,
     name:page===2?'最后一项':i?'<img src=x onerror=alert()>'+'长'.repeat(50):name,
     connected:0,maxConnections:6,password:true,dedicated:true,port:10999,mode:'survival',version:765779,season:null}))
   await route.fulfill({json:{protocol:1,page,pageSize:20,regions,total,results}})
 })
 const share=page.locator('.lobby-share')
 const dialog=page.locator('.panel-confirm')
 const button=(scope,name)=>scope.getByRole('button',{name,exact:true})
 const click=name=>button(page,name).click()
 const apply=async label=>{
   await button(share,label).click()
   await button(dialog,label).click()
   await dialog.waitFor({state:'hidden'})
 }
 const input=page.locator('.lobby-search input[aria-label="房间名"]')
 await page.getByRole('link',{name:'查大厅',exact:true}).click()
 await page.getByText('同名同端口',{exact:true}).waitFor()
 assert.equal(await input.inputValue(),room.name)
 assert(calls.includes('search\nall\n1\n0\n'+room.name))
 assert.equal(await page.locator('.lobby-room img').count(),0)
 assert.equal(await page.locator('.lobby-room').count(),20)
 assert.match(await page.locator('.region-stamps').innerText(),/查询失败/)
 assert.match(await page.locator('.region-stamps').innerText(),/旧缓存/)
 assert(await page.locator('.lobby').evaluate(el=>el.scrollWidth<=el.clientWidth+1))
 await click('下一页')
 await page.getByText('最后一项').waitFor()
 await Promise.all([page.waitForResponse(r=>r.request().postData()?.startsWith('search\nall\n2\n1\n')),click('刷新大厅')])
 assert(calls.includes('search\nall\n2\n1\n'+room.name))
 await pick('大厅区域','东南亚')
 await input.fill('没有结果')
 await input.press('Enter')
 await page.getByText(/暂未搜到匹配房间/).waitFor()
 assert(calls.includes('search\nap-southeast-1\n1\n0\n没有结果'))
 offline=true
 await click('刷新大厅')
 await page.getByText(/暂时无法获取大厅列表/).waitFor()
 assert.equal(await page.getByText(/暂未搜到匹配房间/).count(),0)
 await button(share,'开启链接').click()
 await dialog.waitFor()
 await page.keyboard.press('Escape')
 await dialog.waitFor({state:'hidden'})
 assert(!calls.includes('enable'))
 await apply('开启链接')
 await button(share,'复制链接').waitFor()
 assert.equal(key,key1)
 await page.evaluate(()=>Object.defineProperty(navigator,'clipboard',{value:{writeText:async text=>{window.link=text}}}))
 await button(share,'复制链接').click()
 assert.equal(await page.evaluate(()=>window.link),'http://192.0.2.10:18977/#'+key1)
 assert(!page.url().includes(key))
 await apply('更换链接')
 await share.getByText(/已更换链接/).waitFor()
 assert.equal(key,key2)
 await button(share,'关闭链接').click()
 await dialog.waitFor()
 key=key1
 await button(dialog,'关闭链接').click()
 await share.getByText(/链接状态已变化/).waitFor()
 assert(!calls.includes('disable'))
 await apply('关闭链接')
 await button(share,'开启链接').waitFor()
 assert.equal(key,'')
 await choosePage('运行概览')
 await choosePage('大厅查询')
 assert.equal(await input.inputValue(),'')
 assert.equal(await page.locator('.lobby-room').count(),0)
}

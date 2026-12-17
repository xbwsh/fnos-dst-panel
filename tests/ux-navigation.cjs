const assert=require('node:assert/strict')

module.exports=async function checkNavigation({page,room,pick,refresh}){
  const button=name=>page.getByRole('button',{name,exact:true})
  const go=name=>page.locator('#panel-nav').getByRole('link',{name,exact:true}).click()
  const reload=async()=>{
    await refresh.click()
    await page.locator('header [aria-busy="true"]').waitFor({state:'hidden'})
  }
  const fields=page.locator('.network .settings')
  const host=fields.getByLabel('代理主机',{exact:true})
  const custom=fields.getByPlaceholder('IPv4 或 IPv6')
  const saves=[]
  let reads=0,outage='',history=0
  const mock=async route=>{
    const req=route.request()
    const body=req.postData()||''
    const fail=()=>route.fulfill({status:503,json:{error:'模拟断线'}})
    if(outage==='device'&&req.url().endsWith('snapshot'))return fail()
    if(outage==='rooms'&&req.url().endsWith('rooms')&&!body)return fail()
    if(body.endsWith('\nhistory')){
      history++
      if(outage==='history')return fail()
    }
    if(body==='catalog\nnetwork'){
      reads++
      if(outage==='network')return fail()
    }
    if(body.startsWith('catalog\nconfigure\n'))saves.push(body.split('\n'))
    assert(!/^(benchmark|catalog\ndiagnose|delete\n)/.test(body))
    return route.fallback()
  }
  await page.route('**/api/*',mock)
  await page.setViewportSize({width:1366,height:768})
  const actions=page.locator('.room-actions')
  assert.equal(await actions.getByText('删除房间').count(),0)
  assert.equal(await actions.locator('button').last().innerText(),'启动')
  await button('更多房间操作').click()
  await page.getByText('删除房间',{exact:true}).click()
  assert(await page.locator('#deleteConfirm').isDisabled())
  await page.locator('#deleteCancel').click()

  await go('网络优化')
  await host.fill('example.test')
  await go('存档管理')
  await button('继续编辑').click()
  assert.equal(await host.inputValue(),'example.test')
  await reload()
  assert.equal(reads,2)
  assert.equal(await host.inputValue(),'example.test')
  await button('取消修改').click()
  await button('放弃修改').click()
  assert.equal(await host.inputValue(),'')
  outage='network'
  await reload()
  await button('重试网络状态').waitFor()
  outage=''
  await button('重试网络状态').waitFor({state:'detached',timeout:8500})
  assert.equal(reads,4,'失败后应恢复状态轮询')
  await page.setViewportSize({width:390,height:810})
  await pick('DNS 解析方式','自定义 DNS')
  await button('保存网络设置').click()
  await fields.getByText(/自定义 DNS 需要/).waitFor()
  assert(await custom.evaluate(el=>el===document.activeElement&&el.getBoundingClientRect().top>0&&el.getBoundingClientRect().bottom<innerHeight))
  assert.equal(saves.length,0)
  for(const width of [320,390,1024,1920,3840]){
    await page.setViewportSize({width,height:780})
    assert(await fields.evaluate(el=>{
      const foot=el.querySelector('.foot')
      return el.scrollWidth<=el.clientWidth+1&&foot.scrollWidth<=foot.clientWidth+1
    }),'网络操作栏溢出 '+width)
  }
  await page.setViewportSize({width:390,height:810})
  await fields.getByLabel('智能网络优化',{exact:true}).click()
  assert(await custom.isDisabled())
  await button('保存网络设置').click()
  await fields.getByText(/已保存。下一次/).waitFor()
  assert.deepEqual(saves[0].slice(5,7),['0','smart'])
  await pick('DNS 解析方式','自定义 DNS')
  await custom.fill('invalid')
  await host.fill('example.test')
  await fields.getByLabel('代理端口').fill('8888')
  await button('保存网络设置').click()
  await fields.getByText(/已保存。下一次/).waitFor()
  assert.equal(saves[1][6],'smart')
  await host.fill('unsaved.test')
  await page.setViewportSize({width:1366,height:768})
  await go('性能中心')
  await button('放弃修改').click()
  await page.getByText('系统与处理器').waitFor()
  outage='rooms'
  await reload()
  assert(await button('一键测试').isDisabled())
  assert(!await page.locator('.page-content').evaluate(el=>el.inert))
  await page.getByText('实时监控',{exact:true}).click()
  await button('重试房间数据').waitFor()
  room.phase='running'
  outage='device'
  await page.reload()
  await page.getByLabel('监控房间').waitFor()
  await page.locator('.refresh-warning').filter({hasText:'设备信息刷新失败'}).waitFor()
  assert(await page.getByText('世界实时监控').isVisible())
  await page.getByText('设备信息',{exact:true}).click()
  await button('重试设备信息').waitFor()
  outage=''
  await button('重试设备信息').click()
  await page.getByText('系统与处理器').waitFor()
  outage='history'
  await page.getByText('实时监控',{exact:true}).click()
  await button('重试趋势').waitFor()
  outage=''
  const before=history
  await reload()
  assert(history>before)
  assert.equal(await button('重试趋势').count(),0)
}

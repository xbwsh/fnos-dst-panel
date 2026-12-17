// Use the same production page as vue-browser.cjs, with isolated room responses.
const assert=require('node:assert/strict')
module.exports=async function modInteractions({page,room}){
  const original=page.viewportSize()
  const refresh=page.locator('header [aria-label="刷新"]')
  const bulk=page.locator('.bulk')
  const report=page.locator('.removal-report')
  const row=id=>page.locator('.mod-row[data-mod="'+id+'"]')
  const select=id=>row(id).locator('.n-checkbox').click()
  const button=(parent,name)=>parent.getByRole('button',{name,exact:true})
  const go=async(path,name)=>{
    await page.evaluate(path=>location.hash='#'+path,path)
    await page.getByRole('heading',{level:1,name,exact:true}).waitFor()
  }
  const items=Array.from({length:18},(_,i)=>({id:String(900+i),name:'样本 '+i,ready:true,manifest:'1'}))
  const tasks=[{key:'blocked',id:'900',state:'waiting',mode:'update',reservedIds:['901'],created:1700000000}]
  const snapshot=()=>({rooms:[{...room,modsM:[],modsC:[]}],workshop:{items,tasks,steam:true,job:null}})
  let releaseSearch,releaseRemove
  const holdSearch=new Promise(resolve=>{releaseSearch=resolve})
  const holdRemove=new Promise(resolve=>{releaseRemove=resolve})
  const removals=[]
  let trends=0,settings=0
  const mock=async route=>{
    const body=route.request().postData()
    if(!body)return route.fulfill({json:snapshot()})
    if(body==='catalog\nsettings'){
      settings++
      return route.fulfill({json:{hasKey:true}})
    }
    if(body==='catalog\ntrend\n1\n'){
      trends++
      return route.fulfill({json:{ticket:'cached',cacheAge:60,pages:1,rows:[{id:'878',name:'热门缓存'}]}})
    }
    if(body==='catalog\npoll\ncached'){
      await holdSearch
      return route.fulfill({json:{pages:1,rows:[{id:'878',name:'更新后的热门'}]}})
    }
    if(body.startsWith('catalog\nlocal\n'))return route.fulfill({json:{rows:[],missing:[]}})
    if(body.startsWith('workshop\nremove\n')){
      const id=body.split('\n')[2]
      removals.push(id)
      await holdRemove
      if(id==='903'&&removals.length===2)return route.fulfill({json:{error:'模拟单项移除失败'}})
      const i=items.findIndex(m=>m.id===id)
      if(i<0)return route.fulfill({json:{error:'已被移除'}})
      items.splice(i,1)
      return route.fulfill({json:snapshot()})
    }
    return route.fallback()
  }
  await page.route('**/api/rooms',mock)
  try{
    await page.setViewportSize({width:1366,height:768})
    await refresh.click()
    await go('/mods','模组管理')
    await page.getByText('热门缓存',{exact:true}).waitFor()
    await button(page,'收起结果').click()
    const result=page.waitForResponse(r=>r.request().postData()==='catalog\npoll\ncached')
    releaseSearch()
    await result
    await page.getByText(/正在后台刷新/).waitFor({state:'hidden'})
    assert.equal(await page.locator('.catalog').count(),0)
    await button(page,'展开结果').click()
    await page.getByText('更新后的热门',{exact:true}).waitFor()
    await refresh.click()
    await page.locator('header [aria-label="刷新"][aria-busy=false]').waitFor()
    assert.equal(settings,2)
    assert.equal(trends,1)
    await page.locator('.mod-tabs').getByText(/模组库 ·/).click()
    await row(900).waitFor()
    for(const id of [900,901]){
      assert(await button(row(id),'移除').isDisabled())
      await select(id)
    }
    await button(bulk,'更多').click()
    await page.locator('.n-dropdown-option-body--disabled').getByText('批量移除 · 0',{exact:true}).waitFor()
    await button(bulk,'取消选择').click()
    await bulk.waitFor({state:'detached'})
    for(const width of [390,320]){
      await page.setViewportSize({width,height:740})
      await row(917).scrollIntoViewIfNeeded()
      await select(917)
      await button(bulk,'批量操作').waitFor()
      assert(await bulk.evaluate(el=>{
        const bar=el.getBoundingClientRect()
        const last=document.querySelector('[data-mod="917"]').getBoundingClientRect()
        return bar.bottom<=innerHeight+1&&last.bottom<=bar.top+1&&bar.top>0&&
          el.scrollWidth<=el.clientWidth+1&&el.closest('.page-content').scrollWidth<=innerWidth
      }),'选中最后一行后应能看到批量操作和该行')
      await button(bulk,'取消选择').click()
      await bulk.waitFor({state:'detached'})
    }
    for(const id of [901,902,903,904])await select(id)
    await button(bulk,'批量操作').click()
    await page.getByText('批量移除 · 3',{exact:true}).click()
    assert.match(await page.locator('#question-body').innerText(),/跳过 1[\s\S]*任务正在占用/)
    const first=page.waitForRequest(r=>r.postData()==='workshop\nremove\n902')
    await button(page,'确认移除').click()
    await first
    await go('/tasks','任务中心')
    releaseRemove()
    await go('/mods?tab=library','模组管理')
    await report.getByText('已移除 2 个模组',{exact:true}).waitFor()
    await report.locator('summary').click()
    assert.equal(await report.locator('li').count(),4)
    assert.match(await report.innerText(),/样本 3（903） · 失败 · 模拟单项移除失败/)
    assert.deepEqual(removals,['902','903','904'])
    await button(report,'重试失败项 · 1').click()
    await button(page,'确认移除').click()
    await report.getByText('已移除 1 个模组',{exact:true}).waitFor()
    assert.deepEqual(removals,['902','903','904','903'])
    await button(report,'收起记录').click()
    await go('/','运行概览')
  }finally{
    releaseSearch()
    releaseRemove()
    await page.unroute('**/api/rooms',mock)
    await page.setViewportSize(original)
    await refresh.click()
  }
}

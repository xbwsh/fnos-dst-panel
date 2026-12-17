// Use the same production page as vue-browser.cjs, with isolated room responses.
const assert=require('node:assert/strict')
module.exports=async function modInteractions({page,room}){
  const original=page.viewportSize()
  const refresh=page.locator('header [aria-label="刷新"]')
  const bulk=page.locator('.bulk')
  const report=page.locator('.removal-report')
  const task=key=>page.locator('.tasks .entry[data-mode="remove"][data-task="'+key+'"]')
  const answer=name=>button(page.locator('dialog.panel-confirm[open]'),name).click()
  const reload=async()=>{
    await refresh.click()
    await page.locator('header [aria-label="刷新"][aria-busy=false]').waitFor()
  }
  const row=id=>page.locator('.mod-row[data-mod="'+id+'"]')
  const select=id=>row(id).locator('.n-checkbox').click()
  const button=(parent,name)=>parent.getByRole('button',{name,exact:true})
  const go=async(path,name)=>{
    await page.evaluate(path=>location.hash='#'+path,path)
    await page.getByRole('heading',{level:1,name,exact:true}).waitFor()
  }
  const items=Array.from({length:18},(_,i)=>({id:String(900+i),name:'样本 '+i,ready:true,manifest:'1'}))
  const tasks=[{key:'blocked',id:'900',state:'waiting',mode:'update',reservedIds:['901'],created:1700000000}]
  const localRoom={...room,modsM:[],modsC:[]}
  const snapshot=()=>({rooms:[localRoom],workshop:{items,tasks,steam:true,job:null}})
  let releaseSearch,releaseRemove
  const holdSearch=new Promise(resolve=>{releaseSearch=resolve})
  const holdRemove=new Promise(resolve=>{releaseRemove=resolve})
  const removals=[],cancellations=[],unexpected=[]
  const accepted='移除任务已提交，关闭面板后仍会继续执行。'
  function submitRemoval(ids){
    const entries=ids.split(',').map(part=>{
      const [id,manifest]=part.split(':')
      const item=items.find(m=>m.id===id)
      assert(item&&item.manifest===manifest,'移除目标必须与当前版本一致')
      return {id,manifest,name:item.name,state:'pending',message:'等待移除'}
    })
    const key='remove-'+removals.length
    tasks.push({key,mode:'remove',id:entries[0].id,created:1700000000+removals.length,
      entries,state:'queued',message:'等待移除',reservedIds:entries.map(e=>e.id)})
    return {protocol:1,accepted:true,key}
  }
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
    if(body.startsWith('tasks\nsubmit\nremove\n')){
      removals.push(body)
      if(removals.length===1)await holdRemove
      if(body.endsWith('\n907:1'))return route.fulfill({json:{protocol:1,accepted:true}})
      return route.fulfill({json:submitRemoval(body.split('\n')[3])})
    }
    if(body.startsWith('tasks\ncancel\n')){
      const key=body.split('\n')[2]
      cancellations.push(key)
      const job=tasks.find(t=>t.key===key&&t.mode==='remove'&&t.state==='queued')
      assert(job)
      for(const entry of job.entries){
        if(entry.state==='pending')Object.assign(entry,{state:'cancelled',message:'尚未移除，已取消'})
      }
      Object.assign(job,{state:'cancelled',reservedIds:[],message:'已取消剩余移除项'})
      return route.fulfill({json:snapshot()})
    }
    if(body.startsWith('workshop\nremove\n')||body.startsWith('tasks\nretry\n')){
      unexpected.push(body)
      return route.fulfill({json:{error:'必须重新确认后台移除清单'}})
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
    const submit='tasks\nsubmit\nremove\n'
    const first=page.waitForRequest(r=>r.postData()?.startsWith(submit))
    await answer('确认移除')
    await first
    assert.equal(await page.getByText(accepted,{exact:true}).count(),0,'收到回执前不应告知可关闭面板')
    releaseRemove()
    await page.getByText(accepted,{exact:true}).waitFor()
    await report.waitFor()
    assert.deepEqual(removals,[submit+'902:1,903:1,904:1'])
    assert(await button(row(903),'移除').isDisabled())
    assert(await button(row(904),'重新下载').isDisabled())
    assert(await page.evaluate(()=>window.dispatchEvent(new Event('beforeunload',{cancelable:true}))),
      '移除已提交后，关页不应再触发未完成操作警告')
    // Unload the application completely. The mock daemon progresses with no
    // active Vue instance. Opening the task center reads that durable state.
    const app=page.url().split('#')[0]
    await page.goto('about:blank')
    const job=tasks.find(t=>t.key==='remove-1')
    Object.assign(job.entries[0],{state:'done',message:'已移除'})
    job.reservedIds=['903','904']
    items.splice(items.findIndex(m=>m.id==='902'),1)
    await page.goto(app+'#/tasks')
    const firstTask=task(job.key)
    const progress=firstTask.getByRole('progressbar',{name:'模组移除进度'})
    await progress.waitFor()
    assert.equal(await progress.getAttribute('aria-valuenow'),'1')
    assert.equal(await progress.getAttribute('aria-valuemax'),'3')
    await firstTask.locator('summary').click()
    await firstTask.locator('li').first().waitFor()
    assert.equal(await firstTask.locator('li').count(),3)
    assert.match(await firstTask.innerText(),/样本 2/)
    assert(await firstTask.evaluate(e=>e.scrollWidth<=e.clientWidth+1))

    Object.assign(job.entries[1],{state:'failed',message:'模拟单项移除失败'})
    Object.assign(job.entries[2],{state:'skipped',message:'模拟已有房间引用'})
    Object.assign(job,{state:'failed',reservedIds:[],message:'已处理 3 个模组'})
    await reload()
    const retry=button(firstTask,'重试失败项 · 1')
    await retry.waitFor()
    if(!await firstTask.locator('li').first().isVisible())await firstTask.locator('summary').click()
    await firstTask.locator('li').first().waitFor()
    assert.match(await firstTask.innerText(),/模拟单项移除失败/)
    assert.match(await firstTask.innerText(),/模拟已有房间引用/)
    assert.equal(removals.length,1)
    // A subsequent installation or room edit must never be deleted by
    // blindly replaying an old failed task.
    const failed=items.find(m=>m.id==='903')
    failed.manifest='2'
    await reload()
    assert(!await retry.count()||await retry.isDisabled())
    failed.manifest='1'
    localRoom.modsC=['903']
    await reload()
    assert(!await retry.count()||await retry.isDisabled())
    localRoom.modsC=[]
    await reload()
    await retry.click()
    const prompt=page.locator('#question-body')
    assert.match(await prompt.innerText(),/903/)
    assert.doesNotMatch(await prompt.innerText(),/902|904/)
    await page.keyboard.press('Escape')
    assert.equal(removals.length,1)
    await retry.click()
    await answer('确认移除')
    const next=task('remove-2')
    await button(next,'取消任务').click()
    await button(next,'重新移除 · 1').waitFor()
    assert.deepEqual(removals,[submit+'902:1,903:1,904:1',submit+'903:1'])
    assert.deepEqual(cancellations,['remove-2'])
    assert(items.includes(failed))
    await button(next,'重新移除 · 1').click()
    await page.locator('dialog.panel-confirm[open] [data-cancel]').click()
    assert.equal(removals.length,2)
    // Single removals use the same queue, including legacy items with no
    // local manifest. An empty manifest keeps the trailing colon.
    items.find(m=>m.id==='905').manifest=''
    await reload()
    await go('/mods?tab=library','模组管理')
    await button(row(905),'移除').click()
    await answer('移除')
    await page.getByText(accepted,{exact:true}).waitFor()
    assert.equal(removals.length,3)
    assert.equal(removals[2],submit+'905:')
    // An install between opening the dialog and confirming invalidates the
    // original target. A missing task key is not a successful acknowledgement.
    await button(row(906),'移除').click()
    await page.locator('#question-body').waitFor()
    items.find(m=>m.id==='906').manifest='2'
    await answer('移除')
    await page.getByRole('alert').filter({hasText:'本地版本已变化'}).waitFor()
    assert.equal(removals.length,3)
    await button(row(907),'移除').click()
    await answer('移除')
    await page.getByRole('alert').filter({hasText:'未收到有效的移除任务回执'}).waitFor()
    await reload()
    assert.equal(await page.getByText(accepted,{exact:true}).count(),0)
    assert.deepEqual(removals.slice(3),[submit+'907:1'])
    assert.deepEqual(unexpected,[])
    await go('/','运行概览')
  }finally{
    releaseSearch()
    releaseRemove()
    await page.unroute('**/api/rooms',mock)
    await page.setViewportSize(original)
    await refresh.click()
  }
}

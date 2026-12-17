const assert=require('node:assert/strict')

// Additional controls checks using the production build in the same browser
// as vue-browser.cjs. Only this block sees the running server and outage.
module.exports=async function checkControls({page,room,choosePage,refresh,pick}){
  const draft={...room,id:1,name:'交互测试房间',phase:'',locked:false,shared:false,token:false,caves:true,
    modsM:['123','777'],modsC:['123','777'],modOptions:{shared:{123:{amount:2}}}}
  const workshop={steam:true,items:[{id:'123',name:'测试模组',ready:true,requires:['777']},{id:'777',name:'前置库',ready:true}]}
  const player={id:'KU_test',name:'访客',world:'Master',role:'Wilson'}
  const commits=[],kicks=[],cancellations=[]
  let roster=[player],complete=true,logIndex=0
  async function roomRoute(route){
    const req=route.request(),body=req.postData()||''
    if(req.method()==='GET')return route.fulfill({json:{rooms:[draft],globalRev:'',workshop,
      engine:{installed:'3.4.3'},starEngine:{installed:'1.2.2'}}})
    if(body.startsWith('commit\n')){
      commits.push(body)
      return route.fulfill({json:{saved:true}})
    }
    if(body.endsWith('\nplayers'))return route.fulfill({json:{roster,complete,shards:[{world:'Master',fresh:complete}]}})
    if(body.includes('\nkick:')){
      kicks.push(body)
      return route.fulfill({json:{rooms:[draft]}})
    }
    if(body.endsWith('\nlogs')){
      logIndex++
      return route.fulfill({json:{phase:'running',logs:Array.from({length:100},(_,i)=>'日志 '+(logIndex+i))}})
    }
    return route.fallback()
  }
  let fail=false,task='game-first',progress=0
  async function steamRoute(route){
    if(fail){
      fail=false
      return route.fulfill({status:503,json:{error:'模拟状态接口暂时不可用'}})
    }
    const game={task:task?'running':'ok',logs:['下载 '+(++progress)+'%'],ready:true,build:'123'}
    const control=task?{id:task,canCancel:true}:null
    return route.fulfill({json:{status:'',installed:true,ld32:true,logs:[],game,control}})
  }
  async function cancelRoute(route){
    cancellations.push(await route.request().headerValue('X-DST-Task'))
    task=''
    return route.fulfill({json:{ok:true}})
  }
  const routes=[['**/api/rooms',roomRoute],['**/api/steam',steamRoute],['**/api/task/cancel',cancelRoute]]
  const el=selector=>page.locator(selector)
  const button=name=>page.getByRole('button',{name,exact:true})
  const answer=name=>el('.panel-confirm').getByRole('button',{name,exact:true}).click()
  const focused=field=>field.evaluate(e=>e.getRootNode().activeElement===e)
  const viewport=page.viewportSize()
  await page.setViewportSize({width:390,height:810})
  for(const [path,handler] of routes)await page.route(path,handler)
  try{
    await refresh.click()
    await page.getByText(draft.name,{exact:true}).waitFor()
    // Missing required fields always route back to the visible input.
    await button('配置令牌').click()
    await el('#roomToken').waitFor()
    await el('#roomDesc').fill('跨标签草稿')
    for(const tab of ['M','C','Mods','Review']){
      await el('#tab'+tab).click()
      await el('#saveRoom').click()
      await el('#roomTokenError').waitFor()
      assert(await focused(el('#roomToken')))
      assert.equal(await el('#roomDesc').inputValue(),'跨标签草稿')
    }
    await el('#roomName').fill('  ')
    await el('#tabM').click()
    await el('#saveRoom').click()
    assert(await focused(el('#roomName')))
    assert.equal(commits.length,0)
    for(const exit of ['Escape','#close','#discard']){
      if(exit==='Escape')await page.keyboard.press('Escape')
      else await el(exit).click()
      await answer('继续编辑')
      assert.equal(await el('#roomDesc').inputValue(),'跨标签草稿')
    }
    await el('#roomToken').fill('unused-draft-token')
    await el('#close').click()
    await answer('放弃修改')
    assert.equal(await el('#roomToken').inputValue(),'')
    // Custom options survive disabling and re-enabling until a destructive save.
    await button('编辑').click()
    await el('#tabMods').click()
    const toggle=el('#modRows input[aria-label="启用模组 123"]')
    await toggle.uncheck()
    await el('#saveRoom').click()
    assert.match(await el('#question-body').innerText(),/123/)
    await el('.panel-confirm [data-cancel]').click()
    assert.equal(commits.length,0)
    await toggle.check()
    await el('#modRows button').first().click()
    assert.equal(await el('.optionGrid select').inputValue(),'1')
    await button('恢复默认').click()
    await el('.panel-confirm [data-cancel]').click()
    assert.equal(await el('.optionGrid select').inputValue(),'1')
    await toggle.uncheck()
    await el('#saveRoom').click()
    await answer('清除并保存')
    await el('#editor').waitFor({state:'hidden'})
    assert.equal(commits.length,1)
    assert.match(commits[0],/modopts\n\{"shared":\{\}\}\nmodset\n777\n777\n/)

    // Keep the selected mod when switching a failed JIT2 draft to StarveJIT.
    workshop.items.push({id:'3014076942',name:'璇儿',ready:true})
    await refresh.click()
    await button('编辑').click()
    await pick('运行引擎','JIT2')
    await el('#tabMods').click()
    const xuaner=el('#modRows input[aria-label="启用模组 3014076942"]')
    await xuaner.check()
    assert.match(await el('#modRows').innerText(),/不能与 JIT2/)
    await el('#saveRoom').click()
    await el('#formError').filter({hasText:'璇儿'}).waitFor()
    assert.equal(commits.length,1)
    await pick('运行引擎','StarveJIT')
    assert.equal(await el('#formError').textContent(),'')
    assert(await el('#jitConflict').isHidden())
    await el('#tabMods').click()
    assert(await xuaner.isChecked())
    assert.doesNotMatch(await el('#modRows').innerText(),/不能与|不兼容/)
    await el('#saveRoom').click()
    await el('#editor').waitFor({state:'hidden'})
    assert.equal(commits.length,2)
    assert.match(commits[1],/modset\n123,777,3014076942\n123,777,3014076942\n/)
    assert(commits[1].includes('\nstarvejit\n'))

    draft.phase='running'
    await refresh.click()
    await button('玩家与资源').click()
    await button('踢出').click()
    await el('#question-title').waitFor()
    roster=[]
    await el('#question-title').waitFor({state:'hidden',timeout:5000})
    assert.match(await el('#playerNotice').innerText(),/已离开/)
    roster=[player]
    await button('踢出').click({timeout:5000})
    complete=false
    await answer('踢出玩家')
    await el('#playerNotice').filter({hasText:'尚未同步'}).waitFor()
    assert.deepEqual(kicks,[])
    await el('#closeMonitor').click()

    await button('日志').click()
    const output=el('#output')
    await output.filter({hasText:'日志 1'}).waitFor()
    await el('#follow').uncheck()
    const frozen=await output.evaluate(e=>{
      e.scrollTop=32
      // Retain the actual text node, not just its pixel offset.
      e.original=e.firstChild
      return e.textContent
    })
    await el('#resumeLog').filter({hasText:'新增'}).waitFor({timeout:5000})
    assert.equal(await output.textContent(),frozen)
    assert(await output.evaluate(e=>e.original===e.firstChild&&e.scrollTop===32))
    await button('回到最新').click()
    assert(await el('#follow').isChecked())
    assert.notEqual(await output.textContent(),frozen)
    assert(await output.evaluate(e=>e.scrollTop+e.clientHeight>=e.scrollHeight-1))
    await el('#closeLive').click()

    await choosePage('安装与更新')
    const cancel=el('#gameCancel')
    await cancel.waitFor()
    assert(await el('#gameLog').evaluate(e=>e.open))
    await el('#gameLog summary').click()
    fail=true
    await refresh.click()
    await el('#note').filter({hasText:'自动重试'}).waitFor()
    assert(await el('#gameProgress').isVisible()&&await cancel.isDisabled())
    await el('#gameCancel:enabled').waitFor({timeout:5000})
    assert(!await el('#gameLog').evaluate(e=>e.open))
    assert.deepEqual(cancellations,[])
    task='game-next'
    await refresh.click()
    await el('#gameLog[open]').waitFor()
    await cancel.click()
    await cancel.waitFor({state:'hidden'})
    assert.deepEqual(cancellations,['game-next'])
    await choosePage('运行概览')
    console.log('Cross-tab validation, drafts, mod options, roster, frozen logs and Steam retries OK')
  }finally{
    for(const [path,handler] of routes)await page.unroute(path,handler)
    await page.setViewportSize(viewport)
    await refresh.click()
  }
}

const assert=require('node:assert/strict')

module.exports=async function checkShards({page,room,refresh}){
  const draft={...room,name:'分片测试',runtimeRev:'123',auto:true,masterPhase:'',cavesPhase:'',
    cavesWait:0,cavesRetries:0,cavesError:'',journalError:false,alertCount:0,lastAlert:null}
  const severity={id:'0000000000000012',time:1797570000,level:'error',shard:'Caves',message:'洞穴异常退出，退出码 18',ack:false}
  const newer={...severity,id:'0000000000000013',time:1797570010,shard:'Room',level:'warning',message:'刚到达的房间告警'}
  const record={id:'0000000000000011',time:1797569990,level:'info',shard:'Master',message:'地面专服启动记录'}
  const older={...record,id:'0000000000000010',time:1797569980,shard:'Caves',message:'上一次洞穴进程日志'}
  const actions=[],queries=[],acknowledged=[],unexpected=[]
  const snapshot=()=>({protocol:1,rooms:[draft],globalRev:'r1',workshop:{items:[],tasks:[],steam:true}})
  const phase=(master,caves)=>{
    Object.assign(draft,{phase:master,masterPhase:master,masterReady:master==='running',
      cavesPhase:caves,cavesReady:caves==='running',runtimeRev:String(Number(draft.runtimeRev)+1)})
  }
  async function api(route){
    const req=route.request(),body=req.postData()||''
    const reply=json=>route.fulfill({json})
    if(req.method()==='GET')return reply(snapshot())
    if(!body.startsWith('runtime\n'))return route.fallback()
    const [,id,rev,op]=body.split('\n')
    if(id!==String(draft.id)||rev!==draft.rev)unexpected.push(body)
    if(op==='alerts'||op.startsWith('journal')){
      queries.push(op)
      const records={
        alerts:severity.ack?[newer,severity]:[severity],
        journal:[record],
        ['journal:'+record.id]:[older],
        'journal:Caves:':[severity,older],
        'journal:Master:':[record],
        'journal:Room:':[]
      }[op]
      if(!records)unexpected.push(body)
      return reply({protocol:1,records:records||[],more:op==='journal'})
    }
    if(op.startsWith('ack:')){
      acknowledged.push(op)
      if(op==='ack:'+severity.id){
        severity.ack=true
        // A second alert races the acknowledgement of the visible snapshot.
        Object.assign(draft,{lastAlert:newer,alertCount:1})
      }else if(op==='ack:'+newer.id){
        newer.ack=true
        Object.assign(draft,{lastAlert:null,alertCount:0})
      }else unexpected.push(body)
      return reply({protocol:1,accepted:true})
    }
    const [operation,stamp]=op.split(':')
    if(stamp!==draft.runtimeRev)unexpected.push(body)
    actions.push(operation)
    if(['start-master','restart-master','stop-caves','force-caves'].includes(operation))phase('running','')
    else if(['start-caves','restart-caves'].includes(operation))phase('running','running')
    else if(operation==='stop-master')phase('','')
    else unexpected.push(body)
    return reply(snapshot())
  }
  const controls=page.locator('.world-controls')
  const confirm=page.locator('.panel-confirm')
  const alert=page.locator('.room-alert')
  const drawer=page.locator('.room-journal')
  const button=(scope,name)=>scope.getByRole('button',{name,exact:true})
  const action=name=>button(controls,name)
  const execute=async(name,expected)=>{
    await action(name).click()
    const response=page.waitForResponse(r=>r.url().endsWith('/api/rooms')&&
      r.request().postData()?.includes('\n'+expected+':'))
    await button(confirm,name).click()
    await response
    await confirm.waitFor({state:'hidden'})
    assert.equal(actions.at(-1),expected)
  }
  const narrow=async scope=>assert(await scope.evaluate(el=>el.scrollWidth<=el.clientWidth+1))
  await page.route('**/api/rooms',api)
  try{
    await refresh.click()
    await action('仅启动地面').waitFor()
    await narrow(controls)
    await action('仅启动地面').click()
    await confirm.waitFor()
    await page.keyboard.press('Escape')
    await confirm.waitFor({state:'hidden'})
    assert.equal(actions.length,0)
    await execute('仅启动地面','start-master')
    await execute('重启地面','restart-master')
    // Another operator replaced the ground process during confirmation.
    // Even an identical visible phase must not act on the new generation.
    await action('启动洞穴').click()
    await confirm.waitFor()
    phase('running','')
    await button(confirm,'启动洞穴').click()
    await page.getByRole('alert').filter({hasText:'房间或世界状态已变化'}).waitFor()
    assert.deepEqual(actions,['start-master','restart-master'])
    await execute('启动洞穴','start-caves')
    await action('停止洞穴').waitFor()
    assert(!await action('停止地面').isVisible()||await action('停止地面').isDisabled())
    await execute('重启洞穴','restart-caves')
    await execute('停止洞穴','stop-caves')
    await execute('启动洞穴','start-caves')
    await action('停止洞穴').waitFor()

    phase('running','backoff')
    Object.assign(draft,{cavesWait:5,cavesRetries:1,cavesError:severity.message,lastAlert:severity,alertCount:1})
    await refresh.click()
    await action('取消洞穴重试').waitFor()
    await alert.filter({hasText:severity.message}).waitFor()
    await narrow(controls)
    await execute('取消洞穴重试','stop-caves')
    await button(alert,'查看告警').click()
    await drawer.getByText(severity.message,{exact:true}).first().waitFor()
    await narrow(drawer)
    await button(drawer,'标记为已读').click()
    await drawer.getByText(/有新告警/).waitFor()
    assert.deepEqual(acknowledged,['ack:'+severity.id])
    assert(await button(drawer,'标记为已读').isDisabled())
    await button(drawer,'刷新记录').click()
    await drawer.getByText(newer.message,{exact:true}).waitFor()
    await button(drawer,'标记为已读').click()
    await alert.waitFor({state:'hidden'})
    assert.deepEqual(acknowledged,['ack:'+severity.id,'ack:'+newer.id])
    await page.keyboard.press('Escape')
    await drawer.waitFor({state:'hidden'})

    await execute('停止地面','stop-master')
    await action('仅启动地面').waitFor()
    await button(page.locator('.room-actions'),'历史日志').click()
    await drawer.getByText(record.message,{exact:true}).waitFor()
    await button(drawer,'加载更早记录').click()
    await drawer.getByText(older.message,{exact:true}).first().waitFor()
    assert(await drawer.getByText(record.message,{exact:true}).isVisible())
    await drawer.locator('.n-select').click()
    const menu=page.locator('.n-base-select-menu:visible').last()
    await menu.getByText('洞穴',{exact:true}).click()
    await menu.waitFor({state:'hidden'})
    await drawer.getByText(severity.message,{exact:true}).first().waitFor()
    assert(!await drawer.getByText(record.message,{exact:true}).isVisible())
    assert(queries.includes('journal:'+record.id)&&queries.includes('journal:Caves:'))
    await page.keyboard.press('Escape')
    await drawer.waitFor({state:'hidden'})
    await page.setViewportSize({width:1366,height:768})
    phase('running','timeout')
    await refresh.click()
    await execute('强制停止洞穴','force-caves')
    await action('启动洞穴').waitFor()
    assert.deepEqual(actions,['start-master','restart-master','start-caves','restart-caves',
      'stop-caves','start-caves','stop-caves','stop-master','force-caves'])
    assert.deepEqual(unexpected,[])
  }finally{
    await page.unroute('**/api/rooms',api)
  }
}

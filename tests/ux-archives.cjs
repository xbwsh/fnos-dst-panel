// Extends the two-room fixture in vue-browser.cjs. Gates make races
// reproducible without requiring a real NAS, slow network or long sleeps.
const assert=require('node:assert/strict')
function gate(){
  let open
  const wait=new Promise(resolve=>{open=resolve})
  return {wait,open}
}
module.exports=async function archiveInteractions({page,room,click,pick,refresh}){
  const archive=page.locator('.archives')
  const dialog=page.locator('dialog.panel-confirm[open]')
  const answer=name=>dialog.getByRole('button',{name,exact:true}).click()
  const go=name=>page.locator('#panel-nav').getByRole('link',{name,exact:true}).click()
  const picker=label=>archive.locator('.n-select[aria-label="'+label+'"]')
  const api='**/app/dstpanel/api/rooms',upload='**/app/dstpanel/api/archive/upload'
  const commands=[],lists=[]
  const original=room.rev
  let uploadGate,saveGate,importGate,ticket=0
  const handleUpload=async route=>{
    const key=(++ticket).toString(16).padStart(32,'0')
    if(uploadGate)await uploadGate.wait
    return route.fulfill({json:{key}})
  }
  const handleArchive=async route=>{
    const [scope,id,,op,arg]=(route.request().postData()||'').split('\n')
    if(scope!=='archive')return route.fallback()
    if(op==='list')lists.push(id)
    else commands.push([id,op,arg])
    if(op==='schedule'&&saveGate)await saveGate.wait
    if(op==='import'){
      if(importGate)await importGate.wait
      return route.fulfill({json:{protocol:1,task:'导入'}})
    }
    if(op==='discard-upload')return route.fulfill({json:{protocol:1,discarded:true}})
    return route.fallback()
  }
  async function reload(){
    await refresh.click()
    await page.locator('header button[aria-busy=true]').waitFor({state:'hidden'})
  }
  async function startUpload(){
    await archive.getByRole('button',{name:'选择存档'}).waitFor()
    const sent=page.waitForRequest(upload)
    await archive.locator('input[type=file]').setInputFiles({name:'test.zip',mimeType:'application/zip',buffer:Buffer.from('fixture')})
    await sent
  }
  await page.route(api,handleArchive)
  await page.route(upload,handleUpload)
  try{
    await page.locator('#panel-nav:visible').waitFor()
    await archive.getByText('定时备份',{exact:true}).first().click()
    await pick('备份间隔','每 6 小时')
    await pick('选择房间','测试二号')
    await answer('继续编辑')
    assert.match(await picker('选择房间').innerText(),/松林小屋/)
    await go('任务中心')
    await answer('继续编辑')
    room.rev='changed-room'
    await reload()
    assert.match(await picker('备份间隔').innerText(),/每 6 小时/)
    room.rev=original
    await reload()
    await click('取消修改')
    await answer('放弃修改')
    await picker('备份间隔').getByText('每 3 小时',{exact:true}).waitFor()
    await pick('备份间隔','每 6 小时')
    await pick('保留数量','7 份')
    saveGate=gate()
    await click('保存计划')
    await answer('确认减少')
    await archive.getByText('正在保存',{exact:true}).waitFor()
    for(const label of ['选择房间','备份间隔','保留数量']){
      await picker(label).locator('.n-base-selection--disabled').waitFor()
    }
    saveGate.open()
    await archive.getByText('备份计划已保存。',{exact:true}).waitFor()
    assert.match(await picker('保留数量').innerText(),/7 份/)
    assert.match(commands[0][2],/^6:7:/)
    await archive.getByText(/本地备份 ·/).first().click()
    const row=archive.locator('.record').first()
    assert.equal(await row.getByText('删除备份').count(),0)
    await row.getByRole('button',{name:'更多备份操作'}).click()
    await page.getByText('删除备份',{exact:true}).click()
    await answer('取消')
    assert.equal(commands.length,1)
    await click('导入与迁移')
    await pick('来源房间','测试二号')
    await archive.getByText('复制到当前房间',{exact:true}).waitFor()
    lists.length=0
    await reload()
    assert.deepEqual(lists.sort(),['1','2'])
    assert.equal(commands.length,1)

    // Let the server finish uploading behind the prompt. Discarding must
    // retire the ticket without ever submitting an import for it.
    uploadGate=gate()
    await startUpload()
    await go('任务中心')
    await dialog.getByText('放弃上传？',{exact:true}).waitFor()
    const received=page.waitForResponse(upload)
    uploadGate.open()
    await (await received).finished()
    const retired=page.waitForRequest(req=>req.postData()?.includes('\ndiscard-upload\n'))
    await answer('放弃并离开')
    await retired
    await page.locator('.tasks').waitFor()
    assert.deepEqual(commands.slice(1),[['1','discard-upload','1'.padStart(32,'0')]])

    // Staying resumes exactly once. A new navigation during submission
    // waits for the acknowledgement, but not the actual background work.
    await go('存档管理')
    await archive.getByText('备份记录',{exact:true}).waitFor()
    await archive.locator('.record').first().waitFor()
    await click('导入与迁移')
    uploadGate=gate()
    importGate=gate()
    await startUpload()
    await go('任务中心')
    await answer('继续上传')
    const sent=page.waitForRequest(req=>req.postData()?.includes('\nimport\n'))
    uploadGate.open()
    await sent
    await archive.getByText('正在提交导入',{exact:true}).waitFor()
    await go('任务中心')
    assert(await archive.isVisible())
    assert.equal(await dialog.count(),0)
    importGate.open()
    await page.locator('.tasks').waitFor()
    assert.deepEqual(commands.slice(2),[['1','import','2'.padStart(32,'0')]])
    await go('存档管理')
    await archive.locator('.record').first().waitFor()
  }finally{
    room.rev=original
    saveGate?.open();importGate?.open();uploadGate?.open()
    await page.unroute(api,handleArchive)
    await page.unroute(upload,handleUpload)
  }
}

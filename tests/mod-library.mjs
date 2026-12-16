// Run with Node 22.18+ (built-in TypeScript stripping).
import assert from 'node:assert/strict'
import {usage,closure,planChange} from '../frontend/src/management/library.ts'

const index=new Map()
for(const [id,requires] of [['1',['2','3']],['2',['4']],['3',['4']],['4',[]],['3014076942',[]]]){
  index.set(id,{id,requires,ready:true})
}
const room={modsM:['4'],modsC:['2','4'],caves:true,jit:false}
assert.deepEqual(closure(['1'],index),['1','2','3','4'])
assert.equal(usage(room,'4').text,'地面 + 洞穴')
assert.equal(usage(room,'2').text,'洞穴')
assert.equal(usage({...room,caves:false},'2').enabled,false)
assert.equal(usage({...room,caves:false},'2').cave,true)
const both=planChange(room,['1'],index,['M','C'],true)
assert.deepEqual(both.changes,{M:['1','2','3'],C:['1','3']})
assert.match(both.lines[0],/前置/)
assert.deepEqual(room.modsM,['4'])
assert.deepEqual(planChange(room,['4'],index,['M'],false).changes,{M:['4'],C:[]})
assert.throws(()=>planChange(room,['4'],index,['C'],false),/仍需要/)
assert.deepEqual(planChange(room,['2','4'],index,['C'],false).changes.C,['2','4'])
assert.throws(()=>planChange(room,['4'],index,['M'],true),/无需更改/)
assert.throws(()=>planChange({...room,jit:true},['3014076942'],index,['M'],true),/LuaJIT/)
assert.throws(()=>planChange({...room,modsM:Array.from({length:128},(_,i)=>String(i+100))},['1'],index,['M'],true),/128/)
index.get('4').client=true
assert.throws(()=>planChange(room,['1'],index,['M'],true),/客户端/)
index.delete('4')
assert.throws(()=>planChange(room,['1'],index,['M'],true),/下载或修复/)
console.log('Mod library selection, dependencies, scope and limits OK')

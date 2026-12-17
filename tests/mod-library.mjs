// Run with Node 22.18+ (built-in TypeScript stripping).
import assert from 'node:assert/strict'
import {usage,closure,planChange} from '../frontend/src/management/library.ts'

const index=new Map()
for(const [id,requires] of [['1',['2','3']],['2',['4']],['3',['4']],['4',[]],['3014076942',[]]]){
  index.set(id,{id,requires,ready:true})
}
const room={modsM:['4'],modsC:['2','4'],caves:true,jit:false}
assert.deepEqual(closure(['1'],index),['1','2','3','4'])
assert.equal(usage(room,'4').text,'已启用')
assert.equal(usage(room,'4').legacy,'')
assert.equal(usage(room,'2').legacy,'仅洞穴')
assert.equal(usage(room,'1').text,'未启用')
assert.equal(usage({...room,caves:false},'2').enabled,false)
assert.equal(usage({...room,caves:false},'2').cave,true)
const both=planChange(room,['1'],index,true)
assert.deepEqual(both.changes,{M:['1','2','3'],C:['1','2','3']})
assert.equal(both.lines.length,1)
assert.match(both.lines[0],/前置/)
assert.deepEqual(room.modsM,['4'])
assert.deepEqual(room.modsC,['2','4'])
assert.throws(()=>planChange(room,['4'],index,false),/仍需要/)
assert.throws(()=>planChange({...room,caves:false},['4'],index,false),/仍需要/)
assert.deepEqual(planChange(room,['2','4'],index,false).changes,{M:['2','4'],C:['2','4']})
assert.deepEqual(planChange({...room,caves:false},['2'],index,true).changes,{M:['2'],C:['2']})
assert.deepEqual(planChange({...room,modsC:[]},['4'],index,true).changes,{M:['4'],C:['4']})
assert.throws(()=>planChange(room,['4'],index,true),/无需更改/)
const xuaner='3014076942'
index.set('5',{id:'5',ready:true,requires:[xuaner]})
for(const ids of [[xuaner],['5']]){
  assert.throws(()=>planChange({...room,jit:true},ids,index,true),/璇儿.*JIT2/)
  const star=planChange({...room,jit:true,starvejit:true},ids,index,true)
  assert.deepEqual(star.changes,planChange(room,ids,index,true).changes)
  assert(star.changes.M.includes(xuaner)&&star.changes.C.includes(xuaner))
}
assert.throws(()=>planChange({...room,modsM:Array.from({length:127},(_,i)=>String(i+100))},['1'],index,true),/128/)
const draft={caves:false,jit:false}
const enable=planChange(draft,['1','3'],index,true)
assert.deepEqual(enable.changes,{M:['1','3','2','4'],C:['1','3','2','4']})
assert.equal(usage({...draft,modsM:enable.changes.M,modsC:enable.changes.C},'1').legacy,'')
index.get('4').client=true
assert.throws(()=>planChange(room,['1'],index,true),/客户端/)
index.delete('4')
assert.throws(()=>planChange(room,['1'],index,true),/下载或修复/)
console.log('Shared room mod selection, legacy references, dependencies and limits OK')

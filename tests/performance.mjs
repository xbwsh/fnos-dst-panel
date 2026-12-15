// Node 24 can strip the TypeScript types in this pure assessment module.
import assert from 'node:assert/strict'
import {assess,simulation} from '../frontend/src/assess.ts'
const device={cores:4,load1:0.8,available:8*1048576,disk:20*1048576,writable:true}
function measure(metrics=[],overrides={}){
 return assess({...device,...overrides},[{phase:'running',name:'样例',metrics}])
}
const normal={world:'Master',cpu:30,speed:99,samples:5,slow:0}
assert.equal(measure([normal]).risk,false)
assert.match(measure([normal]).verdict,/暂未见/)
assert.match(measure([{...normal,speed:null}]).verdict,/等待/)
assert.match(measure([{...normal,samples:4}]).verdict,/等待/)
assert.equal(measure([{...normal,slow:2}]).risk,false)
assert.match(measure([normal,{...normal,world:'Caves',slow:3,speed:70}]).reasons.join(),/洞穴/)
assert.equal(measure([normal],{available:1024}).limited,true)
assert.equal(measure([],{available:null}).limited,true)
assert.equal(measure([],{load1:4}).risk,true)
assert.equal(measure([],{disk:1024}).risk,true)
assert.equal(measure([],{writable:false}).risk,true)
assert.equal(measure([{...normal,cpu:100}]).risk,true)
const pair={phase:'running',name:'双世界',caves:true,metrics:[normal]}
assert.equal(assess(device,[pair]).measured,false)
assert.equal(assess(device,[pair]).sampled,1)
assert.equal(assess(device,[pair]).expected,2)
assert.match(assess(device,[pair]).verdict,/部分世界/)
for(const [speed,slow,status] of [[99,0,'流畅'],[96,0,'正常'],[92,0,'轻微降速'],[85,1,'短时波动'],[85,3,'明显降速'],[70,4,'严重降速']]){
 assert.equal(simulation({...normal,speed,slow}),status)
}
const idle={...normal,speed:null,samples:0,sampleState:'empty',world:'Caves'}
assert.equal(assess(device,[{...pair,metrics:[normal,idle]}]).measured,true)
assert.equal(measure([idle]).measured,false)
assert.equal(measure([{...idle,sampleState:'timeout'}]).risk,true)
console.log('Performance guidance OK')

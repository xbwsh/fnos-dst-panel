import {computed,ref,watch} from 'vue'
import {defineStore} from 'pinia'
import {readDevice,readRooms,type Benchmark,type Device,type Room} from '../api'
import {sessionExpired,roomsStale} from '../gateway'

const stamp=()=>new Date().toLocaleTimeString('zh-CN',{hour12:false})
export const usePanel=defineStore('panel',()=>{
  const management=ref<Awaited<ReturnType<typeof readRooms>>>()
  const benchmark=ref<Benchmark>()
  const previous=ref<Benchmark['result']>(null)
  let latest:Benchmark['result']=null
  const rooms=ref<Room[]>([]),device=ref<Device>()
  const busy=ref(false),deviceStale=ref(false)
  const updated=ref(''),deviceUpdated=ref('')
  const error=computed(()=>[
    roomsStale.value?'房间状态刷新失败'+(updated.value?'，保留 '+updated.value+' 的数据':'')+'，相关操作已暂停。':'',
    deviceStale.value?'设备信息刷新失败'+(deviceUpdated.value?'，保留 '+deviceUpdated.value+' 的数据':'')+'。':''
  ].filter(Boolean).join(' '))
  let pending:Promise<void>|undefined
  let controller:AbortController|undefined
  watch(sessionExpired,expired=>{
    if(!expired)return
    controller?.abort()
    management.value=benchmark.value=device.value=undefined
    rooms.value=[]
    latest=previous.value=null
    updated.value=deviceUpdated.value=''
  },{flush:'sync'})
  function refresh(){
    if(document.hidden||sessionExpired.value)return
    return pending??=fetchPanel().finally(()=>{pending=undefined})
  }
  async function fetchPanel(){
    busy.value=true
    const request=new AbortController()
    controller=request
    const timer=setTimeout(()=>request.abort(),10000)
    try{
      await Promise.all([
        readRooms(request.signal).then(data=>{
          if(sessionExpired.value)return
          management.value=data
          const score=data.benchmark?.result
          if(score&&score.at!==latest?.at){
            previous.value=latest
            latest=score
          }
          benchmark.value=data.benchmark
          rooms.value=data.rooms
          updated.value=stamp()
          roomsStale.value=false
        },()=>{roomsStale.value=true}),
        readDevice(request.signal).then(data=>{
          if(sessionExpired.value)return
          device.value=data
          deviceUpdated.value=stamp()
          deviceStale.value=false
        },()=>{deviceStale.value=true})
      ])
    }finally{clearTimeout(timer);busy.value=false;controller=undefined}
  }
  return {management,benchmark,previous,rooms,device,busy,error,updated,deviceUpdated,roomsStale,deviceStale,sessionExpired,refresh}
})

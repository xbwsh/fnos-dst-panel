import {ref} from 'vue'
import {defineStore} from 'pinia'
import {readPanel,type Benchmark,type Device,type Room} from '../api'

export const usePanel=defineStore('panel',()=>{
  const management=ref<Awaited<ReturnType<typeof readPanel>>["management"]>()
  const benchmark=ref<Benchmark>()
  const previous=ref<Benchmark['result']>(null)
  let latest:Benchmark['result']=null
  const rooms=ref<Room[]>([]),device=ref<Device>()
  const busy=ref(false),error=ref(''),updated=ref('')
  let pending:Promise<void>|undefined
  function refresh(){
    if(document.hidden)return
    return pending??=fetchPanel().finally(()=>{pending=undefined})
  }
  async function fetchPanel(){
    busy.value=true
    const controller=new AbortController()
    const timer=setTimeout(()=>controller.abort(),10000)
    try{
      const data=await readPanel(controller.signal)
      management.value=data.management
      const score=data.benchmark?.result
      if(score&&score.at!==latest?.at){
        previous.value=latest
        latest=score
      }
      benchmark.value=data.benchmark
      rooms.value=data.rooms
      device.value=data.device
      updated.value=new Date().toLocaleTimeString('zh-CN',{hour12:false})
      error.value=''
    }catch(e){
      rooms.value=[]
      device.value=undefined
      updated.value=''
      error.value=e instanceof Error&&e.name==='Error'?e.message:'连接失败，请检查网络后重试。'
    }finally{clearTimeout(timer);busy.value=false}
  }
  return {management,benchmark,previous,rooms,device,busy,error,updated,refresh}
})

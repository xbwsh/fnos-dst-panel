import type {Room,JournalSource} from './api'

export const phaseNames:Record<string,string>={
  '':'已关闭',running:'运行中',starting:'开启中',stopping:'关闭中',failed:'异常退出',
  timeout:'退出超时',backoff:'等待重试',unconfirmed:'等待响应',restarting:'重启中'
}
export const sourceNames:Record<JournalSource,string>={Master:'地面',Caves:'洞穴',Room:'房间'}
export const phaseText=(phase:string)=>phaseNames[phase]??'状态未知'
export const off=(phase:string)=>phase===''||phase==='failed'
export const separate=(room:Room)=>room.caves&&room.masterPhase!=null&&room.cavesPhase!=null
// The aggregate phase can be "starting" or "unconfirmed" while only the caves are recovering.
export const masterRunning=(room:Room)=>room.phase==='running'||(
  room.masterPhase==='running'&&['starting','unconfirmed'].includes(room.phase))
export const engine=(room:Room,world:'Master'|'Caves')=>{
  if(!room.jit||room.reverted||world==='Caves'&&room.cavesFallback)return '原版 Lua'
  return (world==='Master'?room.masterVm:room.cavesVm)||'等待检测'
}

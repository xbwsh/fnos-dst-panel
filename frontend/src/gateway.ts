import {ref} from 'vue'

// Both Vue and the shadow-DOM editor use this gateway. Once fnOS rejects a
// session, never restore a previous administrator's data on a later poll.
export const sessionExpired=ref(false)
export const roomsStale=ref(false)
const loginMessage='登录已失效，请从飞牛管理员桌面重新打开应用。'

function needsRooms(url:string,body:RequestInit['body']){
  if(url.endsWith('/archive/upload'))return true
  if(!url.endsWith('/rooms')||typeof body!=='string')return false
  const [scope,op,,action]=body.split('\n')
  if(scope==='preset'&&op==='list')return false
  if(scope==='catalog'||scope==='schema')return false
  if(scope==='runtime')return !['logs','history','players'].includes(action)&&!/^(journal|alerts)(:|$)/.test(action)
  if(scope==='archive')return action!=='list'
  if(scope==='tasks')return op!=='inspect'
  return true
}

export async function panelFetch(url:string,init:RequestInit={}){
  if(sessionExpired.value)throw Error(loginMessage)
  if(roomsStale.value&&init.method==='POST'&&needsRooms(url,init.body))
    throw Error('房间状态未刷新，暂时无法提交操作。请刷新后重试。')
  const res=await fetch(url,init)
  if(res.status===401||res.status===403||res.type==='opaqueredirect'||
    (res.ok&&res.headers.get('content-type')?.includes('text/html')))sessionExpired.value=true
  if(sessionExpired.value)throw Error(loginMessage)
  return res
}

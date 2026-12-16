export interface Metric {
  world:'Master'|'Caves'
  cpu:number|null
  rss:number|null
  speed:number|null
  entities:number|null
  samples:number
  slow:number
  luaUs:number|null
  sampleState:string
  online:number|null
  consoleAge:number|null
  clockAge:number|null
  validAge:number|null
  rosterAge:number|null
  day:number|null
  season:string
  period:string
}
export type History=Partial<Record<Metric['world'],[number,number|null,number|null,number|null,number|null,number|null][]>>
export interface Benchmark {
  busy:boolean
  wait:number
  result:null|{single:number;multi:number;workers:number;writeUs:number|null;readUs:number|null;at:number}
}
export interface ModTask {
  key:string;id:string;mode:'add'|'update'|'repair';name?:string
  state:'queued'|'checking'|'waiting'|'ready'|'running'|'failed'|'cancelled'|'done'
  message:string;created:number;changed:number;approval?:string;direct?:boolean
  dependencies?:{id:string;name:string;installed:boolean}[]
}
export interface RoomIssue {
  id:number
  message:string
  active:boolean
  phase:string
  rev?:string
}
export interface Workshop {
  queueError?:string
  tasks?:ModTask[]
  steam:boolean
  items:{id:string,manifest?:string,requires?:string[],client?:boolean,ready:boolean,name?:string,author?:string,version?:string,bytes?:number}[]
  job:null|{id:string,rootId:string,position:number,count:number,bytes:number,update:boolean,stage:'running'|'failed'|'cancelled'|'done',message:string,elapsed:number,control:null|{id:string,canCancel:boolean,cancelling:boolean}}
}
export interface Room {
  modsM?:string[]
  modsC?:string[]
  rev:string
  metrics:Metric[]
  cpu:number|null
  rss:number|null
  uptime:number
  token:boolean
  locked:boolean
  id:number
  name:string
  phase:string
  players:number
  online:number|null
  port:number
  caves:boolean
  jit:boolean
  starvejit?:boolean
  reverted:boolean
  fallbackReason:string
  masterReady:boolean
  cavesReady:boolean
  shared:boolean
  masterLogOnly:boolean
  cavesLogOnly:boolean
  masterVm:string
  cavesVm:string
}
export interface Device {
  system:string
  arch:string
  cpu:string
  cores:number
  kernel:string
  total:number|null
  available:number|null
  disk:number|null
  load1:number|null
  writable:boolean
  game:boolean
}
export const size=(kb:number|null)=>kb!=null&&Number.isFinite(kb)?(kb/1048576).toFixed(1)+' GiB':'—'
export async function readPanel(signal:AbortSignal){
  async function get(path:string){
    const r=await fetch('/app/dstpanel/api/'+path,{credentials:'same-origin',redirect:'manual',cache:'no-store',signal})
    if(r.status===401||r.status===403||r.type==='opaqueredirect'||(r.ok&&!r.headers.get('content-type')?.includes('application/json')))
      throw Error('请从飞牛管理员桌面重新打开应用。')
    if(!r.ok)throw Error('未能连接管理服务，请稍后重试。')
    return r.json()
  }
  const [data,device]=await Promise.all([get('rooms'),get('snapshot')])
  if(!Array.isArray(data.rooms)||typeof device?.writable!=='boolean')throw Error('面板数据不完整，请检查服务状态。')
  return {management:data,benchmark:data.benchmark as Benchmark,rooms:data.rooms as Room[],device:device as Device}
}
export type Operation='start'|'restart'|'stop'|'force'|'history'|'lua-test'
export async function postRoom(body:string){
  const response=await fetch('/app/dstpanel/api/rooms',{
    method:'POST',credentials:'same-origin',redirect:'manual',cache:'no-store',
    headers:{'X-DST-Action':'rooms','Content-Type':'text/plain;charset=UTF-8'},
    body,signal:AbortSignal.timeout(12000)
  })
  if(!response.headers.get('content-type')?.includes('application/json'))throw Error('请重新登录飞牛管理员账号')
  const result=await response.json()
  if(!response.ok||result.error)throw Error(result.error||'请求失败，请刷新重试')
  return result
}
export async function readRoomPassword(room:Room):Promise<string>{
  const {password}=await postRoom(['password',room.id,room.rev].join('\n'))
  if(typeof password!=='string'||!password||/[\r\n]/.test(password))throw Error('无法读取房间密码，请刷新后重试')
  return password
}
export const runtime=(r:Pick<Room,'id'|'rev'>,op:Operation)=>postRoom(['runtime',r.id,r.rev,op].join('\n'))

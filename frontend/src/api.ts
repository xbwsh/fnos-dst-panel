import {panelFetch} from './gateway'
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
export interface RemovalEntry {
  id:string;manifest:string;name:string
  state:'pending'|'done'|'skipped'|'failed'|'cancelled'
  message:string
}
export interface ModTask {
  key:string;id:string;mode:'add'|'update'|'repair'|'remove';name?:string
  state:'queued'|'checking'|'waiting'|'blocked'|'ready'|'running'|'failed'|'cancelled'|'done'
  message:string;created:number;changed:number;approval?:string;direct?:boolean
  dependencies?:{id:string;name:string;installed:boolean}[]
  reservedIds?:string[]
  entries?:RemovalEntry[]
}
export interface RoomIssue {
  id:number
  message:string
  active:boolean
  phase:string
  rev?:string
}
export type JournalSource='Master'|'Caves'|'Room'
export interface JournalRecord {
  id:string
  time:number
  shard:JournalSource
  level:'info'|'warning'|'error'
  message:string
  ack?:boolean
}
export interface Workshop {
  queueError?:string
  tasks?:ModTask[]
  steam:boolean
  items:{id:string,manifest?:string,requires?:string[],requiresError?:string,requiresUnknown?:boolean,client?:boolean,ready:boolean,name?:string,author?:string,version?:string,bytes?:number}[]
  job:null|{id:string,taskKey?:string,rootId:string,position:number,count:number,bytes:number,update:boolean,stage:'running'|'failed'|'cancelled'|'done',message:string,elapsed:number,control:null|{id:string,canCancel:boolean,cancelling:boolean}}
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
  runtimeRev?:string
  masterPhase?:string
  cavesPhase?:string
  cavesRetries?:number
  cavesWait?:number
  cavesError?:string
  cavesFallback?:string
  auto?:boolean
  retries?:number
  wait?:number
  alertCount?:number
  lastAlert?:JournalRecord|null
  journalError?:boolean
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
async function get(path:string,signal:AbortSignal){
  const r=await panelFetch('/app/dstpanel/api/'+path,{credentials:'same-origin',redirect:'manual',cache:'no-store',signal})
  if(!r.ok||!r.headers.get('content-type')?.includes('application/json'))throw Error('管理服务暂不可用')
  return r.json()
}
export async function readRooms(signal:AbortSignal){
  const data=await get('rooms',signal)
  if(!Array.isArray(data?.rooms)||data.error)throw Error('房间数据不完整')
  return data
}
export async function readDevice(signal:AbortSignal):Promise<Device>{
  const data=await get('snapshot',signal)
  if(typeof data?.writable!=='boolean')throw Error('设备数据不完整')
  return data
}
export type WorldOp='start-master'|'restart-master'|'stop-master'|'start-caves'|'restart-caves'|'stop-caves'|'force-caves'
export type Operation='start'|'restart'|'stop'|'force'|'history'|'lua-test'|WorldOp|'journal'|'alerts'|`journal:${string}`|`alerts:${string}`|`ack:${string}`
export type WorldPreview={draftId:number;worldM:string;worldC:string;count:number;locked:boolean}
async function postAction(action:'rooms'|'lobby',body:string,timeout:number){
  const response=await panelFetch('/app/dstpanel/api/'+action,{
    method:'POST',credentials:'same-origin',redirect:'manual',cache:'no-store',
    headers:{'X-DST-Action':action,'Content-Type':'text/plain;charset=UTF-8'},
    body,signal:AbortSignal.timeout(timeout)
  })
  if(!response.headers.get('content-type')?.includes('application/json'))throw Error('管理服务暂不可用，请稍后重试')
  const result=await response.json()
  if(!response.ok||result.error)throw Error(result.error||'请求失败，请刷新重试')
  return result
}
export const postRoom=(body:string)=>postAction('rooms',body,12000)
export const postLobby=(body:string)=>postAction('lobby',body,18000)
export async function readRoomPassword(room:Room):Promise<string>{
  const {password}=await postRoom(['password',room.id,room.rev].join('\n'))
  if(typeof password!=='string'||!password||/[\r\n]/.test(password))throw Error('无法读取房间密码，请刷新后重试')
  return password
}
export function runtime(r:Pick<Room,'id'|'rev'|'runtimeRev'>,op:Operation){
  const revision=r.runtimeRev&&/^(start|restart|stop|force)-(master|caves)$/.test(op)?':'+r.runtimeRev:''
  return postRoom(['runtime',r.id,r.rev,op+revision].join('\n'))
}

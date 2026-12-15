import type {Device,Room} from './api'

export function assess(device:Device,rooms:Room[]){
  const reasons:string[]=[]
  const active=rooms.filter(r=>r.phase==='running')
  const shards=active.flatMap(r=>r.metrics.map(m=>({...m,name:r.name+' · '+(m.world==='Master'?'地面':'洞穴')})))
  const load=device.load1!=null&&device.cores>0?device.load1/device.cores:null
  const memory=device.available==null?null:device.available/1048576
  if(!device.writable)reasons.push('数据目录不可写，先检查应用权限和存储。')
  if(memory!=null&&memory<2)reasons.push('可用内存不足 2 GiB，先关闭其他高占用任务。')
  if(device.disk!=null&&device.disk<2*1048576)reasons.push('可用磁盘不足 2 GiB，先为存档和更新腾出空间。')
  if(load!=null&&load>=1)reasons.push('一分钟负载达到逻辑核心数，检查其他任务和磁盘等待。')
  for(const s of shards){
    if(s.slow>=3)reasons.push(s.name+' 连续三次模拟速度低于 90%，建议检查实体数量和近期新增的模组。')
    if(s.cpu!=null&&s.cpu>=90)reasons.push(s.name+' 进程当前用量接近或超过一个逻辑核，请对照趋势判断。')
  }
  if(rooms.some(r=>r.phase==='unconfirmed'))reasons.push('有世界长时间未响应，请检查房间日志。')
  const sampled=shards.filter(s=>s.speed!=null&&s.samples>=5).length
  const expected=active.reduce((sum,r)=>sum+(r.caves?2:1),0)
  const measured=sampled>0&&sampled===expected
  const missing=memory==null||device.disk==null||load==null
  const limited=missing||device.cores<2||memory<4||load>=0.7
  const risk=reasons.length>0
  const verdict=risk?'需要关注':missing?'设备数据不足':limited?'资源余量有限':measured?'暂未见持续降速':sampled?'部分世界等待实测':'等待玩家入服实测'
  const explanation=missing?'缺少设备读数，请查看设备信息。':limited?'可用内存低于 4 GiB、逻辑核不足 2 个或系统负载达到核心数的 70%。':
    '已有 '+sampled+' / '+expected+' 个世界连续取得 5 次有效样本。无人或暂停的世界需恢复运行后再观察。'
  return {reasons,verdict,risk,explanation,limited,measured,sampled,expected}
}

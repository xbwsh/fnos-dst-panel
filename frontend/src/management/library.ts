import type {Workshop} from '../api'

export type Item=Workshop['items'][number]
export type Side='M'|'C'
export interface Selection {modsM?:string[],modsC?:string[],caves:boolean,jit:boolean}
export const worldName={M:'地面',C:'洞穴'}
export function usage(room:Selection,id:string){
  const master=!!room.modsM?.includes(id),cave=!!room.modsC?.includes(id)
  const enabled=master||cave&&room.caves
  return {master,cave,enabled,text:master?(cave&&room.caves?'地面 + 洞穴':'地面'):cave&&room.caves?'洞穴':'未启用'}
}

// Resolve known dependencies from the local library without starting Steam requests.
export function closure(ids:string[],index:Map<string,Item>){
  const found=new Set(ids)
  for(const id of found)for(const dep of index.get(id)?.requires??[])found.add(dep)
  return [...found]
}

export function planChange(room:Selection,ids:string[],index:Map<string,Item>,sides:Side[],enable:boolean){
  const requested=new Set(ids)
  const changes:{M:string[],C:string[]}={M:[],C:[]}
  const name=(id:string)=>index.get(id)?.name||id
  const lines:string[]=[]
  const order=enable?closure(ids,index):ids
  for(const side of sides){
    const current=new Set(side==='M'?room.modsM:room.modsC)
    const next=new Set(current)
    const title=worldName[side]
    for(const id of order){
      if(enable){
        const item=index.get(id)
        if(item?.client)throw Error(name(id)+' 仅供客户端使用')
        if(!item?.ready)throw Error('请先下载或修复 '+name(id)+'，再批量启用')
        if(id==='3014076942'&&room.jit&&(side==='M'||room.caves))throw Error('「璇儿」与 LuaJIT 不兼容，请先切换到原版 Lua')
        next.add(id)
      }else next.delete(id)
    }
    if(next.size>128)throw Error(title+'最多启用 128 个模组')
    if(!enable)for(const id of next){
      const needed=index.get(id)?.requires?.find(dep=>requested.has(dep)&&current.has(dep))
      if(needed)throw Error(title+'的「'+name(id)+'」仍需要「'+name(needed)+'」，请一起停用或保留该前置')
    }
    const diff=order.filter(id=>current.has(id)!==next.has(id))
    changes[side]=diff
    if(diff.length)lines.push(title+' · '+diff.map(id=>name(id)+(requested.has(id)?'':'（前置）')).join('、'))
  }
  if(!lines.length)throw Error('所选世界的配置无需更改')
  return {enable,changes,lines}
}

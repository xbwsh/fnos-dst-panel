import type {Workshop} from '../api'

export type Item=Workshop['items'][number]
export interface Selection {modsM?:string[],modsC?:string[],caves:boolean,jit:boolean,starvejit?:boolean}
export const XUANER_ID='3014076942'
export const XUANER_CONFLICT='「璇儿」模组与 JIT2 不兼容，请改用 StarveJIT 或原版 Lua，或停用该模组。'
// A legacy room keeps its actual per-shard state until its owner saves the
// merged draft. A disabled cave may still hold the only reference to a mod.
export function usage(room:Selection,id:string){
  const master=!!room.modsM?.includes(id),cave=!!room.modsC?.includes(id)
  const enabled=master||(cave&&room.caves)
  const legacy=master===cave?'':master?'仅地面':room.caves?'仅洞穴':'洞穴已关闭，保留勾选'
  return {master,cave,enabled,legacy,text:enabled?'已启用':'未启用'}
}

// Resolve known dependencies from the local library without starting Steam requests.
export function closure(ids:string[],index:Map<string,Item>){
  const found=new Set(ids)
  for(const id of found)for(const dep of index.get(id)?.requires??[])found.add(dep)
  return [...found]
}

export function planChange(room:Selection,ids:string[],index:Map<string,Item>,enable:boolean){
  const requested=new Set(ids)
  const name=(id:string)=>index.get(id)?.name||id
  const order=enable?closure(ids,index):[...requested]
  const current=new Set([...(room.modsM??[]),...(room.modsC??[])])
  const next=new Set(current)
  for(const id of order){
    if(enable){
      const item=index.get(id)
      if(item?.client)throw Error(name(id)+' 仅供客户端使用')
      if(!item?.ready)throw Error('请先下载或修复 '+name(id)+'，再批量启用')
      if(id===XUANER_ID&&room.jit&&!room.starvejit)throw Error(XUANER_CONFLICT)
      next.add(id)
    }else next.delete(id)
  }
  if(next.size>128)throw Error('每个房间最多启用 128 个模组，请先停用部分模组')
  if(!enable)for(const id of next){
    const needed=index.get(id)?.requires?.find(dep=>requested.has(dep)&&current.has(dep))
    if(needed)throw Error('「'+name(id)+'」仍需要「'+name(needed)+'」，请一起停用或保留该前置')
  }
  // Selecting a legacy mod on one shard must also allow enabling it across
  // the entire room. Both the editor and closed caves receive the same delta.
  const diff=order.filter(id=>enable
    ? !room.modsM?.includes(id)||!room.modsC?.includes(id)
    : current.has(id))
  if(!diff.length)throw Error('所选模组的配置无需更改')
  const lines=[diff.map(id=>name(id)+(requested.has(id)?'':'（前置）')).join('、')]
  return {enable,changes:{M:diff,C:[...diff]},lines}
}

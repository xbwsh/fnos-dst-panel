import {postRoom} from '../api'

export type Preview=(data:any)=>void
export async function fetchCatalog(args:string[],active:()=>boolean,consume:(item:any)=>void,preview?:Preview){
  const first=await postRoom(['catalog',...args].join('\n'))
  const accept=(data:any)=>{
    if(active())for(const item of data.rows??[])consume(item)
    return data
  }
  if(!first.ticket)return accept(first)
  if(first.cacheAge!=null)preview?.(accept(first))
  const until=Date.now()+119000
  for(let i=0;active()&&Date.now()<until;i++){
    await new Promise(resolve=>setTimeout(resolve,i<6?500:1200))
    if(!active())break
    const data=await postRoom('catalog\npoll\n'+first.ticket)
    if(!data.pending)return accept(data)
  }
  throw Error('查询超时，请重试')
}

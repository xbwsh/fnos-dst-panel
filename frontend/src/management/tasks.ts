import {postRoom,type ModTask} from '../api'
import type {bindControls} from './controls.js'

export const stateText={queued:'排队中',checking:'检查前置',waiting:'待确认',blocked:'等待停服',ready:'等待下载',running:'下载中',done:'已完成',failed:'失败',cancelled:'已取消'}
export const modeText={add:'下载',update:'更新',repair:'检查前置',remove:'移除'}
export const activeTask=(v:ModTask)=>!['done','failed','cancelled'].includes(v.state)
// A removal keeps its first ID as a label even after that target has been released.
export const targetsMod=(task:ModTask,id:string)=>task.mode==='remove'?task.reservedIds?.includes(id):task.id===id
export const modTaskLabel=(task:ModTask)=>task.mode==='remove'?'待移除':stateText[task.state]
export const sendTask=(...parts:string[])=>postRoom(['tasks',...parts].join('\n'))
export async function confirmTask(task:ModTask,ask:ReturnType<typeof bindControls>['requestConfirm'],present:()=>boolean){
  const data=await sendTask('inspect',task.key)
  const row:ModTask=data.row
  if(!present()||!row?.approval||row.approval!==task.approval)return
  const action=row.mode==='update'?'更新':'下载'
  const deps=row.dependencies||[]
  const title=row.direct?'未能检查前置模组':'需要下载 '+deps.filter(m=>!m.installed).length+' 个前置模组'
  const lines=[(row.name||'工坊模组')+' · '+row.id]
  if(row.direct)lines.push(row.message,'仅'+action+'该模组可能导致缺少前置，请手动核对依赖。')
  else{
    if(row.message?.startsWith('前置清单已变化'))lines.push(row.message)
    lines.push(...deps.map(m=>(m.installed?'已安装':'待下载')+' · '+(m.name||'工坊模组')+'（'+m.id+'）'))
  }
  lines.push('仅在信任这些来源时继续。启用模组后专服会执行其代码。')
  const yes=row.direct?'仅'+action+'此项':row.mode==='repair'?'下载前置':row.mode==='update'?'补齐并更新':'一起下载'
  if(await ask(title,lines.join('\n'),yes)&&present())await sendTask('approve',row.key,row.approval)
}

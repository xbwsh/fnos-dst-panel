import {inject,onBeforeUnmount,provide,type InjectionKey} from 'vue'

// Each mounted view can add its own read-only requests to the header refresh.
type Refresh=(panel:Promise<void>)=>Promise<unknown>|void
const refreshKey:InjectionKey<Set<Refresh>>=Symbol('page refresh')
export function providePageRefresh(){
  const readers=new Set<Refresh>()
  provide(refreshKey,readers)
  return (panel:Promise<void>)=>Promise.all([panel,...Array.from(readers,read=>read(panel))])
}
export function usePageRefresh(read:Refresh){
  const readers=inject(refreshKey)!
  readers.add(read)
  onBeforeUnmount(()=>readers.delete(read))
}

// Router changes have an in-panel dialog. Tab close/reload only permits
// the browser's own warning and must never persist the user's credentials.
export function useUnsavedChanges(hasChanges:()=>boolean){
  function warn(event:BeforeUnloadEvent){
    if(!hasChanges())return
    event.preventDefault()
    event.returnValue=true
  }
  window.addEventListener('beforeunload',warn)
  onBeforeUnmount(()=>window.removeEventListener('beforeunload',warn))
}
type Ask=(title:string,body:string,action:string,tone:'warning',cancel:string)=>Promise<boolean>
export function confirmDiscard(ask:Ask,subject:string){
  return ask('放弃修改？',subject+'有未保存的修改，放弃后将恢复已保存的内容。','放弃修改','warning','继续编辑')
}

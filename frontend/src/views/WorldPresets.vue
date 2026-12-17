<script setup lang="ts">
import {computed,inject,onMounted,onBeforeUnmount,ref} from 'vue'
import {NButton,NDropdown,NInput,NSelect} from 'naive-ui'
import {Ellipsis,RefreshCw} from '@lucide/vue'
import {controlsKey} from '../management/context'
import {postRoom,type WorldPreview} from '../api'

type Preset=Pick<WorldPreview,'worldM'|'worldC'>&{id:string;rev:string;name:string}
const props=defineProps<{preview:WorldPreview}>()
const controls=inject(controlsKey)!
const defaults:Preset={id:'official',name:'官方默认设置',rev:'',worldM:'',worldC:''}
const rows=ref<Preset[]>([])
const selected=ref(defaults.id)
const current=computed(()=>rows.value.find(row=>row.id===selected.value)??defaults)
const choices=computed(()=>[defaults,...rows.value].map(row=>({value:row.id,label:row.name})))
const busy=ref(false)
const status=ref(''),error=ref('')
const form=ref<'create'|'rename'|null>(null)
const name=ref('')
const actions=computed(()=>[
  {key:'update',label:'用当前配置覆盖',disabled:!props.preview.count},
  {key:'rename',label:'重命名'},
  {key:'delete',label:'删除预设'}
])
let active=true
onBeforeUnmount(()=>{active=false})
async function run(work:()=>Promise<void>){
  if(busy.value)return
  busy.value=true
  status.value=error.value=''
  try{await work()}
  catch(e){error.value=e instanceof Error?e.message:'无法访问世界预设，请稍后重试'}
  finally{busy.value=false}
}
async function request(...args:string[]){
  const data=await postRoom(['preset',...args].join('\n'))
  if(data.protocol!==1||!Array.isArray(data.presets))throw Error('无法读取预设列表')
  rows.value=data.presets
  selected.value=current.value.id
}
const refresh=()=>run(()=>request('list'))
onMounted(refresh)
function start(op:'create'|'rename'){
  status.value=error.value=''
  name.value=op==='rename'?current.value.name:''
  form.value=op
}
function saveName(){
  const title=name.value.trim(),row=current.value
  if(!form.value||!title||/[\r\n]/.test(title))return
  const create=form.value==='create'
  const {worldM,worldC}=create?props.preview:row
  if(create&&!props.preview.count)return
  void run(async()=>{
    await request(...(create?['create']:['update',row.id,row.rev]),title,worldM,worldC)
    selected.value=rows.value[0].id
    form.value=null
    status.value=create?'预设已保存，可在其他房间使用。房间改动仍需点击「保存配置」。':'预设已重命名。'
  })
}
function perform(action:string){
  const row=current.value
  if(action==='rename')return start('rename')
  void run(async()=>{
    const snapshot=props.preview
    const message=action==='apply'
      ?['应用世界预设','「'+row.name+'」将替换当前草稿中地面和洞穴的世界选项。'+
        (snapshot.locked?'已有存档锁定的地图生成设置将保留。':'')+'点击「保存配置」后才会写入房间。','应用预设']
      :action==='update'
        ?['覆盖世界预设','用当前两个世界的改动覆盖「'+row.name+'」。已应用该预设的房间不会改变。','确认覆盖']
        :['删除世界预设','确定删除「'+row.name+'」？已应用该预设的房间不会改变。','确认删除']
    if(!await controls.requestConfirm(message[0],message[1],message[2])||!active)return
    if(snapshot!==props.preview)throw Error('配置已变化，请重新操作')
    if(action==='apply'){
      if(row.id!==defaults.id){
        await request('list')
        if(!active)return
        if(current.value.rev!==row.rev)throw Error('预设已变化，请重新选择')
      }
      controls.applyPreset(row,snapshot.draftId)
      status.value='已应用到草稿，请核对后保存配置。'
    }else if(action==='update'){
      await request('update',row.id,row.rev,row.name,snapshot.worldM,snapshot.worldC)
      status.value='预设已更新。'
    }else{
      await request('delete',row.id,row.rev)
      status.value='预设已删除。'
    }
  })
}
</script>

<template>
<section class="preset-library" aria-label="世界预设">
  <div class="preset-row">
    <strong>已修改 {{ preview.count }} 项</strong>
    <template v-if="!form">
      <NSelect class="preset-picker" aria-label="选择世界预设" v-model:value="selected"
        :options="choices" :disabled="busy" @update:value="status=error=''" />
      <NButton :disabled="busy" @click="perform('apply')">应用</NButton>
      <NDropdown v-if="current.id!==defaults.id" trigger="click" :options="actions" @select="perform">
        <NButton :disabled="busy" aria-label="管理所选预设"><Ellipsis :size="18"/></NButton>
      </NDropdown>
      <NButton quaternary :disabled="busy" aria-label="刷新预设" @click="refresh"><RefreshCw :size="16"/></NButton>
      <NButton type="primary" :disabled="busy||!preview.count" @click="start('create')">保存为预设</NButton>
    </template>
    <template v-else>
      <NInput v-model:value="name" class="preset-picker" placeholder="预设名称，最多 32 个字符" :maxlength="32"
        :disabled="busy" @keydown.enter.stop.prevent="saveName" @keydown.esc.stop="form=null"/>
      <NButton :disabled="busy" @click="form=null;error=''">取消</NButton>
      <NButton type="primary" :loading="busy" :disabled="!name.trim()||(form==='create'&&!preview.count)"
        @click="saveName">{{ form==='rename'?'确认重命名':'保存预设' }}</NButton>
    </template>
  </div>
  <small v-if="error" role="alert">{{ error }}</small>
  <small v-else-if="status" role="status">{{ status }}</small>
</section>
</template>

<style scoped>
.preset-row{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.preset-picker{flex:1 1 180px;min-width:0;max-width:min(100%,360px)}
.preset-library small{display:block;margin-top:6px;color:var(--sub);overflow-wrap:anywhere}
.preset-library [role=alert]{color:var(--danger,#b44a20)}
</style>

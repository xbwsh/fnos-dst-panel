<script setup lang="ts">
import {usePanel} from '../stores/panel'
import {size} from '../api'
import {Cpu,MemoryStick,HardDrive} from '@lucide/vue'
const panel=usePanel()
</script>
<template>
<template v-if="panel.device">
 <div class="metrics device-stats">
  <article><Cpu/><small>1 分钟负载</small><b>{{panel.device.load1??'—'}}</b><small>{{panel.device.cores??'—'}} 个逻辑核</small></article>
  <article><MemoryStick/><small>可用内存</small><b>{{size(panel.device.available)}}</b><small>共 {{size(panel.device.total)}}</small></article>
  <article><HardDrive/><small>可用磁盘</small><b>{{size(panel.device.disk)}}</b><small>应用数据卷</small></article>
 </div>
 <div class="rooms mt-4">
  <article>
   <h2>系统与处理器</h2>
   <dl>
    <div class="detail"><dt>系统版本</dt><dd>{{panel.device.system?'fnOS '+panel.device.system:'未提供'}}</dd></div>
    <div class="detail"><dt>内核</dt><dd>{{panel.device.kernel||'—'}}</dd></div>
    <div class="detail"><dt>架构</dt><dd>{{panel.device.arch||'—'}}</dd></div>
    <div class="detail"><dt>处理器</dt><dd>{{panel.device.cpu||'—'}}</dd></div>
   </dl>
  </article>
  <article>
   <h2>运行环境</h2>
   <dl>
    <div class="detail"><dt>数据目录</dt><dd :class="panel.device.writable?'good':'warn'">{{panel.device.writable?'可读写':'写入检查失败'}}</dd></div>
    <div class="detail"><dt>饥荒专服</dt><dd>{{panel.device.game?'已检测到':'未检测到'}}</dd></div>
   </dl>
   <RouterLink class="primary inline-block mt-4" to="/tools">安装与更新 →</RouterLink>
  </article>
 </div>
</template>
</template>
<style scoped>
dt{flex:none}
.device-stats b{overflow-wrap:anywhere}
@media(max-width:520px){.device-stats small{font-size:12px}}
</style>

<script setup lang="ts">
import {NButton,NDropdown} from 'naive-ui'
import {Ellipsis} from '@lucide/vue'
const props=defineProps<{label:string;action:string;disabled?:boolean}>()
const emit=defineEmits<{select:[]}>()
</script>
<template>
  <NDropdown trigger="click" placement="bottom-end" :disabled="disabled"
    :options="[{label:action,key:'delete',disabled}]" @select="!props.disabled&&emit('select')">
    <NButton size="small" :disabled="disabled" :aria-label="label" aria-haspopup="menu">
      <template #icon><Ellipsis :size="16"/></template>更多
    </NButton>
  </NDropdown>
</template>

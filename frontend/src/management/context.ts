import type {InjectionKey} from 'vue'
import type {bindControls} from './controls.js'
export const controlsKey:InjectionKey<ReturnType<typeof bindControls>>=Symbol('controls')

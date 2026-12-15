import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwind from '@tailwindcss/vite'

export default defineConfig({
  plugins: [vue(),tailwind()],
  base: '/app/dstpanel/',
  build: {
    cssCodeSplit:false,
    rollupOptions: { output: { entryFileNames:'panel.js',assetFileNames:'panel.[ext]' } }
  }
})

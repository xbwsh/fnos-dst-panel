import {createApp} from 'vue'
import {createPinia} from 'pinia'
import {createRouter,createWebHashHistory} from 'vue-router'
import App from './App.vue'
import Overview from './views/Overview.vue'
import Lobby from './views/Lobby.vue'
import Performance from './views/Performance.vue'
import Network from './views/Network.vue'
import Tasks from './views/Tasks.vue'
import Archives from './views/Archives.vue'
import Mods from './views/Mods.vue'
import './style.css'

const router=createRouter({
  history:createWebHashHistory(),
  routes:[
    {path:'/',component:Overview,meta:{title:'运行概览'}},
    {path:'/lobby',component:Lobby,meta:{title:'大厅查询'}},
    {path:'/performance',component:Performance,meta:{title:'性能中心'}},
    {path:'/tasks',component:Tasks,meta:{title:'任务中心'}},
    {path:'/archives',component:Archives,meta:{title:'存档管理'}},
    {path:'/mods',component:Mods,meta:{title:'模组管理'}},
    {path:'/network',component:Network,meta:{title:'网络优化'}},
    {path:'/tools',component:{render:()=>null},meta:{title:'安装与更新'}},
    {path:'/device',redirect:{path:'/performance',query:{tab:'device'}}},
    {path:'/:pathMatch(.*)*',redirect:'/'}
  ]
})
createApp(App).use(createPinia()).use(router).mount('#app')

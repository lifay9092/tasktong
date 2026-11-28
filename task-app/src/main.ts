import { createApp } from 'vue'
import App from './App.vue'
import './styles.css'
import { applyTheme, cachedTheme } from './theme'

// 先用缓存的主题渲染，避免启动时亮/暗闪烁
applyTheme(cachedTheme())

createApp(App).mount('#app')
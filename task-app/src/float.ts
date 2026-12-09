import { createApp } from 'vue'
import FloatingWindow from './FloatingWindow.vue'
import './styles.css'
import { applyTheme, cachedTheme } from './theme'

// 悬浮窗是透明无边框窗口：清掉默认背景/边距，让卡片外的区域透明可穿透
const html = document.documentElement
const body = document.body
html.style.background = 'transparent'
body.style.background = 'transparent'
body.style.margin = '0'
body.style.overflow = 'hidden'
body.style.height = '100vh'

// 跟随主题（沿用主窗口缓存的浅/深色）
applyTheme(cachedTheme())

createApp(FloatingWindow).mount('#float-root')

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import * as api from './api'
import type { FloatConfig, Task } from './types'

const win = getCurrentWindow()

const floatCfg = ref<FloatConfig | null>(null)
const tasks = ref<Task[]>([])
const now = ref(Date.now())
const loaded = ref(false)
/** 正在提交完成的任务 id（禁用按钮、防重复点击） */
const completing = ref<Set<string>>(new Set())
/** 底部短暂提示（如完成失败） */
const flashMsg = ref('')
let flashTimer: number | undefined

function setCompleting(id: string, on: boolean) {
  const s = new Set(completing.value)
  if (on) s.add(id)
  else s.delete(id)
  completing.value = s
}
function flash(text: string) {
  flashMsg.value = text
  window.clearTimeout(flashTimer)
  flashTimer = window.setTimeout(() => (flashMsg.value = ''), 1600)
}

// ---------- 到期时间解析（无 due_time 视为当天 23:59） ----------
function parseDueMs(t: Task): number | null {
  if (!t.due_date) return null
  const m = /^(\d{1,2}):(\d{2})/.exec(t.due_time ?? '')
  const hh = m ? m[1].padStart(2, '0') : '23'
  const mm = m ? m[2] : '59'
  const ms = new Date(`${t.due_date}T${hh}:${mm}:00`).getTime()
  return Number.isNaN(ms) ? null : ms
}

type Level = 'normal' | 'soon' | 'overdue'
interface Item {
  task: Task
  dueMs: number
  remainText: string
  level: Level
}

function fmtSpan(ms: number): string {
  const totalMin = Math.floor(ms / 60000)
  if (totalMin < 1) return '不到 1 分钟'
  if (totalMin < 60) return `${totalMin} 分钟`
  const h = Math.floor(totalMin / 60)
  if (h < 24) {
    const rm = totalMin % 60
    return rm ? `${h} 小时 ${rm} 分` : `${h} 小时`
  }
  const d = Math.floor(h / 24)
  const rh = h % 24
  return rh ? `${d} 天 ${rh} 小时` : `${d} 天`
}

function levelOf(diff: number): Level {
  if (diff < 0) return 'overdue'
  if (diff <= 30 * 60000) return 'soon'
  return 'normal'
}

/** 当前激活的列表 TAB：'upcoming' 正常提醒 | 'expired' 已过期专项 */
const activeTab = ref<'upcoming' | 'expired'>('upcoming')

/** 全部待提醒项（未过期） */
const upcomingItems = computed<Item[]>(() => {
  const out: Item[] = []
  for (const t of tasks.value) {
    if (t.deleted || t.status === 'done') continue
    const dueMs = parseDueMs(t)
    if (dueMs == null) continue
    const diff = dueMs - now.value
    if (diff < 0) continue // 过期项归入专项列表
    if (t.status === 'expired') continue
    out.push({
      task: t,
      dueMs,
      remainText: `还有 ${fmtSpan(diff)}`,
      level: levelOf(diff),
    })
  }
  out.sort((a, b) => a.dueMs - b.dueMs)
  return out
})

/** 全部已过期专项项（按到期时间降序：刚过期的最紧急，排最上） */
const expiredItems = computed<Item[]>(() => {
  const out: Item[] = []
  for (const t of tasks.value) {
    if (t.deleted || t.status === 'done') continue
    const dueMs = parseDueMs(t)
    if (dueMs == null) continue
    const diff = dueMs - now.value
    if (diff >= 0) continue
    out.push({
      task: t,
      dueMs,
      remainText: `已过期 ${fmtSpan(-diff)}`,
      level: 'overdue',
    })
  }
  out.sort((a, b) => b.dueMs - a.dueMs)
  return out
})

/** 设置开启「显示已过期任务」时才出现已过期 TAB（默认关，保持向后兼容） */
const showExpiredTab = computed(() => floatCfg.value?.show_expired ?? false)

const maxItems = computed(() => {
  const n = floatCfg.value?.max_items ?? 8
  return Math.min(50, Math.max(1, n))
})
/** 当前激活 TAB 的完整列表 */
const activeItems = computed(() =>
  activeTab.value === 'expired' ? expiredItems.value : upcomingItems.value,
)
const shown = computed(() => activeItems.value.slice(0, maxItems.value))
const total = computed(() => activeItems.value.length)
const overflow = computed(() => Math.max(0, total.value - shown.value.length))

const bgOpacity = computed(() => {
  const v = floatCfg.value?.opacity ?? 0.92
  return String(Math.min(1, Math.max(0.3, v)))
})
const emptyText = computed(() => {
  if (!loaded.value) return '加载中…'
  return activeTab.value === 'expired' ? '暂无已过期任务' : '暂无待提醒任务'
})

// 隐藏了已过期 TAB（设置被关）时，强制回到「提醒」TAB
watch(showExpiredTab, (on) => {
  if (!on && activeTab.value === 'expired') activeTab.value = 'upcoming'
})

// ---------- 数据加载 ----------
async function load() {
  try {
    const [s, t] = await Promise.all([api.getSettings(), api.listTasks()])
    floatCfg.value = s.float
    tasks.value = t
    loaded.value = true
  } catch {
    // 静默：窗口刚创建时后端可能尚未就绪，靠定时器兜底
  }
}

// ---------- 交互 ----------
async function openTask(id: string) {
  try {
    await api.openTaskInMain(id)
  } catch {
    /* ignore */
  }
}
/** 快速完成：乐观移除该行，失败回滚并提示 */
async function completeTask(task: Task) {
  const id = task.id
  if (completing.value.has(id)) return
  setCompleting(id, true)
  const idx = tasks.value.findIndex((t) => t.id === id)
  const removed = idx >= 0 ? tasks.value.splice(idx, 1)[0] : null
  try {
    await api.completeTask(id)
  } catch {
    // 回滚到原位置并兜底刷新
    if (removed) tasks.value.splice(idx < 0 ? 0 : idx, 0, removed)
    flash('完成失败，请重试')
    void load()
  } finally {
    setCompleting(id, false)
  }
}
async function openMain() {
  try {
    await api.openTaskInMain('')
  } catch {
    /* ignore */
  }
}
async function closeWin() {
  try {
    await api.hideFloatWindow()
  } catch {
    /* ignore */
  }
}

async function startResize(dir: 'West' | 'East' | 'South') {
  try {
    await win.startResizeDragging(dir)
  } catch {
    /* ignore */
  }
}

// ---------- 位置尺寸持久化（防抖） ----------
let persistTimer: number | undefined
function schedulePersist() {
  window.clearTimeout(persistTimer)
  persistTimer = window.setTimeout(() => {
    api.persistFloatGeometry().catch(() => {})
  }, 350)
}

// ---------- 生命周期 ----------
let timer: number | undefined
let unlisteners: UnlistenFn[] = []
let unMoved: UnlistenFn | undefined
let unResized: UnlistenFn | undefined
let unFocus: UnlistenFn | undefined

onMounted(async () => {
  await load()
  now.value = Date.now()

  // 每分钟重算剩余时间；同时兜底刷新任务
  timer = window.setInterval(() => {
    now.value = Date.now()
    void load()
  }, 30000)

  unlisteners.push(
    await listen('tasks-changed', () => {
      void load()
    }),
    await listen('float-settings-changed', () => {
      void load()
    }),
  )
  unMoved = await win.onMoved(() => schedulePersist())
  unResized = await win.onResized(() => schedulePersist())
  unFocus = await win.onFocusChanged(({ payload }) => {
    if (payload) {
      now.value = Date.now()
      void load()
    }
  })
})

onUnmounted(() => {
  if (timer) window.clearInterval(timer)
  if (persistTimer) window.clearTimeout(persistTimer)
  if (flashTimer) window.clearTimeout(flashTimer)
  unlisteners.forEach((u) => u())
  unMoved?.()
  unResized?.()
  unFocus?.()
})
</script>

<template>
  <div class="fw">
    <div class="fw-bg" :style="{ opacity: bgOpacity }"></div>

      <div class="fw-inner">
      <header class="fw-bar" data-tauri-drag-region>
        <span class="fw-logo" data-tauri-drag-region>☁️</span>
        <span class="fw-title" data-tauri-drag-region>提醒</span>
        <span v-if="total > 0" class="fw-badge">{{ total }}</span>
        <span class="fw-spacer" data-tauri-drag-region></span>
        <button class="fw-btn" title="打开任务通" @mousedown.stop @click="openMain">↗</button>
        <button class="fw-btn" title="关闭悬浮窗" @mousedown.stop @click="closeWin">✕</button>
      </header>

      <!-- TAB 切换：正常提醒 / 已过期专项（仅设置开启时出现） -->
      <div v-if="showExpiredTab" class="fw-tabs">
        <button
          class="fw-tab"
          :class="{ on: activeTab === 'upcoming' }"
          @click="activeTab = 'upcoming'"
        >提醒{{ upcomingItems.length > 0 ? ` (${upcomingItems.length})` : '' }}</button>
        <button
          class="fw-tab"
          :class="{ on: activeTab === 'expired' }"
          @click="activeTab = 'expired'"
        >已过期{{ expiredItems.length > 0 ? ` (${expiredItems.length})` : '' }}</button>
      </div>

      <div class="fw-list">
        <div v-if="shown.length === 0" class="fw-empty">{{ emptyText }}</div>
        <div
          v-for="it in shown"
          :key="it.task.id"
          class="fw-item"
          :class="it.level"
          :title="it.task.name"
          @click="openTask(it.task.id)"
        >
          <span class="fw-pri" :class="it.task.priority || 'medium'"></span>
          <span class="fw-name">{{ it.task.name }}</span>
          <span class="fw-time">{{ it.remainText }}</span>
          <button
            class="fw-done"
            :class="{ busy: completing.has(it.task.id) }"
            title="完成"
            :disabled="completing.has(it.task.id)"
            @mousedown.stop
            @click.stop="completeTask(it.task)"
          >✓</button>
        </div>
        <div v-if="overflow > 0" class="fw-more">还有 {{ overflow }} 项…</div>
      </div>
      </div>

    <div v-if="flashMsg" class="fw-flash">{{ flashMsg }}</div>

    <!-- 缩放热区：左 / 右 / 下 -->
    <div class="fw-rz rz-w" title="拖动调整宽度" @mousedown.stop.prevent="startResize('West')"></div>
    <div class="fw-rz rz-e" title="拖动调整宽度" @mousedown.stop.prevent="startResize('East')"></div>
    <div class="fw-rz rz-s" title="拖动调整高度" @mousedown.stop.prevent="startResize('South')"></div>
  </div>
</template>

<style scoped>
.fw {
  position: relative;
  height: 100vh;
  width: 100vw;
  border-radius: 12px;
  overflow: hidden;
  box-sizing: border-box;
}
.fw-bg {
  position: absolute;
  inset: 0;
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: 12px;
  box-sizing: border-box;
  pointer-events: none;
}
.fw-inner {
  position: relative;
  z-index: 1;
  height: 100%;
  display: flex;
  flex-direction: column;
  color: var(--text);
}

/* 顶部栏（可拖动） */
.fw-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  cursor: grab;
  user-select: none;
  border-bottom: 1px solid var(--border);
}
.fw-bar:active {
  cursor: grabbing;
}
.fw-logo {
  font-size: 13px;
}
.fw-title {
  font-size: 13px;
  font-weight: 600;
}
.fw-badge {
  font-size: 11px;
  line-height: 1;
  padding: 2px 6px;
  border-radius: 9px;
  background: var(--accent-soft);
  color: var(--accent);
}
.fw-spacer {
  flex: 1;
  align-self: stretch;
}
.fw-btn {
  border: none;
  background: transparent;
  color: var(--text-dim);
  font-size: 13px;
  line-height: 1;
  padding: 3px 6px;
  border-radius: 6px;
  cursor: pointer;
}
.fw-btn:hover {
  background: var(--accent-soft);
  color: var(--accent);
}

/* TAB 切换条 */
.fw-tabs {
  display: flex;
  gap: 2px;
  padding: 4px 8px 0;
  border-bottom: 1px solid var(--border);
}
.fw-tab {
  flex: 1;
  border: none;
  background: transparent;
  color: var(--text-dim);
  font-size: 12px;
  font-weight: 500;
  padding: 4px 6px 6px;
  border-bottom: 2px solid transparent;
  cursor: pointer;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.fw-tab:hover {
  color: var(--text);
}
.fw-tab.on {
  color: var(--accent);
  border-bottom-color: var(--accent);
}

/* 列表 */
.fw-list {
  flex: 1;
  overflow-y: auto;
  padding: 6px;
}
.fw-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 8px;
  border-radius: 8px;
  cursor: pointer;
}
.fw-item:hover {
  background: var(--accent-soft);
}
.fw-pri {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex: none;
  background: #9ca3af;
}
.fw-pri.high {
  background: var(--danger);
}
.fw-pri.medium {
  background: #f59e0b;
}
.fw-pri.low {
  background: #38bdf8;
}
.fw-name {
  flex: 1;
  min-width: 0;
  font-size: 13px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.fw-time {
  flex: none;
  font-size: 11px;
  color: var(--text-dim);
  font-variant-numeric: tabular-nums;
}
.fw-item.soon .fw-time {
  color: #f59e0b;
  font-weight: 600;
}
.fw-item.overdue .fw-time {
  color: var(--danger);
  font-weight: 600;
}

/* 快速完成按钮（悬停显示） */
.fw-done {
  flex: none;
  width: 18px;
  height: 18px;
  padding: 0;
  border-radius: 50%;
  border: 1.5px solid var(--border);
  background: transparent;
  color: var(--text-dim);
  font-size: 11px;
  line-height: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.12s, border-color 0.12s, color 0.12s, background 0.12s;
}
.fw-item:hover .fw-done {
  opacity: 1;
}
.fw-done:hover {
  border-color: #22c55e;
  color: #22c55e;
  background: rgba(34, 197, 94, 0.12);
}
.fw-done.busy {
  opacity: 0.45;
  cursor: default;
}
.fw-flash {
  position: absolute;
  left: 50%;
  bottom: 10px;
  transform: translateX(-50%);
  z-index: 6;
  padding: 4px 10px;
  border-radius: 999px;
  background: rgba(0, 0, 0, 0.72);
  color: #fff;
  font-size: 11px;
  pointer-events: none;
}

.fw-empty {
  padding: 24px 8px;
  text-align: center;
  color: var(--text-dim);
  font-size: 12px;
}
.fw-more {
  padding: 6px 8px;
  font-size: 11px;
  color: var(--text-dim);
  text-align: center;
}

/* 缩放热区 */
.fw-rz {
  position: absolute;
  z-index: 5;
}
.rz-w,
.rz-e {
  top: 0;
  bottom: 0;
  width: 6px;
  cursor: ew-resize;
}
.rz-w {
  left: 0;
}
.rz-e {
  right: 0;
}
.rz-s {
  left: 0;
  right: 0;
  bottom: 0;
  height: 6px;
  cursor: ns-resize;
}
</style>

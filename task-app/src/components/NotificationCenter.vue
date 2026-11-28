<script setup lang="ts">
import { onMounted, ref } from 'vue'
import * as api from '../api'
import { confirmAction } from '../dialog'
import type { Notification, Task } from '../types'

const emit = defineEmits<{
  (e: 'open-task', id: string): void
  (e: 'changed'): void
  (e: 'close'): void
}>()

const props = defineProps<{ tasks: Task[] }>()

const items = ref<Notification[]>([])
const loading = ref(true)
const busy = ref(false)
const errorMsg = ref('')

async function load() {
  loading.value = true
  errorMsg.value = ''
  try {
    items.value = await api.listNotifications(200)
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    loading.value = false
  }
}

function taskName(taskId: string): string | null {
  return props.tasks.find((t) => t.id === taskId)?.name ?? null
}

async function markRead(n: Notification) {
  if (n.read) return
  try {
    await api.markNotificationsRead([n.id])
    n.read = true
    emit('changed')
  } catch (e) {
    errorMsg.value = String(e)
  }
}

async function openTask(n: Notification) {
  await markRead(n)
  if (taskName(n.task_id)) {
    emit('open-task', n.task_id)
    emit('close')
  }
}

async function markAll() {
  busy.value = true
  try {
    await api.markAllNotificationsRead()
    for (const n of items.value) n.read = true
    emit('changed')
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}

async function clearAll() {
  if (!(await confirmAction(`清空全部 ${items.value.length} 条通知记录？此操作不可恢复。`))) return
  busy.value = true
  try {
    await api.clearNotifications()
    items.value = []
    emit('changed')
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}

function fmtTime(iso: string): string {
  const s = iso.replace('T', ' ')
  return s.length > 16 ? s.slice(0, 16) : s
}

function kindLabel(kind: string): string {
  return kind === 'Due' ? '已到期' : '即将到期'
}

onMounted(load)
</script>

<template>
  <div class="mask" @click.self="emit('close')">
    <div class="panel">
      <header>
        <h3>通知中心</h3>
        <span class="count">{{ items.filter((n) => !n.read).length }} 条未读 / {{ items.length }} 条</span>
        <span class="spacer"></span>
        <button class="ghost" :disabled="busy" @click="markAll">全部已读</button>
        <button class="ghost danger" :disabled="busy || !items.length" @click="clearAll">清空</button>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>

      <div class="hint">到期预警与到期提醒的历史记录（保留最近 90 天）。点击可打开对应任务。</div>

      <div v-if="loading" class="empty">加载中…</div>
      <div v-else-if="!items.length" class="empty">暂无通知记录</div>
      <div v-else class="list">
        <div
          v-for="n in items"
          :key="n.id"
          class="row"
          :class="{ unread: !n.read, clickable: !!taskName(n.task_id) }"
          @click="openTask(n)"
        >
          <span class="dot"></span>
          <div class="main">
            <div class="title">
              <span class="kind" :class="{ due: n.kind === 'Due' }">{{ kindLabel(n.kind) }}</span>
              {{ n.title }}
            </div>
            <div class="body">{{ n.body }}</div>
            <div class="meta">
              <span>{{ fmtTime(n.created_at) }}</span>
              <span v-if="taskName(n.task_id)" class="link">打开任务：{{ taskName(n.task_id) }}</span>
              <span v-else class="gone">任务已删除</span>
            </div>
          </div>
          <button v-if="!n.read" class="ghost read" title="标记已读" @click.stop="markRead(n)">✓</button>
        </div>
      </div>

      <div v-if="errorMsg" class="error">{{ errorMsg }}</div>
    </div>
  </div>
</template>

<style scoped>
.mask {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.35);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 70;
}

.panel {
  width: 560px;
  max-width: 94vw;
  max-height: 82vh;
  display: flex;
  flex-direction: column;
  background: var(--panel);
  border-radius: 14px;
  padding: 18px 20px;
  box-shadow: 0 20px 60px rgba(0, 0, 0, 0.3);
}

header {
  display: flex;
  align-items: center;
  gap: 8px;
}

header h3 {
  margin: 0;
  font-size: 16px;
}

.count {
  font-size: 12px;
  color: var(--text-dim);
}

.spacer {
  flex: 1;
}

.ghost {
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 3px 8px;
  font-size: 12px;
}

.ghost:hover {
  color: var(--accent);
  background: transparent;
}

.ghost.danger:hover {
  color: var(--danger);
}

.hint {
  font-size: 12px;
  color: var(--text-dim);
  margin: 8px 0 12px;
}

.list {
  flex: 1;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 9px 10px;
  border: 1px solid var(--border);
  border-radius: 8px;
}

.row.unread {
  border-left: 3px solid var(--accent);
  background: var(--accent-soft);
}

.row.clickable {
  cursor: pointer;
}

.row.clickable:hover {
  border-color: var(--accent);
}

.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  margin-top: 6px;
  flex: none;
  background: transparent;
}

.unread .dot {
  background: var(--accent);
}

.main {
  flex: 1;
  min-width: 0;
}

.title {
  font-size: 13px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.kind {
  font-size: 10px;
  color: var(--accent);
  border: 1px solid currentColor;
  border-radius: 999px;
  padding: 0 6px;
  margin-right: 4px;
}

.kind.due {
  color: var(--danger);
}

.body {
  font-size: 12px;
  color: var(--text-dim);
  margin-top: 3px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.meta {
  display: flex;
  gap: 12px;
  font-size: 11px;
  color: var(--text-dim);
  margin-top: 4px;
}

.link {
  color: var(--accent);
}

.gone {
  opacity: 0.7;
}

.read {
  font-size: 14px;
}

.empty {
  text-align: center;
  color: var(--text-dim);
  padding: 36px 0;
  font-size: 13px;
}

.error {
  color: var(--danger);
  font-size: 12px;
  margin-top: 8px;
}
</style>

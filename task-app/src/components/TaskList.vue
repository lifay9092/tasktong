<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Category, Task } from '../types'

const props = defineProps<{
  tasks: Task[]
  categories: Category[]
  /** 批量选择模式 */
  selectMode?: boolean
  selectedIds?: Set<string>
  /** 全局提前提醒档位（分钟），用于计算"剩余多久提醒" */
  globalOffsets?: number[]
}>()

const emit = defineEmits<{
  (e: 'toggle', task: Task): void
  (e: 'remove', task: Task): void
  (e: 'duplicate', task: Task): void
  (e: 'open', task: Task): void
  (e: 'toggle-select', task: Task): void
  (e: 'reorder', ids: string[]): void
}>()

const catMap = computed(() => {
  const m = new Map<string, Category>()
  for (const c of props.categories) m.set(c.id, c)
  return m
})

const priorityText: Record<string, string> = { low: '低', medium: '中', high: '高' }

function isOverdue(t: Task): boolean {
  if (!t.due_date || t.status === 'done') return false
  const today = new Date().toISOString().slice(0, 10)
  return t.due_date < today
}

function isDone(t: Task): boolean {
  return t.status === 'done'
}

/** 列表里只显示到分钟（详情里保留完整秒） */
function shortTime(t: string): string {
  return t.slice(0, 5)
}

const RECURRENCE_LABELS: Record<string, string> = {
  daily: '每天',
  weekly: '每周',
  monthly: '每月',
  yearly: '每年',
}

function recurrenceText(t: Task): string {
  return RECURRENCE_LABELS[t.recurrence ?? ''] ?? '重复'
}

/** 计算下一次提醒时间点 */
function nextRemindAt(t: Task): Date | null {
  if (!t.remind_enabled || !t.due_date) return null
  const due = new Date(`${t.due_date}T${t.due_time || '23:59:00'}`)
  if (Number.isNaN(due.getTime())) return null
  const offsets = t.remind_before != null
    ? [t.remind_before]
    : props.globalOffsets && props.globalOffsets.length
      ? props.globalOffsets
      : [0]
  const candidates = offsets.filter((o) => o >= 0).map((o) => due.getTime() - o * 60000)
  if (!candidates.length) return null
  const now = Date.now()
  const future = candidates.filter((c) => c > now).sort((a, b) => a - b)
  return new Date(future.length ? future[0] : Math.max(...candidates))
}

/** 「剩余 X天X小时X分钟后提醒」 */
function remindText(t: Task): string | null {
  const at = nextRemindAt(t)
  if (!at) return null
  const diff = at.getTime() - Date.now()
  if (diff <= 0) return '已到提醒时间'
  const d = Math.floor(diff / 86400000)
  const h = Math.floor((diff % 86400000) / 3600000)
  const m = Math.floor((diff % 3600000) / 60000)
  const parts: string[] = []
  if (d) parts.push(`${d}天`)
  if (h) parts.push(`${h}小时`)
  if (m || (!d && !h)) parts.push(`${m}分钟`)
  return `剩余${parts.join('')}后提醒`
}

// ---------- 拖拽排序 ----------
const dragId = ref<string | null>(null)
/** 拖放目标：在目标行之前('before')或之后('after')插入 */
const dropTarget = ref<{ id: string; where: 'before' | 'after' } | null>(null)

function onDragStart(t: Task, ev: DragEvent) {
  if (props.selectMode) {
    ev.preventDefault()
    return
  }
  dragId.value = t.id
  if (ev.dataTransfer) {
    ev.dataTransfer.effectAllowed = 'move'
    ev.dataTransfer.setData('text/plain', t.id)
  }
}

function onDragOver(t: Task, ev: DragEvent) {
  if (!dragId.value || dragId.value === t.id) return
  ev.preventDefault()
  if (ev.dataTransfer) ev.dataTransfer.dropEffect = 'move'
  // 以行中线判断插入前/后
  const rect = (ev.currentTarget as HTMLElement).getBoundingClientRect()
  dropTarget.value = { id: t.id, where: ev.clientY < rect.top + rect.height / 2 ? 'before' : 'after' }
}

function onDrop() {
  const from = dragId.value
  const target = dropTarget.value
  dragId.value = null
  dropTarget.value = null
  if (!from || !target || from === target.id) return
  const ids = props.tasks.map((t) => t.id).filter((id) => id !== from)
  const idx = ids.indexOf(target.id)
  if (idx < 0) return
  ids.splice(target.where === 'before' ? idx : idx + 1, 0, from)
  emit('reorder', ids)
}
</script>

<template>
  <div class="list">
    <div v-if="tasks.length === 0" class="empty">还没有任务，在上方快速录入一条吧 ✍️</div>

    <div
      v-for="t in tasks"
      :key="t.id"
      class="item"
      :class="{
        done: isDone(t),
        selectable: selectMode,
        selected: selectMode && selectedIds?.has(t.id),
        dragging: dragId === t.id,
        'drop-before': dropTarget?.id === t.id && dropTarget.where === 'before',
        'drop-after': dropTarget?.id === t.id && dropTarget.where === 'after',
      }"
      :title="selectMode ? '点击选择' : '点击编辑任务（拖动左侧手柄可排序）'"
      :draggable="!selectMode"
      @dragstart="onDragStart(t, $event)"
      @dragend="dragId = null; dropTarget = null"
      @dragover="onDragOver(t, $event)"
      @dragleave="dropTarget?.id === t.id && (dropTarget = null)"
      @drop.prevent="onDrop"
      @click="selectMode ? emit('toggle-select', t) : emit('open', t)"
    >
      <!-- 拖动柄 -->
      <span v-if="!selectMode" class="handle" title="拖动排序" @click.stop>⠿</span>
      <!-- 批量模式下：选择框 -->
      <input
        v-if="selectMode"
        type="checkbox"
        :checked="selectedIds?.has(t.id)"
        @click.stop
        @change="emit('toggle-select', t)"
      />
      <!-- 普通模式：完成图标（点击切换完成） -->
      <button
        v-else
        class="done-btn"
        :class="{ done: isDone(t) }"
        :title="isDone(t) ? '标记为未完成' : '标记为完成'"
        @click.stop="emit('toggle', t)"
      >
        <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
          <circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2" />
          <path v-if="isDone(t)" d="M7.5 12.4l3 3 6-6.2" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </button>

      <div class="main">
        <div class="title-row">
          <span class="title">{{ t.name }}</span>
          <span
            v-if="t.category_id && catMap.get(t.category_id)"
            class="chip"
            :style="{
              color: catMap.get(t.category_id)!.color || 'var(--text-dim)',
              borderColor: catMap.get(t.category_id)!.color || 'var(--border)',
            }"
          >
            {{ catMap.get(t.category_id)!.name }}
          </span>
          <span class="pri" :class="t.priority || 'medium'">{{ priorityText[t.priority || 'medium'] }}</span>
        </div>

        <div class="meta">
          <span v-if="t.due_date" class="due" :class="{ overdue: isOverdue(t) }">
            🗓 {{ t.due_date }}{{ t.due_time ? ' ' + shortTime(t.due_time) : '' }}
            <template v-if="isOverdue(t)">（已过期）</template>
          </span>
          <span v-if="t.subtasks && t.subtasks.length" class="subs">
            ☑ {{ t.subtasks.filter((s) => s.done).length }}/{{ t.subtasks.length }}
          </span>
          <span v-if="remindText(t)" class="remind">⏰ {{ remindText(t) }}</span>
          <span v-if="t.recurrence" class="recurrence" :title="recurrenceText(t)">🔁 {{ recurrenceText(t) }}</span>
          <span v-if="t.description" class="desc" :title="t.description">📝</span>
        </div>
      </div>

      <div class="row-actions">
        <button v-if="!selectMode" class="duplicate" title="复制任务" @click.stop="emit('duplicate', t)">⧉</button>
        <button v-if="!selectMode" class="remove" title="删除" @click.stop="emit('remove', t)">✕</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.empty {
  text-align: center;
  color: var(--text-dim);
  padding: 40px 0;
}

.item {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 10px 12px;
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  transition: 0.15s;
}

.item:hover {
  border-color: var(--accent);
}

.item.dragging {
  opacity: 0.4;
}

.item.drop-before::before,
.item.drop-after::after {
  content: '';
  position: absolute;
  left: 4px;
  right: 4px;
  height: 2px;
  background: var(--accent);
  border-radius: 2px;
}

.item.drop-before::before {
  top: -4px;
}

.item.drop-after::after {
  bottom: -4px;
}

.item {
  position: relative;
}

.handle {
  color: var(--text-dim);
  cursor: grab;
  font-size: 16px;
  line-height: 1.4;
  padding: 0 2px;
  margin-top: 1px;
  user-select: none;
}

.handle:active {
  cursor: grabbing;
}

.item.selectable {
  cursor: pointer;
}

.item.selected {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.item.done .title {
  text-decoration: line-through;
  color: var(--text-dim);
}

.item input[type='checkbox'] {
  width: 16px;
  height: 16px;
  margin-top: 3px;
  accent-color: var(--accent);
  cursor: pointer;
}

.done-btn {
  border: none;
  background: transparent;
  padding: 0;
  margin-top: 1px;
  color: var(--text-dim);
  display: flex;
  align-items: center;
  border-radius: 50%;
}

.done-btn:hover {
  color: var(--accent);
  background: transparent;
}

.done-btn.done {
  color: #10b981;
}

.remind {
  color: var(--accent);
}

.recurrence {
  color: var(--text-dim);
}

.main {
  flex: 1;
  min-width: 0;
}

.title-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.title {
  font-size: 14px;
  word-break: break-word;
}

.chip {
  font-size: 11px;
  padding: 1px 7px;
  border: 1px solid;
  border-radius: 999px;
  line-height: 1.6;
}

.pri {
  font-size: 11px;
  padding: 1px 6px;
  border-radius: 4px;
  background: rgba(128, 128, 128, 0.14);
  color: var(--text-dim);
}

.pri.high {
  background: rgba(239, 68, 68, 0.14);
  color: var(--danger);
}

.pri.low {
  background: rgba(16, 185, 129, 0.14);
  color: #10b981;
}

.meta {
  display: flex;
  gap: 12px;
  font-size: 12px;
  color: var(--text-dim);
  margin-top: 3px;
}

.due.overdue {
  color: var(--danger);
  font-weight: 600;
}

.row-actions {
  display: flex;
  align-items: center;
  gap: 2px;
}

.duplicate {
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 2px 5px;
  font-size: 14px;
  opacity: 0;
}

.item:hover .duplicate {
  opacity: 1;
}

.duplicate:hover {
  color: var(--accent);
  background: transparent;
}

.remove {
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 2px 6px;
  opacity: 0;
}

.item:hover .remove {
  opacity: 1;
}

.remove:hover {
  color: var(--danger);
  background: transparent;
}
</style>
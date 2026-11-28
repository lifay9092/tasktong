<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Category, Directory, GroupBy, Task } from '../types'

const props = defineProps<{
  tasks: Task[]
  categories: Category[]
  directories: Directory[]
  groupBy: GroupBy
}>()

const emit = defineEmits<{
  (e: 'open', task: Task): void
  (e: 'move', payload: { task: Task; field: string; value: string | null }): void
}>()

const priorityLabel: Record<string, string> = { low: '低', medium: '中', high: '高' }
const priorityColor: Record<string, string> = { low: '#10B981', medium: '#6B7280', high: '#EF4444' }

interface Column {
  key: string
  label: string
  color?: string
  /** 拖入该列时要写入的字段值 */
  value: string | null
}

const columns = computed<Column[]>(() => {
  const none: Column = { key: '__none__', label: '未分组', value: null }
  switch (props.groupBy) {
    case 'status':
      return [
        { key: 'todo', label: '待办', value: 'todo', color: '#6B7280' },
        { key: 'doing', label: '进行中', value: 'doing', color: '#4F8EF7' },
        { key: 'done', label: '已完成', value: 'done', color: '#10B981' },
      ]
    case 'priority':
      return [
        { key: 'high', label: '高', value: 'high', color: '#EF4444' },
        { key: 'medium', label: '中', value: 'medium', color: '#6B7280' },
        { key: 'low', label: '低', value: 'low', color: '#10B981' },
      ]
    case 'category':
      return [
        ...props.categories.map((c) => ({
          key: c.id,
          label: `${c.icon ? c.icon + ' ' : ''}${c.name}`,
          value: c.id,
          color: c.color || '#8b93a3',
        })),
        none,
      ]
    case 'directory':
    default:
      return [
        ...props.directories.map((d) => ({
          key: d.id,
          label: d.name,
          value: d.id,
          color: d.color || '#8b93a3',
        })),
        none,
      ]
  }
})

/** 任务所属列 */
function columnOf(t: Task): string {
  switch (props.groupBy) {
    case 'status':
      return t.status ?? 'todo'
    case 'priority':
      return t.priority ?? 'medium'
    case 'category':
      return t.category_id ?? '__none__'
    case 'directory':
    default:
      return t.directory_id ?? '__none__'
  }
}

const grouped = computed(() => {
  const m = new Map<string, Task[]>()
  for (const c of columns.value) m.set(c.key, [])
  for (const t of props.tasks) {
    const k = columnOf(t)
    if (!m.has(k)) m.set(k, [])
    m.get(k)!.push(t)
  }
  return m
})

const fieldForGroup = computed(() => {
  switch (props.groupBy) {
    case 'status':
      return 'status'
    case 'priority':
      return 'priority'
    case 'category':
      return 'category_id'
    default:
      return 'directory_id'
  }
})

// ---------- 拖拽 ----------
const dragTask = ref<Task | null>(null)
const dragOverCol = ref<string | null>(null)

function onDragStart(t: Task, ev: DragEvent) {
  dragTask.value = t
  ev.dataTransfer?.setData('text/plain', t.id)
  if (ev.dataTransfer) ev.dataTransfer.effectAllowed = 'move'
}

function onDrop(col: Column) {
  const t = dragTask.value
  dragTask.value = null
  dragOverCol.value = null
  if (!t) return
  if (columnOf(t) === col.key) return
  emit('move', { task: t, field: fieldForGroup.value, value: col.value })
}

function todayStr(): string {
  const d = new Date()
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

function isOverdue(t: Task): boolean {
  return !!t.due_date && t.due_date < todayStr() && t.status !== 'done'
}
</script>

<template>
  <div class="board">
    <div
      v-for="col in columns"
      :key="col.key"
      class="column"
      :class="{ over: dragOverCol === col.key }"
      @dragover.prevent="dragOverCol = col.key"
      @dragleave="dragOverCol = null"
      @drop.prevent="onDrop(col)"
    >
      <div class="col-head">
        <span class="dot" :style="{ background: col.color || 'var(--text-dim)' }"></span>
        <span class="col-name">{{ col.label }}</span>
        <span class="count">{{ (grouped.get(col.key) ?? []).length }}</span>
      </div>

      <div class="cards">
        <div
          v-for="t in grouped.get(col.key) ?? []"
          :key="t.id"
          class="card"
          :class="{ done: t.status === 'done' }"
          draggable="true"
          @dragstart="onDragStart(t, $event)"
          @click="emit('open', t)"
        >
          <div class="card-title">{{ t.name }}</div>
          <div class="card-meta">
            <span v-if="t.due_date" class="due" :class="{ overdue: isOverdue(t) }">
              🗓 {{ t.due_date.slice(5) }}{{ t.due_time ? ' ' + t.due_time.slice(0, 5) : '' }}
            </span>
            <span
              class="pri"
              :style="{ color: priorityColor[t.priority || 'medium'] }"
            >{{ priorityLabel[t.priority || 'medium'] }}</span>
            <span v-if="t.subtasks?.length" class="subs">
              ☑ {{ t.subtasks.filter((s) => s.done).length }}/{{ t.subtasks.length }}
            </span>
          </div>
        </div>
        <div v-if="!(grouped.get(col.key) ?? []).length" class="empty">拖拽任务到此</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.board {
  flex: 1;
  display: flex;
  gap: 10px;
  overflow-x: auto;
  padding-bottom: 6px;
  min-height: 340px;
}

.column {
  width: 250px;
  flex-shrink: 0;
  background: rgba(128, 128, 128, 0.07);
  border: 1px solid transparent;
  border-radius: 10px;
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.column.over {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.col-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  font-size: 12px;
  font-weight: 600;
}

.dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
}

.col-name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.count {
  color: var(--text-dim);
  font-weight: 400;
}

.cards {
  flex: 1;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 0 6px 6px;
  min-height: 40px;
}

.card {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 8px 10px;
  cursor: grab;
  transition: 0.15s;
}

.card:hover {
  border-color: var(--accent);
}

.card:active {
  cursor: grabbing;
}

.card.done .card-title {
  text-decoration: line-through;
  color: var(--text-dim);
}

.card-title {
  font-size: 13px;
  word-break: break-word;
}

.card-meta {
  display: flex;
  gap: 8px;
  align-items: center;
  margin-top: 4px;
  font-size: 11px;
  color: var(--text-dim);
}

.due.overdue {
  color: var(--danger);
  font-weight: 600;
}

.pri {
  font-weight: 600;
}

.empty {
  font-size: 11px;
  color: var(--text-dim);
  text-align: center;
  padding: 14px 0;
  border: 1px dashed var(--border);
  border-radius: 8px;
}
</style>
<script setup lang="ts">
import { computed } from 'vue'
import type { Category, Task } from '../types'

const props = defineProps<{
  date: string
  tasks: Task[]
  categories: Category[]
}>()
const emit = defineEmits<{
  (e: 'open', task: Task): void
  (e: 'close'): void
}>()

const catMap = computed(() => {
  const m = new Map<string, Category>()
  for (const c of props.categories) m.set(c.id, c)
  return m
})

const now = new Date()
const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`

/** 未完成优先，其次按时间（全天排最后） */
const rows = computed(() =>
  [...props.tasks].sort((a, b) => {
    if ((a.status === 'done') !== (b.status === 'done')) return a.status === 'done' ? 1 : -1
    const at = a.due_time || '99:99'
    const bt = b.due_time || '99:99'
    return at.localeCompare(bt)
  }),
)

function catColor(t: Task): string {
  const c = t.category_id ? catMap.value.get(t.category_id) : null
  return c?.color || '#8b93a3'
}

function overdue(t: Task): boolean {
  return props.date < today && t.status !== 'done'
}
</script>

<template>
  <div class="mask" @click.self="emit('close')">
    <div class="panel">
      <header>
        <h3>{{ date }} 的任务</h3>
        <span class="count">{{ tasks.length }} 条</span>
        <span class="spacer"></span>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>
      <div class="list">
        <div v-if="!rows.length" class="empty">这一天没有任务</div>
        <button
          v-for="t in rows"
          :key="t.id"
          class="row"
          :class="{ done: t.status === 'done', overdue: overdue(t) }"
          :style="{ borderLeftColor: catColor(t) }"
          @click="emit('open', t)"
        >
          <span class="name">{{ t.name }}</span>
          <span v-if="t.due_time" class="time">{{ t.due_time.slice(0, 5) }}</span>
        </button>
      </div>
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
  width: 480px;
  max-width: 92vw;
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
  margin-bottom: 12px;
}

h3 {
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
  font-size: 16px;
  cursor: pointer;
}

.list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  overflow-y: auto;
  min-height: 0;
}

.row {
  display: flex;
  align-items: baseline;
  gap: 8px;
  text-align: left;
  border: 1px solid var(--border);
  border-left: 3px solid var(--accent);
  border-radius: 6px;
  background: rgba(128, 128, 128, 0.08);
  color: var(--text);
  padding: 8px 10px;
  font-size: 13px;
  cursor: pointer;
}

.row:hover {
  background: var(--accent-soft);
}

.row.done .name {
  text-decoration: line-through;
  color: var(--text-dim);
}

.row.overdue {
  background: rgba(239, 68, 68, 0.12);
  color: var(--danger);
}

.name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.time {
  color: var(--text-dim);
  font-size: 12px;
}

.empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 12px 4px;
}
</style>

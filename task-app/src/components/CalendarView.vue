<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Category, Task } from '../types'

const props = defineProps<{
  tasks: Task[]
  categories: Category[]
}>()

const emit = defineEmits<{
  (e: 'open', task: Task): void
  (e: 'open-day', date: string): void
  (e: 'move-date', payload: { task: Task; date: string | null }): void
}>()

const today = new Date()
const anchor = ref(new Date(today.getFullYear(), today.getMonth(), 1))

const catMap = computed(() => {
  const m = new Map<string, Category>()
  for (const c of props.categories) m.set(c.id, c)
  return m
})

/** 按到期日期分组 */
const byDate = computed(() => {
  const m = new Map<string, Task[]>()
  for (const t of props.tasks) {
    if (!t.due_date) continue
    if (!m.has(t.due_date)) m.set(t.due_date, [])
    m.get(t.due_date)!.push(t)
  }
  return m
})

const unscheduled = computed(() => props.tasks.filter((t) => !t.due_date))

const monthLabel = computed(() => `${anchor.value.getFullYear()} 年 ${anchor.value.getMonth() + 1} 月`)

interface Cell {
  date: string
  day: number
  inMonth: boolean
  isToday: boolean
}

function fmt(d: Date): string {
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

const cells = computed<Cell[]>(() => {
  const first = new Date(anchor.value.getFullYear(), anchor.value.getMonth(), 1)
  // 周一为一周起点：getDay() 0=周日
  const offset = (first.getDay() + 6) % 7
  const start = new Date(first)
  start.setDate(first.getDate() - offset)

  const todayStr = fmt(today)
  const out: Cell[] = []
  for (let i = 0; i < 42; i++) {
    const d = new Date(start)
    d.setDate(start.getDate() + i)
    out.push({
      date: fmt(d),
      day: d.getDate(),
      inMonth: d.getMonth() === anchor.value.getMonth(),
      isToday: fmt(d) === todayStr,
    })
  }
  return out
})

function shift(delta: number) {
  anchor.value = new Date(anchor.value.getFullYear(), anchor.value.getMonth() + delta, 1)
}

function goToday() {
  anchor.value = new Date(today.getFullYear(), today.getMonth(), 1)
}

const weekdays = ['一', '二', '三', '四', '五', '六', '日']

function isOverdue(t: Task): boolean {
  return !!t.due_date && t.due_date < fmt(today) && t.status !== 'done'
}

function catColor(t: Task): string {
  const c = t.category_id ? catMap.value.get(t.category_id) : null
  return c?.color || '#8b93a3'
}

// ---------- 拖拽改期 ----------
const dragTask = ref<Task | null>(null)
/** 悬停目标：日期串 或 '__unsched__'（未排期区） */
const dragOver = ref<string | null>(null)

function onDragStart(t: Task, ev: DragEvent) {
  dragTask.value = t
  ev.dataTransfer?.setData('text/plain', t.id)
  if (ev.dataTransfer) ev.dataTransfer.effectAllowed = 'move'
}

function onDragEnd() {
  dragTask.value = null
  dragOver.value = null
}

function dropToDate(date: string | null) {
  const t = dragTask.value
  dragTask.value = null
  dragOver.value = null
  if (!t) return
  if (t.due_date === date) return
  emit('move-date', { task: t, date })
}
</script>

<template>
  <div class="cal">
    <div class="cal-head">
      <button class="nav" @click="shift(-1)">‹</button>
      <span class="label">{{ monthLabel }}</span>
      <button class="nav" @click="shift(1)">›</button>
      <button class="today-btn" @click="goToday">今天</button>
      <span class="spacer"></span>
      <span v-if="unscheduled.length" class="unscheduled-hint">未排期 {{ unscheduled.length }} 条</span>
    </div>

    <div class="weekdays">
      <span v-for="w in weekdays" :key="w">{{ w }}</span>
    </div>

    <div class="grid">
      <div
        v-for="cell in cells"
        :key="cell.date"
        class="cell"
        :class="{ dim: !cell.inMonth, today: cell.isToday, over: dragOver === cell.date }"
        @dragover.prevent="dragOver = cell.date"
        @dragleave="dragOver === cell.date && (dragOver = null)"
        @drop.prevent="dropToDate(cell.date)"
      >
        <div class="day-num" :class="{ clickable: (byDate.get(cell.date) ?? []).length > 0 }" @click.stop="(byDate.get(cell.date) ?? []).length && emit('open-day', cell.date)">{{ cell.day }}</div>
        <div class="chips">
          <div
            v-for="t in (byDate.get(cell.date) ?? []).slice(0, 3)"
            :key="t.id"
            class="chip"
            :class="{ done: t.status === 'done', overdue: isOverdue(t), dragging: dragTask?.id === t.id }"
            :style="{ borderLeftColor: catColor(t) }"
            :title="t.name"
            draggable="true"
            @dragstart="onDragStart(t, $event)"
            @dragend="onDragEnd"
            @click="emit('open', t)"
          >
            <span class="chip-name">{{ t.name }}</span>
            <span v-if="t.due_time" class="chip-time">{{ t.due_time.slice(0, 5) }}</span>
          </div>
          <button v-if="(byDate.get(cell.date) ?? []).length > 3" class="more" @click.stop="emit('open-day', cell.date)">
            +{{ (byDate.get(cell.date) ?? []).length - 3 }}
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="unscheduled.length || dragTask"
      class="unscheduled"
      :class="{ over: dragOver === '__unsched__' }"
      @dragover.prevent="dragOver = '__unsched__'"
      @dragleave="dragOver === '__unsched__' && (dragOver = null)"
      @drop.prevent="dropToDate(null)"
    >
      <span class="unscheduled-title">未排期任务（拖到此处取消排期）</span>
      <span
        v-for="t in unscheduled"
        :key="t.id"
        class="chip"
        :class="{ dragging: dragTask?.id === t.id }"
        :style="{ borderLeftColor: catColor(t) }"
        draggable="true"
        @dragstart="onDragStart(t, $event)"
        @dragend="onDragEnd"
        @click="emit('open', t)"
      >{{ t.name }}</span>
    </div>
  </div>
</template>

<style scoped>
.cal {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 420px;
  flex: 1;
}

.cal-head {
  display: flex;
  align-items: center;
  gap: 8px;
}

.label {
  font-weight: 600;
  font-size: 15px;
  min-width: 110px;
  text-align: center;
}

.nav {
  padding: 2px 10px;
  font-size: 16px;
  line-height: 1.4;
}

.today-btn {
  padding: 3px 10px;
  font-size: 12px;
}

.spacer {
  flex: 1;
}

.unscheduled-hint {
  font-size: 12px;
  color: var(--text-dim);
}

.weekdays {
  display: grid;
  grid-template-columns: repeat(7, 1fr);
  font-size: 12px;
  color: var(--text-dim);
  text-align: center;
}

.grid {
  flex: 1;
  display: grid;
  grid-template-columns: repeat(7, 1fr);
  grid-template-rows: repeat(6, minmax(64px, 1fr));
  gap: 4px;
  min-height: 0;
}

.cell {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 3px;
  overflow: hidden;
}

.cell.dim {
  opacity: 0.45;
}

.cell.today {
  border-color: var(--accent);
  box-shadow: inset 0 0 0 1px var(--accent);
}

.cell.over {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.chip.dragging {
  opacity: 0.4;
}

.day-num {
  font-size: 11px;
  color: var(--text-dim);
}

.day-num.clickable {
  cursor: pointer;
  border-radius: 4px;
  padding: 0 4px;
}

.day-num.clickable:hover {
  background: var(--accent-soft);
  color: var(--accent);
}

.cell.today .day-num {
  color: var(--accent);
  font-weight: 700;
}

.chips {
  display: flex;
  flex-direction: column;
  gap: 2px;
  overflow: hidden;
}

.chip {
  font-size: 11px;
  padding: 1px 5px;
  border-left: 3px solid var(--accent);
  background: rgba(128, 128, 128, 0.12);
  border-radius: 4px;
  cursor: pointer;
  display: flex;
  gap: 4px;
  align-items: baseline;
  overflow: hidden;
}

.chip:hover {
  background: var(--accent-soft);
}

.chip-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.chip-time {
  margin-left: auto;
  color: var(--text-dim);
  font-size: 10px;
}

.chip.done .chip-name {
  text-decoration: line-through;
  color: var(--text-dim);
}

.chip.overdue {
  background: rgba(239, 68, 68, 0.14);
  color: var(--danger);
}

.more {
  align-self: flex-start;
  border: none;
  background: transparent;
  font-size: 10px;
  color: var(--text-dim);
  padding: 0 4px;
  cursor: pointer;
}

.more:hover {
  color: var(--accent);
  background: var(--accent-soft);
  border-radius: 4px;
}

.unscheduled {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  border-top: 1px dashed var(--border);
  padding-top: 8px;
}

.unscheduled-title {
  font-size: 12px;
  color: var(--text-dim);
}

.unscheduled .chip {
  font-size: 12px;
  padding: 2px 8px;
}

.unscheduled.over {
  border-color: var(--accent);
  background: var(--accent-soft);
  border-radius: 8px;
}
</style>
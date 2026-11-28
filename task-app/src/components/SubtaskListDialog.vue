<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Task } from '../types'

const props = defineProps<{ tasks: Task[] }>()
const emit = defineEmits<{
  (e: 'open', parentTaskId: string): void
  (e: 'close'): void
}>()

const query = ref('')
const onlyUndone = ref(false)

interface Row {
  parentId: string
  parentName: string
  subId: string
  name: string
  done: boolean
  linked: boolean
}

const rows = computed<Row[]>(() => {
  const out: Row[] = []
  for (const t of props.tasks) {
    for (const s of t.subtasks ?? []) {
      out.push({
        parentId: t.id,
        parentName: t.name,
        subId: s.id,
        name: s.name,
        done: s.done,
        linked: !!s.task_id,
      })
    }
  }
  return out
})

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase()
  return rows.value
    .filter((r) => !onlyUndone.value || !r.done)
    .filter((r) => !q || r.name.toLowerCase().includes(q) || r.parentName.toLowerCase().includes(q))
})

const undoneCount = computed(() => rows.value.filter((r) => !r.done).length)
</script>

<template>
  <div class="mask" @click.self="emit('close')">
    <div class="panel">
      <header>
        <h3>子任务</h3>
        <span class="count">{{ rows.length }} 个 · 未完成 {{ undoneCount }}</span>
        <span class="spacer"></span>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>

      <div class="bar">
        <input v-model="query" placeholder="搜索子任务 / 所属任务…" />
        <label class="chk"><input v-model="onlyUndone" type="checkbox" /> 只看未完成</label>
      </div>

      <div class="list">
        <div v-if="!filtered.length" class="empty">没有匹配的子任务</div>
        <button v-for="r in filtered" :key="r.parentId + ':' + r.subId" class="row" @click="emit('open', r.parentId)">
          <span class="dot" :class="{ done: r.done }">{{ r.done ? '✔' : '○' }}</span>
          <span class="name" :class="{ done: r.done }">
            <span v-if="r.linked" class="linked">🔗</span>{{ r.name }}
          </span>
          <span class="parent">↳ {{ r.parentName }}</span>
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
  width: 620px;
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
}

.bar {
  display: flex;
  align-items: center;
  gap: 12px;
  margin: 10px 0;
}

.bar input[type='text'],
.bar > input {
  flex: 1;
  padding: 7px 10px;
  font-size: 13px;
}

.chk {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  color: var(--text-dim);
  white-space: nowrap;
}

.list {
  flex: 1;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 10px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: transparent;
  text-align: left;
  font-size: 13px;
}

.row:hover {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.dot {
  color: var(--text-dim);
  width: 14px;
}

.dot.done {
  color: #10b981;
}

.name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.name.done {
  text-decoration: line-through;
  color: var(--text-dim);
}

.linked {
  margin-right: 3px;
  font-size: 11px;
}

.parent {
  color: var(--text-dim);
  font-size: 11px;
  flex-shrink: 0;
  max-width: 40%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.empty {
  text-align: center;
  color: var(--text-dim);
  padding: 30px 0;
  font-size: 13px;
}
</style>
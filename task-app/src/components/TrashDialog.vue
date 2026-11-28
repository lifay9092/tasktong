<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import * as api from '../api'
import { confirmAction } from '../dialog'
import type { Category, Task } from '../types'

const props = defineProps<{ categories: Category[] }>()
const emit = defineEmits<{
  (e: 'changed'): void
  (e: 'close'): void
}>()

const items = ref<Task[]>([])
const loading = ref(true)
const errorMsg = ref('')
const busy = ref(false)

const catMap = computed(() => {
  const m = new Map<string, Category>()
  for (const c of props.categories) m.set(c.id, c)
  return m
})

async function load() {
  loading.value = true
  errorMsg.value = ''
  try {
    items.value = await api.listDeletedTasks()
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    loading.value = false
  }
}

onMounted(load)

async function restore(t: Task) {
  busy.value = true
  try {
    await api.restoreTask(t.id)
    await load()
    emit('changed')
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}

async function purge(t: Task) {
  if (!(await confirmAction(`彻底删除「${t.name}」？此操作不可恢复。`))) return
  busy.value = true
  try {
    await api.purgeTask(t.id)
    await load()
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}

async function emptyAll() {
  if (!items.value.length) return
  if (!(await confirmAction(`清空回收站（${items.value.length} 条）？此操作不可恢复。`))) return
  busy.value = true
  try {
    await api.emptyTrash()
    await load()
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="mask" @click.self="emit('close')">
    <div class="panel">
      <header>
        <h3>回收站</h3>
        <span class="count">{{ items.length }} 条</span>
        <span class="spacer"></span>
        <button class="ghost danger" :disabled="!items.length || busy" @click="emptyAll">清空回收站</button>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>

      <div class="hint">删除的任务会先进入这里，可随时恢复；彻底删除后不可找回。</div>

      <div v-if="loading" class="empty">加载中…</div>
      <div v-else-if="!items.length" class="empty">回收站是空的</div>
      <div v-else class="list">
        <div v-for="t in items" :key="t.id" class="row">
          <div class="main">
            <div class="name">{{ t.name }}</div>
            <div class="meta">
              <span v-if="t.category_id && catMap.get(t.category_id)" class="chip">
                {{ catMap.get(t.category_id)!.name }}
              </span>
              <span v-if="t.due_date" class="due">🗓 {{ t.due_date }}</span>
              <span v-if="t.updated_at" class="deleted-at">删除于 {{ t.updated_at.slice(0, 10) }}</span>
            </div>
          </div>
          <button :disabled="busy" @click="restore(t)">恢复</button>
          <button class="danger" :disabled="busy" @click="purge(t)">彻底删除</button>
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
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: 8px;
}

.main {
  flex: 1;
  min-width: 0;
}

.name {
  font-size: 13px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.meta {
  display: flex;
  gap: 10px;
  font-size: 11px;
  color: var(--text-dim);
  margin-top: 3px;
}

.chip {
  color: var(--accent);
}

.danger {
  color: var(--danger);
}

.danger:hover {
  border-color: var(--danger);
  color: var(--danger);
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
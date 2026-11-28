<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import * as api from '../api'
import { confirmAction, promptText } from '../dialog'
import type { Category, Template } from '../types'

const props = defineProps<{ categories: Category[] }>()
const emit = defineEmits<{
  (e: 'use', template: Template): void
  (e: 'changed'): void
  (e: 'close'): void
}>()

const items = ref<Template[]>([])
const loading = ref(true)
const errorMsg = ref('')
const busy = ref(false)

const catMap = computed(() => {
  const m = new Map<string, Category>()
  for (const c of props.categories) m.set(c.id, c)
  return m
})

const priorityLabel: Record<string, string> = { low: '低', medium: '中', high: '高' }

async function load() {
  loading.value = true
  errorMsg.value = ''
  try {
    items.value = await api.listTemplates()
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    loading.value = false
  }
}

onMounted(load)

async function rename(t: Template) {
  const name = await promptText('重命名模板', t.name)
  if (!name || name === t.name) return
  busy.value = true
  try {
    await api.upsertTemplate({ ...t, name })
    await load()
    emit('changed')
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}

async function remove(t: Template) {
  if (!(await confirmAction(`删除模板「${t.name}」？`))) return
  busy.value = true
  try {
    await api.deleteTemplate(t.id)
    await load()
    emit('changed')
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
        <h3>模板</h3>
        <span class="count">{{ items.length }} 个</span>
        <span class="spacer"></span>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>

      <div class="hint">模板可一键生成任务。在任务详情里点「存为模板」即可把当前任务保存为模板。</div>

      <div v-if="loading" class="empty">加载中…</div>
      <div v-else-if="!items.length" class="empty">还没有模板，去任意任务详情里点「存为模板」</div>
      <div v-else class="list">
        <div v-for="t in items" :key="t.id" class="row">
          <div class="main">
            <div class="name">{{ t.name }}</div>
            <div class="meta">
              <span v-if="t.category_id && catMap.get(t.category_id)" class="chip">
                {{ catMap.get(t.category_id)!.icon || '' }} {{ catMap.get(t.category_id)!.name }}
              </span>
              <span class="pri">优先级 {{ priorityLabel[t.priority || 'medium'] }}</span>
              <span v-if="t.subtasks?.length">子任务 {{ t.subtasks.length }}</span>
              <span v-if="t.remind_enabled" class="remind">🔔 提醒</span>
            </div>
          </div>
          <button class="primary" :disabled="busy" @click="emit('use', t)">使用</button>
          <button :disabled="busy" @click="rename(t)">重命名</button>
          <button class="danger" :disabled="busy" @click="remove(t)">删除</button>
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
  width: 600px;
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
  font-weight: 500;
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

.row button {
  padding: 4px 10px;
  font-size: 12px;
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
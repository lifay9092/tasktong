<script setup lang="ts">
import { onMounted, ref } from 'vue'
import * as api from '../api'
import { confirmAction } from '../dialog'
import type { Category } from '../types'

const props = defineProps<{ categories: Category[] }>()
const emit = defineEmits<{
  (e: 'changed'): void
  (e: 'close'): void
}>()

const list = ref<Category[]>([])
const busy = ref(false)
const errorMsg = ref('')

onMounted(() => {
  // 打开时快照一次，之后的编辑以本地为准，避免父级刷新打断输入
  list.value = props.categories.map((c) => ({ ...c }))
})

const PRESETS = ['#4F8EF7', '#10B981', '#F59E0B', '#EF4444', '#8B5CF6', '#EC4899', '#06B6D4', '#84CC16']

/** 常用图标（可自定义） */
const EMOJIS = ['💼','🏠','📚','🎯','💡','🧾','📞','📅','✈️','🛒','🏃','💊','🎵','🎮','🍽️','🧹','💰','📦','🔧','❤️','⭐','🔥','⏰','🌱','🐱','🎉','🧠','📌']
const pickerFor = ref<string | null>(null)

function openPicker(cat: Category) {
  pickerFor.value = pickerFor.value === cat.id ? null : cat.id
}

function chooseEmoji(cat: Category, e: string) {
  cat.icon = e
  pickerFor.value = null
  commit(cat)
}

function addRow() {
  list.value.push({
    id: '',
    name: '',
    color: PRESETS[list.value.length % PRESETS.length],
    icon: '',
    sort_order: list.value.length,
    deleted: false,
  })
}

async function commit(cat: Category) {
  if (!cat.name.trim()) {
    // 名称为空：若是新建的空行，直接移除
    if (!cat.id) list.value = list.value.filter((c) => c !== cat)
    return
  }
  busy.value = true
  errorMsg.value = ''
  try {
    const saved = await api.upsertCategory({
      id: cat.id,
      name: cat.name.trim(),
      color: cat.color || null,
      icon: cat.icon || null,
      sort_order: cat.sort_order ?? 0,
    })
    Object.assign(cat, saved)
    emit('changed')
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}

async function remove(cat: Category) {
  if (!cat.id) {
    list.value = list.value.filter((c) => c !== cat)
    return
  }
  if (!(await confirmAction(`删除分类「${cat.name}」？该分类下的任务会变为"无分类"，不会被删除。`))) return
  busy.value = true
  try {
    await api.upsertCategory({ ...cat, deleted: true })
    list.value = list.value.filter((c) => c.id !== cat.id)
    emit('changed')
  } catch (e) {
    errorMsg.value = String(e)
  } finally {
    busy.value = false
  }
}

function pickColor(cat: Category, color: string) {
  cat.color = color
  commit(cat)
}
</script>

<template>
  <div class="mask" @click.self="emit('close')">
    <div class="panel">
      <header>
        <h3>分类管理</h3>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>

      <div class="hint">分类用于给任务打标、看板分组与颜色区分。修改后自动保存。</div>

      <div class="rows">
        <div v-for="(cat, idx) in list" :key="cat.id || 'new-' + idx" class="row">
          <div class="icon-wrap">
            <button class="icon-btn" :title="'选择图标'" @click="openPicker(cat)">
              {{ cat.icon || '🙂' }}
            </button>
            <div v-if="pickerFor === cat.id" class="emoji-pop">
              <button
                v-for="e in EMOJIS"
                :key="e"
                class="emoji-item"
                @click="chooseEmoji(cat, e)"
              >{{ e }}</button>
              <input
                v-model="cat.icon"
                class="emoji-custom"
                maxlength="2"
                placeholder="自定义"
                @blur="commit(cat)"
                @keydown.enter="pickerFor = null; commit(cat)"
              />
            </div>
          </div>
          <input
            v-model="cat.name"
            class="name"
            placeholder="分类名称"
            @blur="commit(cat)"
            @keydown.enter="commit(cat)"
          />
          <div class="colors">
            <button
              v-for="c in PRESETS"
              :key="c"
              class="swatch"
              :class="{ active: cat.color === c }"
              :style="{ background: c }"
              :title="c"
              @click="pickColor(cat, c)"
            ></button>
            <input
              v-model="cat.color"
              type="color"
              class="color-input"
              title="自定义颜色"
              @change="commit(cat)"
            />
          </div>
          <button class="ghost danger" title="删除分类" @click="remove(cat)">✕</button>
        </div>

        <div v-if="!list.length" class="empty">还没有分类</div>
      </div>

      <div v-if="errorMsg" class="error">{{ errorMsg }}</div>

      <footer>
        <button @click="addRow">＋ 新增分类</button>
        <span class="spacer"></span>
        <span v-if="busy" class="busy">保存中…</span>
        <button class="primary" @click="emit('close')">完成</button>
      </footer>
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
  max-height: 84vh;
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
  justify-content: space-between;
}

header h3 {
  margin: 0;
  font-size: 16px;
}

.hint {
  font-size: 12px;
  color: var(--text-dim);
  margin: 8px 0 12px;
}

.rows {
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
  padding: 6px 8px;
  border-radius: 8px;
}

.row:hover {
  background: var(--accent-soft);
}

.icon {
  width: 46px;
  text-align: center;
  padding: 6px 4px;
  font-size: 15px;
}

.icon-wrap {
  position: relative;
}

.icon-btn {
  width: 42px;
  height: 32px;
  font-size: 16px;
  padding: 0;
  display: flex;
  align-items: center;
  justify-content: center;
}

.emoji-pop {
  position: absolute;
  z-index: 5;
  top: 36px;
  left: 0;
  width: 252px;
  display: flex;
  flex-wrap: wrap;
  gap: 2px;
  padding: 8px;
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: 10px;
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.18);
}

.emoji-item {
  border: none;
  background: transparent;
  font-size: 16px;
  width: 28px;
  height: 28px;
  padding: 0;
  border-radius: 6px;
}

.emoji-item:hover {
  background: var(--accent-soft);
}

.emoji-custom {
  width: 100%;
  margin-top: 6px;
  padding: 4px 8px;
  font-size: 12px;
}

.name {
  flex: 1;
  padding: 6px 10px;
}

.colors {
  display: flex;
  align-items: center;
  gap: 4px;
}

.swatch {
  width: 16px;
  height: 16px;
  border-radius: 50%;
  padding: 0;
  border: 2px solid transparent;
}

.swatch.active {
  border-color: var(--text);
}

.color-input {
  width: 26px;
  height: 22px;
  padding: 0;
  border: none;
  background: transparent;
  cursor: pointer;
}

.ghost {
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 2px 8px;
}

.ghost:hover {
  color: var(--accent);
  background: transparent;
}

.ghost.danger:hover {
  color: var(--danger);
}

.empty {
  text-align: center;
  color: var(--text-dim);
  padding: 24px;
  font-size: 13px;
}

.error {
  color: var(--danger);
  font-size: 12px;
  margin-top: 8px;
}

footer {
  display: flex;
  align-items: center;
  gap: 10px;
  padding-top: 14px;
  margin-top: 4px;
  border-top: 1px solid var(--border);
}

.spacer {
  flex: 1;
}

.busy {
  font-size: 12px;
  color: var(--text-dim);
}
</style>
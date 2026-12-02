<script setup lang="ts">
import { nextTick, ref, watch } from 'vue'
import ParseDialog from './ParseDialog.vue'
import type { Category, Directory, ParsedTask, Priority, Task, Template } from '../types'

const props = defineProps<{
  directories: Directory[]
  categories: Category[]
  templates: Template[]
  defaultDirectoryId: string | null
}>()

const emit = defineEmits<{
  (e: 'create', task: Partial<Task>): void
  (e: 'use-template', template: Template): void
}>()

const name = ref('')
const expanded = ref(true)
const inputRef = ref<HTMLInputElement>()

const directoryId = ref<string | null>(props.defaultDirectoryId)
const categoryId = ref<string | null>(null)
const dueDate = ref('')
const description = ref('')
const showParse = ref(false)
/** 可选时间，含秒："HH:mm:ss"；为空表示全天任务 */
const dueTime = ref('')
const priority = ref<Priority>('medium')

/** 提醒选项：'off' 表示不提醒，其余为提前分钟数（默认提前 1 小时） */
const REMIND_OPTIONS = [
  { value: 'off', label: '不提醒' },
  { value: '0', label: '到期时' },
  { value: '5', label: '提前 5 分钟' },
  { value: '10', label: '提前 10 分钟' },
  { value: '30', label: '提前 30 分钟' },
  { value: '60', label: '提前 1 小时' },
  { value: '1440', label: '提前 1 天' },
]
const remind = ref('60')

/** 重复选项：'' 表示不重复；完成时自动生成下一周期实例 */
const RECURRENCE_OPTIONS = [
  { value: '', label: '不重复' },
  { value: 'daily', label: '每天' },
  { value: 'weekly', label: '每周' },
  { value: 'monthly', label: '每月' },
  { value: 'yearly', label: '每年' },
]
const recurrence = ref('')

/** 用户是否手动改过分类（改过就不再自动套默认值） */
const catTouched = ref(false)

const LAST_CAT_KEY = 'qa.lastCategoryId'

function readLastCategory(): string | null | undefined {
  try {
    const v = window.localStorage.getItem(LAST_CAT_KEY)
    if (v === null) return undefined // 从未选择过
    return v === '' ? null : v // '' 表示明确选了"（无）"
  } catch {
    return undefined
  }
}

function writeLastCategory(id: string | null) {
  try {
    window.localStorage.setItem(LAST_CAT_KEY, id ?? '')
  } catch {
    /* 忽略 */
  }
}

/** 优先使用上次选择（仍存在时），否则第一个分类 */
function preferredCategoryId(): string | null {
  const last = readLastCategory()
  if (last === null) return null
  if (last !== undefined && props.categories.some((c) => c.id === last)) return last
  return props.categories[0]?.id ?? null
}

watch(
  () => props.categories,
  () => {
    if (!catTouched.value && !categoryId.value) categoryId.value = preferredCategoryId()
  },
  { immediate: true, deep: true },
)

// 切换目录时同步默认目录
watch(
  () => props.defaultDirectoryId,
  (v) => (directoryId.value = v),
)

function focus() {
  nextTick(() => inputRef.value?.focus())
}
defineExpose({ focus })

/** 手动切换分类：记住这次选择 */
function onCategoryChange() {
  catTouched.value = true
  writeLastCategory(categoryId.value)
}

/** 解析文本结果回填 */
function applyParsed(p: ParsedTask) {
  name.value = p.name
  description.value = p.description ?? ''
  dueDate.value = p.due_date ?? ''
  dueTime.value = p.due_time ? (p.due_time.length === 5 ? `${p.due_time}:00` : p.due_time) : ''
  if (p.category_hint) {
    const c = props.categories.find((x) => x.name === p.category_hint)
    if (c) {
      categoryId.value = c.id
      catTouched.value = true
    }
  }
  focus()
}

/** 选择模板 → 立即按模板建任务 */
function onPickTemplate(e: Event) {
  const sel = e.target as HTMLSelectElement
  const id = sel.value
  sel.value = ''
  if (!id) return
  const tpl = props.templates.find((t) => t.id === id)
  if (tpl) emit('use-template', tpl)
}

function submit() {
  const text = name.value.trim()
  if (!text) return
  // 时间必须依附于日期
  const date = dueDate.value || null
  const time = date && dueTime.value ? dueTime.value : null
  emit('create', {
    name: text,
    directory_id: directoryId.value,
    category_id: categoryId.value,
    due_date: date,
    due_time: time,
    description: description.value || null,
    priority: priority.value,
    status: 'todo',
    remind_enabled: remind.value !== 'off',
    remind_before: remind.value === 'off' ? null : Number(remind.value),
    recurrence: (recurrence.value || null) as Task['recurrence'],
  })
  name.value = ''
  dueDate.value = ''
  dueTime.value = ''
  description.value = ''
  recurrence.value = ''
  // 记住本次使用的分类，供下一条任务默认选中
  writeLastCategory(categoryId.value)
  // 保持展开状态与连续录入体验
  focus()
}
</script>

<template>
  <div class="quick-add" :class="{ expanded }">
    <div class="row">
      <span class="plus">＋</span>
      <input
        ref="inputRef"
        v-model="name"
        placeholder="输入任务名，回车快速创建…"
        @keydown.enter.prevent="submit"
      />
      <button class="toggle" title="粘贴文本智能解析" @click="showParse = true">解析</button>
      <button class="toggle" @click="expanded = !expanded">
        {{ expanded ? '收起' : '更多' }}
      </button>
      <button class="primary submit" @click="submit">创建</button>
    </div>

    <div v-if="expanded" class="more">
      <label v-if="templates.length">
        模板
        <select :value="''" @change="onPickTemplate">
          <option value="">选择模板一键创建…</option>
          <option v-for="t in templates" :key="t.id" :value="t.id">{{ t.name }}</option>
        </select>
      </label>
      <label>
        目录
        <select v-model="directoryId">
          <option :value="null">（无）</option>
          <option v-for="d in directories" :key="d.id" :value="d.id">{{ d.name }}</option>
        </select>
      </label>
      <label>
        分类
        <select v-model="categoryId" @change="onCategoryChange">
          <option :value="null">（无）</option>
          <option v-for="c in categories" :key="c.id" :value="c.id">
            {{ c.icon ? c.icon + ' ' : '' }}{{ c.name }}
          </option>
        </select>
      </label>
      <label>
        优先级
        <select v-model="priority">
          <option value="low">低</option>
          <option value="medium">中</option>
          <option value="high">高</option>
        </select>
      </label>
      <label>
        到期日
        <input v-model="dueDate" type="date" />
      </label>
      <label>
        <span class="lab-row">到期时间 <i class="opt">可选，含秒</i></span>
        <input v-model="dueTime" type="time" step="1" :disabled="!dueDate" />
      </label>
      <label>
        <span class="lab-row">提醒 <i v-if="!dueDate" class="opt">需先设到期日才会触发</i></span>
        <select v-model="remind">
          <option v-for="o in REMIND_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
        </select>
      </label>
      <label>
        <span class="lab-row">重复 <i v-if="!dueDate" class="opt">需先设到期日</i></span>
        <select v-model="recurrence">
          <option v-for="o in RECURRENCE_OPTIONS" :key="o.value" :value="o.value">{{ o.label }}</option>
        </select>
      </label>
      <label class="full">
        描述
        <textarea v-model="description" rows="2" placeholder="补充说明（可选）"></textarea>
      </label>
    </div>
    <ParseDialog v-if="showParse" @parsed="applyParsed" @close="showParse = false" />
  </div>
</template>

<style scoped>
.quick-add {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 10px;
}

.row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.plus {
  color: var(--accent);
  font-size: 16px;
  width: 20px;
  text-align: center;
}

.row input {
  flex: 1;
  border: none;
  background: transparent;
  font-size: 15px;
  padding: 8px 4px;
}

.row input:focus {
  border: none;
}

.toggle {
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 4px 8px;
}

.submit {
  padding: 6px 14px;
}

.more {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(130px, 1fr));
  gap: 10px;
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px dashed var(--border);
}

/* 字段内的次级说明（如"可选，含秒"）：与标题同行、不换行 */
.lab-row {
  display: flex;
  align-items: baseline;
  gap: 4px;
  white-space: nowrap;
  line-height: inherit;
}

.more label.full {
  grid-column: 1 / -1;
}

.more textarea {
  resize: vertical;
  font-size: 13px;
}

.more .opt {
  font-style: normal;
  font-size: 10px;
  opacity: 0.7;
}

.more label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--text-dim);
}

.more select,
.more input {
  padding: 5px 8px;
  font-size: 13px;
  /* 统一控件高度：date/time/select 原生高度不一致，会让同行控件错位 */
  height: 32px;
  box-sizing: border-box;
}
</style>
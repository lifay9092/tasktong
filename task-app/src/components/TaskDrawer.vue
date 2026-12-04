<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import { openPath, revealItemInDir } from '@tauri-apps/plugin-opener'
import * as api from '../api'
import { promptText } from '../dialog'
import type { Attachment, Category, Directory, Priority, Task, TaskStatus } from '../types'

const props = defineProps<{
  task: Task
  directories: Directory[]
  categories: Category[]
  /** 全部任务（用于"关联已有任务"） */
  allTasks?: Task[]
}>()

const emit = defineEmits<{
  (e: 'save', task: Task): void
  (e: 'remove', task: Task): void
  (e: 'duplicate', task: Task): void
  (e: 'template-saved'): void
  (e: 'open-task', id: string): void
  (e: 'close'): void
}>()

// 本地草稿，避免每次输入都触发列表刷新
const draft = ref<Task>(clone(props.task))
const newSubtask = ref('')
const subSearch = ref('')
const linkQuery = ref('')
const showLinkPanel = ref(false)

const filteredSubtasks = computed(() => {
  const subs = draft.value.subtasks ?? []
  const q = subSearch.value.trim().toLowerCase()
  return q ? subs.filter((x) => x.name.toLowerCase().includes(q)) : subs
})

const linkCandidates = computed(() => {
  const q = linkQuery.value.trim().toLowerCase()
  const linked = new Set((draft.value.subtasks ?? []).map((x) => x.task_id).filter(Boolean) as string[])
  return (props.allTasks ?? [])
    .filter((t) => t.id !== props.task.id && !linked.has(t.id))
    .filter((t) => !q || t.name.toLowerCase().includes(q))
    .slice(0, 20)
})
const tagText = ref((props.task.tags ?? []).join(', '))
const savedHint = ref('')

watch(
  () => props.task.id,
  () => {
    draft.value = clone(props.task)
    tagText.value = (props.task.tags ?? []).join(', ')
  },
)

function clone(t: Task): Task {
  return JSON.parse(JSON.stringify(t))
}

let timer: number | undefined
function save(patch: Partial<Task> = {}, immediate = false) {
  Object.assign(draft.value, patch)
  window.clearTimeout(timer)
  const run = () => {
    emit('save', clone(draft.value))
    savedHint.value = '已保存'
    window.setTimeout(() => (savedHint.value = ''), 1200)
  }
  if (immediate) run()
  else timer = window.setTimeout(run, 500)
}

const statusOptions: { value: TaskStatus; label: string }[] = [
  { value: 'todo', label: '待办' },
  { value: 'doing', label: '进行中' },
  { value: 'done', label: '已完成' },
]

const priorityOptions: { value: Priority; label: string }[] = [
  { value: 'low', label: '低' },
  { value: 'medium', label: '中' },
  { value: 'high', label: '高' },
]

// 提醒设置用单一 select 表达（enabled + before 的组合）
const remindKey = computed(() => {
  if (!draft.value.remind_enabled) return 'off'
  if (draft.value.remind_before == null) return 'default'
  return String(draft.value.remind_before)
})

function setRemind(key: string) {
  if (key === 'off') save({ remind_enabled: false }, true)
  else if (key === 'default') save({ remind_enabled: true, remind_before: null }, true)
  else save({ remind_enabled: true, remind_before: Number(key) }, true)
}

// 重复规则（完成时自动生成下一周期实例）
const recurrenceOptions = [
  { value: 'daily', label: '每天' },
  { value: 'weekly', label: '每周' },
  { value: 'monthly', label: '每月' },
  { value: 'yearly', label: '每年' },
] as const

function setRecurrence(key: string) {
  save({ recurrence: (key || null) as Task['recurrence'] }, true)
}

// ---------- 到期时间（兼容 HH:mm 与 HH:mm:ss） ----------
const dueTimeValue = computed(() => {
  const t = draft.value.due_time
  if (!t) return ''
  return t.length === 5 ? `${t}:00` : t // <input type=time step=1> 需要 HH:mm:ss
})

function setDueTime(raw: string) {
  save({ due_time: raw || null }, true)
}

// ---------- 子任务 ----------
function uid(): string {
  // 部分 WebView 不支持 crypto.randomUUID，退化实现
  if (typeof crypto !== 'undefined' && 'randomUUID' in crypto) return crypto.randomUUID()
  return `s-${Date.now()}-${Math.random().toString(16).slice(2, 10)}`
}

function addSubtask() {
  const name = newSubtask.value.trim()
  if (!name) return
  const subs = [
    ...(draft.value.subtasks ?? []),
    { id: uid(), name, done: false, sort_order: (draft.value.subtasks?.length ?? 0) },
  ]
  newSubtask.value = ''
  save({ subtasks: subs }, true)
}

function toggleSubtask(id: string) {
  const subs = (draft.value.subtasks ?? []).map((s) => (s.id === id ? { ...s, done: !s.done } : s))
  save({ subtasks: subs }, true)
}

function linkExisting(t: Task) {
  const subs = [
    ...(draft.value.subtasks ?? []),
    { id: uid(), name: t.name, done: false, sort_order: (draft.value.subtasks?.length ?? 0), task_id: t.id },
  ]
  showLinkPanel.value = false
  linkQuery.value = ''
  save({ subtasks: subs }, true)
}

function unlinkSubtask(id: string) {
  const subs = (draft.value.subtasks ?? []).map((s) => (s.id === id ? { ...s, task_id: null } : s))
  save({ subtasks: subs }, true)
}

function openLinked(taskId: string | null | undefined) {
  if (taskId) emit('open-task', taskId)
}

function removeSubtask(id: string) {
  save({ subtasks: (draft.value.subtasks ?? []).filter((s) => s.id !== id) }, true)
}

const subtaskProgress = computed(() => {
  const subs = draft.value.subtasks ?? []
  if (!subs.length) return null
  return `${subs.filter((s) => s.done).length}/${subs.length}`
})

// ---------- 附件（本地文件软连接） ----------
async function addAttachments() {
  try {
    const picked = await openDialog({ multiple: true, title: '选择要关联的本地文件' })
    if (!picked) return
    const files = Array.isArray(picked) ? picked : [picked]
    const existing = draft.value.attachments ?? []
    const added: Attachment[] = files.map((path) => {
      const name = path.split(/[\\/]/).pop() ?? path
      const isImage = /\.(png|jpe?g|gif|webp|bmp|svg)$/i.test(name)
      return { kind: isImage ? 'image' : 'file', path, name }
    })
    save({ attachments: [...existing, ...added] }, true)
  } catch (e) {
    console.error(e)
  }
}

function removeAttachment(path: string) {
  save({ attachments: (draft.value.attachments ?? []).filter((a) => a.path !== path) }, true)
}

async function openAttachment(a: Attachment) {
  try {
    await openPath(a.path)
  } catch {
    // 打开失败时退化为定位到所在文件夹（文件可能已移动）
    await revealItemInDir(a.path).catch(() => {})
  }
}

// ---------- 标签 ----------
function commitTags() {
  const tags = tagText.value
    .split(/[,，\s]+/)
    .map((s) => s.trim())
    .filter(Boolean)
  save({ tags }, true)
}

// ---------- 存为模板 ----------
async function saveAsTemplate() {
  const name = await promptText('模板名称', draft.value.name)
  if (!name) return
  try {
    await api.upsertTemplate({
      name,
      description: draft.value.description,
      directory_id: draft.value.directory_id,
      category_id: draft.value.category_id,
      priority: draft.value.priority,
      remind_enabled: draft.value.remind_enabled,
      remind_before: draft.value.remind_before,
      subtasks: draft.value.subtasks,
      tags: draft.value.tags,
    })
    savedHint.value = '已存为模板'
    window.setTimeout(() => (savedHint.value = ''), 1500)
    emit('template-saved')
  } catch (e) {
    window.alert('保存模板失败：' + (e instanceof Error ? e.message : e))
  }
}

// ---------- 删除 ----------
const confirmingDelete = ref(false)
function doRemove() {
  if (!confirmingDelete.value) {
    confirmingDelete.value = true
    window.setTimeout(() => (confirmingDelete.value = false), 3000)
    return
  }
  emit('remove', props.task)
}
</script>

<template>
  <div class="drawer-mask" @click.self="emit('close')">
    <aside class="drawer">
      <header>
        <input
          class="title"
          :value="draft.name"
          @input="save({ name: ($event.target as HTMLInputElement).value })"
        />
        <span v-if="savedHint" class="saved">{{ savedHint }}</span>
        <button class="ghost" @click="emit('close')">✕</button>
      </header>

      <div class="scroll">
        <!-- 状态 / 优先级 -->
        <div class="row-2">
          <label>状态
            <select :value="draft.status ?? 'todo'" @change="save({ status: ($event.target as HTMLSelectElement).value as TaskStatus }, true)">
              <option v-for="s in statusOptions" :key="s.value" :value="s.value">{{ s.label }}</option>
            </select>
          </label>
          <label>优先级
            <select :value="draft.priority ?? 'medium'" @change="save({ priority: ($event.target as HTMLSelectElement).value as Priority }, true)">
              <option v-for="p in priorityOptions" :key="p.value" :value="p.value">{{ p.label }}</option>
            </select>
          </label>
        </div>

        <!-- 目录 / 分类 -->
        <div class="row-2">
          <label>目录
            <select :value="draft.directory_id ?? ''" @change="save({ directory_id: ($event.target as HTMLSelectElement).value || null }, true)">
              <option value="">（无）</option>
              <option v-for="d in directories" :key="d.id" :value="d.id">{{ d.name }}</option>
            </select>
          </label>
          <label>分类
            <select :value="draft.category_id ?? ''" @change="save({ category_id: ($event.target as HTMLSelectElement).value || null }, true)">
              <option value="">（无）</option>
              <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.icon ? c.icon + ' ' : '' }}{{ c.name }}</option>
            </select>
          </label>
        </div>

        <!-- 到期 / 提醒 -->
        <div class="row-2">
          <label>到期日期
            <input type="date" :value="draft.due_date ?? ''" @change="save({ due_date: ($event.target as HTMLInputElement).value || null }, true)" />
          </label>
          <label>
            <span class="lab-row">到期时间 <i class="opt">可选，含秒</i></span>
            <input type="time" step="1" :value="dueTimeValue" @change="setDueTime(($event.target as HTMLInputElement).value)" />
          </label>
        </div>

        <label>提醒
          <select :value="remindKey" @change="setRemind(($event.target as HTMLSelectElement).value)">
            <option value="off">不提醒</option>
            <option value="default">跟随全局默认档位</option>
            <option value="0">到期时</option>
            <option value="5">提前 5 分钟</option>
            <option value="10">提前 10 分钟</option>
            <option value="30">提前 30 分钟</option>
            <option value="60">提前 1 小时</option>
            <option value="1440">提前 1 天</option>
          </select>
        </label>

        <label>重复
          <select :value="draft.recurrence ?? ''" @change="setRecurrence(($event.target as HTMLSelectElement).value)">
            <option value="">不重复</option>
            <option v-for="r in recurrenceOptions" :key="r.value" :value="r.value">{{ r.label }}</option>
          </select>
        </label>
        <div v-if="draft.recurrence" class="recurrence-hint">完成后自动生成下一周期实例（需先设置到期日期）</div>

        <!-- 描述 -->
        <label class="block">描述
          <textarea
            rows="5"
            placeholder="补充说明、粘贴文字…"
            :value="draft.description ?? ''"
            @input="save({ description: ($event.target as HTMLTextAreaElement).value || null })"
          ></textarea>
        </label>

        <!-- 附件 -->
        <div class="block section">
          <div class="section-head">
            <span>附件（本地文件软连接）</span>
            <button class="small" @click="addAttachments">＋ 添加文件</button>
          </div>
          <div v-if="!draft.attachments?.length" class="empty-line">未关联文件，只记录本地路径，不复制文件本体</div>
          <div v-for="a in draft.attachments ?? []" :key="a.path" class="attach">
            <span class="icon">{{ a.kind === 'image' ? '🖼' : '📄' }}</span>
            <span class="name" :title="a.path" @click="openAttachment(a)">{{ a.name }}</span>
            <button class="ghost" title="移除" @click="removeAttachment(a.path)">✕</button>
          </div>
        </div>

        <!-- 子任务 -->
        <div class="block section">
          <div class="section-head">
            <span>子任务<span v-if="subtaskProgress" class="progress">（{{ subtaskProgress }}）</span></span>
            <button class="small" @click="showLinkPanel = !showLinkPanel">＋ 关联已有任务</button>
          </div>

          <input v-if="(draft.subtasks?.length ?? 0) > 3" v-model="subSearch" class="subtask-search" placeholder="搜索子任务…" />

          <div v-for="s in filteredSubtasks" :key="s.id" class="subtask">
            <input type="checkbox" :checked="s.done" @change="toggleSubtask(s.id)" />
            <span class="name" :class="{ done: s.done }" :title="s.task_id ? '点击打开关联任务' : ''" @click="s.task_id && openLinked(s.task_id)">
              <span v-if="s.task_id" class="linked">🔗</span>{{ s.name }}
            </span>
            <button v-if="s.task_id" class="ghost tiny" title="取消关联（保留为普通子任务）" @click="unlinkSubtask(s.id)">取消关联</button>
            <button class="ghost" @click="removeSubtask(s.id)">✕</button>
          </div>

          <div v-if="showLinkPanel" class="link-panel">
            <input v-model="linkQuery" class="subtask-search" placeholder="搜索要关联的任务…" autofocus />
            <div class="link-list">
              <button v-for="t in linkCandidates" :key="t.id" class="link-row" @click="linkExisting(t)">
                <span class="ln">{{ t.name }}</span>
                <span class="ls">{{ t.status === 'done' ? '已完成' : t.due_date || '' }}</span>
              </button>
              <div v-if="!linkCandidates.length" class="link-empty">没有可关联的任务</div>
            </div>
          </div>

          <input
            v-model="newSubtask"
            class="subtask-add"
            placeholder="添加子任务，回车确认"
            @keydown.enter="addSubtask"
          />
        </div>

        <!-- 标签 -->
        <label class="block">标签
          <input :value="tagText" placeholder="用逗号分隔，如：紧急, 客户" @input="tagText = ($event.target as HTMLInputElement).value" @blur="commitTags" @keydown.enter="commitTags" />
        </label>
      </div>

      <footer>
        <button class="danger" @click="doRemove">
          {{ confirmingDelete ? '再点一次确认删除' : '删除任务' }}
        </button>
        <button @click="emit('duplicate', props.task)">复制任务</button>
        <button @click="saveAsTemplate">存为模板</button>
        <span class="spacer"></span>
        <button class="primary" @click="save({}, true)">保存</button>
      </footer>
    </aside>
  </div>
</template>

<style scoped>
.drawer-mask {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.25);
  display: flex;
  justify-content: flex-end;
  z-index: 60;
}

.drawer {
  width: 480px;
  max-width: 92vw;
  height: 100%;
  background: var(--panel);
  display: flex;
  flex-direction: column;
  box-shadow: -12px 0 40px rgba(0, 0, 0, 0.22);
}

header {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 14px 16px;
  border-bottom: 1px solid var(--border);
}

.title {
  flex: 1;
  border: none;
  background: transparent;
  font-size: 16px;
  font-weight: 600;
  padding: 4px;
}

.title:focus {
  border-bottom: 1px solid var(--accent);
}

.saved {
  font-size: 11px;
  color: var(--text-dim);
}

.scroll {
  flex: 1;
  overflow-y: auto;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.row-2 {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}

label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--text-dim);
}

label .opt {
  font-style: normal;
  font-size: 10px;
  opacity: 0.7;
}

.lab-row {
  display: flex;
  align-items: baseline;
  gap: 4px;
  white-space: nowrap;
  line-height: inherit;
}

label.block {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

textarea {
  resize: vertical;
  line-height: 1.5;
}

/* 同一行内 date/time/select 原生高度不一致，统一一下 */
.scroll select,
.scroll input[type='date'],
.scroll input[type='time'] {
  height: 34px;
  box-sizing: border-box;
}

.section {
  border-top: 1px dashed var(--border);
  padding-top: 12px;
}

.section-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12px;
  color: var(--text-dim);
  margin-bottom: 8px;
}

.progress {
  color: var(--accent);
}

.small {
  padding: 3px 8px;
  font-size: 12px;
}

.empty-line {
  font-size: 12px;
  color: var(--text-dim);
  padding: 6px 2px;
}

.recurrence-hint {
  font-size: 12px;
  color: var(--text-dim);
  margin: -4px 0 8px;
}

.attach,
.subtask {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px;
  border-radius: 8px;
}

.attach:hover,
.subtask:hover {
  background: var(--accent-soft);
}

.attach .name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  cursor: pointer;
}

.attach .name:hover {
  color: var(--accent);
  text-decoration: underline;
}

.subtask .name {
  flex: 1;
  font-size: 13px;
}

.subtask .name.done {
  text-decoration: line-through;
  color: var(--text-dim);
}

.subtask input[type='checkbox'] {
  accent-color: var(--accent);
}

.subtask-search {
  width: 100%;
  padding: 5px 9px;
  font-size: 12px;
  margin-bottom: 6px;
}

.subtask .name .linked {
  margin-right: 3px;
  font-size: 11px;
}

.ghost.tiny {
  font-size: 11px;
  padding: 1px 6px;
}

.link-panel {
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 8px;
  margin-bottom: 8px;
  background: var(--bg);
}

.link-list {
  max-height: 180px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.link-row {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  border: none;
  background: transparent;
  padding: 5px 8px;
  border-radius: 6px;
  font-size: 12px;
  text-align: left;
}

.link-row:hover {
  background: var(--accent-soft);
  color: var(--text);
}

.link-row .ln {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.link-row .ls {
  color: var(--text-dim);
  flex-shrink: 0;
}

.link-empty {
  font-size: 12px;
  color: var(--text-dim);
  padding: 8px;
  text-align: center;
}

.subtask-add {
  margin-top: 6px;
  width: 100%;
  padding: 6px 10px;
  font-size: 13px;
}

.ghost {
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 2px 6px;
  border-radius: 6px;
}

.ghost:hover {
  color: var(--danger);
  background: transparent;
}

footer {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 16px;
  border-top: 1px solid var(--border);
}

.spacer {
  flex: 1;
}

.danger {
  color: var(--danger);
  border-color: var(--border);
}

.danger:hover {
  background: rgba(239, 68, 68, 0.1);
  border-color: var(--danger);
  color: var(--danger);
}
</style>
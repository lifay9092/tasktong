<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import QuickAdd from './components/QuickAdd.vue'
import DirectoryTree from './components/DirectoryTree.vue'
import TaskList from './components/TaskList.vue'
import TaskDrawer from './components/TaskDrawer.vue'
import CategoryManager from './components/CategoryManager.vue'
import CalendarView from './components/CalendarView.vue'
import BoardView from './components/BoardView.vue'
import TrashDialog from './components/TrashDialog.vue'
import TemplateManager from './components/TemplateManager.vue'
import SubtaskListDialog from './components/SubtaskListDialog.vue'
import DayTasksDialog from './components/DayTasksDialog.vue'
import ConflictDialog from './components/ConflictDialog.vue'
import NotificationCenter from './components/NotificationCenter.vue'
import StatsDialog from './components/StatsDialog.vue'
import ReportDialog from './components/ReportDialog.vue'
import { listen } from '@tauri-apps/api/event'
import { getVersion } from '@tauri-apps/api/app'
import { check as checkUpdater, type Update } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'
import { openUrl, revealItemInDir } from '@tauri-apps/plugin-opener'
import * as api from './api'
import { logError, logInfo, logWarn } from './logger'
import { confirmAction, promptText } from './dialog'
import { applyTheme, cachedTheme, watchSystemTheme, type Theme } from './theme'
import { duplicateTask } from './taskUtils'
import type { AppSettings, BackupInfo, Category, ConflictRecord, Directory, GroupBy, SyncLog, Task, Template, ViewMode, ViewPrefs } from './types'

const tasks = ref<Task[]>([])
const directories = ref<Directory[]>([])
const categories = ref<Category[]>([])
const templates = ref<Template[]>([])
const settings = ref<AppSettings | null>(null)
const selectedDir = ref<string | null>(null)
const loading = ref(false)
const syncMsg = ref('')
type StatusKind = 'info' | 'success' | 'error'
/** 顶栏状态语义（用于配色） */
const statusKind = ref<StatusKind>('info')
let statusTimer: number | undefined
/** 瞬时提示（用于展示完整错误详情等），几秒后自动消失 */
const toast = ref<{ text: string; kind: 'error' | 'info' } | null>(null)
let toastTimer: number | undefined

/** 更新顶栏短状态；autoClearMs > 0 时到点自动清空 */
function setStatus(text: string, kind: StatusKind = 'info', autoClearMs = 0) {
  syncMsg.value = text
  statusKind.value = kind
  window.clearTimeout(statusTimer)
  if (autoClearMs > 0) {
    statusTimer = window.setTimeout(() => {
      syncMsg.value = ''
      statusKind.value = 'info'
    }, autoClearMs)
  }
}
/** 弹出瞬时提示条 */
function showToast(text: string, kind: 'error' | 'info' = 'error') {
  toast.value = { text, kind }
  window.clearTimeout(toastTimer)
  toastTimer = window.setTimeout(() => (toast.value = null), kind === 'error' ? 8000 : 3000)
}
/** 统一错误上报：顶栏只显示短状态，完整详情走 toast（日志由调用方记录） */
function reportError(short: string, detail: string) {
  setStatus(short, 'error')
  showToast(detail, 'error')
}

// 任务详情抽屉 / 分类管理
const openTaskId = ref<string | null>(null)
const showCategories = ref(false)
const openTask = computed(() => tasks.value.find((t) => t.id === openTaskId.value) ?? null)

// 视图与筛选（持久化到 settings.view_prefs）
const viewMode = ref<ViewMode>('list')
const boardGroupBy = ref<GroupBy>('status')
const filters = ref<{
  keyword: string
  categoryId: string | null
  status: string | null
  priority: string | null
  due: string | null
  scope: 'dir' | 'all'
}>({
  keyword: '',
  categoryId: null,
  status: null,
  priority: null,
  due: null,
  scope: 'dir',
})

// 批量选择
const selectMode = ref(false)
const selectedIds = ref<Set<string>>(new Set())

// 回收站
const showTrash = ref(false)
// 模板
const showTemplates = ref(false)
// 子任务总览
const showSubtasks = ref(false)
// 日历当日任务弹窗
const openDay = ref<string | null>(null)
const dayTasks = computed(() =>
  openDay.value ? visibleTasks.value.filter((t) => t.due_date === openDay.value) : [],
)
function openDayDetail(date: string) {
  openDay.value = date
}
function openTaskFromDay(task: Task) {
  openDay.value = null
  onOpenTask(task)
}
// 同步冲突
const conflicts = ref<ConflictRecord[]>([])
const showConflicts = ref(false)
// 同步日志
const syncLogs = ref<SyncLog[]>([])
const showSyncLogs = ref(false)
const syncLogBusy = ref(false)
// 通知中心
const unreadNotices = ref(0)
const showNotices = ref(false)
// 数据统计
const showStats = ref(false)
const showReport = ref(false)

const quickAdd = ref<InstanceType<typeof QuickAdd>>()

// ---------- 派生 ----------
/** 当前目录范围内（含子目录）的任务；scope=all 时忽略目录 */
const dirScopedTasks = computed(() => {
  if (filters.value.scope === 'all' || selectedDir.value === null) return tasks.value
  const ids = new Set<string>()
  const collect = (pid: string) => {
    ids.add(pid)
    for (const d of directories.value) if (d.parent_id === pid) collect(d.id)
  }
  collect(selectedDir.value)
  return tasks.value.filter((t) => t.directory_id && ids.has(t.directory_id))
})

/** 再应用筛选条件（关键字 / 分类 / 状态 / 优先级 / 到期） */
const visibleTasks = computed(() => {
  const kw = filters.value.keyword.trim().toLowerCase()
  const today = new Date()
  const iso = (d: Date) =>
    `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
  const todayStr = iso(today)
  const in7 = new Date(today)
  in7.setDate(today.getDate() + 7)
  const weekStr = iso(in7)

  return dirScopedTasks.value.filter((t) => {
    if (filters.value.categoryId && t.category_id !== filters.value.categoryId) return false
    if (filters.value.status && (t.status ?? 'todo') !== filters.value.status) return false
    if (filters.value.priority && (t.priority ?? 'medium') !== filters.value.priority) return false

    if (filters.value.due) {
      const d = t.due_date
      const done = t.status === 'done'
      switch (filters.value.due) {
        case 'none':
          if (d) return false
          break
        case 'overdue':
          if (!d || done || d >= todayStr) return false
          break
        case 'today':
          if (d !== todayStr) return false
          break
        case 'week':
          if (!d || d < todayStr || d > weekStr) return false
          break
      }
    }

    if (kw) {
      const haystack = [t.name, t.description ?? '', ...(t.tags ?? [])].join(' ').toLowerCase()
      if (!haystack.includes(kw)) return false
    }
    return true
  })
})

const hasActiveFilter = computed(
  () =>
    !!filters.value.keyword ||
    !!filters.value.categoryId ||
    !!filters.value.status ||
    !!filters.value.priority ||
    !!filters.value.due,
)

function clearFilters() {
  // 一键清除：所有筛选（含关键字）都清空
  filters.value = {
    keyword: '',
    categoryId: null,
    status: null,
    priority: null,
    due: null,
    scope: 'dir',
  }
}

const doneCount = computed(() => visibleTasks.value.filter((t) => t.status === 'done').length)

// ---------- 加载 ----------
async function reload() {
  loading.value = true
  try {
    const [t, d, c, tpl] = await Promise.all([
      api.listTasks(),
      api.listDirectories(),
      api.listCategories(),
      api.listTemplates(),
    ])
    tasks.value = t
    directories.value = d
    categories.value = c
    templates.value = tpl
    // 顺带刷新冲突列表（本地查询，开销小）
    conflicts.value = await api.listConflicts()
    unreadNotices.value = await api.unreadNotificationCount()
  } catch (e) {
    console.error('读取本地数据失败', e)
    logError('data', `读取本地数据失败：${e instanceof Error ? e.message : e}`)
    reportError('数据读取失败', String(e))
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  await reload()
  await loadAppVersion()
  // 静默检查更新：发现新版本仅在设置页提示，不打断使用
  void doCheckUpdate(true)
  try {
    settings.value = await api.getSettings()
    applyViewPrefs(settings.value.view_prefs)
    applyTheme((settings.value.theme as Theme) || cachedTheme())
  } catch (e) {
    console.error('读取设置失败', e)
    logError('settings', `读取设置失败：${e instanceof Error ? e.message : e}`)
  }
  window.addEventListener('keydown', onKey)
  unlistenSystemTheme = watchSystemTheme(() => (settings.value?.theme as Theme) ?? cachedTheme())
  // 后台提醒触发时刷新列表（例如任务转为过期状态）
  unlistenReminder = await listen('task-reminder', () => {
    reload()
  })
  // 全局快捷键：聚焦快速录入
  unlistenFocus = await listen('focus-quick-add', () => {
    quickAdd.value?.focus()
  })
  // 后台自动同步结果：显示到顶栏状态并刷新列表
  unlistenSyncResult = await listen('sync-result', async (e) => {
    const r = e.payload as { pulled: number; pushed: number; conflicts: number }
    setStatus(`自动同步：拉取 ${r.pulled} / 推送 ${r.pushed} / 冲突 ${r.conflicts}`, 'success', 4000)
    await reload()
  })
  // 悬浮窗点击任务：刷新后打开对应任务详情
  unlistenOpenTask = await listen('open-task', async (e) => {
    const id = (e.payload as { id?: string } | null)?.id
    await reload()
    if (id) openTaskId.value = id
  })
})

let unlistenReminder: (() => void) | undefined
let unlistenSystemTheme: (() => void) | undefined
let unlistenFocus: (() => void) | undefined
let unlistenOpenTask: (() => void) | undefined
let unlistenSyncResult: (() => void) | undefined

onUnmounted(() => {
  window.removeEventListener('keydown', onKey)
  unlistenReminder?.()
  unlistenSystemTheme?.()
  unlistenFocus?.()
  unlistenOpenTask?.()
  unlistenSyncResult?.()
  window.clearTimeout(statusTimer)
  window.clearTimeout(toastTimer)
})

// ---------- 视图偏好 ----------
function applyViewPrefs(prefs: unknown) {
  const p = (prefs ?? {}) as ViewPrefs
  if (p.view) viewMode.value = p.view
  if (p.boardGroupBy) boardGroupBy.value = p.boardGroupBy
  if (p.filters) {
    filters.value = {
      // 关键字不跨会话保留（避免上次搜索把新任务"藏起来"）
      keyword: '',
      categoryId: p.filters.categoryId ?? null,
      status: p.filters.status ?? null,
      priority: p.filters.priority ?? null,
      due: p.filters.due ?? null,
      scope: p.filters.scope ?? 'dir',
    }
  }
}

let prefsTimer: number | undefined
function persistViewPrefs() {
  if (!settings.value) return
  window.clearTimeout(prefsTimer)
  prefsTimer = window.setTimeout(async () => {
    if (!settings.value) return
    const prefs: ViewPrefs = {
      view: viewMode.value,
      boardGroupBy: boardGroupBy.value,
      // 关键字属于临时搜索，不入库
      filters: {
        categoryId: filters.value.categoryId,
        status: filters.value.status,
        priority: filters.value.priority,
        due: filters.value.due,
        scope: filters.value.scope,
      },
    }
    const next: AppSettings = { ...settings.value, view_prefs: prefs as unknown as Record<string, unknown> }
    settings.value = next
    try {
      await api.saveSettings(next)
    } catch (e) {
      console.error('保存视图偏好失败', e)
      logError('settings', `保存视图偏好失败：${e instanceof Error ? e.message : e}`)
    }
  }, 400)
}

watch([viewMode, boardGroupBy, filters], persistViewPrefs, { deep: true })

function onKey(e: KeyboardEvent) {
  if (recording.value) return // 录制快捷键时不触发应用内快捷键
  // Ctrl/Cmd + N：聚焦快速录入（应用内快捷键）
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'n') {
    e.preventDefault()
    quickAdd.value?.focus()
  }
}

// ---------- 任务操作 ----------
/** 统一包裹写操作，失败时把错误显示到顶栏（避免静默失败） */
async function guard(label: string, fn: () => Promise<void>) {
  try {
    await fn()
  } catch (e) {
    console.error(label, e)
    logError('task', `${label}失败：${e instanceof Error ? e.message : e}`)
    reportError(`${label}失败`, `${label}失败：${e instanceof Error ? e.message : e}`)
  }
}

async function onCreate(task: Partial<Task>) {
  if (!task.directory_id && selectedDir.value) task.directory_id = selectedDir.value
  // 新任务按设置决定是否默认开启提醒（开启时跟随全局档位）
  if (task.remind_enabled === undefined) {
    const def = settings.value?.reminder?.default_enabled ?? false
    task.remind_enabled = def
    if (def && task.remind_before === undefined) task.remind_before = null
  }
  await guard('创建任务', async () => {
    const created = await api.upsertTask(task)
    await reload()
    // 若新任务被当前筛选/目录挡住，明确告知用户（避免误以为"没创建成功"）
    if (created && !visibleTasks.value.some((t) => t.id === created.id)) {
      setStatus(`已创建「${created.name}」，但被当前筛选或目录隐藏`, 'info', 5000)
    } else {
      setStatus(created ? `已创建「${created.name}」` : '', 'success', 2500)
    }
  })
}

async function onToggle(task: Task) {
  await guard('更新任务', async () => {
    await api.upsertTask({ ...task, status: task.status === 'done' ? 'todo' : 'done' })
    await reload()
  })
}

async function onRemove(task: Task) {
  await guard('删除任务', async () => {
    await api.deleteTask(task.id)
    if (openTaskId.value === task.id) openTaskId.value = null
    await reload()
  })
}

// ---------- 详情抽屉 ----------
async function onDrawerSave(task: Task) {
  await guard('保存任务', async () => {
    await api.upsertTask(task)
    await reload()
  })
}

async function onDrawerRemove(task: Task) {
  await guard('删除任务', async () => {
    await api.deleteTask(task.id)
    openTaskId.value = null
    await reload()
  })
}

async function onDuplicate(task: Task) {
  await guard('复制任务', async () => {
    const created = await api.upsertTask(duplicateTask(task))
    await reload()
    if (created) openTaskId.value = created.id
  })
}

function onOpenTask(task: Task) {
  openTaskId.value = task.id
}

/** 从子任务 / 通知中心跳转到关联任务 */
function onOpenLinkedTask(id: string) {
  openTaskId.value = id
}

/** 看板拖拽：改分组字段 */
async function onBoardMove(payload: { task: Task; field: string; value: string | null }) {
  await guard('移动任务', async () => {
    await api.upsertTask({ ...payload.task, [payload.field]: payload.value })
    await reload()
  })
}

/** 日历拖拽：改到期日期（null = 取消排期） */
async function onCalendarMove(payload: { task: Task; date: string | null }) {
  await guard('日历改期', async () => {
    await api.upsertTask({ ...payload.task, due_date: payload.date })
    await reload()
    setStatus(payload.date ? `已将「${payload.task.name}」改期到 ${payload.date}` : `已取消「${payload.task.name}」的排期`, 'success', 3000)
  })
}

/** 列表拖拽排序：把可见任务的新顺序填回全量列表的原槽位，其余任务保持相对位置 */
async function onReorder(visibleIds: string[]) {
  const byId = new Map(tasks.value.map((t) => [t.id, t]))
  const ordered = visibleIds.map((id) => byId.get(id)).filter((t): t is Task => !!t)
  const visibleSet = new Set(visibleIds)
  const slots: number[] = []
  tasks.value.forEach((t, i) => {
    if (visibleSet.has(t.id)) slots.push(i)
  })
  const next = [...tasks.value]
  slots.forEach((slot, i) => {
    if (ordered[i]) next[slot] = ordered[i]
  })
  await guard('保存排序', async () => {
    // 只提交 sort_order 真正变化的任务，减少写入与同步量
    const writes = next
      .map((t, i) => ({ t, i }))
      .filter(({ t, i }) => (t.sort_order ?? 0) !== i)
    for (const { t, i } of writes) {
      await api.upsertTask({ ...t, sort_order: i })
    }
    await reload()
    setStatus(writes.length ? `顺序已保存（${writes.length} 条）` : '顺序未变化', 'success', 2500)
  })
}

// ---------- 模板 ----------
async function onUseTemplate(tpl: Template) {
  await guard('按模板创建任务', async () => {
    const created = await api.createTaskFromTemplate(tpl.id, selectedDir.value)
    showTemplates.value = false
    await reload()
    setStatus(`已按模板「${tpl.name}」创建任务`, 'success', 3000)
    if (created && !visibleTasks.value.some((t) => t.id === created.id)) {
      setStatus(`已创建「${created.name}」，但被当前筛选或目录隐藏`, 'info', 5000)
    }
  })
}

// ---------- 批量选择 ----------
function toggleSelectMode() {
  selectMode.value = !selectMode.value
  if (!selectMode.value) selectedIds.value = new Set()
}

function toggleSelect(t: Task) {
  const s = new Set(selectedIds.value)
  if (s.has(t.id)) s.delete(t.id)
  else s.add(t.id)
  selectedIds.value = s
}

function selectAllVisible() {
  selectedIds.value = new Set(visibleTasks.value.map((t) => t.id))
}

function clearSelection() {
  selectedIds.value = new Set()
}

const selectedTasks = computed(() => tasks.value.filter((t) => selectedIds.value.has(t.id)))

const batchDue = ref('')
const batchDir = ref<string>('')
const batchCat = ref<string>('')

async function batchApply(fn: (t: Task) => Partial<Task>, label: string) {
  const targets = selectedTasks.value
  if (!targets.length) return
  await guard(label, async () => {
    for (const t of targets) {
      await api.upsertTask({ ...t, ...fn(t) })
    }
    clearSelection()
    selectMode.value = false
    await reload()
  })
}

function batchComplete() {
  batchApply(() => ({ status: 'done' }), '批量完成')
}

function batchReopen() {
  batchApply(() => ({ status: 'todo' }), '批量取消完成')
}

async function batchDelete() {
  const targets = selectedTasks.value
  if (!targets.length) return
  if (!(await confirmAction(`删除选中的 ${targets.length} 个任务？（可在回收站恢复）`))) return
  await guard('批量删除', async () => {
    for (const t of targets) await api.deleteTask(t.id)
    clearSelection()
    selectMode.value = false
    await reload()
  })
}

function batchMoveDir() {
  if (!batchDir.value) return
  const dirId = batchDir.value === '__none__' ? null : batchDir.value
  batchApply(() => ({ directory_id: dirId }), '批量移动目录').then(() => (batchDir.value = ''))
}

function batchMoveCat() {
  if (!batchCat.value) return
  const catId = batchCat.value === '__none__' ? null : batchCat.value
  batchApply(() => ({ category_id: catId }), '批量改分类').then(() => (batchCat.value = ''))
}

function batchSetDue() {
  if (!batchDue.value) return
  batchApply(() => ({ due_date: batchDue.value }), '批量改到期').then(() => (batchDue.value = ''))
}

// ---------- 目录操作 ----------
async function onCreateDir(payload: { parentId: string | null; name: string }) {
  await guard('创建目录', async () => {
    await api.upsertDirectory({ name: payload.name, parent_id: payload.parentId })
    await reload()
  })
}

async function onRenameDir(dir: Directory) {
  const name = await promptText('重命名目录', dir.name)
  if (!name || name === dir.name) return
  await guard('重命名目录', async () => {
    await api.upsertDirectory({ ...dir, name })
    await reload()
  })
}

async function onRemoveDir(dir: Directory) {
  if (!(await confirmAction(`删除目录「${dir.name}」？（任务不会被删除）`))) return
  await guard('删除目录', async () => {
    await api.upsertDirectory({ ...dir, deleted: true })
    if (selectedDir.value === dir.id) selectedDir.value = null
    await reload()
  })
}

// ---------- 同步 ----------
async function doSync() {
  setStatus('同步中…', 'info')
  logInfo('sync', '用户触发手动同步')
  try {
    const r = await api.syncNow()
    setStatus(`已同步：拉取 ${r.pulled} / 推送 ${r.pushed} / 冲突 ${r.conflicts}`, 'success', 4000)
    logInfo('sync', `同步结果：拉取 ${r.pulled} / 推送 ${r.pushed} / 冲突 ${r.conflicts}`)
    await reload()
    if (showSyncLogs.value) await loadSyncLogs()
  } catch (e) {
    logError('sync', `同步失败：${e}`)
    reportError('同步失败', `同步失败：${e}`)
  }
}

async function loadSyncLogs() {
  if (syncLogBusy.value) return
  syncLogBusy.value = true
  try {
    syncLogs.value = await api.listSyncLogs(200)
  } catch (e) {
    logError('sync', `读取同步日志失败：${e instanceof Error ? e.message : e}`)
  } finally {
    syncLogBusy.value = false
  }
}

async function doClearSyncLogs() {
  if (!(await confirmAction('清空所有同步日志记录？此操作不可撤销。'))) return
  try {
    await api.clearSyncLogs()
    await loadSyncLogs()
    setStatus('同步日志已清空', 'success', 2500)
  } catch (e) {
    reportError('清空失败', `清空同步日志失败：${e}`)
  }
}

function openSyncLogs() {
  showSyncLogs.value = true
  void loadSyncLogs()
}

function syncStatusLabel(status: string): string {
  return status === 'success' ? '成功' : status === 'error' ? '失败' : status === 'skipped' ? '已跳过' : status
}

function fmtLogTime(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

// ---------- 设置弹窗 ----------
const showSettings = ref(false)
const draft = ref<AppSettings | null>(null)
const testResult = ref('')
const resyncMsg = ref('')
const httpTokenDraft = ref('')
const logFilePath = ref<string | null>(null)

// 设置分类导航：点击定位到对应分组，滚动时高亮当前分组
const settingsPane = ref<HTMLElement | null>(null)
const activeCat = ref('sync')
const settingCats = [
  { id: 'sync', label: '同步与云端', icon: '☁️' },
  { id: 'shortcut', label: '全局快捷键', icon: '⌨️' },
  { id: 'appearance', label: '外观', icon: '🎨' },
  { id: 'reminder', label: '提醒规则', icon: '⏰' },
  { id: 'float', label: '悬浮提醒窗', icon: '🪟' },
  { id: 'about', label: '备份与更新', icon: '💾' },
]

/** 点击分类：把右侧内容滚动到对应分组顶部 */
function scrollToCat(id: string) {
  const pane = settingsPane.value
  const el = document.getElementById('cat-' + id)
  if (pane && el) {
    const top = el.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop
    pane.scrollTo({ top, behavior: 'smooth' })
  }
  activeCat.value = id
}

/** 滚动内容区时，依据分组相对位置更新高亮分类 */
function onSettingsScroll() {
  const pane = settingsPane.value
  if (!pane) return
  const paneTop = pane.getBoundingClientRect().top
  let current = settingCats[0].id
  for (const c of settingCats) {
    const el = document.getElementById('cat-' + c.id)
    if (!el) continue
    if (el.getBoundingClientRect().top - paneTop <= 24) current = c.id
  }
  activeCat.value = current
}

async function openSettings() {
  // 从后端刷新一次设置，避免悬浮窗关闭后本地内存里的 float.enabled 过期
  try {
    settings.value = await api.getSettings()
  } catch {
    /* 读不到就用内存里的 */
  }
  draft.value = settings.value
    ? JSON.parse(JSON.stringify(settings.value))
      : {
        webdav: { url: '', username: '', password: '', dir: 'task-app' },
        sync: { mode: 'auto', poll_interval_sec: 20, conflict: 'lastWrite', backend: 'webdav' },
        http: { base_url: '', insecure: false },
        reminder: {
          offsets: [10],
          default_enabled: false,
          dnd_enabled: false,
          dnd_start: '22:00',
          dnd_end: '08:00',
        },
        float: {
          enabled: false,
          always_on_top: true,
          opacity: 0.92,
          show_expired: false,
          max_items: 8,
          shortcut: '',
        },
        shortcut: 'CmdOrCtrl+Shift+N',
        theme: 'system',
        view_prefs: {},
      }
  activeCat.value = 'sync'
  testResult.value = ''
  httpTokenDraft.value = ''
  shortcutDraft.value = draft.value?.shortcut ?? ''
  shortcutMsg.value = ''
  floatShortcutDraft.value = draft.value?.float?.shortcut ?? ''
  floatShortcutMsg.value = ''
  api.getLogPath().then((p) => (logFilePath.value = p)).catch(() => {})
  showSettings.value = true
}

async function persistHttpToken() {
  const t = httpTokenDraft.value.trim()
  if (t) await api.saveHttpToken(t)
}

async function testConnection() {
  if (!draft.value) return
  testResult.value = '测试中…'
  try {
    if (draft.value.sync?.backend === 'http') {
      await persistHttpToken()
      if (httpTokenDraft.value.trim().length === 0) {
        const saved = await api.getHttpTokenExists()
        if (!saved) throw new Error('API Token 未保存：请在「服务地址」下方的「API Token」输入框填入 sync-server 启动时的 --token 值（不是 WebDAV 密码），填完点击别处或点保存设置')
      }
      testResult.value = await api.testHttpConnection(draft.value.http ?? { base_url: '' })
    } else {
      testResult.value = await api.testWebdav(draft.value.webdav)
    }
  } catch (e) {
    testResult.value = `失败：${e}`
    logError('http', `连接测试失败（${draft.value?.sync?.backend ?? 'webdav'}）：${e instanceof Error ? e.message : e}`)
  }
}

/** 首次接入 HTTP 权威源：从服务端拉取全量快照覆盖本地缓存 */
async function bootstrapHttp() {
  if (!draft.value) return
  resyncMsg.value = '拉取全量中…'
  try {
    if (httpTokenDraft.value.trim()) await api.saveHttpToken(httpTokenDraft.value.trim())
    const n = await api.httpBootstrap()
    resyncMsg.value = `完成：已拉取 ${n} 条实体`
    await reload()
  } catch (e) {
    resyncMsg.value = `失败：${e}`
    logError('http', `HTTP 全量拉取失败：${e instanceof Error ? e.message : e}`)
  }
}

/** 从 WebDAV legacy 迁移：把本地缓存全量导入服务端 */
async function importHttp() {
  if (!draft.value) return
  resyncMsg.value = '上传本地数据中…'
  try {
    await persistHttpToken()
    const n = await api.httpImportLocal()
    resyncMsg.value = `完成：已导入 ${n} 条实体到服务端`
    await reload()
  } catch (e) {
    resyncMsg.value = `失败：${e}`
    logError('http', `HTTP 本地导入失败：${e instanceof Error ? e.message : e}`)
  }
}

/** 保存当前草稿并全量重新上传（重置推送游标） */
async function doResync() {
  if (!draft.value) return
  resyncMsg.value = '全量同步中…'
  try {
    if (httpTokenDraft.value.trim()) await api.saveHttpToken(httpTokenDraft.value.trim())
    await api.saveSettings(draft.value)
    settings.value = draft.value
    const r = await api.resyncAll()
    resyncMsg.value = `完成：推送 ${r.pushed} / 拉取 ${r.pulled} / 冲突 ${r.conflicts}`
    logInfo('http', `全量同步完成：推送 ${r.pushed} / 拉取 ${r.pulled} / 冲突 ${r.conflicts}`)
    await reload()
  } catch (e) {
    resyncMsg.value = `失败：${e}`
    logError('http', `全量同步失败：${e instanceof Error ? e.message : e}`)
  }
}

async function saveSettings() {
  if (!draft.value) return
  if (httpTokenDraft.value.trim()) await api.saveHttpToken(httpTokenDraft.value.trim())
  await api.saveSettings(draft.value)
  settings.value = draft.value
  applyTheme((draft.value.theme as Theme) || 'system')
  showSettings.value = false
  setStatus('设置已保存', 'success', 2500)
}

// ---------- 全局快捷键 ----------
const shortcutDraft = ref('')
const shortcutMsg = ref('')
const floatShortcutDraft = ref('')
const floatShortcutMsg = ref('')
/** 当前正在录制的快捷键：quick-add | float | null */
const recording = ref<'quick-add' | 'float' | null>(null)

/** 把键盘事件转换为 Tauri 加速器字符串 */
function accelFromEvent(e: KeyboardEvent): string | null {
  const k = e.key
  if (['Control', 'Shift', 'Alt', 'Meta'].includes(k)) return null // 只按了修饰键
  const parts: string[] = []
  if (e.ctrlKey || e.metaKey) parts.push('CmdOrCtrl')
  if (e.altKey) parts.push('Alt')
  if (e.shiftKey) parts.push('Shift')
  if (!parts.length) return null // 至少要有修饰键，避免占用普通按键
  let key = ''
  const code = e.code || ''
  if (/^Key[A-Z]$/.test(code)) key = code.slice(3)
  else if (/^Digit[0-9]$/.test(code)) key = code.slice(5)
  else if (/^F\d{1,2}$/.test(code)) key = code
  else {
    const map: Record<string, string> = {
      ' ': 'Space', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right',
      Enter: 'Enter', Escape: 'Escape', Tab: 'Tab', Backspace: 'Backspace', Delete: 'Delete',
      Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown',
    }
    key = map[k] ?? (k.length === 1 ? k.toUpperCase() : '')
  }
  if (!key) return null
  parts.push(key)
  return parts.join('+')
}

function startRecord(target: 'quick-add' | 'float') {
  recording.value = target
  if (target === 'quick-add') shortcutMsg.value = '请按下组合键（Esc 取消）'
  else floatShortcutMsg.value = '请按下组合键（Esc 取消）'
  // 临时挂起当前快捷键，避免按下"当前组合键"时被系统拦截
  api.suspendShortcut().catch(() => {})
  window.addEventListener('keydown', onRecordKey, true)
}

function stopRecord() {
  const wasRecording = recording.value
  recording.value = null
  window.removeEventListener('keydown', onRecordKey, true)
  // 恢复原快捷键（若已 apply 新值，会以新值为准另外注册）
  if (wasRecording) api.resumeShortcut().catch(() => {})
}

function onRecordKey(e: KeyboardEvent) {
  if (!recording.value) return
  e.preventDefault()
  e.stopPropagation()
  const target = recording.value
  if (e.key === 'Escape') {
    stopRecord()
    if (target === 'quick-add') shortcutMsg.value = '已取消录制'
    else floatShortcutMsg.value = '已取消录制'
    return
  }
  const accel = accelFromEvent(e)
  if (!accel) return // 还在按修饰键，继续等
  if (target === 'quick-add') {
    shortcutDraft.value = accel
    shortcutMsg.value = `已录制：${accel}，点"应用"生效`
  } else {
    floatShortcutDraft.value = accel
    floatShortcutMsg.value = `已录制：${accel}，点"应用"生效`
  }
  stopRecord()
}

function clearShortcut() {
  shortcutDraft.value = ''
  shortcutMsg.value = '已清空，点"应用"以关闭快捷键'
}

async function applyShortcut() {
  shortcutMsg.value = '应用中…'
  try {
    const v = await api.setGlobalShortcut(shortcutDraft.value)
    if (settings.value) settings.value.shortcut = v
    if (draft.value) draft.value.shortcut = v
    shortcutDraft.value = v
    shortcutMsg.value = v ? `已生效：${v}` : '已关闭快捷键'
  } catch (e) {
    shortcutMsg.value = `失败：${e instanceof Error ? e.message : e}`
    logError('shortcut', `快捷键设置失败：${e instanceof Error ? e.message : e}`)
  }
}

function clearFloatShortcut() {
  floatShortcutDraft.value = ''
  floatShortcutMsg.value = '已清空，点"应用"以关闭快捷键'
}

async function applyFloatShortcut() {
  floatShortcutMsg.value = '应用中…'
  try {
    const v = await api.setFloatShortcut(floatShortcutDraft.value)
    if (settings.value?.float) settings.value.float.shortcut = v
    if (draft.value?.float) draft.value.float.shortcut = v
    floatShortcutDraft.value = v
    floatShortcutMsg.value = v ? `已生效：${v}` : '已关闭快捷键'
  } catch (e) {
    floatShortcutMsg.value = `失败：${e instanceof Error ? e.message : e}`
    logError('shortcut', `悬浮窗快捷键设置失败：${e instanceof Error ? e.message : e}`)
  }
}

// ---------- 服务端备份管理 ----------
const backups = ref<BackupInfo[]>([])
const backupBusy = ref(false)
const backupMsg = ref('')

async function loadBackups() {
  if (backupBusy.value) return
  backupBusy.value = true
  backupMsg.value = ''
  try {
    backups.value = await api.httpListBackups()
  } catch (e) {
    backupMsg.value = `加载失败：${e instanceof Error ? e.message : e}`
    logError('backup', `加载备份列表失败：${e instanceof Error ? e.message : e}`)
  } finally {
    backupBusy.value = false
  }
}

async function doCreateBackup() {
  if (backupBusy.value) return
  backupBusy.value = true
  try {
    const info = await api.httpCreateBackup()
    backupMsg.value = `已备份：${info.name}`
    await loadBackups()
  } catch (e) {
    backupMsg.value = `备份失败：${e instanceof Error ? e.message : e}`
    logError('backup', `创建备份失败：${e instanceof Error ? e.message : e}`)
  } finally {
    backupBusy.value = false
  }
}

async function doDeleteBackup(name: string) {
  if (!await confirmAction(`确定删除备份 ${name}？此操作不可恢复。`)) return
  if (backupBusy.value) return
  backupBusy.value = true
  try {
    await api.httpDeleteBackup(name)
    backupMsg.value = `已删除：${name}`
    await loadBackups()
  } catch (e) {
    backupMsg.value = `删除失败：${e instanceof Error ? e.message : e}`
    logError('backup', `删除备份 ${name} 失败：${e instanceof Error ? e.message : e}`)
  } finally {
    backupBusy.value = false
  }
}

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`
  return `${(n / 1024 / 1024).toFixed(1)} MB`
}

// ---------- 自动更新 ----------
const appVersion = ref('')
// 注意：Update 实例继承 Resource，rid 用 WeakMap 存放。
// 绝不能放进 ref/reactive（Proxy 会导致读 rid 失败："Cannot read private member"），
// 用普通变量持有实例，只把可序列化的展示数据放进 ref 驱动 UI。
let pendingUpdate: Update | null = null
const updateInfo = ref<{ version: string; date?: string; body?: string } | null>(null)
/** 当前更新包下载直链，用于自动更新失败时手动打开浏览器下载 */
const updateDownloadUrl = ref('')
const updateBusy = ref(false)
const updateMsg = ref('')
const downloadTotal = ref(0)
/** 已累计下载字节数（chunkLength 是每块的增量，必须累加） */
let downloadReceived = 0

async function loadAppVersion() {
  try {
    appVersion.value = await getVersion()
  } catch (e) {
    console.error(e)
  }
}

/**
 * 调用 updater 检查更新。
 * 注意：某些网络环境（代理/CDN）会缓存 GitHub 的带签名下载链接，过期后返回 XML 错误页，
 * 导致 reqwest 解析 JSON 失败（"error decoding response body"）。
 * 加 no-cache 头绕开缓存，并对瞬时失败做一次重试。
 */
function checkWithRetry() {
  const options = {
    headers: {
      'Cache-Control': 'no-cache',
      Pragma: 'no-cache',
      // updater 的 reqwest 未启用 gzip 解压，代理若强行 gzip 会导致 "error decoding response body"
      'Accept-Encoding': 'identity',
    },
  }
  return checkUpdater(options).catch(() => checkUpdater(options))
}

async function doCheckUpdate(silent = false) {
  if (updateBusy.value) return
  updateBusy.value = true
  if (!silent) updateMsg.value = '正在检查更新…'
  try {
    const update = await checkWithRetry()
    pendingUpdate = update
    if (update) {
      updateInfo.value = { version: update.version, date: update.date, body: update.body }
      const rawPlatforms = (update.rawJson as Record<string, unknown>)?.platforms as
        | Record<string, { url?: string }>
        | undefined
      const platformKey = Object.keys(rawPlatforms ?? {}).find((k) => k.startsWith('windows-x86_64'))
      updateDownloadUrl.value = (platformKey && rawPlatforms?.[platformKey]?.url) || ''
      updateMsg.value = `发现新版本 v${update.version}`
    } else {
      updateInfo.value = null
      updateDownloadUrl.value = ''
      if (!silent) updateMsg.value = `已是最新版本（v${appVersion.value}）`
    }
  } catch (e) {
    updateMsg.value = `检查更新失败：${e instanceof Error ? e.message : e}`
    logError('updater', `检查更新失败：${e instanceof Error ? e.message : e}`)
  } finally {
    updateBusy.value = false
  }
}

async function doInstallUpdate() {
  const update = pendingUpdate
  if (!update || updateBusy.value) return
  updateBusy.value = true
  updateMsg.value = '正在下载更新…'
  // 代理/CDN 可能缓存带签名的下载链接，过期后返回非安装包内容导致解码/校验失败。
  // 加 no-cache 头并对瞬时失败重试一次。
  const downloadOptions = {
    headers: { 'Cache-Control': 'no-cache', Pragma: 'no-cache', 'Accept-Encoding': 'identity' },
  }
  const runDownload = () =>
    update.downloadAndInstall((event) => {
      if (event.event === 'Started') {
        // 每次下载（含重试）开始时重置累计值
        downloadTotal.value = event.data.contentLength ?? 0
        downloadReceived = 0
        updateMsg.value = '正在下载更新… 0%'
      } else if (event.event === 'Progress') {
        // chunkLength 为本块新增字节，需累加才是已下载总量
        downloadReceived += event.data.chunkLength
        if (downloadTotal.value > 0) {
          const pct = Math.min(100, Math.round((downloadReceived / downloadTotal.value) * 100))
          updateMsg.value = `正在下载更新… ${pct}%`
        } else {
          // 服务端未返回 Content-Length（分块传输/代理）时，退化为显示已下载体积
          updateMsg.value = `正在下载更新… ${(downloadReceived / 1048576).toFixed(1)} MB`
        }
      } else if (event.event === 'Finished') {
        updateMsg.value = '下载完成，正在安装…'
      }
    }, downloadOptions)
  try {
    try {
      await runDownload()
    } catch (firstErr) {
      logWarn('updater', `下载更新首次失败，重试：${firstErr instanceof Error ? firstErr.message : firstErr}`)
      updateMsg.value = '下载遇到问题，正在重试…'
      await runDownload()
    }
    updateMsg.value = '更新已安装，正在重启…'
    logInfo('updater', `更新包下载完成，准备安装 v${update.version}`)
    await relaunch()
  } catch (e) {
    updateMsg.value = `更新失败：${e instanceof Error ? e.message : e}`
    logError('updater', `下载/安装更新失败：${e instanceof Error ? e.message : e}`)
    updateBusy.value = false
  }
}

/** 自动更新失败时用浏览器打开安装包直链（用户当前网络环境可能拦截 updater 请求） */
async function openManualDownload() {
  if (!updateDownloadUrl.value) return
  try {
    await openUrl(updateDownloadUrl.value)
  } catch (e) {
    updateMsg.value = `打开下载页失败：${e instanceof Error ? e.message : e}`
    logError('updater', `打开手动下载链接失败：${e instanceof Error ? e.message : e}`)
  }
}

/** 关闭设置弹窗：撤销未保存的主题预览 */
function closeSettings() {
  stopRecord()
  if (settings.value) applyTheme((settings.value.theme as Theme) || 'system')
  showSettings.value = false
}

/** 主题即时预览（保存时入库） */
function onThemeChange(v: string) {
  if (!draft.value) return
  draft.value.theme = v
  applyTheme(v as Theme)
}

/** 提前提醒档位（分钟）多选 */
const OFFSET_PRESETS = [5, 10, 30, 60, 1440]
const offsetLabel = (m: number) => (m >= 1440 ? `${m / 1440} 天` : m >= 60 ? `${m / 60} 小时` : `${m} 分钟`)

function hasOffset(m: number): boolean {
  return !!draft.value?.reminder.offsets.includes(m)
}

function toggleOffset(m: number) {
  if (!draft.value) return
  const set = new Set(draft.value.reminder.offsets)
  if (set.has(m)) set.delete(m)
  else set.add(m)
  draft.value.reminder.offsets = [...set].sort((a, b) => a - b)
}
</script>

<template>
  <div class="app">
    <!-- 顶部栏 -->
    <header class="topbar">
      <div class="brand">☁️ 任务通</div>
      <div class="stats">
        共 {{ tasks.length }} 条 · 已完成 {{ doneCount }}
      </div>
      <div class="spacer"></div>
      <span class="sync-msg" :class="statusKind" :title="syncMsg">{{ syncMsg }}</span>
      <button v-if="conflicts.length" class="conflict-btn" :class="{ on: showConflicts }" @click="showConflicts = true">
        冲突 {{ conflicts.length }}
      </button>
      <button class="notice-btn" :class="{ on: showNotices }" @click="showNotices = true">
        通知<span v-if="unreadNotices" class="badge">{{ unreadNotices > 99 ? '99+' : unreadNotices }}</span>
      </button>
      <button @click="showStats = true">统计</button>
      <button @click="showReport = true">周报/月报</button>
      <button @click="showCategories = true">分类</button>
      <button @click="showTemplates = true">模板</button>
      <button @click="showSubtasks = true">子任务</button>
      <button @click="showTrash = true">回收站</button>
      <button @click="doSync">同步</button>
      <button @click="openSettings">设置</button>
    </header>

    <div class="body">
      <DirectoryTree
        :directories="directories"
        :selected-id="selectedDir"
        @select="selectedDir = $event"
        @create="onCreateDir"
        @rename="onRenameDir"
        @remove="onRemoveDir"
      />

      <main class="content">
        <QuickAdd
          ref="quickAdd"
          :directories="directories"
          :categories="categories"
          :templates="templates"
          :default-directory-id="selectedDir"
          @create="onCreate"
          @use-template="onUseTemplate"
        />

        <!-- 视图切换 + 筛选栏 -->
        <div class="toolbar">
          <span class="scope">{{ selectedDir ? directories.find((d) => d.id === selectedDir)?.name : '全部任务' }}</span>

          <div class="segmented">
            <button :class="{ on: viewMode === 'list' }" @click="viewMode = 'list'">列表</button>
            <button :class="{ on: viewMode === 'calendar' }" @click="viewMode = 'calendar'">日历</button>
            <button :class="{ on: viewMode === 'board' }" @click="viewMode = 'board'">看板</button>
          </div>

          <select v-if="viewMode === 'board'" v-model="boardGroupBy" class="group-select" title="看板分组维度">
            <option value="status">按状态</option>
            <option value="category">按分类</option>
            <option value="priority">按优先级</option>
            <option value="directory">按目录</option>
          </select>

          <input v-model="filters.keyword" class="kw" placeholder="搜索名称/描述/标签…" />
          <select v-model="filters.categoryId">
            <option :value="null">全部分类</option>
            <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.icon ? c.icon + ' ' : '' }}{{ c.name }}</option>
          </select>
          <select v-model="filters.status">
            <option :value="null">全部状态</option>
            <option value="todo">待办</option>
            <option value="doing">进行中</option>
            <option value="done">已完成</option>
          </select>
          <select v-model="filters.priority">
            <option :value="null">全部优先级</option>
            <option value="high">高</option>
            <option value="medium">中</option>
            <option value="low">低</option>
          </select>
          <select v-model="filters.due">
            <option :value="null">全部到期</option>
            <option value="overdue">已逾期</option>
            <option value="today">今天</option>
            <option value="week">未来 7 天</option>
            <option value="none">无期限</option>
          </select>
          <select v-model="filters.scope" title="搜索范围">
            <option value="dir">当前目录</option>
            <option value="all">全部目录</option>
          </select>
          <button v-if="hasActiveFilter" class="clear" @click="clearFilters">清除</button>
          <span class="spacer"></span>
          <button :class="{ on: selectMode }" class="batch-toggle" @click="toggleSelectMode">
            {{ selectMode ? '退出批量' : '批量' }}
          </button>
        </div>

        <!-- 批量操作栏 -->
        <div v-if="selectMode" class="batchbar">
          <span class="sel-count">已选 {{ selectedIds.size }} 条</span>
          <button class="link" @click="selectAllVisible">全选</button>
          <button class="link" @click="clearSelection">取消选择</button>
          <span class="divider"></span>
          <button :disabled="!selectedIds.size" @click="batchComplete">标记完成</button>
          <button :disabled="!selectedIds.size" @click="batchReopen">取消完成</button>
          <select v-model="batchDir" :disabled="!selectedIds.size" title="移动到目录">
            <option value="">移动到目录…</option>
            <option value="__none__">（无目录）</option>
            <option v-for="d in directories" :key="d.id" :value="d.id">{{ d.name }}</option>
          </select>
          <button :disabled="!batchDir" @click="batchMoveDir">应用</button>
          <select v-model="batchCat" :disabled="!selectedIds.size" title="改分类">
            <option value="">改分类…</option>
            <option value="__none__">（无分类）</option>
            <option v-for="c in categories" :key="c.id" :value="c.id">{{ c.name }}</option>
          </select>
          <button :disabled="!batchCat" @click="batchMoveCat">应用</button>
          <input v-model="batchDue" type="date" :disabled="!selectedIds.size" title="改到期日" />
          <button :disabled="!batchDue" @click="batchSetDue">应用</button>
          <button class="danger" :disabled="!selectedIds.size" @click="batchDelete">删除</button>
        </div>

        <div v-if="loading" class="loading">加载中…</div>

        <!-- 筛选把内容全挡住了：显式提示，避免误以为任务丢失 -->
        <div v-else-if="hasActiveFilter && tasks.length > 0 && visibleTasks.length === 0" class="filter-empty">
          <span>当前筛选条件下没有任务（共 {{ tasks.length }} 条被隐藏）</span>
          <button class="link" @click="clearFilters">清除筛选</button>
        </div>

        <TaskList
          v-else-if="viewMode === 'list'"
          :tasks="visibleTasks"
          :categories="categories"
          :select-mode="selectMode"
          :selected-ids="selectedIds"
          :global-offsets="settings?.reminder?.offsets ?? [10]"
          @toggle="onToggle"
          @remove="onRemove"
          @duplicate="onDuplicate"
          @open="onOpenTask"
          @toggle-select="toggleSelect"
          @reorder="onReorder"
        />
        <CalendarView
          v-else-if="viewMode === 'calendar'"
          :tasks="visibleTasks"
          :categories="categories"
          @open="onOpenTask"
          @open-day="openDayDetail"
          @move-date="onCalendarMove"
        />
        <BoardView
          v-else
          :tasks="visibleTasks"
          :categories="categories"
          :directories="directories"
          :group-by="boardGroupBy"
          @open="onOpenTask"
          @move="onBoardMove"
        />
      </main>
    </div>

    <!-- 任务详情抽屉 -->
    <TaskDrawer
      v-if="openTask"
      :task="openTask"
      :directories="directories"
      :categories="categories"
      :all-tasks="tasks"
      @open-task="onOpenLinkedTask"
      @save="onDrawerSave"
      @remove="onDrawerRemove"
      @duplicate="onDuplicate"
      @template-saved="reload"
      @close="openTaskId = null"
    />

    <!-- 分类管理 -->
    <CategoryManager
      v-if="showCategories"
      :categories="categories"
      @changed="reload"
      @close="showCategories = false"
    />

    <!-- 回收站 -->
    <TrashDialog
      v-if="showTrash"
      :categories="categories"
      @changed="reload"
      @close="showTrash = false"
    />

    <!-- 子任务总览 -->
    <SubtaskListDialog
      v-if="showSubtasks"
      :tasks="tasks"
      @open="(id) => { openTaskId = id; showSubtasks = false }"
      @close="showSubtasks = false"
    />

    <!-- 日历当日任务 -->
    <DayTasksDialog
      v-if="openDay"
      :date="openDay"
      :tasks="dayTasks"
      :categories="categories"
      @open="openTaskFromDay"
      @close="openDay = null"
    />

    <!-- 模板 -->
    <TemplateManager
      v-if="showTemplates"
      :categories="categories"
      @use="onUseTemplate"
      @changed="reload"
      @close="showTemplates = false"
    />

    <!-- 同步冲突 -->
    <ConflictDialog
      v-if="showConflicts"
      :categories="categories"
      :directories="directories"
      @changed="reload"
      @close="showConflicts = false"
    />

    <!-- 通知中心 -->
    <NotificationCenter
      v-if="showNotices"
      :tasks="tasks"
      @open-task="onOpenLinkedTask"
      @changed="reload"
      @close="showNotices = false"
    />

    <!-- 数据统计 -->
    <StatsDialog v-if="showStats" :tasks="tasks" :categories="categories" @close="showStats = false" />

    <!-- 周报/月报日志 -->
    <ReportDialog
      v-if="showReport"
      :categories="categories"
      @open-task="(id) => { showReport = false; onOpenLinkedTask(id) }"
      @close="showReport = false"
    />

    <!-- 瞬时提示（完整错误详情等，几秒自动消失） -->
    <div v-if="toast" class="app-toast" :class="toast.kind">{{ toast.text }}</div>

    <!-- 设置弹窗 -->
    <div v-if="showSettings" class="modal-mask" @click.self="closeSettings">
      <div v-if="draft" class="modal settings-modal">
        <div class="settings-header">
          <h3>设置</h3>
          <button class="settings-close" title="关闭" @click="closeSettings">✕</button>
        </div>

        <div class="settings-body">
          <nav class="settings-nav">
            <button
              v-for="c in settingCats"
              :key="c.id"
              :class="{ active: activeCat === c.id }"
              @click="scrollToCat(c.id)"
            >
              <span class="nav-ico">{{ c.icon }}</span>{{ c.label }}
            </button>
          </nav>

          <div ref="settingsPane" class="settings-pane" @scroll.passive="onSettingsScroll">
        <div id="cat-sync" class="set-group">
        <section>
          <h4>同步后端</h4>
          <label>后端
            <select v-model="draft.sync.backend">
              <option value="http">任务通云（单权威源，推荐）</option>
              <option value="webdav">WebDAV（legacy）</option>
            </select>
          </label>
          <div class="field-hint">单权威源：所有端共享同一服务端数据库，本地仅作缓存。</div>
          <template v-if="draft.sync.backend === 'http'">
            <label>服务地址
              <input v-model="draft.http.base_url" placeholder="https://your.domain:8787/" />
            </label>
            <label>API Token
              <input v-model="httpTokenDraft" type="password" placeholder="填 sync-server 的 --token 值（不是 WebDAV 密码）" @blur="persistHttpToken" />
            </label>
            <label class="check">
              <input v-model="draft.http.insecure" type="checkbox" />
              <span>跳过 TLS 证书校验（自签证书未内置 CA 时勾选）</span>
            </label>
            <div class="field-hint secure-hint">🔐 Token 加密保存在系统凭据管理器，不写入数据库。<br/>它来自启动 sync-server 时的 --token 参数，不是 WebDAV 密码。<br/>填写后点击输入框外或"保存设置"才会保存。</div>
            <div class="row">
              <button @click="testConnection">测试连接</button>
              <button @click="bootstrapHttp">拉取全量快照</button>
              <button @click="importHttp">上传本地数据</button>
              <span class="test-result">{{ testResult }}</span>
            </div>
          </template>
        </section>

        <section v-if="draft.sync?.backend !== 'http'">
          <h4>WebDAV 云端（legacy）</h4>
          <label>服务地址
            <input v-model="draft.webdav.url" placeholder="https://dav.example.com/remote.php/dav/files/user/" />
          </label>
          <label>用户名
            <input v-model="draft.webdav.username" />
          </label>
          <label>密码 / 应用密码
            <input v-model="draft.webdav.password" type="password" />
          </label>
          <div class="field-hint secure-hint">
            🔐 密码加密保存在系统凭据管理器（Windows 凭据管理器 / macOS 钥匙串），不写入本地数据库或云端快照。留空保存即清除已存密码。
          </div>
          <label>数据目录
            <input v-model="draft.webdav.dir" placeholder="task-app" />
          </label>
          <label class="check">
            <input v-model="draft.webdav.insecure" type="checkbox" />
            <span>跳过证书校验（局域网自签名 https 时勾选）</span>
          </label>
          <div class="row">
            <button @click="testConnection">测试连接</button>
            <span class="test-result">{{ testResult }}</span>
          </div>
        </section>

        <section>
          <h4>同步</h4>
          <label>模式
            <select v-model="draft.sync.mode">
              <option value="auto">自动（后台轮询）</option>
              <option value="manual">仅手动</option>
            </select>
          </label>
          <label>轮询间隔（秒）
            <input v-model.number="draft.sync.poll_interval_sec" type="number" min="10" />
          </label>
          <label>冲突处理
            <select v-model="draft.sync.conflict">
              <option value="lastWrite">最后写入优先（LWW）</option>
              <option value="ask">提示我手动处理</option>
            </select>
          </label>
          <div class="row">
            <button @click="doResync">重新全量上传</button>
            <span class="test-result">{{ resyncMsg }}</span>
          </div>
          <div class="field-hint">自动同步按上方间隔周期性执行完整同步（先推后拉）；若存在未处理冲突，将跳过后续自动同步，直至冲突处理完毕。</div>
          <div class="row">
            <button @click="openSyncLogs">查看同步日志</button>
          </div>
        </section>
        </div>

        <div id="cat-shortcut" class="set-group">
        <section>
          <h4>全局快捷键</h4>
          <div class="row">
            <input
              v-model="shortcutDraft"
              class="shortcut-input"
              :class="{ recording: recording === 'quick-add' }"
              :readonly="recording === 'quick-add'"
              :placeholder="recording === 'quick-add' ? '请按下组合键…' : '如 CmdOrCtrl+Shift+N'"
            />
            <button :class="{ on: recording === 'quick-add' }" @click="recording === 'quick-add' ? stopRecord() : startRecord('quick-add')">
              {{ recording === 'quick-add' ? '录制中…' : '录制' }}
            </button>
            <button @click="clearShortcut">清除</button>
            <button class="primary" @click="applyShortcut">应用</button>
          </div>
          <div class="test-result">{{ shortcutMsg }}</div>
          <div class="field-hint">点「录制」后按下组合键（需含 Ctrl/Alt/Shift 之一），自动生成；留空关闭。可从任意位置唤出窗口并聚焦输入框。</div>
        </section>
        </div>

        <div id="cat-appearance" class="set-group">
        <section>
          <h4>外观</h4>
          <label>主题
            <select :value="draft.theme" @change="onThemeChange(($event.target as HTMLSelectElement).value)">
              <option value="system">跟随系统</option>
              <option value="light">浅色</option>
              <option value="dark">深色</option>
            </select>
          </label>
        </section>
        </div>

        <div id="cat-reminder" class="set-group">
        <section>
          <h4>提醒规则</h4>
          <label class="check">
            <input v-model="draft.reminder.default_enabled" type="checkbox" />
            <span>新任务默认开启提醒</span>
          </label>

          <div class="field-block">
            <span class="field-label">提前提醒档位（任务未单独设置时生效）</span>
            <div class="offsets">
              <label v-for="m in OFFSET_PRESETS" :key="m" class="offset-item">
                <input type="checkbox" :checked="hasOffset(m)" @change="toggleOffset(m)" />
                <span>{{ offsetLabel(m) }}</span>
              </label>
            </div>
            <span class="field-hint">
              当前：{{ draft.reminder.offsets.length ? draft.reminder.offsets.map(offsetLabel).join('、') : '未设置（不会预警，仅到期提醒）' }}
            </span>
          </div>

          <label class="check">
            <input v-model="draft.reminder.dnd_enabled" type="checkbox" />
            <span>开启免打扰时段（此时段内不弹通知）</span>
          </label>
          <div class="row">
            <label class="dnd-time">开始
              <input v-model="draft.reminder.dnd_start" type="time" :disabled="!draft.reminder.dnd_enabled" />
            </label>
            <label class="dnd-time">结束
              <input v-model="draft.reminder.dnd_end" type="time" :disabled="!draft.reminder.dnd_enabled" />
            </label>
            <span class="field-hint">支持跨午夜（如 22:00 – 08:00）</span>
          </div>
        </section>
        </div>

        <div id="cat-float" class="set-group">
        <section v-if="draft.float">
          <h4>悬浮提醒窗（桌面）</h4>
          <div class="field-hint">在桌面上常驻一个小窗口，实时显示临近到期的任务；点击任务可回到主窗口查看详情。</div>
          <label class="check">
            <input v-model="draft.float.enabled" type="checkbox" />
            <span>显示悬浮窗</span>
          </label>
          <label class="check">
            <input v-model="draft.float.always_on_top" type="checkbox" :disabled="!draft.float.enabled" />
            <span>悬浮在其他窗口之上</span>
          </label>
          <label class="check">
            <input v-model="draft.float.show_expired" type="checkbox" :disabled="!draft.float.enabled" />
            <span>显示已过期任务</span>
          </label>
          <div class="row">
            <label class="dnd-time">背景不透明度
              <input v-model.number="draft.float.opacity" type="range" min="0.3" max="1" step="0.02" :disabled="!draft.float.enabled" />
            </label>
            <span class="field-hint">{{ Math.round(draft.float.opacity * 100) }}%</span>
          </div>
          <label>显示任务数量上限
            <input v-model.number="draft.float.max_items" type="number" min="1" max="50" :disabled="!draft.float.enabled" />
          </label>
          <div class="field-block">
            <span class="field-label">显示/隐藏快捷键</span>
            <div class="row">
              <input
                v-model="floatShortcutDraft"
                class="shortcut-input"
                :class="{ recording: recording === 'float' }"
                :readonly="recording === 'float'"
                :placeholder="recording === 'float' ? '请按下组合键…' : '如 CmdOrCtrl+Shift+F'"
              />
              <button :class="{ on: recording === 'float' }" @click="recording === 'float' ? stopRecord() : startRecord('float')">
                {{ recording === 'float' ? '录制中…' : '录制' }}
              </button>
              <button @click="clearFloatShortcut">清除</button>
              <button class="primary" @click="applyFloatShortcut">应用</button>
            </div>
            <div class="test-result">{{ floatShortcutMsg }}</div>
            <div class="field-hint">录制后按组合键即可随时显示/隐藏悬浮窗；留空则关闭该快捷键。需含 Ctrl/Alt/Shift 之一。</div>
          </div>
          <div class="field-hint">按到期时间排序，剩余时间越短越靠前。拖动顶部栏移动，拖动左/右/下边缘调整大小；位置与尺寸会自动记住，重启沿用。</div>
        </section>
        </div>

        <div id="cat-about" class="set-group">
        <section v-if="draft.sync?.backend === 'http'">
          <h4>备份管理（服务端）</h4>
          <div class="field-hint">服务端每天自动备份一次，仅保留最近 30 天。备份可在此查看或删除。</div>
          <div class="row">
            <button :disabled="backupBusy" @click="loadBackups">刷新列表</button>
            <button :disabled="backupBusy" @click="doCreateBackup">立即备份</button>
          </div>
          <div v-if="backups.length" class="backup-list">
            <div v-for="b in backups" :key="b.name" class="backup-row">
              <span class="backup-name">{{ b.name }}</span>
              <span class="backup-meta">{{ fmtBytes(b.size) }} · {{ b.created_at.slice(0, 19).replace('T', ' ') }}</span>
              <button :disabled="backupBusy" @click="doDeleteBackup(b.name)">删除</button>
            </div>
          </div>
          <div v-else class="field-hint">暂无备份</div>
          <div v-if="backupMsg" class="field-hint">{{ backupMsg }}</div>
        </section>

        <section>
          <h4>关于与更新</h4>
          <div class="field-hint">当前版本：v{{ appVersion || '读取中…' }}</div>
          <div v-if="updateInfo" class="update-found">
            发现新版本 v{{ updateInfo.version }}<span v-if="updateInfo.date"> · {{ updateInfo.date }}</span>
            <div v-if="updateInfo.body" class="update-notes">{{ updateInfo.body }}</div>
          </div>
          <div class="row">
            <button :disabled="updateBusy" @click="doCheckUpdate(false)">检查更新</button>
            <button v-if="updateInfo" class="primary" :disabled="updateBusy" @click="doInstallUpdate">
              下载并安装
            </button>
            <button v-if="updateDownloadUrl" @click="openManualDownload">手动下载</button>
          </div>
          <div class="field-hint">若自动更新失败（网络/代理问题），可点「手动下载」用浏览器获取安装包。</div>
          <div class="field-hint">安装过程中应用会自动退出，完成后将自动重启。</div>
          <div v-if="updateMsg" class="field-hint">{{ updateMsg }}</div>
          <div class="field-hint" v-if="logFilePath" :title="logFilePath">
            日志文件：{{ logFilePath }}
          </div>
          <div class="row">
            <button @click="revealItemInDir(logFilePath!).catch(() => {})" :disabled="!logFilePath">
              打开日志目录
            </button>
          </div>
        </section>
        </div>
          </div>
        </div>

        <div class="settings-footer">
          <button @click="closeSettings">取消</button>
          <button class="primary" @click="saveSettings">保存</button>
        </div>
      </div>
    </div>

    <!-- 同步日志查看 -->
    <div v-if="showSyncLogs" class="modal-mask sync-log-mask" @click.self="showSyncLogs = false">
      <div class="modal sync-log-modal">
        <div class="settings-header">
          <h3>同步日志</h3>
          <button class="settings-close" title="关闭" @click="showSyncLogs = false">✕</button>
        </div>
        <div class="sync-log-body">
          <div class="row">
            <button :disabled="syncLogBusy" @click="loadSyncLogs">刷新</button>
            <button :disabled="syncLogBusy || !syncLogs.length" @click="doClearSyncLogs">清空</button>
            <span class="field-hint">记录每次手动/后台同步的推送、拉取、冲突与结果（最多 200 条）</span>
          </div>
          <div v-if="syncLogs.length" class="sync-log-list">
            <div v-for="log in syncLogs" :key="log.id" class="sync-log-item" :class="log.status">
              <div class="sync-log-head">
                <span class="sync-log-badge" :class="log.status">{{ syncStatusLabel(log.status) }}</span>
                <span class="sync-log-trigger">{{ log.trigger === 'auto' ? '后台自动' : '手动' }}</span>
                <span class="sync-log-backend">{{ log.backend === 'http' ? '任务通云' : 'WebDAV' }}</span>
                <span class="sync-log-time">{{ fmtLogTime(log.created_at) }}</span>
              </div>
              <div class="sync-log-detail">
                推送 {{ log.pushed }} · 拉取 {{ log.pulled }} · 新增冲突 {{ log.conflicts }}
                · 未处理冲突 {{ log.unresolved_conflicts }} · 耗时 {{ log.duration_ms }}ms
              </div>
              <div class="sync-log-msg">{{ log.message }}</div>
            </div>
          </div>
          <div v-else class="field-hint">暂无同步记录</div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.app {
  height: 100%;
  display: flex;
  flex-direction: column;
}

.topbar {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 16px;
  border-bottom: 1px solid var(--border);
  background: var(--panel);
  flex-wrap: nowrap;
  min-width: 0;
}

.brand {
  font-weight: 700;
  font-size: 15px;
  flex: none;
  white-space: nowrap;
}

.stats {
  font-size: 12px;
  color: var(--text-dim);
  flex: none;
  white-space: nowrap;
}

/* 中间状态文本：单行省略号，长错误也不再挤压右侧按钮 */
.sync-msg {
  font-size: 12px;
  color: var(--text-dim);
  flex: 0 1 auto;
  min-width: 0;
  max-width: 42%;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.sync-msg.error {
  color: var(--danger);
}
.sync-msg.success {
  color: #16a34a;
}

/* 顶栏按钮固定尺寸，不因长文本被压缩或换行 */
.topbar > button {
  flex: none;
  white-space: nowrap;
}

/* 窄窗口下隐藏统计文本，保证按钮不被挤出/换行 */
@media (max-width: 900px) {
  .stats {
    display: none;
  }
}

.spacer {
  flex: 1 1 auto;
  min-width: 0;
}

.body {
  flex: 1;
  display: flex;
  min-height: 0;
}

.content {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  overflow-y: auto;
}

.list-head {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  font-weight: 600;
}

.hint {
  font-size: 12px;
  color: var(--text-dim);
  font-weight: 400;
}

/* 工具栏 */
.toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.scope {
  font-weight: 600;
  margin-right: 4px;
}

.segmented {
  display: flex;
  border: 1px solid var(--border);
  border-radius: 8px;
  overflow: hidden;
}

.segmented button {
  border: none;
  border-radius: 0;
  padding: 5px 12px;
  font-size: 12px;
  background: var(--panel);
}

.segmented button.on {
  background: var(--accent);
  color: #fff;
}

.segmented button.on:hover {
  color: #fff;
}

.toolbar .kw {
  width: 180px;
  padding: 5px 9px;
  font-size: 12px;
}

.toolbar select {
  padding: 5px 8px;
  font-size: 12px;
}

.group-select {
  min-width: 92px;
}

.clear {
  padding: 4px 9px;
  font-size: 12px;
  color: var(--text-dim);
}

.batch-toggle.on {
  background: var(--accent);
  border-color: var(--accent);
  color: #fff;
}

/* 冲突提醒按钮 */
.conflict-btn {
  border-color: var(--danger);
  color: var(--danger);
  font-weight: 600;
}

.conflict-btn.on {
  background: var(--danger);
  border-color: var(--danger);
  color: #fff;
}

.notice-btn {
  position: relative;
}

.notice-btn .badge {
  position: absolute;
  top: -6px;
  right: -7px;
  min-width: 16px;
  height: 16px;
  line-height: 16px;
  padding: 0 4px;
  border-radius: 999px;
  background: var(--danger);
  color: #fff;
  font-size: 10px;
  text-align: center;
}

.secure-hint {
  margin: -4px 0 12px;
  line-height: 1.5;
}

.backup-list {
  border: 1px solid var(--border);
  border-radius: 6px;
  overflow: hidden;
  margin: 8px 0;
  max-height: 180px;
  overflow-y: auto;
}

.backup-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px;
  border-bottom: 1px dashed var(--border);
  font-size: 12px;
}

.backup-row:last-child { border-bottom: none; }
.backup-name { flex: 1; font-family: monospace; }
.backup-meta { color: var(--text-dim); }

.update-found {
  margin: 6px 0;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  font-size: 12px;
  background: rgba(59, 130, 246, 0.08);
}

.update-notes {
  margin-top: 4px;
  color: var(--text-dim);
  white-space: pre-wrap;
  max-height: 120px;
  overflow-y: auto;
}

/* 批量操作栏 */
.batchbar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  padding: 8px 10px;
  border: 1px solid var(--accent);
  border-radius: 10px;
  background: var(--accent-soft);
}

.sel-count {
  font-size: 12px;
  font-weight: 600;
  color: var(--accent);
}

.batchbar .link {
  border: none;
  background: transparent;
  color: var(--accent);
  padding: 2px 6px;
  font-size: 12px;
}

.batchbar .link:hover {
  text-decoration: underline;
  background: transparent;
}

.batchbar .divider {
  width: 1px;
  height: 16px;
  background: var(--border);
}

.batchbar button {
  padding: 4px 10px;
  font-size: 12px;
}

.batchbar select,
.batchbar input[type='date'] {
  padding: 4px 8px;
  font-size: 12px;
  height: 30px;
}

.batchbar button.danger {
  color: var(--danger);
}

.batchbar button.danger:hover {
  border-color: var(--danger);
  color: var(--danger);
}

/* 日历视图需要撑满高度 */
.content {
  min-height: 0;
}

.loading {
  color: var(--text-dim);
  text-align: center;
  padding: 30px;
}

.filter-empty {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 24px;
  border: 1px dashed var(--border);
  border-radius: 10px;
  color: var(--text-dim);
  font-size: 13px;
}

.filter-empty .link {
  border: none;
  background: transparent;
  color: var(--accent);
  font-size: 13px;
  padding: 2px 6px;
}

.filter-empty .link:hover {
  text-decoration: underline;
  background: transparent;
}

/* 弹窗 */
.modal-mask {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.4);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 50;
}

.modal {
  width: 460px;
  max-height: 86vh;
  overflow-y: auto;
  background: var(--panel);
  border-radius: 14px;
  padding: 20px 22px;
  box-shadow: 0 20px 60px rgba(0, 0, 0, 0.3);
}

.modal h3 {
  margin: 0 0 12px;
}

.modal h4 {
  margin: 16px 0 8px;
  font-size: 13px;
  color: var(--text-dim);
}

.modal label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--text-dim);
  margin-bottom: 10px;
}

.modal input,
.modal select {
  padding: 7px 10px;
  font-size: 13px;
}

.row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.check {
  flex-direction: row;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--text-dim);
}

.check input {
  width: auto;
}

/* 提醒规则 */
.field-block {
  margin: 10px 0;
}

.field-label {
  font-size: 12px;
  color: var(--text-dim);
  display: block;
  margin-bottom: 6px;
}

.field-hint {
  font-size: 11px;
  color: var(--text-dim);
  opacity: 0.9;
}

.offsets {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 6px;
}

.offset-item {
  flex-direction: row !important;
  align-items: center;
  gap: 4px;
  padding: 4px 10px;
  border: 1px solid var(--border);
  border-radius: 999px;
  font-size: 12px;
  color: var(--text) !important;
  cursor: pointer;
}

.offset-item:hover {
  border-color: var(--accent);
}

.shortcut-input {
  flex: 1;
  font-family: ui-monospace, Consolas, monospace;
}

.shortcut-input.recording {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.row button.on {
  background: var(--accent);
  border-color: var(--accent);
  color: #fff;
}

.dnd-time {
  flex-direction: column;
  gap: 4px;
  margin-bottom: 0 !important;
}

.test-result {
  font-size: 12px;
  color: var(--text-dim);
  white-space: pre-line;
  line-height: 1.6;
}

.modal-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  margin-top: 20px;
}

/* ---------- 设置弹窗：左侧分类导航 + 右侧内容 ---------- */
.modal.settings-modal {
  width: 720px;
  max-width: 92vw;
  height: 560px;
  max-height: 86vh;
  padding: 0;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}
.settings-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 20px 12px;
}
.settings-header h3 {
  margin: 0;
}
.settings-close {
  border: none;
  background: transparent;
  color: var(--text-dim);
  font-size: 14px;
  padding: 4px 8px;
  border-radius: 6px;
  cursor: pointer;
}
.settings-close:hover {
  background: var(--accent-soft);
  color: var(--accent);
}
.settings-body {
  flex: 1;
  display: flex;
  min-height: 0;
  border-top: 1px solid var(--border);
}
.settings-nav {
  width: 152px;
  flex: none;
  padding: 10px 8px;
  overflow-y: auto;
  border-right: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.settings-nav button {
  display: flex;
  align-items: center;
  gap: 8px;
  text-align: left;
  border: none;
  background: transparent;
  color: var(--text-dim);
  padding: 8px 10px;
  border-radius: 8px;
  font-size: 13px;
  cursor: pointer;
}
.settings-nav button:hover {
  background: var(--accent-soft);
  color: var(--accent);
}
.settings-nav button.active {
  background: var(--accent-soft);
  color: var(--accent);
  font-weight: 600;
}
.nav-ico {
  font-size: 13px;
  flex: none;
}
.settings-pane {
  flex: 1;
  overflow-y: auto;
  padding: 4px 20px 18px;
  scroll-behavior: smooth;
}
.set-group {
  padding: 4px 0 12px;
  scroll-margin-top: 8px;
}
.set-group + .set-group {
  border-top: 1px dashed var(--border);
}
.set-group > section:first-child h4 {
  margin-top: 8px;
}
.settings-footer {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  padding: 12px 20px;
  border-top: 1px solid var(--border);
}

/* 瞬时提示条（完整错误信息等） */
.app-toast {
  position: fixed;
  left: 50%;
  bottom: 24px;
  transform: translateX(-50%);
  max-width: min(680px, 80vw);
  padding: 10px 14px;
  border-radius: 10px;
  font-size: 12.5px;
  line-height: 1.5;
  color: #fff;
  background: rgba(30, 34, 42, 0.94);
  box-shadow: 0 10px 30px rgba(0, 0, 0, 0.28);
  z-index: 80;
  white-space: pre-wrap;
  word-break: break-word;
}
.app-toast.error {
  background: #b91c1c;
}
.app-toast.info {
  background: #334155;
}

/* 同步日志弹窗（位于设置弹窗之上） */
.sync-log-mask { z-index: 120; }
.modal.sync-log-modal {
  width: 640px;
  max-width: 92vw;
  max-height: 82vh;
  display: flex;
  flex-direction: column;
}
.sync-log-body {
  padding: 4px 18px 18px;
  overflow: auto;
}
.sync-log-list {
  margin-top: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.sync-log-item {
  border: 1px solid var(--border, #e2e8f0);
  border-left: 3px solid #94a3b8;
  border-radius: 8px;
  padding: 8px 10px;
  background: var(--panel, rgba(127, 127, 127, 0.05));
  font-size: 12.5px;
}
.sync-log-item.success { border-left-color: #16a34a; }
.sync-log-item.error { border-left-color: #dc2626; }
.sync-log-item.skipped { border-left-color: #f59e0b; }
.sync-log-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.sync-log-badge {
  font-weight: 600;
  padding: 1px 7px;
  border-radius: 999px;
  font-size: 11px;
  background: #e2e8f0;
  color: #334155;
}
.sync-log-badge.success { background: #dcfce7; color: #166534; }
.sync-log-badge.error { background: #fee2e2; color: #991b1b; }
.sync-log-badge.skipped { background: #fef3c7; color: #92400e; }
.sync-log-trigger, .sync-log-backend { opacity: 0.85; }
.sync-log-time { margin-left: auto; opacity: 0.7; }
.sync-log-detail { margin-top: 4px; }
.sync-log-msg { margin-top: 3px; opacity: 0.85; word-break: break-word; }
</style>
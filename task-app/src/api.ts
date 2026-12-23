// 统一封装 Tauri invoke，自动解包 ApiResponse
import { invoke } from '@tauri-apps/api/core'
import { logError } from './logger'
import type {
  ApiResponse,
  AppSettings,
  BackupInfo,
  Category,
  ConflictRecord,
  Directory,
  Notification,
  ParsedTask,
  ReportResponse,
  SyncLog,
  SyncResult,
  Task,
  Template,
  WebdavConfig,
  HttpConfig,
} from './types'

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    const res = await invoke<ApiResponse<T>>(cmd, args)
    if (!res.success) {
      logError('api', `${cmd} 返回错误: ${res.error ?? '未知错误'}`)
      throw new Error(res.error ?? `${cmd} 失败`)
    }
    return res.data as T
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e)
    // 避免重复记录：上面已记录 success=false 的错误
    if (!msg.startsWith(`${cmd} 返回错误`)) logError('api', `${cmd} 调用异常: ${msg}`)
    throw e
  }
}

// ---- 读取 ----
export const listTasks = () => call<Task[]>('list_tasks')
export const listDirectories = () => call<Directory[]>('list_directories')
export const listCategories = () => call<Category[]>('list_categories')
export const getSettings = () => call<AppSettings>('get_settings')
export const getCounts = () => call<[number, number, number]>('get_counts')

// ---- 写入 ----
export const upsertTask = (task: Partial<Task>) => call<Task>('upsert_task', { task })
export const completeTask = (id: string) => call<Task>('complete_task', { id })
export const deleteTask = (id: string) => call<null>('delete_task', { id })
export const upsertDirectory = (dir: Partial<Directory>) =>
  call<Directory>('upsert_directory', { dir })
export const upsertCategory = (cat: Partial<Category>) =>
  call<Category>('upsert_category', { cat })
export const saveSettings = (settings: AppSettings) =>
  call<null>('save_settings', { settings })

// ---- 回收站 ----
export const listDeletedTasks = () => call<Task[]>('list_deleted_tasks')
export const restoreTask = (id: string) => call<Task>('restore_task', { id })
export const purgeTask = (id: string) => call<null>('purge_task', { id })
export const emptyTrash = () => call<number>('empty_trash')

// ---- 模板 ----
export const listTemplates = () => call<Template[]>('list_templates')
export const upsertTemplate = (template: Partial<Template>) =>
  call<Template>('upsert_template', { template })
export const deleteTemplate = (id: string) => call<null>('delete_template', { id })
export const createTaskFromTemplate = (templateId: string, directoryId?: string | null) =>
  call<Task>('create_task_from_template', { templateId, directoryId: directoryId ?? null })

// ---- 文本解析 / 快捷键 ----
export const parseTaskText = (text: string) => call<ParsedTask>('parse_task_text', { text })
export const getReportLogs = (params: {
  start_date: string
  end_date: string
  category_id?: string | null
  directory_id?: string | null
  keyword?: string | null
}) => call<ReportResponse>('get_report_logs', {
  startDate: params.start_date,
  endDate: params.end_date,
  categoryId: params.category_id ?? null,
  directoryId: params.directory_id ?? null,
  keyword: params.keyword ?? null,
})
export const setGlobalShortcut = (accel: string) => call<string>('set_global_shortcut', { accel })
export const setFloatShortcut = (accel: string) => call<string>('set_float_shortcut', { accel })
export const suspendShortcut = () => call<null>('suspend_shortcut')
export const resumeShortcut = () => call<null>('resume_shortcut')

// ---- 同步 ----
export const syncNow = () => invoke<SyncResult>('sync_now')
export const listSyncLogs = (limit = 100) => call<SyncLog[]>('list_sync_logs', { limit })
export const clearSyncLogs = () => call<null>('clear_sync_logs')
export const resyncAll = () => invoke<SyncResult>('resync_all')
export const testWebdav = (cfg: WebdavConfig) => invoke<string>('test_webdav', { cfg })
export const testHttpConnection = (cfg: HttpConfig) => invoke<string>('test_http_connection', { cfg })
export const httpBootstrap = () => invoke<number>('http_bootstrap')
export const httpImportLocal = () => invoke<number>('http_import_local')
export const saveHttpToken = (token: string) => invoke<null>('save_http_token', { token })
export const getHttpTokenExists = () => invoke<boolean>('http_token_exists')
export const httpListBackups = () => invoke<BackupInfo[]>('http_list_backups')
export const httpCreateBackup = () => invoke<BackupInfo>('http_create_backup')
export const httpDeleteBackup = (name: string) => invoke<null>('http_delete_backup', { name })

// ---- 冲突 ----
export const listConflicts = () => call<ConflictRecord[]>('list_conflicts')
export const resolveConflict = (id: string, resolution: 'local' | 'remote' | 'merged', task?: Task) =>
  call<null>('resolve_conflict', { id, resolution, task: task ?? null })

// ---- 通知中心 ----
export const listNotifications = (limit = 100) => call<Notification[]>('list_notifications', { limit })
export const unreadNotificationCount = () => call<number>('unread_notification_count')
export const markNotificationsRead = (ids: string[]) => call<null>('mark_notifications_read', { ids })
export const markAllNotificationsRead = () => call<null>('mark_all_notifications_read')
export const clearNotifications = () => call<null>('clear_notifications')

// ---- 日志 ----
export { getLogPath, readLogs } from './logger'

// ---- 悬浮提醒窗 ----
export const hideFloatWindow = () => call<null>('hide_float_window')
export const persistFloatGeometry = () => call<null>('persist_float_geometry')
export const openTaskInMain = (id: string) => call<null>('open_task_in_main', { id })
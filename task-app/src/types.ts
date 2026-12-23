// 与 Rust 端 models.rs 保持一致的类型定义

export type TaskStatus = 'todo' | 'doing' | 'done' | 'expired'
export type Priority = 'low' | 'medium' | 'high'

export interface Attachment {
  kind: 'image' | 'file'
  path: string
  name: string
  remote?: string | null
}

export interface Subtask {
  id: string
  name: string
  done: boolean
  sort_order?: number
  /** 关联的任务 id（关联型子任务） */
  task_id?: string | null
}

export interface Directory {
  id: string
  name: string
  parent_id?: string | null
  color?: string | null
  sort_order?: number
  created_at?: string
  updated_at?: string
  deleted?: boolean
}

export interface Category {
  id: string
  name: string
  color?: string | null
  icon?: string | null
  sort_order?: number
  created_at?: string
  updated_at?: string
  deleted?: boolean
}

export interface Task {
  id: string
  name: string
  description?: string | null
  attachments?: Attachment[]
  directory_id?: string | null
  category_id?: string | null
  priority?: Priority
  due_date?: string | null
  due_time?: string | null
  remind_before?: number | null
  remind_enabled?: boolean
  /** 重复规则：不传/null = 不重复；daily | weekly | monthly | yearly（完成时生成下一周期实例） */
  recurrence?: 'daily' | 'weekly' | 'monthly' | 'yearly' | null
  subtasks?: Subtask[]
  status?: TaskStatus
  tags?: string[]
  sort_order?: number
  /** 完成时间（状态转为 done 时由后端打点） */
  completed_at?: string | null
  created_at?: string
  updated_at?: string
  deleted?: boolean
}

/** 任务模板：任务的骨架，用于一键新建常见任务 */
export interface Template {
  id: string
  name: string
  description?: string | null
  directory_id?: string | null
  category_id?: string | null
  priority?: Priority
  remind_enabled?: boolean
  remind_before?: number | null
  subtasks?: Subtask[]
  tags?: string[]
  sort_order?: number
  created_at?: string
  updated_at?: string
  deleted?: boolean
}

export interface WebdavConfig {
  url: string
  username: string
  password: string
  dir?: string
  insecure?: boolean
}

export interface SyncConfig {
  mode: 'auto' | 'manual'
  poll_interval_sec: number
  conflict: 'lastWrite' | 'ask'
  backend?: 'webdav' | 'http'
}

export interface HttpConfig {
  base_url: string
  insecure?: boolean
}

export interface ReminderConfig {
  offsets: number[]
  default_enabled: boolean
  dnd_enabled: boolean
  dnd_start: string
  dnd_end: string
}

/** 桌面常驻悬浮提醒窗配置（仅桌面端；窗口位置尺寸另存本机，不在此） */
export interface FloatConfig {
  enabled: boolean
  always_on_top: boolean
  /** 背景不透明度 0.3–1.0（只作用于背景，文字始终清晰） */
  opacity: number
  show_expired: boolean
  max_items: number
  /** 显示/隐藏悬浮窗的全局快捷键（空=不启用） */
  shortcut: string
}

export interface AppSettings {
  webdav: WebdavConfig
  sync: SyncConfig
  http: HttpConfig
  reminder: ReminderConfig
  float: FloatConfig
  /** 全局快捷键（加速器字符串，空=不启用） */
  shortcut: string
  theme: string
  view_prefs: Record<string, unknown>
}

/** 文本解析结果 */
export interface ParsedTask {
  name: string
  description?: string | null
  category_hint?: string | null
  due_date?: string | null
  due_time?: string | null
}

export interface SyncResult {
  pulled: number
  pushed: number
  conflicts: number
  last_sync_at: string
}

/** 同步日志：每次手动/后台同步的结果记录 */
export interface SyncLog {
  id: string
  created_at: string
  /** http | webdav */
  backend: string
  /** manual | auto */
  trigger: string
  /** success | error | skipped */
  status: string
  pushed: number
  pulled: number
  conflicts: number
  unresolved_conflicts: number
  duration_ms: number
  message: string
}

/** 同步冲突：本地副本被云端 LWW 覆盖时留存，供手动合并 */
export interface ConflictRecord {
  id: string
  entity_type: 'task' | 'directory' | 'category' | 'setting' | 'template'
  entity_id: string
  local: Task | Record<string, unknown>
  remote: Task | Record<string, unknown>
  detected_at: string
}

export interface ApiResponse<T> {
  success: boolean
  data: T | null
  error: string | null
}

/** 服务端数据库备份 */
export interface BackupInfo {
  name: string
  size: number
  created_at: string
}

/** 通知中心的一条提醒记录 */
export interface Notification {
  id: string
  task_id: string
  /** Upcoming | Due */
  kind: string
  title: string
  body: string
  created_at: string
  read: boolean
}

/** 视图模式 */
export type ViewMode = 'list' | 'calendar' | 'board'
/** 看板分组维度 */
export type GroupBy = 'status' | 'category' | 'priority' | 'directory'

export interface ViewPrefs {
  view?: ViewMode
  boardGroupBy?: GroupBy
  filters?: {
    keyword?: string
    categoryId?: string | null
    status?: string | null
    priority?: string | null
    due?: string | null
    scope?: 'dir' | 'all'
  }
}

/** 周报/月报：单条任务变更 */
export interface ReportChange {
  id: string
  entity_id: string
  timestamp: string
  /** created | updated | completed | deleted | restored */
  action: string
  task_name: string
  category_id?: string | null
  directory_id?: string | null
  priority?: string
  origin?: string
  /** 人类可读的字段变化摘要，如「状态 待办→已完成」 */
  changes: string[]
}

export interface ReportDay {
  date: string
  created: number
  updated: number
  completed: number
  deleted: number
  items: ReportChange[]
}

export interface ReportResponse {
  start_date: string
  end_date: string
  totals: {
    created: number
    updated: number
    completed: number
    deleted: number
    tasks: number
    active_days: number
  }
  days: ReportDay[]
  earliest_log_at?: string | null
  /** http（服务端全端）| webdav（本机缓存） */
  source?: string
}
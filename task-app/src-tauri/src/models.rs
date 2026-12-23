//! 核心数据模型：Task / Directory / Category / Setting / ChangeLog
//! 这些模型跨端共享（Tauri 桌面端 + Flutter 移动端），字段需保持稳定。

use serde::{Deserialize, Serialize};

// ============ 枚举 ============

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Todo,
    Doing,
    Done,
    Expired,
}

impl Default for TaskStatus {
    fn default() -> Self {
        Self::Todo
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    Medium,
    High,
}

impl Default for Priority {
    fn default() -> Self {
        Self::Medium
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChangeOp {
    Add,
    Update,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EntityType {
    Task,
    Directory,
    Category,
    Setting,
    Template,
}

impl std::fmt::Display for EntityType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Task => "task",
            Self::Directory => "directory",
            Self::Category => "category",
            Self::Setting => "setting",
            Self::Template => "template",
        };
        write!(f, "{s}")
    }
}

// ============ 附件（软连接） ============

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Attachment {
    /// image | file
    pub kind: String,
    /// 本地文件路径（软连接，不复制文件本体）
    pub path: String,
    /// 文件名
    pub name: String,
    /// 可选：上传到 WebDAV 后的远程路径（P2 能力）
    #[serde(default)]
    pub remote: Option<String>,
}

// ============ 子任务 ============

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Subtask {
    pub id: String,
    pub name: String,
    pub done: bool,
    #[serde(default)]
    pub sort_order: i64,
    /// 若该子任务关联了另一条任务，则记录其 id（关联型子任务）
    #[serde(default)]
    pub task_id: Option<String>,
}

// ============ 目录 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Directory {
    /// 新建时前端可不传，由后端生成
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// 父目录 ID，null 为根目录
    #[serde(default)]
    pub parent_id: Option<String>,
    /// 颜色，如 "#4F8EF7"
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub deleted: bool,
}

// ============ 分类 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    /// 新建时前端可不传，由后端生成
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// 颜色标记
    #[serde(default)]
    pub color: Option<String>,
    /// 图标（可选，emoji 或图标名）
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub deleted: bool,
}

// ============ 任务 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    /// 新建时前端可不传，由后端生成
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// 富文本描述（含文字 + 图片 + 软连接附件）
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    /// 所属目录
    #[serde(default)]
    pub directory_id: Option<String>,
    /// 所属分类
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub priority: Priority,
    /// 到期日期 "2026-11-30"
    #[serde(default)]
    pub due_date: Option<String>,
    /// 到期时间 "18:00"
    #[serde(default)]
    pub due_time: Option<String>,
    /// 提前提醒分钟数
    #[serde(default)]
    pub remind_before: Option<i64>,
    #[serde(default)]
    pub remind_enabled: bool,
    /// 重复规则：None = 不重复；"daily" | "weekly" | "monthly" | "yearly"。
    /// 完成时自动生成下一周期的实例（见 commands.rs 的 upsert_task）
    #[serde(default)]
    pub recurrence: Option<String>,
    #[serde(default)]
    pub subtasks: Vec<Subtask>,
    #[serde(default)]
    pub status: TaskStatus,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sort_order: i64,
    /// 完成时间（状态转为 done 时打点，撤销完成时清空；统计用）
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub deleted: bool,
}

// ============ 模板 ============
///
/// 模板保存"任务的骨架"（名称/描述/目录/分类/优先级/提醒/子任务），
/// 不含到期时间（由使用时决定），用于一键新建常见任务。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Template {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub directory_id: Option<String>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub remind_enabled: bool,
    #[serde(default)]
    pub remind_before: Option<i64>,
    #[serde(default)]
    pub subtasks: Vec<Subtask>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub deleted: bool,
}

// ============ WebDAV 配置 ============

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WebdavConfig {
    /// 如 https://dav.example.com/remote.php/dav/files/user/
    pub url: String,
    pub username: String,
    pub password: String,
    /// 数据存放子目录，如 "task-app"
    #[serde(default)]
    pub dir: String,
    /// 跳过 TLS 证书校验（局域网自签名证书常用）。默认 false。
    #[serde(default)]
    pub insecure: bool,
}

// ============ 同步设置 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    /// auto | manual
    #[serde(default = "default_sync_mode")]
    pub mode: String,
    /// 轮询间隔秒数，默认 20
    #[serde(default = "default_poll_interval")]
    pub poll_interval_sec: u64,
    /// lastWrite | ask
    #[serde(default = "default_conflict")]
    pub conflict: String,
    /// 同步后端：webdav(legacy) | http(单权威源)
    #[serde(default = "default_backend")]
    pub backend: String,
}

fn default_sync_mode() -> String { "auto".into() }
fn default_poll_interval() -> u64 { 20 }
fn default_conflict() -> String { "lastWrite".into() }
fn default_backend() -> String { "webdav".into() }
fn default_shortcut() -> String { "CmdOrCtrl+Shift+N".into() }
/// 悬浮窗显示/隐藏快捷键默认关闭（留空）
fn default_float_shortcut() -> String { String::new() }

impl Default for SyncConfig {
    fn default() -> Self {
        Self { mode: default_sync_mode(), poll_interval_sec: default_poll_interval(), conflict: default_conflict(), backend: default_backend() }
    }
}

// ============ 提醒规则 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReminderConfig {
    /// 任务未单独指定提前量时，使用的多档提前提醒（分钟），如 [10, 60, 1440]
    #[serde(default = "default_offsets")]
    pub offsets: Vec<i64>,
    /// 新任务默认是否开启提醒
    #[serde(default)]
    pub default_enabled: bool,
    /// 免打扰开关
    #[serde(default)]
    pub dnd_enabled: bool,
    /// 免打扰开始 "22:00"
    #[serde(default = "default_dnd_start")]
    pub dnd_start: String,
    /// 免打扰结束 "08:00"（支持跨午夜：start > end）
    #[serde(default = "default_dnd_end")]
    pub dnd_end: String,
}

fn default_offsets() -> Vec<i64> {
    vec![10]
}
fn default_dnd_start() -> String {
    "22:00".into()
}
fn default_dnd_end() -> String {
    "08:00".into()
}

impl Default for ReminderConfig {
    fn default() -> Self {
        Self {
            offsets: default_offsets(),
            default_enabled: false,
            dnd_enabled: false,
            dnd_start: default_dnd_start(),
            dnd_end: default_dnd_end(),
        }
    }
}

// ============ 悬浮提醒窗配置 ============

/// 桌面常驻悬浮窗的配置。仅桌面端使用；移动端忽略。
/// 注意：窗口坐标/尺寸不在此结构内，单独存设备本地 kv（`float_window_state`），
/// 避免跨设备同步把别的机器窗口位置带过来。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FloatConfig {
    /// 是否显示悬浮窗
    #[serde(default)]
    pub enabled: bool,
    /// 是否置顶于其他窗口
    #[serde(default = "default_true")]
    pub always_on_top: bool,
    /// 背景不透明度（0.3–1.0，只作用于背景，文字始终清晰）
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    /// 是否显示已过期任务
    #[serde(default)]
    pub show_expired: bool,
    /// 列表最多显示条数
    #[serde(default = "default_max_items")]
    pub max_items: u32,
    /// 显示/隐藏悬浮窗的全局快捷键（加速器字符串，空=不启用）
    #[serde(default = "default_float_shortcut")]
    pub shortcut: String,
}

fn default_true() -> bool {
    true
}
fn default_opacity() -> f64 {
    0.92
}
fn default_max_items() -> u32 {
    8
}

impl Default for FloatConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            always_on_top: true,
            opacity: default_opacity(),
            show_expired: false,
            max_items: default_max_items(),
            shortcut: default_float_shortcut(),
        }
    }
}

// ============ HTTP 单权威源配置 ============

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HttpConfig {
    #[serde(default)]
    pub base_url: String,
    /// 跳过 TLS 证书校验（token 存系统凭据管理器，不落库）
    #[serde(default)]
    pub insecure: bool,
}

// ============ 全局设置 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub webdav: WebdavConfig,
    #[serde(default)]
    pub sync: SyncConfig,
    #[serde(default)]
    pub http: HttpConfig,
    #[serde(default)]
    pub reminder: ReminderConfig,
    /// 悬浮提醒窗配置（桌面端）
    #[serde(default)]
    pub float: FloatConfig,
    /// 全局快捷键（加速器字符串，如 "CmdOrCtrl+Shift+N"；空表示不启用）
    #[serde(default = "default_shortcut")]
    pub shortcut: String,
    #[serde(default)]
    pub theme: String,
    /// 各视图布局、筛选、颜色配置
    #[serde(default)]
    pub view_prefs: serde_json::Value,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            webdav: WebdavConfig::default(),
            sync: SyncConfig::default(),
            http: HttpConfig::default(),
            reminder: ReminderConfig::default(),
            float: FloatConfig::default(),
            shortcut: default_shortcut(),
            theme: "system".into(),
            view_prefs: serde_json::json!({}),
        }
    }
}

// ============ 变更日志（增量同步） ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeLog {
    pub id: String,
    /// 变更序号（用于增量拉取，全局单调递增）
    pub seq: i64,
    pub entity_type: EntityType,
    pub entity_id: String,
    pub op: ChangeOp,
    /// 变更内容（完整实体快照，便于合并）
    pub payload: serde_json::Value,
    pub timestamp: String,
}

// ============ 冲突记录 ============

/// LWW 覆盖本地数据时留存的冲突副本，供用户手动合并/选择。
/// 远端版本在 LWW 下已生效，`local` 是被覆盖前的本地版本。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictRecord {
    pub id: String,
    pub entity_type: EntityType,
    pub entity_id: String,
    /// 被覆盖前的本地版本（完整实体 JSON）
    pub local: serde_json::Value,
    /// 云端版本（当前已生效）
    pub remote: serde_json::Value,
    pub detected_at: String,
}

// ============ 通知记录 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    pub id: String,
    pub task_id: String,
    /// upcoming | due
    pub kind: String,
    pub title: String,
    pub body: String,
    pub created_at: String,
    pub read: bool,
}

// ============ 同步结果 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncResult {
    pub pulled: usize,
    pub pushed: usize,
    pub conflicts: usize,
    pub last_sync_at: String,
}

// ============ 同步日志 ============

/// 一次同步操作（手动/后台自动）的结果记录。
/// `backend`: http | webdav；`trigger`: manual | auto；`status`: success | error | skipped。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncLog {
    pub id: String,
    pub created_at: String,
    pub backend: String,
    pub trigger: String,
    pub status: String,
    /// 推送条数（失败/跳过时为 0）
    pub pushed: usize,
    /// 拉取条数（失败/跳过时为 0）
    pub pulled: usize,
    /// 本次新增冲突数
    pub conflicts: usize,
    /// 记录时仍未处理的冲突总数（用于解释"自动同步被跳过"）
    pub unresolved_conflicts: usize,
    /// 耗时毫秒
    pub duration_ms: u64,
    /// 人类可读的结果说明（含错误/跳过原因）
    pub message: String,
}

// ============ 周报/月报日志统计 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportChange {
    pub id: String,
    pub entity_id: String,
    pub timestamp: String,
    /// created | updated | completed | deleted | restored
    pub action: String,
    pub task_name: String,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub directory_id: Option<String>,
    #[serde(default)]
    pub priority: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub changes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportDay {
    pub date: String,
    #[serde(default)]
    pub created: usize,
    #[serde(default)]
    pub updated: usize,
    #[serde(default)]
    pub completed: usize,
    #[serde(default)]
    pub deleted: usize,
    #[serde(default)]
    pub items: Vec<ReportChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportTotals {
    #[serde(default)]
    pub created: usize,
    #[serde(default)]
    pub updated: usize,
    #[serde(default)]
    pub completed: usize,
    #[serde(default)]
    pub deleted: usize,
    #[serde(default)]
    pub tasks: usize,
    #[serde(default)]
    pub active_days: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportResponse {
    pub start_date: String,
    pub end_date: String,
    pub totals: ReportTotals,
    pub days: Vec<ReportDay>,
    #[serde(default)]
    pub earliest_log_at: Option<String>,
    /// 数据源：http（服务端全端）| webdav（本机缓存）
    #[serde(default)]
    pub source: String,
}

// ============ 统一响应 ============

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub data: Option<T>,
    pub error: Option<String>,
}

impl<T> ApiResponse<T> {
    pub fn ok(data: T) -> Self {
        Self { success: true, data: Some(data), error: None }
    }
    pub fn err(msg: impl Into<String>) -> Self {
        Self { success: false, data: None, error: Some(msg.into()) }
    }
}

// ============ 重复规则 ============

/// 重复任务完成时，计算下一周期的到期日（YYYY-MM-DD）。
/// 从 `base`（当前到期日）起逐周期推进，直到晚于 `now`（补签时跳过错过的周期）。
/// monthly/yearly 固定原始"日"推进：1 月 31 日 → 2 月 28/29 日 → 3 月 31 日（各月按月末截断）。
/// 返回 None 表示无到期日或规则未知。
pub fn next_due_date(
    due_date: &str,
    recurrence: &str,
    now: chrono::NaiveDate,
) -> Option<String> {
    use chrono::Datelike;

    let mut cur = chrono::NaiveDate::parse_from_str(due_date, "%Y-%m-%d").ok()?;
    let fmt = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();

    // 最多推进 1000 个周期，防止异常数据死循环
    match recurrence {
        "daily" => {
            for _ in 0..1000 {
                cur = cur.checked_add_days(chrono::Days::new(1))?;
                if cur > now {
                    return Some(fmt(cur));
                }
            }
        }
        "weekly" => {
            for _ in 0..1000 {
                cur = cur.checked_add_days(chrono::Days::new(7))?;
                if cur > now {
                    return Some(fmt(cur));
                }
            }
        }
        "monthly" => {
            let orig_day = cur.day();
            for _ in 0..1000 {
                let (y, m) = (cur.year(), cur.month());
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                let last = days_in_month(ny, nm);
                cur = chrono::NaiveDate::from_ymd_opt(ny, nm, orig_day.min(last))?;
                if cur > now {
                    return Some(fmt(cur));
                }
            }
        }
        "yearly" => {
            let (orig_month, orig_day) = (cur.month(), cur.day());
            for _ in 0..1000 {
                let ny = cur.year() + 1;
                let last = days_in_month(ny, orig_month);
                cur = chrono::NaiveDate::from_ymd_opt(ny, orig_month, orig_day.min(last))?;
                if cur > now {
                    return Some(fmt(cur));
                }
            }
        }
        _ => return None, // 未知规则不滚动（前向兼容）
    }
    None
}

/// 某年某月的天数
fn days_in_month(y: i32, m: u32) -> u32 {
    use chrono::{Datelike, Duration};
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let first_next = chrono::NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();
    (first_next - Duration::days(1)).day0() + 1
}

/// 由已完成的重复任务生成下一实例：保留内容、重置状态/子任务/完成时间。
/// 无重复规则或无到期日时返回 None。
pub fn next_occurrence_task(prev: &Task, now: chrono::NaiveDateTime) -> Option<Task> {
    let recurrence = prev.recurrence.as_deref()?;
    let due = prev.due_date.as_deref()?;
    let today = now.date();
    let next_due = next_due_date(due, recurrence, today)?;

    let subtasks = prev
        .subtasks
        .iter()
        .map(|s| Subtask {
            id: uuid::Uuid::new_v4().to_string(),
            name: s.name.clone(),
            done: false,
            sort_order: s.sort_order,
            task_id: s.task_id.clone(),
        })
        .collect();

    Some(Task {
        id: uuid::Uuid::new_v4().to_string(),
        name: prev.name.clone(),
        description: prev.description.clone(),
        attachments: prev.attachments.clone(),
        directory_id: prev.directory_id.clone(),
        category_id: prev.category_id.clone(),
        priority: prev.priority.clone(),
        due_date: Some(next_due),
        due_time: prev.due_time.clone(),
        remind_before: prev.remind_before,
        remind_enabled: prev.remind_enabled,
        recurrence: prev.recurrence.clone(),
        subtasks,
        status: TaskStatus::Todo,
        tags: prev.tags.clone(),
        sort_order: prev.sort_order,
        completed_at: None,
        created_at: String::new(),
        updated_at: String::new(),
        deleted: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 前端"快速录入"只传少量字段，必须能反序列化（id 由后端生成）
    #[test]
    fn partial_task_deserializes() {
        let json = r#"{"name":"买牛奶","status":"todo","priority":"medium"}"#;
        let task: Task = serde_json::from_str(json).expect("部分任务应可反序列化");
        assert_eq!(task.name, "买牛奶");
        assert_eq!(task.id, "");
        assert_eq!(task.status, TaskStatus::Todo);
    }

    use chrono::NaiveDate;
    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn next_due_daily_weekly() {
        let now = d(2026, 12, 2);
        assert_eq!(next_due_date("2026-12-01", "daily", now).unwrap(), "2026-12-03");
        assert_eq!(next_due_date("2026-12-01", "weekly", now).unwrap(), "2026-12-08");
    }

    #[test]
    fn next_due_monthly_clamps_and_yearly() {
        let now = d(2026, 12, 2);
        // 1 月 31 日 → 2 月末（月末截断）
        assert_eq!(next_due_date("2026-01-31", "monthly", now).unwrap(), "2026-12-31");
        assert_eq!(next_due_date("2026-01-31", "yearly", now).unwrap(), "2027-01-31");
    }

    #[test]
    fn next_due_skips_missed_periods() {
        // 到期日已过去 5 天，daily 应推进到"未来"的第一天
        assert_eq!(next_due_date("2026-11-20", "daily", d(2026, 11, 25)).unwrap(), "2026-11-26");
        // 月重复、已过期 2 个周期 → 推进到下月
        assert_eq!(next_due_date("2026-08-10", "monthly", d(2026, 11, 25)).unwrap(), "2026-12-10");
    }

    #[test]
    fn next_due_unknown_rule_or_bad_date() {
        assert!(next_due_date("2026-12-01", "biweekly", d(2026, 12, 2)).is_none());
        assert!(next_due_date("not-a-date", "daily", d(2026, 12, 2)).is_none());
    }

    #[test]
    fn next_occurrence_copies_and_resets() {
        use chrono::NaiveDateTime;
        let mut prev: Task = serde_json::from_str(
            r#"{"id":"t1","name":"交房租","recurrence":"monthly","due_date":"2026-11-01",
                "due_time":"09:00","remind_enabled":true,"remind_before":60,
                "subtasks":[{"id":"s1","name":"转账","done":true}]}"#,
        )
        .unwrap();
        prev.status = TaskStatus::Done;
        prev.completed_at = Some("2026-11-01T09:05:00Z".into());

        let next = next_occurrence_task(&prev, NaiveDateTime::new(d(2026, 11, 5), chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap())).unwrap();
        assert_ne!(next.id, prev.id);
        assert_eq!(next.name, "交房租");
        assert_eq!(next.due_date.unwrap(), "2026-12-01");
        assert_eq!(next.due_time.as_deref(), Some("09:00"));
        assert_eq!(next.remind_before, Some(60));
        assert_eq!(next.status, TaskStatus::Todo);
        assert!(next.completed_at.is_none());
        assert_eq!(next.subtasks.len(), 1);
        assert!(!next.subtasks[0].done);
        assert_ne!(next.subtasks[0].id, "s1");
        assert_eq!(next.recurrence.as_deref(), Some("monthly"));
        // 无重复规则 / 无到期日 → 不生成
        let mut no_rec = prev.clone();
        no_rec.recurrence = None;
        assert!(next_occurrence_task(&no_rec, chrono::Local::now().naive_local()).is_none());
    }

    /// 目录树"新建目录"只传 name + parent_id
    #[test]
    fn partial_directory_deserializes() {
        let json = r#"{"name":"工作","parent_id":null}"#;
        let dir: Directory = serde_json::from_str(json).expect("部分目录应可反序列化");
        assert_eq!(dir.name, "工作");
        assert_eq!(dir.id, "");
        assert!(dir.parent_id.is_none());
    }

    #[test]
    fn partial_category_deserializes() {
        let json = r##"{"name":"学习","color":"#F59E0B","icon":"📚"}"##;
        let cat: Category = serde_json::from_str(json).expect("部分分类应可反序列化");
        assert_eq!(cat.id, "");
        assert_eq!(cat.name, "学习");
    }

    /// 旧版设置（float 无 shortcut 字段）应平滑迁移为关闭
    #[test]
    fn legacy_float_config_deserializes() {
        let json = r##"{"enabled":true,"always_on_top":true,"opacity":0.9,"show_expired":false,"max_items":8}"##;
        let cfg: FloatConfig = serde_json::from_str(json).expect("旧版悬浮窗配置应可反序列化");
        assert!(cfg.enabled);
        assert_eq!(cfg.shortcut, "");
    }

    /// 完整实体序列化 → 反序列化 应无损失
    #[test]
    fn task_roundtrip() {
        let task = Task {
            id: "t1".into(),
            name: "周报".into(),
            description: Some("写周报".into()),
            attachments: vec![Attachment {
                kind: "file".into(),
                path: "C:/a.docx".into(),
                name: "a.docx".into(),
                remote: None,
            }],
            directory_id: Some("d1".into()),
            category_id: None,
            priority: Priority::High,
            due_date: Some("2026-11-30".into()),
            due_time: Some("18:00".into()),
            remind_before: Some(30),
            remind_enabled: true,
            recurrence: None,
            subtasks: vec![Subtask { id: "s1".into(), name: "收集数据".into(), done: false, sort_order: 0, task_id: None }],
            status: TaskStatus::Doing,
            tags: vec!["紧急".into()],
            sort_order: 0,
            completed_at: None,
            created_at: "2026-11-24T00:00:00Z".into(),
            updated_at: "2026-11-24T00:00:00Z".into(),
            deleted: false,
        };
        let json = serde_json::to_string(&task).unwrap();
        let back: Task = serde_json::from_str(&json).unwrap();
        assert_eq!(back.name, task.name);
        assert_eq!(back.attachments.len(), 1);
        assert_eq!(back.subtasks.len(), 1);
        assert_eq!(back.status, TaskStatus::Doing);
        assert_eq!(back.remind_before, Some(30));
    }
}

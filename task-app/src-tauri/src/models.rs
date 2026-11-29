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

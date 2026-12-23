//! 任务通 Sync Server 数据模型。
//! 实体字段与 `../同步协议.md` v1 完全一致；ChangeLog 增加服务端 rev。
//! 只定义服务端需要的字段（payload 以 serde_json::Value 透传），模型层保持轻量。

use serde::{Deserialize, Serialize};

pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EntityType {
    Task,
    Directory,
    Category,
    Template,
    Setting,
}

impl std::fmt::Display for EntityType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Task => "task",
            Self::Directory => "directory",
            Self::Category => "category",
            Self::Template => "template",
            Self::Setting => "setting",
        };
        write!(f, "{s}")
    }
}

impl std::str::FromStr for EntityType {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "task" => Ok(Self::Task),
            "directory" => Ok(Self::Directory),
            "category" => Ok(Self::Category),
            "template" => Ok(Self::Template),
            "setting" => Ok(Self::Setting),
            _ => Err(format!("未知 entity_type: {s}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChangeOp {
    Add,
    Update,
    Delete,
}

impl std::str::FromStr for ChangeOp {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "add" => Ok(Self::Add),
            "update" => Ok(Self::Update),
            "delete" => Ok(Self::Delete),
            _ => Err(format!("未知 op: {s}")),
        }
    }
}

impl std::fmt::Display for ChangeOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Add => "add",
            Self::Update => "update",
            Self::Delete => "delete",
        };
        write!(f, "{s}")
    }
}

/// 客户端提交的变更（推送请求中）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingChange {
    pub id: String,
    pub entity_type: EntityType,
    pub entity_id: String,
    pub op: ChangeOp,
    /// 客户端修改时看到的实体版本；新实体为 0
    #[serde(default)]
    pub base_rev: i64,
    pub payload: serde_json::Value,
    #[serde(default = "now_iso")]
    pub timestamp: String,
}

/// 服务端变更日志（拉取响应中）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutgoingChange {
    pub id: String,
    pub rev: i64,
    pub entity_type: EntityType,
    pub entity_id: String,
    pub op: ChangeOp,
    pub payload: serde_json::Value,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushRequest {
    #[serde(default)]
    pub device_id: String,
    pub changes: Vec<IncomingChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictInfo {
    pub id: String,
    pub entity_type: EntityType,
    pub entity_id: String,
    pub reason: String,
    pub server_payload: serde_json::Value,
    pub server_rev: i64,
}

/// 单条被接受的变更的实体级 rev（供客户端精确更新 base_rev）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppliedRev {
    pub change_id: String,
    pub entity_type: EntityType,
    pub entity_id: String,
    pub rev: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushResponse {
    pub applied: usize,
    pub server_rev: i64,
    pub conflicts: Vec<ConflictInfo>,
    /// 每条成功变更写入后的实体版本；旧客户端忽略此字段（前向兼容）
    #[serde(default)]
    pub applied_revs: Vec<AppliedRev>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullResponse {
    pub changes: Vec<OutgoingChange>,
    pub next_rev: i64,
    pub has_more: bool,
    pub server_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotResponse {
    pub tasks: Vec<serde_json::Value>,
    pub directories: Vec<serde_json::Value>,
    pub categories: Vec<serde_json::Value>,
    pub templates: Vec<serde_json::Value>,
    pub server_rev: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImportRequest {
    #[serde(default)]
    pub tasks: Vec<serde_json::Value>,
    #[serde(default)]
    pub directories: Vec<serde_json::Value>,
    #[serde(default)]
    pub categories: Vec<serde_json::Value>,
    #[serde(default)]
    pub templates: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResponse {
    pub imported: usize,
    pub server_rev: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub rev: i64,
    pub version: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupInfo {
    pub name: String,
    pub size: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupListResponse {
    pub backups: Vec<BackupInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteBackupResponse {
    pub deleted: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyRequest {
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyResponse {
    pub ok: bool,
}

// ============ 周报/月报日志统计 ============

/// 一条任务变更明细（用于周报/月报回顾）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportChange {
    pub id: String,
    pub entity_id: String,
    /// 变更时刻（RFC3339 UTC，来自 change.timestamp）
    pub timestamp: String,
    /// created | updated | completed | deleted | restored
    pub action: String,
    pub task_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory_id: Option<String>,
    pub priority: String,
    pub origin: String,
    /// 人类可读的字段变化摘要，如「状态 待办→已完成」
    pub changes: Vec<String>,
}

/// 某一天的汇总
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportDay {
    /// YYYY-MM-DD（按客户端时区）
    pub date: String,
    pub created: usize,
    pub updated: usize,
    pub completed: usize,
    pub deleted: usize,
    pub items: Vec<ReportChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportTotals {
    pub created: usize,
    pub updated: usize,
    pub completed: usize,
    pub deleted: usize,
    /// 涉及的不同任务数
    pub tasks: usize,
    pub active_days: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportResponse {
    pub start_date: String,
    pub end_date: String,
    pub totals: ReportTotals,
    pub days: Vec<ReportDay>,
    /// changes 表中最早的任务变更时刻（UTC），用于提示历史完整性
    pub earliest_log_at: Option<String>,
}

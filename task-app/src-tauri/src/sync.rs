//! WebDAV 同步引擎（纯 WebDAV、无后端）。
//!
//! ## 云端目录结构
//! ```text
//! <webdav>/<dir>/
//!   ├── changes/                     # 追加式变更日志（每设备独立文件，避免竞争）
//!   │     ├── devA-20261124T120000-12.json
//!   │     └── devB-20261124T120010-7.json
//!   ├── tasks.json                   # 快照（便于查看/备份）
//!   ├── directories.json
//!   ├── categories.json
//!   └── settings.json
//! ```
//!
//! ## 策略
//! - 推送：把本地未推送的变更写入一个新的变更文件（文件名唯一，追加不覆盖）
//! - 拉取：PROPFIND 列出 changes/，下载未见过的文件 → 按 LWW 合并落库
//! - 首次同步即新设备：按文件名时间顺序回放全部变更，重建完整状态
//! - 冲突：LWW（`updated_at` 较新者胜），冲突计数用于提示

use std::sync::Mutex;

use crate::db::Store;
use crate::models::*;
use crate::webdav::WebdavClient;

#[derive(Clone)]
pub struct SyncEngine {
    pub store: std::sync::Arc<Mutex<Store>>,
}

struct SyncState {
    device_id: String,
    last_pushed_seq: i64,
    seen_files: Vec<String>,
}

impl SyncEngine {
    pub fn new(store: std::sync::Arc<Mutex<Store>>) -> Self {
        Self { store }
    }

    fn load_state(&self) -> Result<SyncState, String> {
        let store = self.store.lock().unwrap();
        let device_id = match store.get_kv("device_id")? {
            Some(v) => v,
            None => {
                let v = uuid::Uuid::new_v4().to_string();
                store.set_kv("device_id", &v)?;
                v
            }
        };
        let last_pushed_seq = store
            .get_kv("last_pushed_seq")?
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        let seen_files = store
            .get_kv("sync_seen_files")?
            .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok())
            .unwrap_or_default();
        Ok(SyncState { device_id, last_pushed_seq, seen_files })
    }

    fn save_last_pushed(&self, seq: i64) -> Result<(), String> {
        self.store.lock().unwrap().set_kv("last_pushed_seq", &seq.to_string())
    }

    fn save_seen(&self, files: &[String]) -> Result<(), String> {
        let json = serde_json::to_string(files).map_err(|e| e.to_string())?;
        self.store.lock().unwrap().set_kv("sync_seen_files", &json)
    }

    /// 完整同步：先推后拉。返回统计。
    pub async fn sync(&self, cfg: &WebdavConfig) -> Result<SyncResult, String> {
        Self::ensure_remote_dirs(cfg).await?;
        let client = WebdavClient::new(cfg)?;

        let pushed = self.push(&client).await?;
        let (pulled, conflicts) = self.pull(&client).await?;
        self.write_snapshots(&client).await.ok();

        Ok(SyncResult {
            pulled,
            pushed,
            conflicts,
            last_sync_at: chrono::Utc::now().to_rfc3339(),
        })
    }

    /// 逐级确保远端目录存在：
    /// 1) 以 cfg.url 为根，逐段创建 cfg.dir（如 "task-app" → MKCOL /task-app）
    /// 2) 再在数据目录下创建 changes
    ///
    /// 之前只 MKCOL 了一层 changes，父目录不存在时服务端返回 409/404，
    /// 而错误又被吞掉，最终表现为 "PROPFIND changes 返回 404"。
    pub async fn ensure_remote_dirs(cfg: &WebdavConfig) -> Result<(), String> {
        let mut root_cfg = cfg.clone();
        root_cfg.dir = String::new();
        let root = WebdavClient::new(&root_cfg)?;

        let mut acc = String::new();
        for seg in cfg.dir.split('/').filter(|s| !s.trim().is_empty()) {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg.trim());
            root.mkcol(&acc)
                .await
                .map_err(|e| format!("创建数据目录「{acc}」失败：{e}"))?;
        }

        let base = WebdavClient::new(cfg)?;
        base.mkcol("changes")
            .await
            .map_err(|e| format!("创建 changes 目录失败：{e}"))?;
        Ok(())
    }

    /// 仅拉取（轮询时用，开销更小；目录不存在时视为无数据）
    pub async fn pull_only(&self, cfg: &WebdavConfig) -> Result<SyncResult, String> {
        let client = WebdavClient::new(cfg)?;
        let (pulled, conflicts) = self.pull(&client).await?;
        Ok(SyncResult {
            pulled,
            pushed: 0,
            conflicts,
            last_sync_at: chrono::Utc::now().to_rfc3339(),
        })
    }

    async fn push(&self, client: &WebdavClient) -> Result<usize, String> {
        let state = self.load_state()?;
        let changes = {
            let store = self.store.lock().unwrap();
            store.local_changes_since(state.last_pushed_seq)?
        };
        if changes.is_empty() {
            return Ok(0);
        }
        let max_seq = changes.iter().map(|c| c.seq).max().unwrap_or(state.last_pushed_seq);
        let ts = chrono::Utc::now().format("%Y%m%dT%H%M%S%3f").to_string();
        // 设备短 id，避免文件名过长
        let dev = &state.device_id[..8.min(state.device_id.len())];
        let file = format!("changes/{dev}-{ts}-{max_seq}.json");
        let body = serde_json::to_string(&changes).map_err(|e| e.to_string())?;
        client.put_text(&file, &body).await?;
        self.save_last_pushed(max_seq)?;
        Ok(changes.len())
    }

    async fn pull(&self, client: &WebdavClient) -> Result<(usize, usize), String> {
        let state = self.load_state()?;
        let mut files = client.list("changes").await?;
        files.sort(); // 文件名含时间戳，排序即时间顺序

        // 跳过"自己设备推送"的变更文件（文件名前缀 = deviceId 短 id），避免自回声
        let dev = &state.device_id[..8.min(state.device_id.len())].to_string();
        let unseen: Vec<String> = files
            .into_iter()
            .filter(|f| !state.seen_files.contains(f) && !f.starts_with(dev.as_str()))
            .collect();
        if unseen.is_empty() {
            return Ok((0, 0));
        }

        let mut applied_total = 0;
        let mut conflicts = 0;
        let mut seen = state.seen_files.clone();

        for name in unseen {
            let path = format!("changes/{name}");
            let Some(text) = client.get_text(&path).await? else {
                // 文件刚被清理/移动，标记为已见以避免反复重试
                seen.push(name);
                continue;
            };
            let Ok(changes) = serde_json::from_str::<Vec<ChangeLog>>(&text) else {
                seen.push(name);
                continue;
            };
            let (applied, file_conflicts) = {
                let store = self.store.lock().unwrap();
                store.apply_remote_changes(&changes)?
            };
            conflicts += file_conflicts;
            applied_total += applied;
            seen.push(name);
        }

        self.save_seen(&seen)?;
        Ok((applied_total, conflicts))
    }

    /// 写快照，便于人工查看与备份（非同步依赖）
    async fn write_snapshots(&self, client: &WebdavClient) -> Result<(), String> {
        let (tasks, dirs, cats, templates, settings) = {
            let store = self.store.lock().unwrap();
            (
                store.list_tasks()?,
                store.list_directories()?,
                store.list_categories()?,
                store.list_templates()?,
                store.get_settings()?,
            )
        };
        client.put_text("tasks.json", &serde_json::to_string_pretty(&tasks).unwrap()).await?;
        client.put_text("directories.json", &serde_json::to_string_pretty(&dirs).unwrap()).await?;
        client.put_text("categories.json", &serde_json::to_string_pretty(&cats).unwrap()).await?;
        client.put_text("templates.json", &serde_json::to_string_pretty(&templates).unwrap()).await?;
        // 快照不含密码
        let mut safe = settings;
        safe.webdav.password = String::new();
        client.put_text("settings.json", &serde_json::to_string_pretty(&safe).unwrap()).await?;
        Ok(())
    }

    /// 测试连接：逐步骤执行并返回报告，便于定位是建目录、写入还是读取失败
    pub async fn test_connection(cfg: &WebdavConfig) -> Result<String, String> {
        let mut lines: Vec<String> = Vec::new();

        // 1) 建目录（含多级）
        Self::ensure_remote_dirs(cfg)
            .await
            .map_err(|e| format!("初始化目录失败：{e}"))?;
        lines.push("✔ 目录已就绪（逐级创建成功）".into());

        let client = WebdavClient::new(cfg)?;

        // 2) 写入探针
        client
            .put_text("changes/_probe.json", "[]")
            .await
            .map_err(|e| format!("写入测试失败：{e}"))?;
        lines.push("✔ 可写入（PUT 成功）".into());

        // 3) 读回探针
        match client.get_text("changes/_probe.json").await {
            Ok(Some(_)) => lines.push("✔ 可读取（GET 成功）".into()),
            Ok(None) => return Err("写入后读取不到测试文件（服务器可能未真正持久化）".into()),
            Err(e) => return Err(format!("读取测试失败：{e}")),
        }

        // 4) 列举
        let files = client
            .list("changes")
            .await
            .map_err(|e| format!("列举目录失败：{e}"))?;
        lines.push(format!("✔ 可列举（changes 下 {} 个文件）", files.len()));

        Ok(lines.join("\n"))
    }
}
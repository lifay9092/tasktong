//! HTTP 单权威源同步引擎（与 sync-server API v1 对齐）。
//! WebDAV 引擎保留在 sync.rs 中作为 legacy。

use std::sync::{Arc, Mutex};

use reqwest::Client;
use tokio::sync::watch;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::Store;
use crate::{log_error, log_info, log_warn};
use crate::models::*;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HttpSyncConfig {
    pub base_url: String,
    pub token: String,
    #[serde(default)]
    pub insecure: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpSyncResult {
    pub applied: usize,
    pub pulled: usize,
    pub server_rev: i64,
    pub conflicts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupInfo {
    pub name: String,
    pub size: i64,
    pub created_at: String,
}

#[derive(Clone)]
pub struct HttpSyncEngine {
    pub store: Arc<Mutex<Store>>,
}

impl HttpSyncEngine {
    pub fn new(store: Arc<Mutex<Store>>) -> Self {
        Self { store }
    }

    fn client(cfg: &HttpSyncConfig) -> Result<Client, String> {
        let mut b = Client::builder().timeout(std::time::Duration::from_secs(30));
        if cfg.insecure {
            b = b.danger_accept_invalid_certs(true);
        }
        b.build().map_err(|e| {
            log_error!("http", "创建 HTTP 客户端失败: {e}");
            e.to_string()
        })
    }

    /// 读取错误响应体（截断到 500 字符）并计入日志，便于定位服务端返回的具体错误。
    async fn error_body(resp: reqwest::Response) -> String {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let body: String = body.chars().take(500).collect();
        format!("HTTP {} body={}", status, body)
    }

    fn url(cfg: &HttpSyncConfig, path: &str) -> String {
        format!("{}/{}", cfg.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
    }

    pub async fn test_connection(cfg: &HttpSyncConfig) -> Result<String, String> {
        log_info!("http", "测试连接：GET {} /health", cfg.base_url);
        let client = Self::client(cfg)?;
        let health: Value = client
            .get(Self::url(cfg, "health"))
            .send().await.map_err(|e| {
                log_error!("http", "连接健康检查失败: {e}");
                format!("连接健康检查失败: {e}")
            })?
            .json().await.map_err(|e| {
                log_error!("http", "健康检查响应解析失败: {e}");
                e.to_string()
            })?;
        let verify: Value = client
            .post(Self::url(cfg, "v1/auth/verify"))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .json(&json!({"token": cfg.token}))
            .send().await.map_err(|e| {
                log_error!("http", "验证 token 请求失败: {e}");
                format!("验证 token 失败: {e}")
            })?
            .json().await.map_err(|e| {
                log_error!("http", "token 验证响应解析失败: {e}");
                e.to_string()
            })?;
        if verify.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            log_error!("http", "token 验证失败：服务端返回 ok != true");
            return Err("token 验证失败".into());
        }
        log_info!("http", "连接测试成功");
        Ok(format!("连接成功 ✔ 服务端 rev={}", health.get("rev").map(|v| v.to_string()).unwrap_or_default()))
    }

    /// 首次接入：全量快照覆盖本地缓存。
    pub async fn bootstrap(&self, cfg: &HttpSyncConfig) -> Result<usize, String> {
        let client = Self::client(cfg)?;
        let resp = client
            .get(Self::url(cfg, "v1/snapshot"))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .send().await.map_err(|e| {
                log_error!("http", "拉取快照请求失败: {e}");
                e.to_string()
            })?;
        if !resp.status().is_success() {
            let detail = Self::error_body(resp).await;
            log_error!("http", "拉取快照失败: {detail}");
            return Err(format!("拉取快照返回 {detail}"));
        }
        let data: Value = resp.json().await.map_err(|e| {
            log_error!("http", "快照响应解析失败: {e}");
            e.to_string()
        })?;
        let parse = |key: &str| -> Result<Vec<Value>, String> {
            Ok(data.get(key).and_then(|v| v.as_array()).cloned().unwrap_or_default())
        };
        let tasks: Vec<Task> = parse("tasks")?.iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok()).collect();
        let dirs: Vec<Directory> = parse("directories")?.iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok()).collect();
        let cats: Vec<Category> = parse("categories")?.iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok()).collect();
        let tpls: Vec<Template> = parse("templates")?.iter()
            .filter_map(|v| serde_json::from_value(v.clone()).ok()).collect();
        let rev = data.get("server_rev").and_then(|v| v.as_i64()).unwrap_or(0);
        let n = tasks.len() + dirs.len() + cats.len() + tpls.len();
        let store = self.store.lock().unwrap();
        store.replace_snapshot(&tasks, &dirs, &cats, &tpls, rev)?;
        Ok(n)
    }

    /// 把本地缓存（原 WebDAV 时代数据）全量导入服务端，保留原 ID。
    pub async fn import_local_data(&self, cfg: &HttpSyncConfig) -> Result<usize, String> {
        let client = Self::client(cfg)?;
        let (tasks, dirs, cats, tpls) = {
            let store = self.store.lock().unwrap();
            (
                store.list_tasks()?,
                store.list_directories()?,
                store.list_categories()?,
                store.list_templates()?,
            )
        };
        let body = json!({
            "tasks": tasks,
            "directories": dirs,
            "categories": cats,
            "templates": tpls,
        });
        let resp = client.post(Self::url(cfg, "v1/import"))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .json(&body)
            .send().await.map_err(|e| {
                log_error!("http", "导入请求失败: {e}");
                e.to_string()
            })?;
        if !resp.status().is_success() {
            let detail = Self::error_body(resp).await;
            log_error!("http", "导入失败: {detail}");
            return Err(format!("导入返回 {detail}"));
        }
        let data: Value = resp.json().await.map_err(|e| {
            log_error!("http", "导入响应解析失败: {e}");
            e.to_string()
        })?;
        let imported = data.get("imported").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let rev = data.get("server_rev").and_then(|v| v.as_i64()).unwrap_or(0);
        self.store.lock().unwrap().set_server_rev(rev)?;
        Ok(imported)
    }

    /// SSE 实时监听：收到 change 事件时通过 watch 通道通知（rev）。
    /// 断线自动重连；[stop] 收到 true 时退出。
    pub async fn listen_events(
        &self,
        cfg: HttpSyncConfig,
        rev_tx: watch::Sender<i64>,
        mut stop: watch::Receiver<bool>,
    ) {
        loop {
            if *stop.borrow() || stop.changed().await.is_err() { break; }
            let since = match self.store.lock().unwrap().server_rev() {
                Ok(v) => v,
                Err(e) => { log_error!("http", "SSE 读取 server_rev 失败: {e}"); 0 }
            };
            let url = Self::url(&cfg, &format!("v1/events?since={since}"));
            let client = match Self::client(&cfg) { Ok(c) => c, Err(e) => {
                log_error!("http", "SSE 创建客户端失败: {e}");
                tokio::time::sleep(std::time::Duration::from_secs(5)).await; continue;
            }};
            let resp = client.get(&url)
                .header("Authorization", format!("Bearer {}", cfg.token))
                .header("Accept", "text/event-stream")
                .send().await;
            let resp = match resp {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    let detail = Self::error_body(r).await;
                    log_warn!("http", "SSE 连接失败: {detail}；5 秒后重连");
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await; continue;
                }
                Err(e) => {
                    log_warn!("http", "SSE 连接异常: {e}；5 秒后重连");
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await; continue;
                }
            };
            log_info!("http", "SSE 已连接，since={since}");
            let mut stream = resp.bytes_stream();
            let mut buf = String::new();
            let mut event = String::new();
            loop {
                tokio::select! {
                    _ = stop.changed() => { if *stop.borrow() { return; } }
                    chunk = stream.next() => {
                        let Some(chunk) = chunk else {
                            log_warn!("http", "SSE 连接已断开；5 秒后重连");
                            break;
                        };
                        let bytes = match chunk {
                            Ok(b) => b,
                            Err(e) => { log_warn!("http", "SSE 流读取异常: {e}；5 秒后重连"); break; }
                        };
                        buf.push_str(&String::from_utf8_lossy(&bytes));
                        while let Some(pos) = buf.find('\n') {
                            let line: String = buf.drain(..=pos).collect();
                            let line = line.trim();
                            if let Some(name) = line.strip_prefix("event:") { event = name.trim().to_string(); }
                            else if let Some(data) = line.strip_prefix("data:") {
                                if event == "change" {
                                    if let Ok(v) = serde_json::from_str::<Value>(data.trim()) {
                                        let rev = v.get("rev").and_then(|x| x.as_i64()).unwrap_or(0);
                                        if rev > 0 { let _ = rev_tx.send(rev); }
                                    }
                                }
                                event.clear();
                            } else if line.is_empty() { event.clear(); }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
    }

    /// 一次完整同步：先推后拉。
    pub async fn sync(&self, cfg: &HttpSyncConfig) -> Result<HttpSyncResult, String> {
        let client = Self::client(cfg)?;
        let auth = format!("Bearer {}", cfg.token);

        // ---- 推送 ----
        let (device_id, pending) = {
            let store = self.store.lock().unwrap();
            let seq = store.last_pushed_seq()?;
            (store.get_kv("device_id")?.unwrap_or_default(), store.local_changes_since(seq)?)
        };
        let mut pushed = 0usize;
        let mut conflicts = 0usize;
        let mut server_rev = {
            let store = self.store.lock().unwrap();
            store.server_rev()?
        };
        if !pending.is_empty() {
            let mut changes = Vec::new();
            for c in &pending {
                let base_rev = {
                    let store = self.store.lock().unwrap();
                    store.entity_rev(&c.entity_type.to_string(), &c.entity_id)?
                };
                changes.push(json!({
                    "id": c.id,
                    "entity_type": c.entity_type,
                    "entity_id": c.entity_id,
                    "op": c.op,
                    "base_rev": base_rev,
                    "payload": c.payload,
                    "timestamp": c.timestamp,
                }));
            }
            let push_url = Self::url(cfg, "v1/sync");
            log_info!("http", "推送 {} 条变更 → {}", pending.len(), push_url);
            let resp = client
                .post(&push_url)
                .header("Authorization", &auth)
                .json(&json!({"device_id": device_id, "changes": changes}))
                .send().await.map_err(|e| {
                    log_error!("http", "推送请求失败: {e}");
                    e.to_string()
                })?;
            let push_status = resp.status();
            if !push_status.is_success() {
                log_error!("http", "推送返回 HTTP {push_status}");
                return Err(format!("推送返回 {push_status}"));
            }
            let data: Value = resp.json().await.map_err(|e| {
                log_error!("http", "推送响应解析失败: {e}");
                e.to_string()
            })?;
            pushed = data.get("applied").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            server_rev = data.get("server_rev").and_then(|v| v.as_i64()).unwrap_or(server_rev);
            conflicts = data.get("conflicts").and_then(|v| v.as_array())
                .map(|a| a.len()).unwrap_or(0);
            log_info!("http", "推送结果：成功={pushed} 冲突={conflicts} server_rev={server_rev}");
            // 服务端冲突：记录被覆盖的本地版本
            if let Some(cs) = data.get("conflicts").and_then(|v| v.as_array()) {
                for c in cs {
                    let entity_id = c.get("entity_id").and_then(|v| v.as_str()).unwrap_or("");
                    let entity_type = c.get("entity_type").and_then(|v| v.as_str()).unwrap_or("task");
                    let server_rev = c.get("server_rev").and_then(|v| v.as_i64()).unwrap_or(0);
                    log_warn!("sync", "冲突：type={entity_type} id={entity_id} server_rev={server_rev} reason={}",
                        c.get("reason").and_then(|v| v.as_str()).unwrap_or(""));
                    let local = {
                        let store = self.store.lock().unwrap();
                        store.get_task(entity_id).ok().flatten()
                    };
                    if let Some(task) = local {
                        if let Ok(local_json) = serde_json::to_string(&task) {
                            let store = self.store.lock().unwrap();
                            let remote = c.get("server_payload").map(|v| v.to_string()).unwrap_or_default();
                            let _ = store.save_http_conflict(entity_type, entity_id, &local_json, &remote, server_rev);
                        }
                    }
                }
            }
            // 更新本地游标与每个实体的 base_rev
            // 关键：必须按服务端返回的"实体级 rev"逐条设置，不能用全局 server_rev。
            // 批量推送时每条变更的实体 rev 不同，用全局值会导致后续推送 base_rev 偏大，
            // 被服务端判为冲突且无法收敛（用户解决冲突后再次同步仍冲突）。
            let max_seq = pending.iter().map(|c| c.seq).max().unwrap_or(0);
            let store = self.store.lock().unwrap();
            store.set_kv("last_pushed_seq", &max_seq.to_string())?;
            store.set_server_rev(server_rev)?;
            match data.get("applied_revs") {
                Some(Value::Array(list)) => {
                    // 新服务端：按实体级 rev 精确设置（批量推送时各实体 rev 不同）
                    for item in list {
                        let entity_type = item.get("entity_type").and_then(|v| v.as_str()).unwrap_or("task");
                        let entity_id = item.get("entity_id").and_then(|v| v.as_str()).unwrap_or("");
                        let rev = item.get("rev").and_then(|v| v.as_i64()).unwrap_or(0);
                        if rev > 0 {
                            store.set_entity_rev(entity_type, entity_id, rev)?;
                        }
                    }
                    // 冲突实体不在 applied_revs 中，其 base_rev 保持推送前的值
                }
                _ => {
                    // 兼容旧服务端（未返回 applied_revs）：退化为全局 rev，
                    // 但至少跳过冲突实体，避免错误 base_rev 在冲突后进一步放大。
                    let conflict_keys: Vec<(&str, &str)> = data.get("conflicts")
                        .and_then(|v| v.as_array())
                        .map(|arr| arr.iter().map(|c| (
                            c.get("entity_type").and_then(|v| v.as_str()).unwrap_or("task"),
                            c.get("entity_id").and_then(|v| v.as_str()).unwrap_or(""),
                        )).collect())
                        .unwrap_or_default();
                    for c in &pending {
                        let t = c.entity_type.to_string();
                        let is_conflict = conflict_keys.iter()
                            .any(|(ct, id)| ct == &t && id == &c.entity_id);
                        if !is_conflict {
                            store.set_entity_rev(&t, &c.entity_id, server_rev)?;
                        }
                    }
                }
            }
        }

        // ---- 拉取 ----
        let since = {
            let store = self.store.lock().unwrap();
            store.server_rev()?
        };
        let pull_url = Self::url(cfg, &format!("v1/sync?since={since}&limit=500"));
        let resp = client
            .get(&pull_url)
            .header("Authorization", &auth)
            .send().await.map_err(|e| {
                log_error!("http", "拉取请求失败: {e}");
                e.to_string()
            })?;
        let pull_status = resp.status();
        if !pull_status.is_success() {
            log_error!("http", "拉取返回 HTTP {pull_status}");
            return Err(format!("拉取返回 {pull_status}"));
        }
        let data: Value = resp.json().await.map_err(|e| {
            log_error!("http", "拉取响应解析失败: {e}");
            e.to_string()
        })?;
        let changes = data.get("changes").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let next_rev = data.get("next_rev").and_then(|v| v.as_i64()).unwrap_or(since);
        log_info!("http", "拉取结果：{} 条变更，since={since} → next_rev={next_rev}", changes.len());
        let pulled = {
            let store = self.store.lock().unwrap();
            store.apply_server_changes(&changes, next_rev)?
        };

        Ok(HttpSyncResult { applied: pushed, pulled, server_rev: next_rev, conflicts })
    }

    /// 周报/月报统计：请求服务端 /v1/report（全端共享的权威变更时间线）。
    pub async fn report(
        cfg: &HttpSyncConfig,
        start: &str,
        end: &str,
        tz_offset_minutes: i32,
        category_id: Option<&str>,
        directory_id: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<ReportResponse, String> {
        let mut url = reqwest::Url::parse(&Self::url(cfg, "v1/report")).map_err(|e| e.to_string())?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("start", start);
            q.append_pair("end", end);
            q.append_pair("tz_offset_minutes", &tz_offset_minutes.to_string());
            if let Some(c) = category_id.filter(|s| !s.is_empty()) {
                q.append_pair("category_id", c);
            }
            if let Some(d) = directory_id.filter(|s| !s.is_empty()) {
                q.append_pair("directory_id", d);
            }
            if let Some(k) = keyword.filter(|s| !s.is_empty()) {
                q.append_pair("keyword", k);
            }
        }
        let resp = Self::client(cfg)?
            .get(url)
            .header("Authorization", format!("Bearer {}", cfg.token))
            .send()
            .await
            .map_err(|e| format!("请求周报统计失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(Self::error_body(resp).await);
        }
        let mut data: Value = resp.json().await.map_err(|e| e.to_string())?;
        if let Some(obj) = data.as_object_mut() {
            obj.insert("source".into(), json!("http"));
        }
        serde_json::from_value(data).map_err(|e| format!("解析周报统计失败: {e}"))
    }

    pub async fn list_backups(cfg: &HttpSyncConfig) -> Result<Vec<BackupInfo>, String> {
        let resp = Self::client(cfg)?
            .get(Self::url(cfg, "v1/backups"))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .send()
            .await
            .map_err(|e| { log_error!("backup", "获取备份列表请求失败: {e}"); e.to_string() })?;
        if !resp.status().is_success() {
            let detail = Self::error_body(resp).await;
            log_error!("backup", "获取备份列表失败: {detail}");
            return Err(format!("获取备份列表返回 {detail}"));
        }
        let data: Value = resp.json().await.map_err(|e| {
            log_error!("backup", "备份列表响应解析失败: {e}"); e.to_string()
        })?;
        let backups = data.get("backups").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        serde_json::from_value(Value::Array(backups)).map_err(|e| {
            log_error!("backup", "备份列表反序列化失败: {e}"); e.to_string()
        })
    }

    pub async fn create_backup(cfg: &HttpSyncConfig) -> Result<BackupInfo, String> {
        let resp = Self::client(cfg)?
            .post(Self::url(cfg, "v1/backups"))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .send()
            .await
            .map_err(|e| { log_error!("backup", "立即备份请求失败: {e}"); e.to_string() })?;
        if !resp.status().is_success() {
            let detail = Self::error_body(resp).await;
            log_error!("backup", "立即备份失败: {detail}");
            return Err(format!("立即备份返回 {detail}"));
        }
        resp.json::<BackupInfo>().await.map_err(|e| {
            log_error!("backup", "备份响应解析失败: {e}"); e.to_string()
        })
    }

    pub async fn delete_backup(cfg: &HttpSyncConfig, name: &str) -> Result<(), String> {
        let resp = Self::client(cfg)?
            .delete(Self::url(cfg, &format!("v1/backups/{}", name)))
            .header("Authorization", format!("Bearer {}", cfg.token))
            .send()
            .await
            .map_err(|e| { log_error!("backup", "删除备份请求失败: {e}"); e.to_string() })?;
        if !resp.status().is_success() {
            let detail = Self::error_body(resp).await;
            log_error!("backup", "删除备份 {} 失败: {}", name, detail);
            return Err(format!("删除备份返回 {detail}"));
        }
        Ok(())
    }
}


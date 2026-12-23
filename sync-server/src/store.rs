//! SQLite 权威存储层。
//! - `entities`：每个实体当前状态 + 版本号 rev
//! - `changes`：追加式变更日志（rev 全局单调递增）
//! - `kv`：全局游标等状态
//! 推送在单个事务内完成：校验 base_rev → 分配 rev → 写实体 + 写变更。

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::models::*;

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("打开数据库失败: {e}"))?;
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS entities (
                entity_type TEXT NOT NULL,
                entity_id   TEXT NOT NULL,
                rev         INTEGER NOT NULL,
                deleted     INTEGER NOT NULL DEFAULT 0,
                data        TEXT NOT NULL,
                PRIMARY KEY (entity_type, entity_id)
            );
            CREATE TABLE IF NOT EXISTS changes (
                rev         INTEGER PRIMARY KEY AUTOINCREMENT,
                id          TEXT NOT NULL UNIQUE,
                entity_type TEXT NOT NULL,
                entity_id   TEXT NOT NULL,
                op          TEXT NOT NULL,
                payload     TEXT NOT NULL,
                timestamp   TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_changes_entity ON changes(entity_type, entity_id);
            CREATE TABLE IF NOT EXISTS kv (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            INSERT OR IGNORE INTO kv(key, value) VALUES ('server_rev', '0');
            "#,
        )
        .map_err(|e| format!("建表失败: {e}"))?;
        Ok(Self { conn })
    }

    /// 生成一致性快照到 target 路径（VACUUM INTO）。调用方需持有 Store 写锁，避免与写入并发。
    pub fn vacuum_into(&self, target: &Path) -> Result<(), String> {
        // SQLite 字符串字面量中单引号需转义为两个单引号
        let target_str = target.to_string_lossy().replace('\'', "''");
        self.conn
            .execute_batch(&format!("VACUUM INTO '{target_str}'"))
            .map_err(|e| format!("VACUUM INTO 失败: {e}"))
    }

    /// 打开内存库（测试用）
    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        conn.execute_batch(
            r#"
            CREATE TABLE entities (entity_type TEXT NOT NULL, entity_id TEXT NOT NULL,
                rev INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0, data TEXT NOT NULL,
                PRIMARY KEY (entity_type, entity_id));
            CREATE TABLE changes (rev INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
                entity_type TEXT NOT NULL, entity_id TEXT NOT NULL, op TEXT NOT NULL,
                payload TEXT NOT NULL, timestamp TEXT NOT NULL);
            CREATE INDEX idx_changes_entity ON changes(entity_type, entity_id);
            CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT OR IGNORE INTO kv(key, value) VALUES ('server_rev', '0');
            "#,
        )
        .map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    pub fn server_rev(&self) -> Result<i64, String> {
        self.conn
            .query_row("SELECT value FROM kv WHERE key = 'server_rev'", [], |r| r.get::<_, String>(0))
            .and_then(|s| s.parse::<i64>().map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))))
            .map_err(|e| e.to_string())
    }

    fn entity_rev(&self, entity_type: &str, entity_id: &str) -> Result<Option<i64>, String> {
        self.conn
            .query_row(
                "SELECT rev FROM entities WHERE entity_type = ?1 AND entity_id = ?2",
                params![entity_type, entity_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())
    }


    /// 拉取：since 之后的变更，按 rev 升序。
    pub fn pull(&self, since: i64, limit: i64) -> Result<PullResponse, String> {
        let limit = limit.clamp(1, 1000);
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, rev, entity_type, entity_id, op, payload, timestamp
                 FROM changes WHERE rev > ?1 ORDER BY rev ASC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![since, limit], |r| {
                Ok(OutgoingChange {
                    id: r.get(0)?,
                    rev: r.get(1)?,
                    entity_type: r.get::<_, String>(2)?.parse().unwrap_or(EntityType::Task),
                    entity_id: r.get(3)?,
                    op: r.get::<_, String>(4)?.parse().unwrap_or(ChangeOp::Update),
                    payload: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or(serde_json::Value::Null),
                    timestamp: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut changes = Vec::new();
        for row in rows {
            changes.push(row.map_err(|e| e.to_string())?);
        }
        let has_more = changes.len() as i64 == limit;
        let next_rev = changes.last().map(|c| c.rev).unwrap_or(since);
        Ok(PullResponse {
            changes,
            next_rev,
            has_more,
            server_time: now_iso(),
        })
    }

    /// 推送：单事务，校验 base_rev，分配 rev，写实体与变更日志。
    pub fn push(&mut self, req: &PushRequest) -> Result<PushResponse, String> {
        let tx = self.conn.transaction().map_err(|e| e.to_string())?;
        let mut server_rev = tx
            .query_row("SELECT value FROM kv WHERE key = 'server_rev'", [], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .parse::<i64>()
            .map_err(|e| e.to_string())?;

        let mut applied = 0usize;
        let mut conflicts = Vec::new();
        let mut applied_revs = Vec::new();

        for c in &req.changes {
            // 幂等：变更 id 已存在则跳过
            let exists: Option<i64> = tx
                .query_row("SELECT rev FROM changes WHERE id = ?1", params![c.id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            if exists.is_some() {
                applied += 1;
                continue;
            }

            let type_str = c.entity_type.to_string();
            let current_rev = tx
                .query_row(
                    "SELECT rev FROM entities WHERE entity_type = ?1 AND entity_id = ?2",
                    params![type_str, c.entity_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;

            // 并发检测：客户端 base_rev 落后于服务端 → 冲突
            if current_rev.unwrap_or(0) != c.base_rev {
                let payload: Option<String> = tx
                    .query_row(
                        "SELECT data FROM entities WHERE entity_type = ?1 AND entity_id = ?2",
                        params![type_str, c.entity_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
                conflicts.push(ConflictInfo {
                    id: c.id.clone(),
                    entity_type: c.entity_type.clone(),
                    entity_id: c.entity_id.clone(),
                    reason: "base_rev_mismatch".into(),
                    server_payload: payload
                        .and_then(|s| serde_json::from_str(&s).ok())
                        .unwrap_or(serde_json::Value::Null),
                    server_rev: current_rev.unwrap_or(0),
                });
                continue;
            }

            server_rev += 1;
            let deleted = matches!(c.op, ChangeOp::Delete)
                || c.payload.get("deleted").and_then(|v| v.as_bool()).unwrap_or(false);
            let data = c.payload.to_string();
            let op_str = c.op.to_string();

            tx.execute(
                "INSERT INTO entities (entity_type, entity_id, rev, deleted, data)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(entity_type, entity_id) DO UPDATE SET
                    rev=excluded.rev, deleted=excluded.deleted, data=excluded.data",
                params![type_str, c.entity_id, server_rev, deleted as i32, data],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO changes (id, rev, entity_type, entity_id, op, payload, timestamp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![c.id, server_rev, type_str, c.entity_id, op_str, data, c.timestamp],
            )
            .map_err(|e| e.to_string())?;
            applied += 1;
            applied_revs.push(AppliedRev {
                change_id: c.id.clone(),
                entity_type: c.entity_type.clone(),
                entity_id: c.entity_id.clone(),
                rev: server_rev,
            });
        }

        tx.execute(
            "UPDATE kv SET value = ?1 WHERE key = 'server_rev'",
            params![server_rev.to_string()],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;

        Ok(PushResponse { applied, server_rev, conflicts, applied_revs })
    }

    /// 周报/月报统计：委托 report 模块基于 changes 表聚合
    pub fn report(
        &self,
        start_date: &str,
        end_date: &str,
        tz_offset_minutes: i32,
        category_id: Option<&str>,
        directory_id: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<crate::models::ReportResponse, String> {
        crate::report::query_report(
            &self.conn,
            start_date,
            end_date,
            tz_offset_minutes,
            category_id,
            directory_id,
            keyword,
        )
    }

    /// 全量快照（按类型序列化 entities.data）。
    pub fn snapshot(&self) -> Result<SnapshotResponse, String> {
        let mut out = SnapshotResponse {
            tasks: vec![],
            directories: vec![],
            categories: vec![],
            templates: vec![],
            server_rev: self.server_rev()?,
        };
        let mut stmt = self
            .conn
            .prepare("SELECT entity_type, data FROM entities WHERE deleted = 0 ORDER BY entity_type, entity_id")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (t, data) = row.map_err(|e| e.to_string())?;
            let value: serde_json::Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
            match t.as_str() {
                "task" => out.tasks.push(value),
                "directory" => out.directories.push(value),
                "category" => out.categories.push(value),
                "template" => out.templates.push(value),
                _ => {}
            }
        }
        Ok(out)
    }

    /// 从 WebDAV 快照导入（保留原 id，幂等）。
    pub fn import(&mut self, req: &ImportRequest) -> Result<ImportResponse, String> {
        let groups = [
            (EntityType::Task, &req.tasks),
            (EntityType::Directory, &req.directories),
            (EntityType::Category, &req.categories),
            (EntityType::Template, &req.templates),
        ];
        let mut imported = 0usize;
        for (entity_type, items) in groups {
            let type_str = entity_type.to_string();
            for item in items {
                let entity_id = item
                    .get("id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| "导入实体缺少 id 字段".to_string())?
                    .to_string();
                // 已存在则跳过（幂等）
                if self.entity_rev(&type_str, &entity_id)?.is_some() {
                    continue;
                }
                let change = IncomingChange {
                    id: uuid::Uuid::new_v4().to_string(),
                    entity_type: entity_type.clone(),
                    entity_id: entity_id.clone(),
                    op: ChangeOp::Add,
                    base_rev: 0,
                    payload: item.clone(),
                    timestamp: now_iso(),
                };
                let result = self.push(&PushRequest {
                    device_id: "import".into(),
                    changes: vec![change],
                })?;
                if result.conflicts.is_empty() {
                    imported += 1;
                }
            }
        }
        Ok(ImportResponse { imported, server_rev: self.server_rev()? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn change(id: &str, entity_id: &str, base_rev: i64, name: &str) -> IncomingChange {
        IncomingChange {
            id: id.into(),
            entity_type: EntityType::Task,
            entity_id: entity_id.into(),
            op: ChangeOp::Update,
            base_rev,
            payload: json!({"id": entity_id, "name": name, "updated_at": "2026-11-29T00:00:00Z"}),
            timestamp: now_iso(),
        }
    }

    #[test]
    fn push_assigns_monotonic_rev_and_pull_by_cursor() {
        let mut store = Store::open_in_memory().unwrap();
        let r = store.push(&PushRequest {
            device_id: "d1".into(),
            changes: vec![change("c1", "t1", 0, "A"), change("c2", "t2", 0, "B")],
        }).unwrap();
        assert_eq!(r.applied, 2);
        assert_eq!(r.server_rev, 2);
        assert!(r.conflicts.is_empty());

        let pulled = store.pull(0, 500).unwrap();
        assert_eq!(pulled.changes.len(), 2);
        assert_eq!(pulled.changes[0].rev, 1);
        assert_eq!(pulled.changes[1].rev, 2);
        assert_eq!(pulled.next_rev, 2);
        assert!(!pulled.has_more);

        let empty = store.pull(2, 500).unwrap();
        assert!(empty.changes.is_empty());
        assert_eq!(empty.next_rev, 2);
    }

    #[test]
    fn duplicate_change_id_is_idempotent() {
        let mut store = Store::open_in_memory().unwrap();
        let c = change("same-id", "t1", 0, "A");
        let r1 = store.push(&PushRequest { device_id: "d1".into(), changes: vec![c.clone()] }).unwrap();
        let r2 = store.push(&PushRequest { device_id: "d1".into(), changes: vec![c] }).unwrap();
        assert_eq!(r1.applied, 1);
        assert_eq!(r2.applied, 1);
        assert_eq!(r1.server_rev, 1);
        assert_eq!(r2.server_rev, 1, "重复变更不应分配新 rev");
        assert_eq!(store.pull(0, 500).unwrap().changes.len(), 1);
    }

    #[test]
    fn stale_base_rev_is_conflict_not_overwrite() {
        let mut store = Store::open_in_memory().unwrap();
        store.push(&PushRequest {
            device_id: "d1".into(),
            changes: vec![change("c1", "t1", 0, "server")],
        }).unwrap();
        // 客户端拿着旧版本 rev=0 修改，服务端已是 rev=1
        let r = store.push(&PushRequest {
            device_id: "d2".into(),
            changes: vec![change("c2", "t1", 0, "stale-client")],
        }).unwrap();
        assert_eq!(r.applied, 0);
        assert_eq!(r.conflicts.len(), 1);
        assert_eq!(r.conflicts[0].reason, "base_rev_mismatch");
        assert_eq!(r.conflicts[0].server_rev, 1);
        assert_eq!(r.conflicts[0].server_payload["name"], "server");
        // 服务端数据未被覆盖
        let snap = store.snapshot().unwrap();
        assert_eq!(snap.tasks[0]["name"], "server");
    }

    #[test]
    fn correct_base_rev_updates_entity() {
        let mut store = Store::open_in_memory().unwrap();
        store.push(&PushRequest { device_id: "d1".into(), changes: vec![change("c1", "t1", 0, "v1")] }).unwrap();
        let r = store.push(&PushRequest {
            device_id: "d1".into(),
            changes: vec![change("c2", "t1", 1, "v2")],
        }).unwrap();
        assert_eq!(r.applied, 1);
        assert!(r.conflicts.is_empty());
        assert_eq!(r.server_rev, 2);
        let snap = store.snapshot().unwrap();
        assert_eq!(snap.tasks.len(), 1, "同一实体只应有一条");
        assert_eq!(snap.tasks[0]["name"], "v2");
    }

    #[test]
    fn delete_marks_entity_deleted_and_excluded_from_snapshot() {
        let mut store = Store::open_in_memory().unwrap();
        store.push(&PushRequest { device_id: "d1".into(), changes: vec![change("c1", "t1", 0, "A")] }).unwrap();
        let mut del = change("c2", "t1", 1, "A");
        del.op = ChangeOp::Delete;
        del.payload = json!({"id": "t1", "name": "A", "deleted": true});
        store.push(&PushRequest { device_id: "d1".into(), changes: vec![del] }).unwrap();
        let snap = store.snapshot().unwrap();
        assert!(snap.tasks.is_empty(), "软删除实体不进快照");
        assert_eq!(store.pull(0, 500).unwrap().changes.len(), 2, "删除变更仍在日志中可供其他端应用");
    }

    #[test]
    fn import_is_idempotent_and_preserves_ids() {
        let mut store = Store::open_in_memory().unwrap();
        let req = ImportRequest {
            tasks: vec![json!({"id": "orig-1", "name": "导入任务"})],
            ..Default::default()
        };
        let r1 = store.import(&req).unwrap();
        let r2 = store.import(&req).unwrap();
        assert_eq!(r1.imported, 1);
        assert_eq!(r2.imported, 0, "重复导入应跳过");
        let snap = store.snapshot().unwrap();
        assert_eq!(snap.tasks.len(), 1);
        assert_eq!(snap.tasks[0]["id"], "orig-1");
    }

    #[test]
    fn pull_limit_and_has_more() {
        let mut store = Store::open_in_memory().unwrap();
        let changes: Vec<_> = (0..5).map(|i| change(&format!("c{i}"), &format!("t{i}"), 0, "A")).collect();
        store.push(&PushRequest { device_id: "d1".into(), changes }).unwrap();
        let p1 = store.pull(0, 2).unwrap();
        assert_eq!(p1.changes.len(), 2);
        assert!(p1.has_more);
        assert_eq!(p1.next_rev, 2);
        let p2 = store.pull(p1.next_rev, 2).unwrap();
        assert_eq!(p2.changes[0].rev, 3);
        let p3 = store.pull(p2.next_rev, 2).unwrap();
        assert_eq!(p3.changes[0].rev, 5);
        assert!(!p3.has_more);
    }

    /// 批量推送时每条变更返回各自的实体级 rev（不是全局 server_rev）
    #[test]
    fn push_returns_per_entity_revs() {
        let mut store = Store::open_in_memory().unwrap();
        let changes = vec![
            change("c1", "t1", 0, "A"),
            change("c2", "t2", 0, "B"),
            change("c3", "t1", 1, "A2"),
        ];
        let resp = store.push(&PushRequest { device_id: "d1".into(), changes }).unwrap();
        assert_eq!(resp.server_rev, 3);
        assert_eq!(resp.applied_revs.len(), 3);
        assert_eq!(resp.applied_revs[0].rev, 1);
        assert_eq!(resp.applied_revs[1].rev, 2);
        assert_eq!(resp.applied_revs[2].rev, 3);
        assert_eq!(resp.applied_revs[0].entity_id, "t1");
    }

    /// base_rev 偏大时判冲突且不分配新 rev，也不出现在 applied_revs 中
    #[test]
    fn push_conflict_excludes_applied_rev() {
        let mut store = Store::open_in_memory().unwrap();
        store.push(&PushRequest {
            device_id: "d1".into(),
            changes: vec![change("c1", "t1", 0, "A")],
        }).unwrap();
        let resp = store.push(&PushRequest {
            device_id: "d1".into(),
            changes: vec![change("c2", "t1", 5, "A2")], // base_rev 偏大
        }).unwrap();
        assert_eq!(resp.applied, 0);
        assert_eq!(resp.conflicts.len(), 1);
        assert_eq!(resp.conflicts[0].server_rev, 1);
        assert!(resp.applied_revs.is_empty());
    }
}

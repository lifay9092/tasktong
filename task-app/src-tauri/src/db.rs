//! SQLite 本地存储层。
//!
//! 设计思路：
//! - 每类实体一张表，实体完整内容以 JSON 存 `data` 列（字段扩展无需改表）
//! - 同时把高频查询/索引字段（id / updated_at / deleted / directory_id ...）单独建列
//! - `change_logs` 表记录所有变更，配合全局自增 `seq` 支持增量同步
//! - `sync_state` 记录本轮已同步到的 seq，实现"只拉新变更"

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::models::*;

pub struct Store {
    conn: Mutex<Connection>,
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

impl Store {
    /// 打开（或创建）指定路径的数据库，并完成建表/迁移。
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("打开数据库失败: {e}"))?;
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.pragma_update(None, "foreign_keys", "ON").ok();
        let store = Self { conn: Mutex::new(conn) };
        store.migrate()?;
        Ok(store)
    }

    /// 周报/月报统计（WebDAV legacy 模式，从本地 change_logs 聚合）
    pub fn report_local(
        &self,
        start_date: &str,
        end_date: &str,
        tz_offset_minutes: i32,
        category_id: Option<&str>,
        directory_id: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<crate::models::ReportResponse, String> {
        let conn = self.conn.lock().unwrap();
        crate::report::query_local_report(
            &conn,
            start_date,
            end_date,
            tz_offset_minutes,
            category_id,
            directory_id,
            keyword,
        )
    }

    fn migrate(&self) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS directories (
                id          TEXT PRIMARY KEY,
                parent_id   TEXT,
                updated_at  TEXT NOT NULL,
                deleted     INTEGER NOT NULL DEFAULT 0,
                sort_order  INTEGER NOT NULL DEFAULT 0,
                data        TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_dir_parent ON directories(parent_id);

            CREATE TABLE IF NOT EXISTS categories (
                id          TEXT PRIMARY KEY,
                updated_at  TEXT NOT NULL,
                deleted     INTEGER NOT NULL DEFAULT 0,
                sort_order  INTEGER NOT NULL DEFAULT 0,
                data        TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS tasks (
                id           TEXT PRIMARY KEY,
                directory_id TEXT,
                category_id  TEXT,
                status       TEXT,
                due_date     TEXT,
                updated_at   TEXT NOT NULL,
                deleted      INTEGER NOT NULL DEFAULT 0,
                sort_order   INTEGER NOT NULL DEFAULT 0,
                data         TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_task_dir ON tasks(directory_id);
            CREATE INDEX IF NOT EXISTS idx_task_due ON tasks(due_date);
            CREATE INDEX IF NOT EXISTS idx_task_status ON tasks(status);

            CREATE TABLE IF NOT EXISTS kv (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS templates (
                id          TEXT PRIMARY KEY,
                updated_at  TEXT NOT NULL,
                deleted     INTEGER NOT NULL DEFAULT 0,
                sort_order  INTEGER NOT NULL DEFAULT 0,
                data        TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS entity_revs (
                entity_type TEXT NOT NULL,
                entity_id   TEXT NOT NULL,
                rev         INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (entity_type, entity_id)
            );

            CREATE TABLE IF NOT EXISTS change_logs (
                seq         INTEGER PRIMARY KEY AUTOINCREMENT,
                id          TEXT NOT NULL,
                entity_type TEXT NOT NULL,
                entity_id   TEXT NOT NULL,
                op          TEXT NOT NULL,
                payload     TEXT NOT NULL,
                timestamp   TEXT NOT NULL,
                origin      TEXT NOT NULL DEFAULT 'local'
            );
            CREATE INDEX IF NOT EXISTS idx_changelog_ts ON change_logs(timestamp);
            CREATE UNIQUE INDEX IF NOT EXISTS idx_changelog_id ON change_logs(id);

            CREATE TABLE IF NOT EXISTS conflicts (
                id          TEXT PRIMARY KEY,
                entity_type TEXT NOT NULL,
                entity_id   TEXT NOT NULL,
                local       TEXT NOT NULL,
                remote      TEXT NOT NULL,
                detected_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_conflict_entity ON conflicts(entity_type, entity_id);

            CREATE TABLE IF NOT EXISTS notifications (
                id         TEXT PRIMARY KEY,
                task_id    TEXT NOT NULL,
                kind       TEXT NOT NULL,
                title      TEXT NOT NULL,
                body       TEXT NOT NULL,
                created_at TEXT NOT NULL,
                read       INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_notify_read ON notifications(read, created_at);

            CREATE TABLE IF NOT EXISTS sync_logs (
                id                  TEXT PRIMARY KEY,
                created_at          TEXT NOT NULL,
                backend             TEXT NOT NULL,
                trigger             TEXT NOT NULL,
                status              TEXT NOT NULL,
                pushed              INTEGER NOT NULL DEFAULT 0,
                pulled              INTEGER NOT NULL DEFAULT 0,
                conflicts           INTEGER NOT NULL DEFAULT 0,
                unresolved_conflicts INTEGER NOT NULL DEFAULT 0,
                duration_ms         INTEGER NOT NULL DEFAULT 0,
                message             TEXT NOT NULL DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS idx_synclog_created ON sync_logs(created_at DESC);
            "#,
        )
        .map_err(|e| format!("建表失败: {e}"))?;

        // 幂等迁移：conflicts 增加 server_rev 列（解决冲突后校正 base_rev 用）
        let has_server_rev = conn
            .prepare("PRAGMA table_info(conflicts)")
            .map_err(|e| e.to_string())?
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .any(|name| name == "server_rev");
        if !has_server_rev {
            conn.execute(
                "ALTER TABLE conflicts ADD COLUMN server_rev INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(|e| format!("迁移 conflicts.server_rev 失败: {e}"))?;
        }

        Ok(())
    }

    // ==================== 变更日志 ====================

    fn log_change(
        conn: &Connection,
        entity_type: EntityType,
        entity_id: &str,
        op: ChangeOp,
        payload: &serde_json::Value,
    ) -> Result<(), String> {
        conn.execute(
            "INSERT INTO change_logs (id, entity_type, entity_id, op, payload, timestamp, origin)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'local')",
            params![
                uuid::Uuid::new_v4().to_string(),
                serde_json::to_string(&entity_type).unwrap(),
                entity_id,
                serde_json::to_string(&op).unwrap(),
                payload.to_string(),
                now_iso(),
            ],
        )
        .map_err(|e| format!("写变更日志失败: {e}"))?;
        Ok(())
    }

    /// 本地产生、尚未推送的变更（用于上传 WebDAV）
    pub fn local_changes_since(&self, seq: i64) -> Result<Vec<ChangeLog>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT seq, id, entity_type, entity_id, op, payload, timestamp
                      FROM change_logs WHERE origin = 'local' AND seq > ?1 ORDER BY seq ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![seq], row_to_change)
            .map_err(|e| e.to_string())?;
        collect_rows(rows)
    }

    /// 取出 seq 之后的全部变更（调试/审计、以及"全量重放"用）
    #[allow(dead_code)]
    pub fn changes_since(&self, seq: i64) -> Result<Vec<ChangeLog>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT seq, id, entity_type, entity_id, op, payload, timestamp
                      FROM change_logs WHERE seq > ?1 ORDER BY seq ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![seq], row_to_change)
            .map_err(|e| e.to_string())?;
        collect_rows(rows)
    }

    #[allow(dead_code)]
    pub fn max_seq(&self) -> Result<i64, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM change_logs", [], |r| r.get(0))
            .map_err(|e| e.to_string())
    }

    /// 应用远端变更：写入 change_logs（origin=remote）并落库到实体表。
    /// 幂等：同一变更 id 已存在则跳过。
    /// 返回 (实际应用条数, 发生 LWW 覆盖的条数)。
    pub fn apply_remote_changes(&self, changes: &[ChangeLog]) -> Result<(usize, usize), String> {
        let conn = self.conn.lock().unwrap();
        let mut applied = 0;
        let mut conflicts = 0;
        for c in changes {
            let exists: Option<i64> = conn
                .query_row("SELECT seq FROM change_logs WHERE id = ?1", params![c.id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            if exists.is_some() {
                continue;
            }
            conn.execute(
                "INSERT INTO change_logs (id, entity_type, entity_id, op, payload, timestamp, origin)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'remote')",
                params![
                    c.id,
                    serde_json::to_string(&c.entity_type).unwrap(),
                    c.entity_id,
                    serde_json::to_string(&c.op).unwrap(),
                    c.payload.to_string(),
                    c.timestamp,
                ],
            )
            .map_err(|e| e.to_string())?;

            // 落库到实体表（LWW：仅当远端 updated_at 更新或本地无记录时才覆盖）
            let overwrote = self.apply_entity_lww(&conn, &c.entity_type, &c.op, &c.payload)?;
            applied += 1;
            if overwrote {
                conflicts += 1;
            }
        }
        Ok((applied, conflicts))
    }

    fn apply_entity_lww(
        &self,
        conn: &Connection,
        entity_type: &EntityType,
        op: &ChangeOp,
        payload: &serde_json::Value,
    ) -> Result<bool, String> {
        match entity_type {
            EntityType::Task => {
                let Ok(task) = serde_json::from_value::<Task>(payload.clone()) else { return Ok(false) };
                let local_data: Option<String> = conn
                    .query_row("SELECT data FROM tasks WHERE id = ?1", params![task.id], |r| r.get(0))
                    .optional()
                    .map_err(|e| e.to_string())?;
                if should_overwrite(conn, "tasks", &task.id, &task.updated_at)? {
                    // 真冲突 = 本地有未推送的修改且被云端覆盖（否则只是普通的远端更新）
                    let is_conflict = local_data.is_some() && has_unpushed_local_change(conn, &task.id);
                    if is_conflict {
                        if let Some(local_json) = &local_data {
                            save_conflict_record(conn, &task.id, local_json, &payload);
                        }
                    }
                    let data = serde_json::to_string(&task).map_err(|e| e.to_string())?;
                    let status = serde_json::to_value(&task.status).unwrap();
                    let deleted = matches!(op, ChangeOp::Delete) || task.deleted;
                    conn.execute(
                        "INSERT INTO tasks (id, directory_id, category_id, status, due_date,
                                            updated_at, deleted, sort_order, data)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                         ON CONFLICT(id) DO UPDATE SET
                            directory_id=excluded.directory_id, category_id=excluded.category_id,
                            status=excluded.status, due_date=excluded.due_date,
                            updated_at=excluded.updated_at, deleted=excluded.deleted,
                            sort_order=excluded.sort_order, data=excluded.data",
                        params![
                            task.id, task.directory_id, task.category_id, status.as_str(),
                            task.due_date, task.updated_at, deleted as i32, task.sort_order, data
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                    return Ok(is_conflict);
                }
                Ok(false)
            }
            EntityType::Directory => {
                let Ok(dir) = serde_json::from_value::<Directory>(payload.clone()) else { return Ok(false) };
                let existed_before = entity_exists(conn, "directories", &dir.id)?;
                if should_overwrite(conn, "directories", &dir.id, &dir.updated_at)? {
                    let data = serde_json::to_string(&dir).map_err(|e| e.to_string())?;
                    conn.execute(
                        "INSERT INTO directories (id, parent_id, updated_at, deleted, sort_order, data)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                         ON CONFLICT(id) DO UPDATE SET
                            parent_id=excluded.parent_id, updated_at=excluded.updated_at,
                            deleted=excluded.deleted, sort_order=excluded.sort_order, data=excluded.data",
                        params![dir.id, dir.parent_id, dir.updated_at, dir.deleted as i32, dir.sort_order, data],
                    )
                    .map_err(|e| e.to_string())?;
                    return Ok(existed_before);
                }
                Ok(false)
            }
            EntityType::Category => {
                let Ok(cat) = serde_json::from_value::<Category>(payload.clone()) else { return Ok(false) };
                let existed_before = entity_exists(conn, "categories", &cat.id)?;
                if should_overwrite(conn, "categories", &cat.id, &cat.updated_at)? {
                    let data = serde_json::to_string(&cat).map_err(|e| e.to_string())?;
                    conn.execute(
                        "INSERT INTO categories (id, updated_at, deleted, sort_order, data)
                         VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT(id) DO UPDATE SET
                            updated_at=excluded.updated_at, deleted=excluded.deleted,
                            sort_order=excluded.sort_order, data=excluded.data",
                        params![cat.id, cat.updated_at, cat.deleted as i32, cat.sort_order, data],
                    )
                    .map_err(|e| e.to_string())?;
                    return Ok(existed_before);
                }
                Ok(false)
            }
            EntityType::Template => {
                let Ok(tpl) = serde_json::from_value::<Template>(payload.clone()) else { return Ok(false) };
                let existed_before = entity_exists(conn, "templates", &tpl.id)?;
                if should_overwrite(conn, "templates", &tpl.id, &tpl.updated_at)? {
                    let data = serde_json::to_string(&tpl).map_err(|e| e.to_string())?;
                    conn.execute(
                        "INSERT INTO templates (id, updated_at, deleted, sort_order, data)
                         VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT(id) DO UPDATE SET
                            updated_at=excluded.updated_at, deleted=excluded.deleted,
                            sort_order=excluded.sort_order, data=excluded.data",
                        params![tpl.id, tpl.updated_at, tpl.deleted as i32, tpl.sort_order, data],
                    )
                    .map_err(|e| e.to_string())?;
                    return Ok(existed_before);
                }
                Ok(false)
            }
            EntityType::Setting => {
                // 设置暂按最后写入直接保存；密码只存系统凭据，快照不含密码
                if let Ok(mut s) = serde_json::from_value::<AppSettings>(payload.clone()) {
                    s.webdav.password.clear();
                    let text = serde_json::to_string(&s).map_err(|e| e.to_string())?;
                    let existed = conn
                        .query_row("SELECT 1 FROM kv WHERE key='app_settings'", [], |_| Ok(()))
                        .optional()
                        .map_err(|e| e.to_string())?
                        .is_some();
                    conn.execute(
                        "INSERT INTO kv (key, value) VALUES ('app_settings', ?1)
                         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                        params![text],
                    )
                    .map_err(|e| e.to_string())?;
                    return Ok(existed);
                }
                Ok(false)
            }
        }
    }

    // ==================== 目录 ====================

    pub fn list_directories(&self) -> Result<Vec<Directory>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT data FROM directories WHERE deleted = 0 ORDER BY sort_order ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| e.to_string())?;
            out.push(serde_json::from_str::<Directory>(&s).map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn upsert_directory(&self, mut dir: Directory) -> Result<Directory, String> {
        if dir.id.is_empty() {
            dir.id = uuid::Uuid::new_v4().to_string();
        }
        if dir.created_at.is_empty() {
            dir.created_at = now_iso();
        }
        dir.updated_at = now_iso();

        let data = serde_json::to_string(&dir).map_err(|e| e.to_string())?;
        let payload = serde_json::to_value(&dir).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO directories (id, parent_id, updated_at, deleted, sort_order, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                parent_id=excluded.parent_id, updated_at=excluded.updated_at,
                deleted=excluded.deleted, sort_order=excluded.sort_order, data=excluded.data",
            params![dir.id, dir.parent_id, dir.updated_at, dir.deleted as i32, dir.sort_order, data],
        )
        .map_err(|e| format!("保存目录失败: {e}"))?;
        Self::log_change(&conn, EntityType::Directory, &dir.id, ChangeOp::Update, &payload)?;
        Ok(dir)
    }

    // ==================== 分类 ====================

    pub fn list_categories(&self) -> Result<Vec<Category>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT data FROM categories WHERE deleted = 0 ORDER BY sort_order ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| e.to_string())?;
            out.push(serde_json::from_str::<Category>(&s).map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn upsert_category(&self, mut cat: Category) -> Result<Category, String> {
        if cat.id.is_empty() {
            cat.id = uuid::Uuid::new_v4().to_string();
        }
        if cat.created_at.is_empty() {
            cat.created_at = now_iso();
        }
        cat.updated_at = now_iso();

        let data = serde_json::to_string(&cat).map_err(|e| e.to_string())?;
        let payload = serde_json::to_value(&cat).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO categories (id, updated_at, deleted, sort_order, data)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                updated_at=excluded.updated_at, deleted=excluded.deleted,
                sort_order=excluded.sort_order, data=excluded.data",
            params![cat.id, cat.updated_at, cat.deleted as i32, cat.sort_order, data],
        )
        .map_err(|e| format!("保存分类失败: {e}"))?;
        Self::log_change(&conn, EntityType::Category, &cat.id, ChangeOp::Update, &payload)?;
        Ok(cat)
    }

    // ==================== 模板 ====================

    pub fn list_templates(&self) -> Result<Vec<Template>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT data FROM templates WHERE deleted = 0 ORDER BY sort_order ASC, updated_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| e.to_string())?;
            out.push(serde_json::from_str::<Template>(&s).map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn upsert_template(&self, mut tpl: Template) -> Result<Template, String> {
        if tpl.id.is_empty() {
            tpl.id = uuid::Uuid::new_v4().to_string();
        }
        if tpl.created_at.is_empty() {
            tpl.created_at = now_iso();
        }
        tpl.updated_at = now_iso();

        let data = serde_json::to_string(&tpl).map_err(|e| e.to_string())?;
        let payload = serde_json::to_value(&tpl).map_err(|e| e.to_string())?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO templates (id, updated_at, deleted, sort_order, data)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                updated_at=excluded.updated_at, deleted=excluded.deleted,
                sort_order=excluded.sort_order, data=excluded.data",
            params![tpl.id, tpl.updated_at, tpl.deleted as i32, tpl.sort_order, data],
        )
        .map_err(|e| format!("保存模板失败: {e}"))?;
        Self::log_change(&conn, EntityType::Template, &tpl.id, ChangeOp::Update, &payload)?;
        Ok(tpl)
    }

    pub fn delete_template(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let data: Option<String> = conn
            .query_row("SELECT data FROM templates WHERE id = ?1", params![id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(data) = data else { return Ok(()) };
        let mut tpl: Template = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        tpl.deleted = true;
        tpl.updated_at = now_iso();
        let new_data = serde_json::to_string(&tpl).map_err(|e| e.to_string())?;
        let payload = serde_json::to_value(&tpl).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE templates SET deleted=1, updated_at=?1, data=?2 WHERE id=?3",
            params![tpl.updated_at, new_data, id],
        )
        .map_err(|e| e.to_string())?;
        Self::log_change(&conn, EntityType::Template, id, ChangeOp::Delete, &payload)?;
        Ok(())
    }

    pub fn get_template(&self, id: &str) -> Result<Option<Template>, String> {
        let conn = self.conn.lock().unwrap();
        let data: Option<String> = conn
            .query_row("SELECT data FROM templates WHERE id = ?1 AND deleted = 0", params![id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        match data {
            Some(s) => Ok(Some(serde_json::from_str(&s).map_err(|e| e.to_string())?)),
            None => Ok(None),
        }
    }

    // ==================== 任务 ====================

    pub fn list_tasks(&self) -> Result<Vec<Task>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT data FROM tasks WHERE deleted = 0 ORDER BY sort_order ASC, updated_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| e.to_string())?;
            out.push(serde_json::from_str::<Task>(&s).map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn upsert_task(&self, mut task: Task) -> Result<Task, String> {
        if task.id.is_empty() {
            task.id = uuid::Uuid::new_v4().to_string();
        }
        if task.created_at.is_empty() {
            task.created_at = now_iso();
        }
        // 完成时间打点：转为 done 且无记录时补记；离开 done（撤销/重开）时清空
        if task.status == TaskStatus::Done {
            if task.completed_at.is_none() {
                task.completed_at = Some(now_iso());
            }
        } else {
            task.completed_at = None;
        }
        task.updated_at = now_iso();

        let data = serde_json::to_string(&task).map_err(|e| e.to_string())?;
        let payload = serde_json::to_value(&task).map_err(|e| e.to_string())?;
        let status = serde_json::to_value(&task.status).unwrap();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO tasks (id, directory_id, category_id, status, due_date,
                                updated_at, deleted, sort_order, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                directory_id=excluded.directory_id, category_id=excluded.category_id,
                status=excluded.status, due_date=excluded.due_date,
                updated_at=excluded.updated_at, deleted=excluded.deleted,
                sort_order=excluded.sort_order, data=excluded.data",
            params![
                task.id,
                task.directory_id,
                task.category_id,
                status.as_str(),
                task.due_date,
                task.updated_at,
                task.deleted as i32,
                task.sort_order,
                data
            ],
        )
        .map_err(|e| format!("保存任务失败: {e}"))?;
        Self::log_change(&conn, EntityType::Task, &task.id, ChangeOp::Update, &payload)?;
        Ok(task)
    }

    pub fn delete_task(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        // 软删除：标记 deleted=1，便于同步删除状态
        let data: Option<String> = conn
            .query_row("SELECT data FROM tasks WHERE id = ?1", params![id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(data) = data else { return Ok(()) };
        let mut task: Task = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        task.deleted = true;
        task.updated_at = now_iso();
        let new_data = serde_json::to_string(&task).map_err(|e| e.to_string())?;
        let payload = serde_json::to_value(&task).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE tasks SET deleted=1, updated_at=?1, data=?2 WHERE id=?3",
            params![task.updated_at, new_data, id],
        )
        .map_err(|e| e.to_string())?;
        Self::log_change(&conn, EntityType::Task, id, ChangeOp::Delete, &payload)?;
        Ok(())
    }

    // ==================== 回收站 ====================

    /// 列出回收站（已软删除的任务）
    pub fn list_deleted_tasks(&self) -> Result<Vec<Task>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT data FROM tasks WHERE deleted = 1 ORDER BY updated_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| e.to_string())?;
            out.push(serde_json::from_str::<Task>(&s).map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    /// 从回收站恢复任务（deleted=false，作为一次 Update 同步到其他端）
    pub fn restore_task(&self, id: &str) -> Result<Task, String> {
        let conn = self.conn.lock().unwrap();
        let data: Option<String> = conn
            .query_row("SELECT data FROM tasks WHERE id = ?1", params![id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(data) = data else {
            return Err("任务不存在".into());
        };
        let mut task: Task = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        task.deleted = false;
        task.updated_at = now_iso();
        let new_data = serde_json::to_string(&task).map_err(|e| e.to_string())?;
        let payload = serde_json::to_value(&task).map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE tasks SET deleted=0, updated_at=?1, data=?2 WHERE id=?3",
            params![task.updated_at, new_data, id],
        )
        .map_err(|e| e.to_string())?;
        Self::log_change(&conn, EntityType::Task, id, ChangeOp::Update, &payload)?;
        Ok(task)
    }

    /// 彻底删除单个任务（仅本地清理，不再产生变更日志）
    pub fn purge_task(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM tasks WHERE id = ?1 AND deleted = 1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 清空回收站，返回清除条数
    pub fn empty_trash(&self) -> Result<usize, String> {
        let conn = self.conn.lock().unwrap();
        let n = conn
            .execute("DELETE FROM tasks WHERE deleted = 1", [])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    // ==================== 冲突 ====================

    /// 未解决的冲突记录（LWW 已按时间戳自动生效，被覆盖的本地副本留存于此）
    pub fn list_conflicts(&self) -> Result<Vec<ConflictRecord>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, entity_id, local, remote, detected_at FROM conflicts ORDER BY detected_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| {
            Ok(ConflictRecord {
                id: r.get(0)?,
                entity_type: EntityType::Task, // 当前仅记录任务冲突
                entity_id: r.get(1)?,
                local: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or(serde_json::Value::Null),
                remote: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(serde_json::Value::Null),
                detected_at: r.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    /// 解决冲突：
    /// - `local`  → 以留存的本地副本覆盖当前数据（重新入库并同步到云端）
    /// - `remote` → 以云端副本覆盖本地实体（服务端已生效，拉取游标会跳过该变更，必须显式写回）
    /// - `merged` → 以用户合并后的任务入库
    pub fn resolve_conflict(&self, id: &str, resolution: &str, merged: Option<Task>) -> Result<(), String> {
        let record = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT local, remote, server_rev FROM conflicts WHERE id = ?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?
        };
        let Some((local, remote, server_rev)) = record else {
            return Err("冲突记录不存在或已解决".into());
        };
        match resolution {
            "local" => {
                let task: Task = serde_json::from_str(&local).map_err(|e| format!("本地副本解析失败：{e}"))?;
                let saved = self.upsert_task(task)?;
                // 以本地副本重新推送时，base_rev 必须对齐服务端当前 rev
                if server_rev > 0 {
                    self.set_entity_rev("task", &saved.id, server_rev)?;
                }
            }
            "remote" => {
                // 拉取游标已越过冲突产生的服务端 rev，云端版本不会再被拉下来，
                // 必须把 conflict.remote 写回本地，否则选"保留云端"后本地仍是旧版本。
                if !remote.is_empty() && remote != "null" {
                    let task: Task = serde_json::from_str(&remote)
                        .map_err(|e| format!("云端副本解析失败：{e}"))?;
                    let saved = self.upsert_task(task)?;
                    if server_rev > 0 {
                        self.set_entity_rev("task", &saved.id, server_rev)?;
                    }
                }
            }
            "merged" => {
                let task = merged.ok_or("缺少合并后的任务数据")?;
                let saved = self.upsert_task(task)?;
                if server_rev > 0 {
                    self.set_entity_rev("task", &saved.id, server_rev)?;
                }
            }
            other => return Err(format!("未知的冲突解决方式：{other}")),
        }
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM conflicts WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ==================== 同步日志 ====================

    /// 追加一条同步日志（手动/后台自动同步共用）。
    pub fn add_sync_log(&self, log: &SyncLog) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO sync_logs
             (id, created_at, backend, trigger, status, pushed, pulled, conflicts,
              unresolved_conflicts, duration_ms, message)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                log.id,
                log.created_at,
                log.backend,
                log.trigger,
                log.status,
                log.pushed as i64,
                log.pulled as i64,
                log.conflicts as i64,
                log.unresolved_conflicts as i64,
                log.duration_ms as i64,
                log.message,
            ],
        )
        .map_err(|e| format!("写同步日志失败: {e}"))?;
        Ok(())
    }

    /// 同步日志列表（最新在前），`limit` 限制条数。
    pub fn list_sync_logs(&self, limit: i64) -> Result<Vec<SyncLog>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, created_at, backend, trigger, status, pushed, pulled, conflicts,
                             unresolved_conflicts, duration_ms, message
                      FROM sync_logs ORDER BY created_at DESC, rowid DESC LIMIT ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([limit], |r| {
            Ok(SyncLog {
                id: r.get(0)?,
                created_at: r.get(1)?,
                backend: r.get(2)?,
                trigger: r.get(3)?,
                status: r.get(4)?,
                pushed: r.get::<_, i64>(5)? as usize,
                pulled: r.get::<_, i64>(6)? as usize,
                conflicts: r.get::<_, i64>(7)? as usize,
                unresolved_conflicts: r.get::<_, i64>(8)? as usize,
                duration_ms: r.get::<_, i64>(9)? as u64,
                message: r.get(10)?,
            })
        })
        .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    /// 清空同步日志。
    pub fn clear_sync_logs(&self) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM sync_logs", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ==================== 通知历史 ====================

    /// 写入一条通知历史（去重由 notify::scan 的 sent 键保证）
    pub fn add_notification(
        &self,
        task_id: &str,
        kind: &str,
        title: &str,
        body: &str,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO notifications (id, task_id, kind, title, body, created_at, read)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            params![
                uuid::Uuid::new_v4().to_string(),
                task_id,
                kind,
                title,
                body,
                now_iso(),
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_notifications(&self, limit: i64) -> Result<Vec<Notification>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, task_id, kind, title, body, created_at, read
                      FROM notifications ORDER BY created_at DESC, rowid DESC LIMIT ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit], |r| {
                Ok(Notification {
                    id: r.get(0)?,
                    task_id: r.get(1)?,
                    kind: r.get(2)?,
                    title: r.get(3)?,
                    body: r.get(4)?,
                    created_at: r.get(5)?,
                    read: r.get::<_, i32>(6)? != 0,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn unread_notification_count(&self) -> Result<i64, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM notifications WHERE read = 0", [], |r| r.get(0))
            .map_err(|e| e.to_string())
    }

    pub fn mark_notifications_read(&self, ids: &[String]) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        for id in ids {
            conn.execute("UPDATE notifications SET read = 1 WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn mark_all_notifications_read(&self) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("UPDATE notifications SET read = 1 WHERE read = 0", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_notifications(&self) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM notifications", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 清理超过保留期的通知（默认 90 天）
    pub fn prune_notifications(&self, before_iso: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM notifications WHERE created_at < ?1", params![before_iso])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ==================== KV（设置等） ====================

    pub fn get_kv(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())
    }

    pub fn set_kv(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppSettings, String> {
        let mut settings = match self.get_kv("app_settings")? {
            Some(s) => serde_json::from_str(&s).map_err(|e| e.to_string())?,
            None => AppSettings::default(),
        };
        // 密码从系统凭据注入内存（落库时始终为空串）。
        // 凭据服务不可用时降级为空串，保证其余设置仍可读（同步会明确报密码缺失）。
        if settings.webdav.password.is_empty() {
            match crate::secure_store::get_password() {
                Ok(p) => settings.webdav.password = p,
                Err(e) => eprintln!("[warn] 读取系统凭据失败：{e}"),
            }
        }
        Ok(settings)
    }

    /// 保存设置：密码写入系统凭据管理器，数据库只保存空串。
    pub fn set_settings(&self, settings: &AppSettings) -> Result<(), String> {
        crate::secure_store::set_password(&settings.webdav.password)?;
        let mut safe = settings.clone();
        safe.webdav.password.clear();
        let s = serde_json::to_string(&safe).map_err(|e| e.to_string())?;
        self.set_kv("app_settings", &s)
    }

    // ==================== HTTP 单权威源状态 ====================

    pub fn last_pushed_seq(&self) -> Result<i64, String> {
        Ok(self.get_kv("last_pushed_seq")?.and_then(|v| v.parse::<i64>().ok()).unwrap_or(0))
    }

    pub fn get_task(&self, id: &str) -> Result<Option<Task>, String> {
        let conn = self.conn.lock().unwrap();
        let data: Option<String> = conn.query_row(
            "SELECT data FROM tasks WHERE id = ?1", params![id], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        match data {
            Some(s) => Ok(Some(serde_json::from_str(&s).map_err(|e| e.to_string())?)),
            None => Ok(None),
        }
    }

    pub fn server_rev(&self) -> Result<i64, String> {
        Ok(self.get_kv("server_rev")?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    pub fn set_server_rev(&self, rev: i64) -> Result<(), String> {
        self.set_kv("server_rev", &rev.to_string())
    }

    /// 记录 HTTP 同步冲突（远端版本已生效，本地副本留存供手动合并）。
    /// 保存 HTTP 同步冲突。按 (entity_type, entity_id) 去重（旧实现每次新 UUID，
    /// 导致解决后再次同步累积同样的冲突）；server_rev 用于解决后校正实体 base_rev。
    pub fn save_http_conflict(
        &self, entity_type: &str, entity_id: &str, local: &str, remote: &str,
        server_rev: i64,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        // 先删同实体旧记录（只保留一条最新冲突），再插入
        conn.execute(
            "DELETE FROM conflicts WHERE entity_type = ?1 AND entity_id = ?2",
            params![entity_type, entity_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO conflicts (id,entity_type,entity_id,local,remote,detected_at,server_rev)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                uuid::Uuid::new_v4().to_string(), entity_type, entity_id,
                local, remote, chrono::Utc::now().to_rfc3339(), server_rev,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn entity_rev(&self, entity_type: &str, entity_id: &str) -> Result<i64, String> {
        let conn = self.conn.lock().unwrap();
        let v: Option<i64> = conn.query_row(
            "SELECT rev FROM entity_revs WHERE entity_type = ?1 AND entity_id = ?2",
            params![entity_type, entity_id], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        Ok(v.unwrap_or(0))
    }

    pub fn set_entity_rev(&self, entity_type: &str, entity_id: &str, rev: i64) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO entity_revs (entity_type, entity_id, rev) VALUES (?1, ?2, ?3)
             ON CONFLICT(entity_type, entity_id) DO UPDATE SET rev=excluded.rev",
            params![entity_type, entity_id, rev]).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 应用服务端变更（带 rev）：直接覆盖实体 + 记录 entity_rev。
    pub fn apply_server_changes(&self, changes: &[serde_json::Value], server_rev: i64) -> Result<usize, String> {
        let conn = self.conn.lock().unwrap();
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        let mut applied = 0;
        for c in changes {
            let entity_type = c.get("entity_type").and_then(|v| v.as_str()).unwrap_or("task");
            let entity_id = c.get("entity_id").and_then(|v| v.as_str()).unwrap_or("");
            let rev = c.get("rev").and_then(|v| v.as_i64()).unwrap_or(server_rev);
            let mut payload = c.get("payload").cloned().unwrap_or(serde_json::Value::Null);
            if let Some(obj) = payload.as_object_mut() { obj.remove("_rev"); }
            let data = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
            let deleted = payload.get("deleted").and_then(|v| v.as_bool()).unwrap_or(false);
            let sort_order = payload.get("sort_order").and_then(|v| v.as_i64()).unwrap_or(0);
            let updated_at = payload.get("updated_at").and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| c.get("timestamp").and_then(|v| v.as_str()).unwrap_or("").to_string());
            let table = match entity_type {
                "task" => "tasks",
                "directory" => "directories",
                "category" => "categories",
                "template" => "templates",
                _ => "",
            };
            if table.is_empty() { continue; }
            let sql = match entity_type {
                "task" => format!("INSERT INTO tasks (id,directory_id,category_id,status,due_date,updated_at,deleted,sort_order,data)
                    VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
                    ON CONFLICT(id) DO UPDATE SET directory_id=excluded.directory_id,category_id=excluded.category_id,
                    status=excluded.status,due_date=excluded.due_date,updated_at=excluded.updated_at,
                    deleted=excluded.deleted,sort_order=excluded.sort_order,data=excluded.data"),
                _ => format!("INSERT INTO {table} (id,updated_at,deleted,sort_order,data)
                    VALUES (?1,?2,?3,?4,?5)
                    ON CONFLICT(id) DO UPDATE SET updated_at=excluded.updated_at,deleted=excluded.deleted,
                    sort_order=excluded.sort_order,data=excluded.data"),
            };
            let d = payload.get("directory_id").cloned().unwrap_or(serde_json::Value::Null);
            let cat = payload.get("category_id").cloned().unwrap_or(serde_json::Value::Null);
            let status = payload.get("status").and_then(|v| v.as_str()).unwrap_or("todo");
            let due = payload.get("due_date").cloned().unwrap_or(serde_json::Value::Null);
            let j = |v: &serde_json::Value| -> Option<String> {
                if v.is_null() { None } else { Some(v.as_str().unwrap_or("").to_string()) }
            };
            if entity_type == "task" {
                tx.execute(&sql, params![entity_id, j(&d), j(&cat), status, j(&due), updated_at, deleted as i32, sort_order, data]).map_err(|e| e.to_string())?;
            } else {
                tx.execute(&sql, params![entity_id, updated_at, deleted as i32, sort_order, data]).map_err(|e| e.to_string())?;
            }
            let et = entity_type.to_string();
            let eid = entity_id.to_string();
            tx.execute("INSERT INTO entity_revs (entity_type,entity_id,rev) VALUES (?1,?2,?3)
                ON CONFLICT(entity_type,entity_id) DO UPDATE SET rev=excluded.rev",
                params![et, eid, rev]).ok();
            applied += 1;
        }
        tx.execute("INSERT INTO kv (key,value) VALUES ('server_rev',?1)
            ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![server_rev.to_string()]).ok();
        tx.commit().map_err(|e| e.to_string())?;
        Ok(applied)
    }

    /// 全量替换本地缓存（首连 snapshot）：清空实体与变更队列。
    pub fn replace_snapshot(
        &self, tasks: &[Task], dirs: &[Directory], cats: &[Category], tpls: &[Template], server_rev: i64,
    ) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for table in ["tasks", "directories", "categories", "templates", "entity_revs", "change_logs"] {
            tx.execute(&format!("DELETE FROM {table}"), []).map_err(|e| e.to_string())?;
        }
        for t in tasks {
            let data = serde_json::to_string(t).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO tasks (id,directory_id,category_id,status,due_date,updated_at,deleted,sort_order,data)
                VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![t.id,t.directory_id,t.category_id,
                    serde_json::to_value(&t.status).unwrap().as_str().unwrap(),
                    t.due_date,t.updated_at,t.deleted as i32,t.sort_order,data]).ok();
        }
        for d in dirs {
            let data = serde_json::to_string(d).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO directories (id,parent_id,updated_at,deleted,sort_order,data)
                VALUES (?1,?2,?3,?4,?5,?6)",
                params![d.id,d.parent_id,d.updated_at,d.deleted as i32,d.sort_order,data]).ok();
        }
        for c in cats {
            let data = serde_json::to_string(c).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO categories (id,updated_at,deleted,sort_order,data)
                VALUES (?1,?2,?3,?4,?5)",
                params![c.id,c.updated_at,c.deleted as i32,c.sort_order,data]).ok();
        }
        for t in tpls {
            let data = serde_json::to_string(t).map_err(|e| e.to_string())?;
            tx.execute("INSERT INTO templates (id,updated_at,deleted,sort_order,data)
                VALUES (?1,?2,?3,?4,?5)",
                params![t.id,t.updated_at,t.deleted as i32,t.sort_order,data]).ok();
        }
        tx.execute("INSERT INTO kv (key,value) VALUES ('server_rev',?1)
            ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![server_rev.to_string()]).ok();
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 重置同步游标：换了 WebDAV 地址或数据目录后，需要重新全量推送
    pub fn reset_sync_cursor(&self) -> Result<(), String> {
        self.set_kv("last_pushed_seq", "0")?;
        self.set_kv("sync_seen_files", "[]")?;
        Ok(())
    }

    // ==================== 初始化数据 ====================

    /// 首次运行预置常用分类（仅当从未初始化且分类为空时执行）
    pub fn seed_defaults(&self) -> Result<(), String> {
        if self.get_kv("seeded")?.is_some() {
            return Ok(());
        }
        let (_, _, cats) = self.counts()?;
        if cats == 0 {
            let defaults = [
                ("工作", "#4F8EF7", "💼"),
                ("生活", "#10B981", "🏠"),
                ("学习", "#F59E0B", "📚"),
            ];
            for (i, (name, color, icon)) in defaults.iter().enumerate() {
                self.upsert_category(Category {
                    id: String::new(),
                    name: (*name).to_string(),
                    color: Some((*color).to_string()),
                    icon: Some((*icon).to_string()),
                    sort_order: i as i64,
                    created_at: String::new(),
                    updated_at: String::new(),
                    deleted: false,
                })?;
            }
        }
        self.set_kv("seeded", "1")?;
        Ok(())
    }

    // ==================== 统计 ====================

    pub fn counts(&self) -> Result<(i64, i64, i64), String> {
        let conn = self.conn.lock().unwrap();
        let tasks: i64 = conn
            .query_row("SELECT COUNT(*) FROM tasks WHERE deleted = 0", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let dirs: i64 = conn
            .query_row("SELECT COUNT(*) FROM directories WHERE deleted = 0", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let cats: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories WHERE deleted = 0", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        Ok((tasks, dirs, cats))
    }
}

// ==================== 辅助函数 ====================

fn row_to_change(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChangeLog> {
    Ok(ChangeLog {
        seq: row.get(0)?,
        id: row.get(1)?,
        entity_type: serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or(EntityType::Task),
        entity_id: row.get(3)?,
        op: serde_json::from_str(&row.get::<_, String>(4)?).unwrap_or(ChangeOp::Update),
        payload: serde_json::from_str(&row.get::<_, String>(5)?).unwrap_or(serde_json::Value::Null),
        timestamp: row.get(6)?,
    })
}

fn collect_rows<I>(rows: I) -> Result<Vec<ChangeLog>, String>
where
    I: Iterator<Item = rusqlite::Result<ChangeLog>>,
{
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// LWW 判断：本地无记录，或远端 updated_at 不早于本地时覆盖。
fn should_overwrite(conn: &Connection, table: &str, id: &str, remote_updated: &str) -> Result<bool, String> {
    let local: Option<String> = conn
        .query_row(&format!("SELECT updated_at FROM {table} WHERE id = ?1"), params![id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    match local {
        None => Ok(true),
        Some(local_ts) => Ok(remote_updated >= local_ts.as_str()),
    }
}

/// 该实体是否有尚未推送到云端的本地修改（本地改了、云端也改了 → 真冲突）
fn has_unpushed_local_change(conn: &Connection, entity_id: &str) -> bool {
    let last_pushed: i64 = conn
        .query_row("SELECT value FROM kv WHERE key = 'last_pushed_seq'", [], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let n: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM change_logs
             WHERE entity_type = 'task' AND entity_id = ?1 AND origin = 'local' AND seq > ?2",
            params![entity_id, last_pushed],
            |r| r.get(0),
        )
        .ok()
        .flatten()
        .unwrap_or(0);
    n > 0
}

/// 留存冲突副本：同一实体已有未解决冲突时，保留最早的本地副本、更新远端副本
fn save_conflict_record(conn: &Connection, entity_id: &str, local_json: &str, remote_payload: &serde_json::Value) {
    let detected_at = now_iso();
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM conflicts WHERE entity_type = 'task' AND entity_id = ?1",
            params![entity_id],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    if let Some(id) = existing {
        let _ = conn.execute(
            "UPDATE conflicts SET remote = ?1, detected_at = ?2 WHERE id = ?3",
            params![remote_payload.to_string(), detected_at, id],
        );
        return;
    }
    let local: serde_json::Value =
        serde_json::from_str(local_json).unwrap_or(serde_json::Value::Null);
    let rec = ConflictRecord {
        id: uuid::Uuid::new_v4().to_string(),
        entity_type: EntityType::Task,
        entity_id: entity_id.to_string(),
        local,
        remote: remote_payload.clone(),
        detected_at,
    };
    let _ = conn.execute(
        "INSERT INTO conflicts (id, entity_type, entity_id, local, remote, detected_at)
         VALUES (?1, 'task', ?2, ?3, ?4, ?5)",
        params![
            rec.id,
            rec.entity_id,
            serde_json::to_string(&rec.local).unwrap_or_default(),
            serde_json::to_string(&rec.remote).unwrap_or_default(),
            rec.detected_at,
        ],
    );
}

/// 该实体 id 在本地是否已存在
fn entity_exists(conn: &Connection, table: &str, id: &str) -> Result<bool, String> {
    conn.query_row(&format!("SELECT 1 FROM {table} WHERE id = ?1"), params![id], |_| Ok(()))
        .optional()
        .map_err(|e| e.to_string())
        .map(|r| r.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_store(tag: &str) -> (Store, PathBuf) {
        let mut p = std::env::temp_dir();
        p.push(format!("taskapp-test-{tag}-{}.db", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_file(&p);
        let store = Store::open(&p).expect("打开临时库");
        (store, p)
    }

    /// 复现线上问题：前端只传 name（无 id），应能创建成功并被列出
    #[test]
    fn create_task_from_partial_json() {
        let (store, path) = temp_store("task");
        let task: Task = serde_json::from_str(r#"{"name":"买牛奶","status":"todo"}"#).unwrap();
        let saved = store.upsert_task(task).expect("创建任务");
        assert!(!saved.id.is_empty(), "后端应生成 id");

        let all = store.list_tasks().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "买牛奶");
        assert_eq!(store.max_seq().unwrap(), 1, "应写入一条变更日志");
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn create_directory_from_partial_json() {
        let (store, path) = temp_store("dir");
        let dir: Directory = serde_json::from_str(r#"{"name":"工作","parent_id":null}"#).unwrap();
        let saved = store.upsert_directory(dir).expect("创建目录");
        assert!(!saved.id.is_empty());

        // 子目录
        let sub: Directory =
            serde_json::from_str(&format!(r#"{{"name":"子目录","parent_id":"{}"}}"#, saved.id)).unwrap();
        let sub_saved = store.upsert_directory(sub).unwrap();

        let all = store.list_directories().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(sub_saved.parent_id.as_deref(), Some(saved.id.as_str()));
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 软删除后不应再出现在列表里
    #[test]
    fn deleted_task_hidden() {
        let (store, path) = temp_store("del");
        let task: Task = serde_json::from_str(r#"{"name":"临时任务"}"#).unwrap();
        let saved = store.upsert_task(task).unwrap();
        store.delete_task(&saved.id).unwrap();
        assert!(store.list_tasks().unwrap().is_empty());
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 首次运行预置分类只执行一次
    #[test]
    fn seed_defaults_idempotent() {
        let (store, path) = temp_store("seed");
        store.seed_defaults().unwrap();
        let first = store.list_categories().unwrap().len();
        assert_eq!(first, 3);
        store.seed_defaults().unwrap();
        assert_eq!(store.list_categories().unwrap().len(), 3, "重复 seed 不应再加");
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 回收站：删除 → 出现在回收站 → 恢复 → 回到列表
    #[test]
    fn trash_restore_flow() {
        let (store, path) = temp_store("trash");
        let task: Task = serde_json::from_str(r#"{"name":"待回收"}"#).unwrap();
        let saved = store.upsert_task(task).unwrap();
        store.delete_task(&saved.id).unwrap();

        assert!(store.list_tasks().unwrap().is_empty());
        assert_eq!(store.list_deleted_tasks().unwrap().len(), 1);

        let restored = store.restore_task(&saved.id).unwrap();
        assert!(!restored.deleted);
        assert_eq!(store.list_tasks().unwrap().len(), 1);
        assert!(store.list_deleted_tasks().unwrap().is_empty());

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 彻底删除 & 清空回收站
    #[test]
    fn trash_purge_and_empty() {
        let (store, path) = temp_store("purge");
        for name in ["a", "b", "c"] {
            let t: Task = serde_json::from_str(&format!(r#"{{"name":"{name}"}}"#)).unwrap();
            let saved = store.upsert_task(t).unwrap();
            store.delete_task(&saved.id).unwrap();
        }
        assert_eq!(store.list_deleted_tasks().unwrap().len(), 3);

        // 彻底删除一个
        let one = store.list_deleted_tasks().unwrap()[0].id.clone();
        store.purge_task(&one).unwrap();
        assert_eq!(store.list_deleted_tasks().unwrap().len(), 2);

        // 清空
        let n = store.empty_trash().unwrap();
        assert_eq!(n, 2);
        assert!(store.list_deleted_tasks().unwrap().is_empty());

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 未删除的任务不能被 purge 掉（防误删）
    #[test]
    fn purge_only_affects_trashed() {
        let (store, path) = temp_store("purgeguard");
        let t: Task = serde_json::from_str(r#"{"name":"正常任务"}"#).unwrap();
        let saved = store.upsert_task(t).unwrap();
        store.purge_task(&saved.id).unwrap(); // 不是 deleted=1，应无效
        assert_eq!(store.list_tasks().unwrap().len(), 1);
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 模板：创建（部分字段）→ 列表 → 读取 → 删除
    #[test]
    fn template_crud() {
        let (store, path) = temp_store("tpl");
        let tpl: Template = serde_json::from_str(
            r#"{"name":"每周周报","priority":"high","subtasks":[{"id":"a","name":"收集数据","done":false}]}"#,
        )
        .unwrap();
        let saved = store.upsert_template(tpl).unwrap();
        assert!(!saved.id.is_empty());

        let all = store.list_templates().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "每周周报");
        assert_eq!(all[0].subtasks.len(), 1);

        assert!(store.get_template(&saved.id).unwrap().is_some());
        store.delete_template(&saved.id).unwrap();
        assert!(store.list_templates().unwrap().is_empty());
        assert!(store.get_template(&saved.id).unwrap().is_none());

        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 模板删除后应留下 deleted 变更（用于同步）
    #[test]
    fn template_delete_logs_change() {
        let (store, path) = temp_store("tpldel");
        let tpl: Template = serde_json::from_str(r#"{"name":"临时模板"}"#).unwrap();
        let saved = store.upsert_template(tpl).unwrap();
        store.delete_template(&saved.id).unwrap();
        let changes = store.changes_since(0).unwrap();
        assert!(changes.iter().any(|c| matches!(c.entity_type, EntityType::Template)
            && matches!(c.op, crate::models::ChangeOp::Delete)));
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 密码只存系统凭据，绝不能出现在 SQLite 的 app_settings 中
    #[test]
    fn saved_settings_never_store_password_plaintext() {
        let (store, path) = temp_store("securepwd");
        let mut settings = AppSettings::default();
        settings.webdav.password = "super-secret-token".into();
        // keyring 服务不可用时 set_settings 会返回错误；此时跳过断言避免环境依赖
        if store.set_settings(&settings).is_ok() {
            let raw = store.get_kv("app_settings").unwrap().unwrap();
            assert!(!raw.contains("super-secret-token"), "密码明文写入了数据库");
            let parsed: AppSettings = serde_json::from_str(&raw).unwrap();
            assert!(parsed.webdav.password.is_empty());
        }
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 通知历史：写入 → 未读计数 → 标记已读 → 清空
    #[test]
    fn notification_history_flow() {
        let (store, path) = temp_store("notifyhist");
        assert_eq!(store.unread_notification_count().unwrap(), 0);
        store.add_notification("task-1", "Due", "已到期", "「任务一」已到期").unwrap();
        store.add_notification("task-2", "Upcoming", "即将到期", "「任务二」还有 10 分钟").unwrap();
        assert_eq!(store.unread_notification_count().unwrap(), 2);
        let list = store.list_notifications(10).unwrap();
        assert_eq!(list.len(), 2);
        assert!(!list[0].read);
        store.mark_notifications_read(&[list[0].id.clone()]).unwrap();
        assert_eq!(store.unread_notification_count().unwrap(), 1);
        store.mark_all_notifications_read().unwrap();
        assert_eq!(store.unread_notification_count().unwrap(), 0);
        store.clear_notifications().unwrap();
        assert!(store.list_notifications(10).unwrap().is_empty());
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 同步日志：追加、按时间倒序、limit、清空
    #[test]
    fn sync_log_crud() {
        let (store, path) = temp_store("synclog");
        let mk = |id: &str, created: &str| SyncLog {
            id: id.into(),
            created_at: created.into(),
            backend: "http".into(),
            trigger: "auto".into(),
            status: "success".into(),
            pushed: 1, pulled: 2, conflicts: 0,
            unresolved_conflicts: 0,
            duration_ms: 123,
            message: "推送 1 / 拉取 2 / 新增冲突 0".into(),
        };
        store.add_sync_log(&mk("a", "2026-01-01T00:00:00Z")).unwrap();
        store.add_sync_log(&mk("b", "2026-01-02T00:00:00Z")).unwrap();
        let all = store.list_sync_logs(100).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "b", "最新日志应排在最前");
        assert_eq!(all[1].pushed, 1);
        assert_eq!(all[0].duration_ms, 123);
        let one = store.list_sync_logs(1).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].id, "b");
        store.clear_sync_logs().unwrap();
        assert!(store.list_sync_logs(100).unwrap().is_empty());
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 完成时间打点：转 done 时记 completed_at，撤销完成时清空
    #[test]
    fn completed_at_stamped_on_status_change() {
        let (store, path) = temp_store("completedat");
        let saved = store.upsert_task(serde_json::from_str(r#"{"name":"打点测试"}"#).unwrap()).unwrap();
        assert!(saved.completed_at.is_none());

        let mut done = saved.clone();
        done.status = TaskStatus::Done;
        let done = store.upsert_task(done).unwrap();
        assert!(done.completed_at.is_some(), "转 done 应打点 completed_at");

        // 保持 done 再次保存：打点时间不应被刷新
        let again = store.upsert_task(done.clone()).unwrap();
        assert_eq!(again.completed_at, done.completed_at);

        let mut reopen = done.clone();
        reopen.status = TaskStatus::Todo;
        let reopen = store.upsert_task(reopen).unwrap();
        assert!(reopen.completed_at.is_none(), "撤销完成应清空 completed_at");
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 回归：同一实体的 HTTP 冲突只保留一条，重复同步不累积
    #[test]
    fn http_conflict_dedupes_by_entity() {
        let (store, path) = temp_store("conflictdedupe");
        store.save_http_conflict("task", "t1", "{\"name\":\"本地\"}", "{\"name\":\"云端\"}", 7).unwrap();
        assert_eq!(store.list_conflicts().unwrap().len(), 1);
        store.save_http_conflict("task", "t1", "{\"name\":\"本地2\"}", "{\"name\":\"云端2\"}", 8).unwrap();
        assert_eq!(store.list_conflicts().unwrap().len(), 1, "同实体冲突应去重");
        let c = &store.list_conflicts().unwrap()[0];
        assert_eq!(c.local["name"], "本地2");
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// 回归：旧版数据库（conflicts 无 server_rev 列）打开后应自动加列
    #[test]
    fn migrate_conflicts_server_rev() {
        let mut p = std::env::temp_dir();
        p.push(format!("taskapp-test-migrate-{}.db", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_file(&p);
        {
            let conn = rusqlite::Connection::open(&p).unwrap();
            conn.execute_batch(
                "CREATE TABLE conflicts (
                    id TEXT PRIMARY KEY, entity_type TEXT NOT NULL, entity_id TEXT NOT NULL,
                    local TEXT NOT NULL, remote TEXT NOT NULL, detected_at TEXT NOT NULL
                 );",
            ).unwrap();
        }
        let store = Store::open(&p).expect("旧库应能升级打开");
        store.save_http_conflict("task", "t1", "{}", "{}", 6).unwrap();
        assert_eq!(store.list_conflicts().unwrap().len(), 1);
        drop(store);
        let _ = std::fs::remove_file(p);
    }

    /// 回归：解决冲突（保留云端）应写回云端实体并校正 base_rev
    #[test]
    fn resolve_conflict_remote_applies_server_payload() {
        let (store, path) = temp_store("resolveremote");
        let local = store.upsert_task(serde_json::from_str(r#"{"id":"t1","name":"旧本地"}"#).unwrap()).unwrap();
        let remote = serde_json::to_string(&Task {
            name: "云端新版".into(),
            ..local.clone()
        }).unwrap();
        store.save_http_conflict("task", &local.id, &serde_json::to_string(&local).unwrap(), &remote, 9).unwrap();
        let cid = store.list_conflicts().unwrap()[0].id.clone();

        store.resolve_conflict(&cid, "remote", None).unwrap();
        let saved = store.get_task(&local.id).unwrap().unwrap();
        assert_eq!(saved.name, "云端新版", "保留云端应写回远端内容");
        assert_eq!(store.entity_rev("task", &local.id).unwrap(), 9, "base_rev 应校正为服务端 rev");
        assert!(store.list_conflicts().unwrap().is_empty(), "解决后冲突记录应删除");
        drop(store);
        let _ = std::fs::remove_file(path);
    }
}
//! 数据库定时备份管理。
//! - 每日一个 SQLite 一致性快照：`sync-server-YYYY-MM-DD.db`
//! - 使用 SQLite VACUUM INTO 在持锁状态下生成，保证备份点一致
//! - 自动清理超过保留期的备份；API 删除做严格文件名校验防目录穿越

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Duration, NaiveDate, Utc};

use crate::models::BackupInfo;
use crate::store::Store;

pub struct BackupManager {
    backup_dir: PathBuf,
    retention_days: u64,
}

impl BackupManager {
    /// backup_dir 为 None 时默认使用 db 同目录下的 backups/
    pub fn new(db_path: PathBuf, backup_dir: Option<PathBuf>, retention_days: u64) -> Self {
        let dir = backup_dir.unwrap_or_else(|| {
            db_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("backups")
        });
        Self { backup_dir: dir, retention_days }
    }

    /// 生成当天备份。若当天文件已存在则直接返回，不重复生成。
    /// 持有 Store 锁调用，确保与写入互斥。
    pub fn create_backup(&self, store: &std::sync::Mutex<Store>) -> Result<BackupInfo, String> {
        fs::create_dir_all(&self.backup_dir)
            .map_err(|e| format!("创建备份目录失败: {e}"))?;
        let date = Utc::now().format("%Y-%m-%d").to_string();
        let name = format!("sync-server-{date}.db");
        let target = self.backup_dir.join(&name);
        if !target.exists() {
            // 先写临时文件，成功后再原子改名，避免中途失败留下半个备份
            let tmp = self.backup_dir.join(format!(".{name}.tmp"));
            if tmp.exists() {
                fs::remove_file(&tmp).map_err(|e| format!("清理临时备份失败: {e}"))?;
            }
            let store = store.lock().unwrap();
            store
                .vacuum_into(&tmp)
                .map_err(|e| format!("生成备份失败: {e}"))?;
            drop(store);
            fs::rename(&tmp, &target).map_err(|e| format!("写入备份文件失败: {e}"))?;
        }
        self.info_for(&name)
    }

    pub fn list_backups(&self) -> Result<Vec<BackupInfo>, String> {
        if !self.backup_dir.exists() {
            return Ok(Vec::new());
        }
        let mut result = Vec::new();
        let entries = fs::read_dir(&self.backup_dir)
            .map_err(|e| format!("读取备份目录失败: {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("读取备份项失败: {e}"))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_valid_backup_name(&name) {
                result.push(self.info_for(&name)?);
            }
        }
        // 文件名含日期，倒序即最新在前
        result.sort_by(|a, b| b.name.cmp(&a.name));
        Ok(result)
    }

    pub fn delete_backup(&self, name: &str) -> Result<(), String> {
        if !is_valid_backup_name(name) {
            return Err("无效的备份文件名".into());
        }
        let path = self.backup_dir.join(name);
        if !path.exists() {
            return Err(format!("备份不存在: {name}"));
        }
        fs::remove_file(&path).map_err(|e| format!("删除备份失败: {e}"))
    }

    /// 删除超过保留期的备份，返回删除数量
    pub fn cleanup(&self) -> Result<usize, String> {
        let today = Utc::now().date_naive();
        let mut removed = 0usize;
        for info in self.list_backups()? {
            if let Some(date) = date_from_name(&info.name) {
                if today - date > Duration::days(self.retention_days as i64) {
                    self.delete_backup(&info.name)?;
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    fn info_for(&self, name: &str) -> Result<BackupInfo, String> {
        let path = self.backup_dir.join(name);
        let meta = fs::metadata(&path).map_err(|e| format!("读取备份信息失败: {e}"))?;
        let created_at = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| chrono::DateTime::<Utc>::from_timestamp(d.as_secs() as i64, 0).unwrap_or_else(Utc::now))
            .unwrap_or_else(Utc::now)
            .to_rfc3339();
        Ok(BackupInfo {
            name: name.to_string(),
            size: meta.len() as i64,
            created_at,
        })
    }
}

fn is_valid_backup_name(name: &str) -> bool {
    date_from_name(name).is_some()
}

fn date_from_name(name: &str) -> Option<NaiveDate> {
    let s = name.strip_prefix("sync-server-")?.strip_suffix(".db")?;
    if s.len() != 10 {
        return None;
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("tasktong-backup-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn touch(dir: &Path, name: &str) {
        fs::write(dir.join(name), b"dummy").unwrap();
    }

    #[test]
    fn list_backups_sorts_newest_first_and_ignores_invalid() {
        let dir = temp_dir("list");
        touch(&dir, "sync-server-2026-11-01.db");
        touch(&dir, "sync-server-2026-11-03.db");
        touch(&dir, "junk.db");
        touch(&dir, "sync-server-bad-date.db");
        let mgr = BackupManager::new(dir.join("db.sqlite"), Some(dir.clone()), 30);
        let list = mgr.list_backups().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "sync-server-2026-11-03.db");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn delete_backup_rejects_path_traversal() {
        let dir = temp_dir("delete");
        touch(&dir, "sync-server-2026-11-03.db");
        let mgr = BackupManager::new(dir.join("db.sqlite"), Some(dir.clone()), 30);
        assert!(mgr.delete_backup("../sync-server-2026-11-03.db").is_err());
        assert!(mgr.delete_backup("sync-server-2026-11-03.db/../../x").is_err());
        assert!(mgr.delete_backup("junk.db").is_err());
        assert!(mgr.delete_backup("sync-server-2026-11-03.db").is_ok());
        assert!(mgr.delete_backup("sync-server-2026-11-03.db").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cleanup_only_removes_expired() {
        let dir = temp_dir("cleanup");
        let today = Utc::now().date_naive();
        let old = (today - Duration::days(40)).format("%Y-%m-%d").to_string();
        let recent = (today - Duration::days(2)).format("%Y-%m-%d").to_string();
        touch(&dir, &format!("sync-server-{old}.db"));
        touch(&dir, &format!("sync-server-{recent}.db"));
        let mgr = BackupManager::new(dir.join("db.sqlite"), Some(dir.clone()), 30);
        assert_eq!(mgr.cleanup().unwrap(), 1);
        let list = mgr.list_backups().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, format!("sync-server-{recent}.db"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn create_backup_uses_vacuum_into_and_skips_same_day() {
        let dir = temp_dir("create");
        let db_path = dir.join("db.sqlite");
        let store = Store::open(&db_path).unwrap();
        let mgr = BackupManager::new(db_path, Some(dir.join("backups")), 30);
        let lock = Mutex::new(store);
        let first = mgr.create_backup(&lock).unwrap();
        assert!(first.name.starts_with("sync-server-"));
        assert!(first.size > 0);
        let second = mgr.create_backup(&lock).unwrap();
        assert_eq!(first.name, second.name);
        assert_eq!(mgr.list_backups().unwrap().len(), 1);
        drop(lock); // Windows 上必须先释放 Store 持有的 DB 连接才能删目录
        fs::remove_dir_all(dir).unwrap();
    }
}

//! WebDAV 密码的安全存储：系统凭据管理器（Windows 凭据管理器 / macOS Keychain / Linux Secret Service）。
//!
//! SQLite 的 app_settings 中 webdav.password 永远存空串；密码只保存在系统凭据中。
//! 兼容迁移：首次读取时若发现旧版明文密码残留，自动写入凭据管理器并清空数据库字段。

use keyring::Entry;

use crate::db::Store;

const SERVICE: &str = "com.lifay.task-app";
const USER: &str = "webdav-password";

fn entry() -> Result<Entry, String> {
    Entry::new(SERVICE, USER).map_err(|e| format!("打开系统凭据存储失败：{e}"))
}

/// 读取密码（不存在时返回空串）
pub fn get_password() -> Result<String, String> {
    match entry()?.get_password() {
        Ok(p) => Ok(p),
        // NotFound 属于正常情况：尚未配置密码
        Err(keyring::Error::NoEntry) => Ok(String::new()),
        Err(e) => Err(format!("读取密码失败：{e}")),
    }
}

/// 写入密码；密码为空时删除凭据条目
pub fn set_password(password: &str) -> Result<(), String> {
    let entry = entry()?;
    if password.is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("删除密码失败：{e}")),
        }
    } else {
        entry
            .set_password(password)
            .map_err(|e| format!("保存密码到系统凭据失败：{e}"))
    }
}

/// 迁移旧版明文密码：db 中残留密码时写入 keyring 并清空数据库字段。
/// 需要在持有 store 锁之前调用（避免与 set_settings 内部的锁嵌套）。
pub fn migrate_legacy_password(store: &Store) -> Result<(), String> {
    let mut settings = store.get_settings()?;
    if settings.webdav.password.is_empty() {
        return Ok(());
    }
    // 旧密码迁入系统凭据；若 keyring 写入失败则保留明文，避免丢失用户配置
    set_password(&settings.webdav.password)?;
    settings.webdav.password.clear();
    // 直接写 kv：set_settings 会再次剥离密码，这里传空串语义一致
    store.set_settings(&settings)?;
    Ok(())
}

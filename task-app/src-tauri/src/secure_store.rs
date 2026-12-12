//! 凭据存储：
//! - WebDAV 密码：系统凭据管理器（Windows 凭据管理器 / macOS Keychain / Linux Secret Service）
//! - HTTP 同步 token：本地配置文件 + 可逆混淆
//!   原因：本机实测 keyring 的 set_password 返回 Ok 但读回为空，不可靠；
//!   token 可随时重置，存当前用户目录（APPDATA/task-app）风险可控。
//! app_settings 中 webdav.password 永远为空串；密码只保存在系统凭据中。

use keyring::Entry;

use crate::db::Store;

const USER: &str = "webdav-password";

/// 凭据服务名：debug（开发调试）与 release（正式版）隔离，避免两套程序共用同一凭据。
/// 与 `tauri.dev.conf.json` 里 dev 构建使用的 identifier（com.lifay.task-app.dev）保持一致。
fn service_name() -> &'static str {
    if cfg!(debug_assertions) {
        "com.lifay.task-app.dev"
    } else {
        "com.lifay.task-app"
    }
}

fn entry() -> Result<Entry, String> {
    Entry::new(service_name(), USER).map_err(|e| format!("打开系统凭据存储失败：{e}"))
}

/// 读取 WebDAV 密码（不存在时返回空串）
pub fn get_password() -> Result<String, String> {
    match entry()?.get_password() {
        Ok(p) => Ok(p),
        // NotFound 属于正常情况：尚未配置密码
        Err(keyring::Error::NoEntry) => Ok(String::new()),
        Err(e) => Err(format!("读取密码失败：{e}")),
    }
}

/// 写入 WebDAV 密码；密码为空时删除凭据条目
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

/// HTTP token 存储路径：优先 APPDATA，其次 HOME。
/// debug 构建使用 `task-app-dev` 子目录，与正式版的 `task-app` 隔离。
fn token_file_path() -> Result<std::path::PathBuf, String> {
    let base = std::env::var("APPDATA")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|e| format!("无法定位配置目录: {e}"))?;
    let dir_name = if cfg!(debug_assertions) { "task-app-dev" } else { "task-app" };
    let dir = std::path::Path::new(&base).join(dir_name);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {e}"))?;
    Ok(dir.join("http_token.bin"))
}

/// 简单可逆混淆（避免明文出现在配置里；非强加密，token 可随时重置）。
fn obfuscate(data: &[u8]) -> Vec<u8> {
    const KEY: &[u8] = b"task-app-http-token-v1";
    data.iter().enumerate().map(|(i, b)| b ^ KEY[i % KEY.len()]).collect()
}

/// 读取 HTTP 同步 token（不存在返回空串）
pub fn get_token() -> Result<String, String> {
    let path = token_file_path()?;
    match std::fs::read(&path) {
        Ok(bytes) => {
            let plain = obfuscate(&bytes);
            String::from_utf8(plain).map_err(|e| format!("token 文件损坏: {e}"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("读取 token 失败: {e}")),
    }
}

/// 写入 HTTP 同步 token；空串时删除文件
pub fn set_token(token: &str) -> Result<(), String> {
    let path = token_file_path()?;
    if token.is_empty() {
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("删除 token 失败: {e}")),
        }
    } else {
        std::fs::write(&path, obfuscate(token.as_bytes()))
            .map_err(|e| format!("保存 token 失败: {e}"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_file_roundtrip() {
        set_token("roundtrip-test").unwrap();
        assert_eq!(get_token().unwrap(), "roundtrip-test");
        set_token("").unwrap();
        assert_eq!(get_token().unwrap(), "");
    }
}

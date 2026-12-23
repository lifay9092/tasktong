//! 任务通 Sync Server —— 单权威数据源入口。

mod api;
mod backup;
mod config;
mod models;
mod report;
mod store;

use tracing_subscriber::fmt::writer::MakeWriterExt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tracing_subscriber::EnvFilter;

use api::AppState;
use backup::BackupManager;
use config::Config;
use store::Store;

#[tokio::main]
async fn main() -> Result<(), String> {
    let cfg = Config::from_args()?;

    // 日志同时输出到控制台和 logs/sync-server.<日期>.log（按天轮转），
    // 便于追溯同步/网络异常；写文件失败时退化为仅控制台输出。
    let log_dir = cfg.db_path.parent().unwrap_or(std::path::Path::new(".")).join("logs");
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    if std::fs::create_dir_all(&log_dir).is_ok() {
        let file_appender = tracing_appender::rolling::daily(&log_dir, "sync-server.log");
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stdout.and(file_appender))
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }

    if let Some(parent) = cfg.db_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建数据库目录失败: {e}"))?;
    }
    let store = Arc::new(Mutex::new(Store::open(&cfg.db_path)?));
    let backup = Arc::new(BackupManager::new(
        cfg.db_path.clone(),
        cfg.backup_dir.clone(),
        cfg.backup_retention_days,
    ));
    let state = AppState::new(store.clone(), cfg.token.clone(), backup.clone());
    let app = api::router(state.clone());

    // 定时备份：启动即备份一次，之后每 24 小时。同步 VACUUM INTO 放到 blocking 线程执行。
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(24 * 3600));
        loop {
            interval.tick().await;
            let store = store.clone();
            let backup = backup.clone();
            tokio::task::spawn_blocking(move || -> Result<(), String> {
                if let Err(e) = backup.create_backup(&store) {
                    tracing::warn!("自动备份失败: {e}");
                }
                match backup.cleanup() {
                    Ok(n) if n > 0 => tracing::info!("已清理 {n} 个过期备份"),
                    Err(e) => tracing::warn!("清理过期备份失败: {e}"),
                    _ => {}
                }
                Ok(())
            })
            .await
            .ok();
        }
    });

    let tls = match (&cfg.tls_cert, &cfg.tls_key) {
        (Some(cert), Some(key)) => Some(axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key)
            .await
            .map_err(|e| format!("加载 TLS 证书失败: {e}"))?),
        _ => None,
    };

    tracing::info!("任务通 Sync Server 启动: {}  db={:?}", cfg.listen, cfg.db_path);

    if let Some(tls) = tls {
        axum_server::bind_rustls(cfg.listen.parse().map_err(|e| format!("监听地址错误: {e}"))?, tls)
            .serve(app.into_make_service())
            .await
            .map_err(|e| format!("服务运行失败: {e}"))?;
    } else {
        let listener = tokio::net::TcpListener::bind(&cfg.listen)
            .await
            .map_err(|e| format!("监听 {} 失败: {e}", cfg.listen))?;
        tracing::warn!("未配置 TLS，使用明文 HTTP（仅限本地/内网测试）");
        axum::serve(listener, app.into_make_service())
            .await
            .map_err(|e| format!("服务运行失败: {e}"))?;
    }
    Ok(())
}

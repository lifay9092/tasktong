//! 任务通 Sync Server —— 单权威数据源入口。

mod api;
mod config;
mod models;
mod store;

use std::sync::{Arc, Mutex};

use tracing_subscriber::EnvFilter;

use api::AppState;
use config::Config;
use store::Store;

#[tokio::main]
async fn main() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let cfg = Config::from_args()?;
    if let Some(parent) = cfg.db_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建数据库目录失败: {e}"))?;
    }
    let store = Store::open(&cfg.db_path)?;
    let state = AppState::new(Arc::new(Mutex::new(store)), cfg.token.clone());
    let app = api::router(state);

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

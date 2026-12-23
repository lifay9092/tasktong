//! Axum HTTP API handlers。

use std::sync::{Arc, Mutex};
use std::convert::Infallible;

use axum::{
    Json, Router,
    response::sse::{Event, KeepAlive, Sse},
    extract::{Query, State, Path},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, delete},
};
use serde::Deserialize;
use tokio::sync::broadcast;
use futures::Stream;

use crate::backup::BackupManager;
use crate::models::*;
use crate::store::Store;

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub token: String,
    /// 变更广播（SSE）。每条成功写入的变更发一个 rev 事件。
    pub event_tx: broadcast::Sender<i64>,
    /// 数据库备份管理器
    pub backup: Arc<BackupManager>,
}

impl AppState {
    pub fn new(store: Arc<Mutex<Store>>, token: String, backup: Arc<BackupManager>) -> Self {
        let (event_tx, _) = broadcast::channel(256);
        Self { store, token, event_tx, backup }
    }

    /// 广播新 rev（订阅者数量超过容量时忽略即可）。
    pub fn broadcast_rev(&self, rev: i64) {
        let _ = self.event_tx.send(rev);
    }
}

#[derive(Deserialize)]
pub struct SyncQuery {
    #[serde(default)]
    since: i64,
    #[serde(default = "default_limit")]
    limit: i64,
}

fn default_limit() -> i64 { 500 }

#[derive(Deserialize)]
pub struct ReportQuery {
    /// YYYY-MM-DD（客户端当地日期，闭区间）
    start: String,
    end: String,
    /// 客户端时区相对 UTC 的偏移分钟数（东八区 = 480），默认 480
    #[serde(default = "default_tz_offset")]
    tz_offset_minutes: i32,
    category_id: Option<String>,
    directory_id: Option<String>,
    keyword: Option<String>,
}

fn default_tz_offset() -> i32 { 480 }

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/v1/snapshot", get(snapshot_handler))
        .route("/v1/sync", get(pull_handler).post(push_handler))
        .route("/v1/import", post(import_handler))
        .route("/v1/events", get(events_handler))
        .route("/v1/report", get(report_handler))
        .route("/v1/backups", get(list_backups_handler).post(create_backup_handler))
        .route("/v1/backups/{name}", delete(delete_backup_handler))
        .layer(middleware::from_fn_with_state(state.clone(), auth_middleware));

    Router::new()
        .route("/health", get(health_handler))
        .route("/v1/auth/verify", post(verify_handler))
        .merge(protected)
        .with_state(state)
}

async fn auth_middleware(
    State(state): State<AppState>,
    headers: HeaderMap,
    req: axum::extract::Request,
    next: Next,
) -> Response {
    let authorized = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|t| t == state.token)
        .unwrap_or(false);
    if !authorized {
        tracing::warn!(
            "鉴权失败：method={} path={} has_auth_header={}",
            req.method(), req.uri().path(), headers.contains_key(header::AUTHORIZATION)
        );
        return (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "unauthorized".into(),
                message: "invalid or missing token".into(),
            }),
        )
            .into_response();
    }
    next.run(req).await
}

async fn health_handler(State(state): State<AppState>) -> Result<Json<HealthResponse>, ApiError> {
    Ok(Json(HealthResponse {
        status: "ok".into(),
        rev: state.store.lock().unwrap().server_rev()?,
        version: env!("CARGO_PKG_VERSION"),
    }))
}

async fn verify_handler(
    State(state): State<AppState>,
    Json(body): Json<VerifyRequest>,
) -> Response {
    if body.token == state.token {
        Json(VerifyResponse { ok: true }).into_response()
    } else {
        tracing::warn!("verify token 失败：提供的 token 与服务端不匹配");
        (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "unauthorized".into(),
                message: "invalid token".into(),
            }),
        )
            .into_response()
    }
}

async fn snapshot_handler(State(state): State<AppState>) -> Result<Json<SnapshotResponse>, ApiError> {
    Ok(Json(state.store.lock().unwrap().snapshot()?))
}

async fn pull_handler(
    State(state): State<AppState>,
    Query(q): Query<SyncQuery>,
) -> Result<Json<PullResponse>, ApiError> {
    let start = std::time::Instant::now();
    let resp = state.store.lock().unwrap().pull(q.since, q.limit)?;
    tracing::debug!(
        "pull since={} limit={} → {} 条, next_rev={}, 耗时={}ms",
        q.since, q.limit, resp.changes.len(), resp.next_rev, start.elapsed().as_millis()
    );
    Ok(Json(resp))
}

async fn push_handler(
    State(state): State<AppState>,
    Json(body): Json<PushRequest>,
) -> Result<Json<PushResponse>, ApiError> {
    let start = std::time::Instant::now();
    let device = body.device_id.clone();
    let change_count = body.changes.len();
    let result = state.store.lock().unwrap().push(&body)?;
    tracing::info!(
        "push device={} 变更={} → 成功={} 冲突={} server_rev={} 耗时={}ms",
        device, change_count, result.applied, result.conflicts.len(),
        result.server_rev, start.elapsed().as_millis()
    );
    for c in &result.conflicts {
        tracing::warn!(
            "冲突: change={} type={} id={} reason={} server_rev={}",
            c.id, c.entity_type, c.entity_id, c.reason, c.server_rev
        );
    }
    if result.applied > 0 && result.server_rev > 0 {
        state.broadcast_rev(result.server_rev);
    }
    Ok(Json(result))
}

async fn import_handler(
    State(state): State<AppState>,
    Json(body): Json<ImportRequest>,
) -> Result<Json<ImportResponse>, ApiError> {
    let result = state.store.lock().unwrap().import(&body)?;
    tracing::info!("import 实体={} → 成功={} server_rev={}",
        body.tasks.len() + body.directories.len() + body.categories.len() + body.templates.len(),
        result.imported, result.server_rev);
    if result.imported > 0 {
        state.broadcast_rev(result.server_rev);
    }
    Ok(Json(result))
}

/// SSE 事件流：先补发 since 之后的历史变更，再持续广播新 rev。
async fn events_handler(
    State(state): State<AppState>,
    Query(q): Query<SyncQuery>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let mut rx = state.event_tx.subscribe();
    let since = q.since;
    let store = state.store.clone();

    let stream = async_stream::stream! {
        // 1) 补发 since 之后已有的变更（最多 500 条）
        match { let s = store.lock().unwrap(); s.pull(since, 500) } {
            Ok(pull) => {
                for c in pull.changes {
                    let data = serde_json::json!({
                        "rev": c.rev,
                        "entity_type": c.entity_type,
                        "entity_id": c.entity_id,
                    }).to_string();
                    yield Ok(Event::default().event("change").data(data));
                }
            }
            Err(e) => tracing::warn!("SSE 补发历史变更失败 since={}: {}", since, e),
        }
        // 2) 持续监听广播
        loop {
            match rx.recv().await {
                Ok(rev) => {
                    let data = serde_json::json!({"rev": rev}).to_string();
                    yield Ok(Event::default().event("change").data(data));
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    let data = serde_json::json!({"rev": -1, "lagged": n}).to_string();
                    yield Ok(Event::default().event("heartbeat").data(data));
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// 周报/月报按天聚合统计（基于服务端 changes 表，覆盖所有端）
async fn report_handler(
    State(state): State<AppState>,
    Query(q): Query<ReportQuery>,
) -> Result<Json<ReportResponse>, ApiError> {
    let start = std::time::Instant::now();
    let resp = state.store.lock().unwrap().report(
        &q.start,
        &q.end,
        q.tz_offset_minutes,
        q.category_id.as_deref(),
        q.directory_id.as_deref(),
        q.keyword.as_deref(),
    )?;
    tracing::debug!(
        "report {}~{} → 活跃 {} 天 / 新建 {} / 修改 {} / 完成 {} / 耗时 {}ms",
        q.start, q.end, resp.totals.active_days, resp.totals.created,
        resp.totals.updated, resp.totals.completed, start.elapsed().as_millis()
    );
    Ok(Json(resp))
}

/// 列出备份
async fn list_backups_handler(State(state): State<AppState>) -> Result<Json<BackupListResponse>, ApiError> {
    let backups = state.backup.list_backups()?;
    Ok(Json(BackupListResponse { backups }))
}

/// 手动立即备份（同一天已有则直接返回已有备份）
async fn create_backup_handler(State(state): State<AppState>) -> Result<Json<BackupInfo>, ApiError> {
    let info = state.backup.create_backup(&state.store)?;
    Ok(Json(info))
}

/// 删除指定备份（严格校验文件名，防目录穿越）
async fn delete_backup_handler(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<DeleteBackupResponse>, ApiError> {
    if let Err(e) = state.backup.delete_backup(&name) {
        tracing::warn!("删除备份 {} 失败: {}", name, e);
        return Err(ApiError(e));
    }
    Ok(Json(DeleteBackupResponse { deleted: name }))
}

/// 统一错误转 500。
struct ApiError(String);

impl From<String> for ApiError {
    fn from(e: String) -> Self { Self(e) }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        tracing::error!("api error: {}", self.0);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "internal".into(),
                message: self.0,
            }),
        )
            .into_response()
    }
}

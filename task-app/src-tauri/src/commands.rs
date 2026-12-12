//! Tauri 命令层：前端通过 `invoke` 调用这些函数。

use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, State, WebviewWindow};

use crate::db::Store;
use crate::{log_error, log_info};
use crate::http_sync::{BackupInfo, HttpSyncConfig, HttpSyncEngine};
use crate::models::*;
use crate::secure_store;
use crate::sync::SyncEngine;

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub sync: SyncEngine,
    pub http_sync: HttpSyncEngine,
}

impl AppState {
    pub fn new_arc(store: Arc<Mutex<Store>>) -> Self {
        let sync = SyncEngine::new(store.clone());
        let http_sync = HttpSyncEngine::new(store.clone());
        Self { store, sync, http_sync }
    }
}

type R<T> = Result<ApiResponse<T>, String>;

fn ok<T>(data: T) -> R<T> {
    Ok(ApiResponse::ok(data))
}

/// 数据变更后通知所有窗口（悬浮窗据此刷新列表）
fn emit_tasks_changed(app: &AppHandle) {
    let _ = app.emit("tasks-changed", ());
}

// ==================== 读取 ====================

#[tauri::command]
pub fn list_tasks(state: State<'_, AppState>) -> R<Vec<Task>> {
    let store = state.store.lock().unwrap();
    match store.list_tasks() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn list_directories(state: State<'_, AppState>) -> R<Vec<Directory>> {
    let store = state.store.lock().unwrap();
    match store.list_directories() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn list_categories(state: State<'_, AppState>) -> R<Vec<Category>> {
    let store = state.store.lock().unwrap();
    match store.list_categories() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> R<AppSettings> {
    let store = state.store.lock().unwrap();
    match store.get_settings() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn get_counts(state: State<'_, AppState>) -> R<(i64, i64, i64)> {
    let store = state.store.lock().unwrap();
    match store.counts() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

// ==================== 写入 ====================

#[tauri::command]
pub fn upsert_task(app: AppHandle, state: State<'_, AppState>, task: Task) -> R<Task> {
    let store = state.store.lock().unwrap();
    // 记录改前状态：重复任务"非 done → done"时需生成下一周期实例
    let prev_status = store.get_task(&task.id).ok().flatten().map(|t| t.status);
    let saved = match store.upsert_task(task) {
        Ok(v) => v,
        Err(e) => return Ok(ApiResponse::err(e)),
    };
    if let Some(prev) = prev_status {
        if prev != TaskStatus::Done && saved.status == TaskStatus::Done {
            spawn_next_occurrence(&store, &saved);
        }
    }
    emit_tasks_changed(&app);
    ok(saved)
}

/// 重复任务完成时生成下一周期实例。
/// 若已存在同名同规则、到期日相同的未完成实例（如撤销后重新完成），则跳过避免重复。
fn spawn_next_occurrence(store: &Store, done: &Task) {
    let Some(next) = crate::models::next_occurrence_task(done, chrono::Local::now().naive_local())
    else {
        return;
    };
    let exists = store.list_tasks().unwrap_or_default().iter().any(|t| {
        !t.deleted
            && t.status != TaskStatus::Done
            && t.name == done.name
            && t.recurrence == done.recurrence
            && t.due_date == next.due_date
    });
    if exists {
        return;
    }
    if let Err(e) = store.upsert_task(next) {
        eprintln!("生成重复任务下一实例失败: {e}");
    }
}

/// 悬浮窗等处的「快速完成」：按 id 读取数据库最新任务后置为已完成。
/// 直接读 DB 现状再更新，避免前端用旧快照整条覆盖导致并发丢改动（upsert_task 是整条替换）。
/// 幂等：任务不存在/已删除/已完成时直接返回，不产生副作用。
#[tauri::command]
pub fn complete_task(app: AppHandle, state: State<'_, AppState>, id: String) -> R<Task> {
    let store = state.store.lock().unwrap();
    let mut task = match store.get_task(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return Ok(ApiResponse::err("任务不存在")),
        Err(e) => return Ok(ApiResponse::err(e)),
    };
    if task.deleted || task.status == TaskStatus::Done {
        return ok(task);
    }
    task.status = TaskStatus::Done;
    let saved = match store.upsert_task(task) {
        Ok(v) => v,
        Err(e) => return Ok(ApiResponse::err(e)),
    };
    // 重复任务完成时滚动生成下一周期实例（与主窗口完成行为一致）
    spawn_next_occurrence(&store, &saved);
    emit_tasks_changed(&app);
    ok(saved)
}

#[tauri::command]
pub fn delete_task(app: AppHandle, state: State<'_, AppState>, id: String) -> R<()> {
    let store = state.store.lock().unwrap();
    match store.delete_task(&id) {
        Ok(v) => {
            emit_tasks_changed(&app);
            ok(v)
        }
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn upsert_directory(state: State<'_, AppState>, dir: Directory) -> R<Directory> {
    let store = state.store.lock().unwrap();
    match store.upsert_directory(dir) {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

// ==================== 回收站 ====================

#[tauri::command]
pub fn list_deleted_tasks(state: State<'_, AppState>) -> R<Vec<Task>> {
    let store = state.store.lock().unwrap();
    match store.list_deleted_tasks() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn restore_task(app: AppHandle, state: State<'_, AppState>, id: String) -> R<Task> {
    let store = state.store.lock().unwrap();
    match store.restore_task(&id) {
        Ok(v) => {
            emit_tasks_changed(&app);
            ok(v)
        }
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn purge_task(app: AppHandle, state: State<'_, AppState>, id: String) -> R<()> {
    let store = state.store.lock().unwrap();
    match store.purge_task(&id) {
        Ok(v) => {
            emit_tasks_changed(&app);
            ok(v)
        }
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn empty_trash(app: AppHandle, state: State<'_, AppState>) -> R<usize> {
    let store = state.store.lock().unwrap();
    match store.empty_trash() {
        Ok(v) => {
            emit_tasks_changed(&app);
            ok(v)
        }
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn upsert_category(state: State<'_, AppState>, cat: Category) -> R<Category> {
    let store = state.store.lock().unwrap();
    match store.upsert_category(cat) {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: AppSettings) -> R<()> {
    // 地址/数据目录变化 → 同步游标归零，保证数据会重新推送到新位置
    let result = {
        let store = state.store.lock().unwrap();
        let endpoint_changed = match store.get_settings() {
            Ok(old) => {
                old.webdav.url.trim_end_matches('/') != settings.webdav.url.trim_end_matches('/')
                    || old.webdav.dir.trim_matches('/') != settings.webdav.dir.trim_matches('/')
            }
            Err(_) => false,
        };
        let r = store.set_settings(&settings);
        if r.is_ok() && endpoint_changed {
            if let Err(e) = store.reset_sync_cursor() {
                return Ok(ApiResponse::err(e));
            }
        }
        r
    };
    // 锁已释放，按最新设置应用悬浮窗（显隐/置顶）
    match result {
        Ok(()) => {
            let _ = crate::float::ensure(&app, &state.store, &settings.float);
            let _ = app.emit("float-settings-changed", ());
            ok(())
        }
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

// ==================== 模板 ====================

#[tauri::command]
pub fn list_templates(state: State<'_, AppState>) -> R<Vec<Template>> {
    let store = state.store.lock().unwrap();
    match store.list_templates() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn upsert_template(state: State<'_, AppState>, template: Template) -> R<Template> {
    let store = state.store.lock().unwrap();
    match store.upsert_template(template) {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn delete_template(state: State<'_, AppState>, id: String) -> R<()> {
    let store = state.store.lock().unwrap();
    match store.delete_template(&id) {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// 从模板创建任务；directory_id 可覆盖模板里的目录（如当前选中目录）
#[tauri::command]
pub fn create_task_from_template(
    state: State<'_, AppState>,
    template_id: String,
    directory_id: Option<String>,
) -> R<Task> {
    let store = state.store.lock().unwrap();
    let tpl = match store.get_template(&template_id) {
        Ok(Some(t)) => t,
        Ok(None) => return Ok(ApiResponse::err("模板不存在")),
        Err(e) => return Ok(ApiResponse::err(e)),
    };

    // 子任务需要新 id，避免与模板共享
    let subtasks: Vec<Subtask> = tpl
        .subtasks
        .iter()
        .enumerate()
        .map(|(i, s)| Subtask {
            id: uuid::Uuid::new_v4().to_string(),
            name: s.name.clone(),
            done: false,
            sort_order: i as i64,
            task_id: s.task_id.clone(),
        })
        .collect();

    let task = Task {
        id: String::new(),
        name: tpl.name.clone(),
        description: tpl.description.clone(),
        attachments: vec![],
        directory_id: directory_id.or(tpl.directory_id.clone()),
        category_id: tpl.category_id.clone(),
        priority: tpl.priority.clone(),
        due_date: None,
        due_time: None,
        remind_before: tpl.remind_before,
        remind_enabled: tpl.remind_enabled,
        recurrence: None,
        subtasks,
        status: TaskStatus::Todo,
        tags: tpl.tags.clone(),
        sort_order: 0,
        completed_at: None,
        created_at: String::new(),
        updated_at: String::new(),
        deleted: false,
    };

    match store.upsert_task(task) {
        Ok(t) => ok(t),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

// ==================== 全局快捷键 ====================

#[tauri::command]
pub fn set_global_shortcut(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    accel: String,
) -> R<String> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;

    let _ = app.global_shortcut().unregister_all();
    let trimmed = accel.trim().to_string();

    if !trimmed.is_empty() {
        match trimmed.parse::<tauri_plugin_global_shortcut::Shortcut>() {
            Ok(sc) => {
                if let Err(e) = app.global_shortcut().register(sc) {
                    return Ok(ApiResponse::err(format!("快捷键注册失败：{e}")));
                }
            }
            Err(e) => return Ok(ApiResponse::err(format!("快捷键格式无效：{e}"))),
        }
    }

    let store = state.store.lock().unwrap();
    match store.get_settings() {
        Ok(mut s) => {
            s.shortcut = trimmed.clone();
            if let Err(e) = store.set_settings(&s) {
                return Ok(ApiResponse::err(e));
            }
        }
        Err(e) => return Ok(ApiResponse::err(e)),
    }
    ok(trimmed)
}

/// 临时挂起全局快捷键（录制时用，不落库）
#[tauri::command]
pub fn suspend_shortcut(app: tauri::AppHandle) -> R<()> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let _ = app.global_shortcut().unregister_all();
    ok(())
}

/// 恢复全局快捷键（从设置读取，重新注册）
#[tauri::command]
pub fn resume_shortcut(app: tauri::AppHandle, state: State<'_, AppState>) -> R<()> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let accel = {
        let store = state.store.lock().unwrap();
        store.get_settings().map(|s| s.shortcut).unwrap_or_default()
    };
    if !accel.trim().is_empty() {
        if let Ok(sc) = accel.parse::<tauri_plugin_global_shortcut::Shortcut>() {
            let _ = app.global_shortcut().register(sc);
        }
    }
    ok(())
}

// ==================== 文本解析 ====================

#[tauri::command]
pub fn parse_task_text(text: String) -> R<crate::parse::ParsedTask> {
    ok(crate::parse::parse_task_text(&text))
}

// ==================== 同步 ====================

#[tauri::command]
pub async fn sync_now(state: State<'_, AppState>) -> Result<SyncResult, String> {
    let (backend, webdav, http_cfg, token) = {
        let store = state.store.lock().unwrap();
        let settings = store.get_settings()?;
        (settings.sync.backend.clone(), settings.webdav, settings.http.clone(), secure_store::get_token().unwrap_or_default())
    };
    log_info!("sync", "开始同步，后端={backend}，地址={}", if backend == "http" { &http_cfg.base_url } else { &webdav.url });
    let started = std::time::Instant::now();
    let result = if backend == "http" {
        if http_cfg.base_url.trim().is_empty() || token.is_empty() {
            return Err("请先配置 HTTP 服务地址和 token".into());
        }
        match state.http_sync.sync(&HttpSyncConfig {
            base_url: http_cfg.base_url,
            token,
            insecure: http_cfg.insecure,
        }).await {
            Ok(result) => {
                log_info!("sync", "HTTP 同步完成：推送={} 拉取={} 冲突={} 耗时={}ms",
                    result.applied, result.pulled, result.conflicts, started.elapsed().as_millis());
                Ok(SyncResult {
                    pulled: result.pulled,
                    pushed: result.applied,
                    conflicts: result.conflicts,
                    last_sync_at: chrono::Utc::now().to_rfc3339(),
                })
            },
            Err(e) => {
                log_error!("sync", "HTTP 同步失败：{e}（耗时 {}ms）", started.elapsed().as_millis());
                Err(e)
            },
        }
    } else {
        match state.sync.sync(&webdav).await {
            Ok(r) => {
                log_info!("sync", "WebDAV 同步完成：推送={} 拉取={} 冲突={} 耗时={}ms",
                    r.pushed, r.pulled, r.conflicts, started.elapsed().as_millis());
                Ok(r)
            },
            Err(e) => {
                log_error!("sync", "WebDAV 同步失败：{e}（耗时 {}ms）", started.elapsed().as_millis());
                Err(e)
            },
        }
    };
    result
}

/// 重置推送游标后全量同步（换目录/换服务器/数据不一致时用）
#[tauri::command]
pub async fn resync_all(state: State<'_, AppState>) -> Result<SyncResult, String> {
    let cfg = {
        let store = state.store.lock().unwrap();
        store.reset_sync_cursor()?;
        store.get_settings()?.webdav
    };
    state.sync.sync(&cfg).await
}

#[tauri::command]
pub async fn test_webdav(cfg: WebdavConfig) -> Result<String, String> {
    SyncEngine::test_connection(&cfg).await
}

// ==================== HTTP 单权威源 ====================

#[tauri::command]
pub async fn test_http_connection(cfg: HttpConfig) -> Result<String, String> {
    let token = secure_store::get_token().map_err(|e| {
        log_error!("http", "读取 API token 失败: {e}");
        e
    })?;
    if token.is_empty() {
        log_error!("http", "连接测试失败：未保存 API token");
        return Err("请先保存 API token".into());
    }
    HttpSyncEngine::test_connection(&HttpSyncConfig {
        base_url: cfg.base_url,
        token,
        insecure: cfg.insecure,
    }).await.map_err(|e| { log_error!("http", "HTTP 连接测试失败: {e}"); e })
}

#[tauri::command]
pub async fn http_bootstrap(state: State<'_, AppState>) -> Result<usize, String> {
    let (cfg, token) = {
        let store = state.store.lock().unwrap();
        let settings = store.get_settings()?;
        (settings.http.clone(), secure_store::get_token().unwrap_or_default())
    };
    if cfg.base_url.trim().is_empty() || token.is_empty() {
        log_error!("http", "HTTP 全量拉取失败：未配置服务地址或 token");
        return Err("请先配置 HTTP 服务地址和 token".into());
    }
    state.http_sync.bootstrap(&HttpSyncConfig {
        base_url: cfg.base_url,
        token,
        insecure: cfg.insecure,
    }).await.map_err(|e| { log_error!("http", "HTTP 全量拉取失败: {e}"); e })
}

#[tauri::command]
pub fn save_http_token(token: String) -> Result<(), String> {
    secure_store::set_token(&token)
}

/// 从 WebDAV legacy 迁移：把本地缓存全量导入服务端。
#[tauri::command]
pub async fn http_import_local(state: State<'_, AppState>) -> Result<usize, String> {
    let (cfg, token) = {
        let store = state.store.lock().unwrap();
        let settings = store.get_settings()?;
        (settings.http.clone(), secure_store::get_token().unwrap_or_default())
    };
    if cfg.base_url.trim().is_empty() || token.is_empty() {
        log_error!("http", "HTTP 本地导入失败：未配置服务地址或 token");
        return Err("请先配置 HTTP 服务地址和 token".into());
    }
    state.http_sync.import_local_data(&HttpSyncConfig {
        base_url: cfg.base_url, token, insecure: cfg.insecure,
    }).await.map_err(|e| { log_error!("http", "HTTP 本地导入失败: {e}"); e })
}

#[tauri::command]
pub fn http_token_exists() -> Result<bool, String> {
    Ok(!secure_store::get_token()?.is_empty())
}

// ---------- 服务端备份管理 ----------

/// 读取当前 HTTP 配置（服务地址 + token），未配置时返回错误
fn http_cfg_from_state(state: &AppState) -> Result<HttpSyncConfig, String> {
    let cfg = {
        let store = state.store.lock().unwrap();
        store.get_settings()?.http.clone()
    };
    let token = secure_store::get_token().unwrap_or_default();
    if cfg.base_url.trim().is_empty() || token.is_empty() {
        log_error!("backup", "备份操作失败：未配置 HTTP 服务地址或 token");
        return Err("请先配置 HTTP 服务地址和 token".into());
    }
    Ok(HttpSyncConfig { base_url: cfg.base_url, token, insecure: cfg.insecure })
}

#[tauri::command]
pub async fn http_list_backups(state: State<'_, AppState>) -> Result<Vec<BackupInfo>, String> {
    let cfg = http_cfg_from_state(&state)?;
    HttpSyncEngine::list_backups(&cfg).await.map_err(|e| { log_error!("backup", "列出备份失败: {e}"); e })
}

#[tauri::command]
pub async fn http_create_backup(state: State<'_, AppState>) -> Result<BackupInfo, String> {
    let cfg = http_cfg_from_state(&state)?;
    HttpSyncEngine::create_backup(&cfg).await.map_err(|e| { log_error!("backup", "创建备份失败: {e}"); e })
}

#[tauri::command]
pub async fn http_delete_backup(state: State<'_, AppState>, name: String) -> Result<(), String> {
    let cfg = http_cfg_from_state(&state)?;
    HttpSyncEngine::delete_backup(&cfg, &name).await.map_err(|e| { log_error!("backup", "删除备份 {} 失败: {}", name, e); e })
}

// ==================== 冲突 ====================

#[tauri::command]
pub fn list_conflicts(state: State<'_, AppState>) -> R<Vec<ConflictRecord>> {
    let store = state.store.lock().unwrap();
    match store.list_conflicts() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// resolution: "local" | "remote" | "merged"（merged 时需传合并后的任务）
#[tauri::command]
pub fn resolve_conflict(
    state: State<'_, AppState>,
    id: String,
    resolution: String,
    task: Option<Task>,
) -> R<()> {
    let store = state.store.lock().unwrap();
    match store.resolve_conflict(&id, &resolution, task) {
        Ok(()) => ok(()),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

// ==================== 通知中心 ====================

#[tauri::command]
pub fn list_notifications(state: State<'_, AppState>, limit: Option<i64>) -> R<Vec<Notification>> {
    let store = state.store.lock().unwrap();
    match store.list_notifications(limit.unwrap_or(100)) {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn unread_notification_count(state: State<'_, AppState>) -> R<i64> {
    let store = state.store.lock().unwrap();
    match store.unread_notification_count() {
        Ok(v) => ok(v),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn mark_notifications_read(state: State<'_, AppState>, ids: Vec<String>) -> R<()> {
    let store = state.store.lock().unwrap();
    match store.mark_notifications_read(&ids) {
        Ok(()) => ok(()),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn mark_all_notifications_read(state: State<'_, AppState>) -> R<()> {
    let store = state.store.lock().unwrap();
    match store.mark_all_notifications_read() {
        Ok(()) => ok(()),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

#[tauri::command]
pub fn clear_notifications(state: State<'_, AppState>) -> R<()> {
    let store = state.store.lock().unwrap();
    match store.clear_notifications() {
        Ok(()) => ok(()),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

// ==================== 日志 ====================

/// 前端写入日志（统一落盘到 app_data_dir/logs/task-app.log）
#[tauri::command]
pub fn write_log(level: String, target: String, message: String) {
    crate::log::write(&level, &target, &message);
}

/// 查询日志文件路径（供 UI 展示给用户）
#[tauri::command]
pub fn get_log_path() -> Option<String> {
    crate::log::log_path()
}

/// 读取最近 N 行日志
#[tauri::command]
pub fn read_logs(max_lines: usize) -> Vec<String> {
    crate::log::read_recent(max_lines)
}

// ==================== 悬浮提醒窗 ====================

/// 隐藏悬浮窗（悬浮窗右上角关闭按钮调用）。同时把 enabled 置为 false，
/// 避免下次启动又自动出现；改回显示走设置里的开关。
#[tauri::command]
pub fn hide_float_window(app: AppHandle, state: State<'_, AppState>) -> R<()> {
    {
        let store = state.store.lock().unwrap();
        if let Ok(mut s) = store.get_settings() {
            s.float.enabled = false;
            let _ = store.set_settings(&s);
        }
    }
    let _ = crate::float::hide(&app);
    let _ = app.emit("float-settings-changed", ());
    ok(())
}

/// 持久化悬浮窗当前位置尺寸（前端在 move/resize 结束时防抖调用）。
#[tauri::command]
pub fn persist_float_geometry(window: WebviewWindow, state: State<'_, AppState>) -> R<()> {
    let store = state.store.lock().unwrap();
    match crate::float::persist_geometry(&window, &store) {
        Ok(()) => ok(()),
        Err(e) => Ok(ApiResponse::err(e)),
    }
}

/// 从悬浮窗点击任务：唤起主窗口并打开该任务详情。
#[tauri::command]
pub fn open_task_in_main(app: AppHandle, id: String) -> R<()> {
    crate::float::open_task_in_main(&app, &id);
    ok(())
}

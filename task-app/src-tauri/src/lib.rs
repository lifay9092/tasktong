mod commands;
mod db;
mod float;
mod http_sync;
mod log;
mod models;
mod notify;
mod parse;
mod report;
mod secure_store;
mod sync;
mod webdav;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};

use commands::AppState;
use db::Store;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed { return; }
                    // 悬浮窗快捷键：读取当前设置匹配（快捷键可能随时在设置里改）
                    let float_accel = {
                        let state = app.try_state::<AppState>();
                        state.and_then(|s| s.store.lock().unwrap().get_settings().ok())
                            .map(|x| x.float.shortcut).unwrap_or_default()
                    };
                    if !float_accel.trim().is_empty() {
                        if let Ok(sc) = float_accel.parse::<Shortcut>() {
                            if *shortcut == sc {
                                toggle_float_window(app);
                                return;
                            }
                        }
                    }
                    // 其余快捷键（快速录入）：显示主窗并聚焦输入框
                    show_main_window(app);
                    let _ = app.emit("focus-quick-add", ());
                })
                .build(),
        )
        .setup(|app| {
            // 数据库放在应用数据目录
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("获取数据目录失败: {e}"))?;
            std::fs::create_dir_all(&data_dir)?;
            log::init(&data_dir);
            log_info!("startup", "应用启动，数据目录: {}", data_dir.display());
            let db_path = data_dir.join("task-app.db");

            let store = Store::open(&db_path)
                .map_err(|e| format!("初始化数据库失败: {e}"))?;
            // 迁移旧版明文密码到系统凭据管理器（失败不阻断启动）
            if let Err(e) = secure_store::migrate_legacy_password(&store) {
                eprintln!("[warn] 密码迁移失败：{e}");
            }
            // 首次运行预置分类
            store.seed_defaults().ok();
            let store = Arc::new(Mutex::new(store));

            let app_state = AppState::new_arc(store.clone());
            app.manage(app_state.clone());

            // 后台轮询同步（默认 20 秒，可在设置中调整）
            spawn_sync_loop(app_state.clone(), app.handle().clone());
            // SSE 实时推送（HTTP 单权威源）；断线由轮询兜底
            spawn_http_sse(app_state, app.handle().clone());
            // 到期提醒调度（30 秒粒度）
            notify::spawn(app.handle().clone(), store.clone());

            // 全局快捷键（读取设置后注册；非法值静默忽略）
            {
                let s = store.lock().unwrap();
                if let Ok(settings) = s.get_settings() {
                    for accel in [&settings.shortcut, &settings.float.shortcut] {
                        if !accel.trim().is_empty() {
                            if let Ok(sc) = accel.parse::<Shortcut>() {
                                let _ = app.global_shortcut().register(sc);
                            }
                        }
                    }
                }
            }

            // 托盘图标 + 菜单
            setup_tray(app)?;

            // 按设置显示悬浮提醒窗（默认关闭，不打扰）
            {
                let cfg = {
                    let s = store.lock().unwrap();
                    s.get_settings().map(|x| x.float).unwrap_or_default()
                };
                let _ = float::ensure_now(app.handle(), &store, &cfg);
            }
            Ok(())
        })
        // 关闭窗口时最小化到托盘，保持后台提醒；悬浮窗关闭视为关闭该功能
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                if window.label() == float::LABEL {
                    // 记录为关闭，避免重启后又自动出现
                    if let Some(state) = window.app_handle().try_state::<AppState>() {
                        let store = state.store.lock().unwrap();
                        if let Ok(mut s) = store.get_settings() {
                            s.float.enabled = false;
                            let _ = store.set_settings(&s);
                        }
                    }
                    let _ = window.app_handle().emit("float-settings-changed", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_tasks,
            commands::list_directories,
            commands::list_categories,
            commands::get_settings,
            commands::get_counts,
            commands::upsert_task,
            commands::complete_task,
            commands::delete_task,
            commands::upsert_directory,
            commands::upsert_category,
            commands::list_deleted_tasks,
            commands::restore_task,
            commands::purge_task,
            commands::empty_trash,
            commands::list_templates,
            commands::upsert_template,
            commands::delete_template,
            commands::create_task_from_template,
            commands::parse_task_text,
            commands::get_report_logs,
            commands::set_global_shortcut,
            commands::set_float_shortcut,
            commands::suspend_shortcut,
            commands::resume_shortcut,
            commands::save_settings,
            commands::sync_now,
            commands::list_sync_logs,
            commands::clear_sync_logs,
            commands::resync_all,
            commands::test_webdav,
            commands::test_http_connection,
            commands::http_bootstrap,
            commands::save_http_token,
            commands::http_token_exists,
            commands::http_import_local,
            commands::http_list_backups,
            commands::http_create_backup,
            commands::http_delete_backup,
            commands::list_conflicts,
            commands::resolve_conflict,
            commands::list_notifications,
            commands::unread_notification_count,
            commands::mark_notifications_read,
            commands::mark_all_notifications_read,
            commands::clear_notifications,
            commands::hide_float_window,
            commands::persist_float_geometry,
            commands::open_task_in_main,
            commands::write_log,
            commands::get_log_path,
            commands::read_logs,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// 托盘：左键点击显示窗口；右键菜单可显示/退出
fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let toggle_float = MenuItem::with_id(app, "float", "显示/隐藏悬浮窗", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &toggle_float, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("任务通")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "float" => toggle_float_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// 托盘菜单：显示/隐藏悬浮窗（翻转 enabled 并持久化）
fn toggle_float_window(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let (cfg, store) = {
        let s = state.store.lock().unwrap();
        match s.get_settings() {
            Ok(mut set) => {
                set.float.enabled = !set.float.enabled;
                let _ = s.set_settings(&set);
                (set.float, state.store.clone())
            }
            Err(_) => return,
        }
    };
    let _ = float::ensure(app, &store, &cfg);
    let _ = app.emit("float-settings-changed", ());
}

/// HTTP 单权威源 SSE 监听：收到变更事件立即触发一次完整同步。
/// 设置切换/退出时通过 stop watch 通道停止。
fn spawn_http_sse(state: AppState, app_handle: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let (rev_tx, mut rev_rx) = tokio::sync::watch::channel::<i64>(0);
        let (_stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        // 读取设置，HTTP 后端且自动同步时启动
        let (cfg, token, enabled) = {
            let s = state.store.lock().unwrap();
            match s.get_settings() {
                Ok(set) => (
                    crate::http_sync::HttpSyncConfig {
                        base_url: set.http.base_url.clone(),
                        token: String::new(), // 下面注入
                        insecure: set.http.insecure,
                    },
                    crate::secure_store::get_token().unwrap_or_default(),
                    set.sync.backend == "http" && set.sync.mode == "auto",
                ),
                Err(_) => (Default::default(), String::new(), false),
            }
        };
        if !enabled || cfg.base_url.trim().is_empty() || token.is_empty() { return; }
        let cfg = crate::http_sync::HttpSyncConfig { token: token.clone(), ..cfg };
        let engine = state.http_sync.clone();
        let listen = tokio::spawn(async move {
            engine.listen_events(cfg, rev_tx, stop_rx).await;
        });
        while rev_rx.changed().await.is_ok() {
            let rev = *rev_rx.borrow_and_update();
            if rev <= 0 { continue; }
            // 收到事件 → 立即同步（先推后拉），走统一入口（含冲突守卫与日志）
            if let Ok(Some(r)) = crate::commands::perform_auto_sync(&state).await {
                let _ = app_handle.emit("sync-result", r);
            }
        }
        listen.abort();
    });
}

/// 后台自动同步：按设置的间隔（默认 20 秒）周期性执行完整同步（先推后拉）。
/// 覆盖 HTTP 与 WebDAV 两种后端，统一走 `perform_auto_sync`（含冲突守卫 + 同步日志）。
/// 仅在 自动模式 + 后端已配置 时执行；手动模式下不触发。
fn spawn_sync_loop(state: AppState, app_handle: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        // 启动后稍等，避免与界面初始化抢占
        tokio::time::sleep(Duration::from_secs(3)).await;
        loop {
            let (should_sync, interval) = {
                let s = state.store.lock().unwrap();
                match s.get_settings() {
                    Ok(settings) => {
                        let configured = if settings.sync.backend == "http" {
                            !settings.http.base_url.trim().is_empty()
                                && !crate::secure_store::get_token().unwrap_or_default().is_empty()
                        } else {
                            !settings.webdav.url.trim().is_empty()
                        };
                        (
                            settings.sync.mode == "auto" && configured,
                            settings.sync.poll_interval_sec.max(10),
                        )
                    }
                    Err(_) => (false, 20),
                }
            };
            if should_sync {
                if let Ok(Some(r)) = crate::commands::perform_auto_sync(&state).await {
                    // 自动同步结果广播给主窗口（顶栏状态），日志由 perform_sync 统一落库
                    let _ = app_handle.emit("sync-result", r);
                }
            }
            tokio::time::sleep(Duration::from_secs(interval)).await;
        }
    });
}
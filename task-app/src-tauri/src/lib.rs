mod commands;
mod db;
mod models;
mod notify;
mod parse;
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
use sync::SyncEngine;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        show_main_window(app);
                        let _ = app.emit("focus-quick-add", ());
                    }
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

            app.manage(AppState::new_arc(store.clone()));

            // 后台轮询同步（默认 20 秒，可在设置中调整）
            spawn_sync_loop(store.clone());
            // 到期提醒调度（30 秒粒度）
            notify::spawn(app.handle().clone(), store.clone());

            // 全局快捷键（读取设置后注册；非法值静默忽略）
            let accel = {
                let s = store.lock().unwrap();
                s.get_settings().map(|x| x.shortcut).unwrap_or_default()
            };
            if !accel.trim().is_empty() {
                if let Ok(sc) = accel.parse::<Shortcut>() {
                    let _ = app.global_shortcut().register(sc);
                }
            }

            // 托盘图标 + 菜单
            setup_tray(app)?;
            Ok(())
        })
        // 关闭窗口时最小化到托盘，保持后台提醒
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_tasks,
            commands::list_directories,
            commands::list_categories,
            commands::get_settings,
            commands::get_counts,
            commands::upsert_task,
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
            commands::set_global_shortcut,
            commands::suspend_shortcut,
            commands::resume_shortcut,
            commands::save_settings,
            commands::sync_now,
            commands::resync_all,
            commands::test_webdav,
            commands::list_conflicts,
            commands::resolve_conflict,
            commands::list_notifications,
            commands::unread_notification_count,
            commands::mark_notifications_read,
            commands::mark_all_notifications_read,
            commands::clear_notifications,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// 托盘：左键点击显示窗口；右键菜单可显示/退出
fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("任务通")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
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

/// 后台轮询：周期性拉取远端变更。仅在配置了 WebDAV 且自动同步开启时生效。
fn spawn_sync_loop(store: Arc<Mutex<Store>>) {
    tauri::async_runtime::spawn(async move {
        // 启动后稍等，避免与界面初始化抢占
        tokio::time::sleep(Duration::from_secs(3)).await;
        loop {
            let (cfg, interval) = {
                let s = store.lock().unwrap();
                match s.get_settings() {
                    Ok(settings) => (settings.webdav, settings.sync.poll_interval_sec.max(10)),
                    Err(_) => (Default::default(), 20),
                }
            };

            if !cfg.url.trim().is_empty() {
                let engine = SyncEngine::new(store.clone());
                let _ = engine.pull_only(&cfg).await;
            }

            tokio::time::sleep(Duration::from_secs(interval)).await;
        }
    });
}
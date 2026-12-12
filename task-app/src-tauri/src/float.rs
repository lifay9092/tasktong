//! 桌面常驻悬浮提醒窗：创建/显隐/置顶/位置尺寸持久化。
//!
//! - 悬浮窗是一个独立的无边框透明窗口（label = "float"），加载 `float.html`。
//! - 位置/尺寸存设备本地 kv `float_window_state`（物理像素），重启沿用，不随设置跨端同步。
//! - 数据刷新由前端自行 invoke `list_tasks`，本模块只负责窗口生命周期。

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::db::Store;
use crate::models::FloatConfig;
use crate::{log_info, log_warn};

pub const LABEL: &str = "float";
const GEOMETRY_KEY: &str = "float_window_state";
/// 默认窗口尺寸（逻辑像素）
const DEFAULT_W: f64 = 320.0;
const DEFAULT_H: f64 = 420.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

pub fn load_geometry(store: &Store) -> Option<Geometry> {
    store
        .get_kv(GEOMETRY_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Geometry>(&s).ok())
}

fn save_geometry(store: &Store, g: Geometry) {
    if let Ok(s) = serde_json::to_string(&g) {
        let _ = store.set_kv(GEOMETRY_KEY, &s);
    }
}

/// 读取当前悬浮窗位置尺寸并持久化（前端在 move/resize 结束时防抖调用）。
pub fn persist_geometry(window: &WebviewWindow, store: &Store) -> Result<(), String> {
    let pos = window.outer_position().map_err(|e| e.to_string())?;
    let size = window.outer_size().map_err(|e| e.to_string())?;
    save_geometry(
        store,
        Geometry {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
        },
    );
    Ok(())
}

/// 同步版：确保悬浮窗存在并按配置显示/隐藏、设置置顶。已存在则只更新属性。
/// 仅应在应用启动 setup（事件循环尚未运行、主线程可安全创建窗口）中直接调用。
pub fn ensure_now(
    app: &AppHandle,
    store: &Arc<Mutex<Store>>,
    cfg: &FloatConfig,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.set_always_on_top(cfg.always_on_top);
        if cfg.enabled {
            let _ = win.show();
        } else {
            let _ = win.hide();
        }
        return Ok(());
    }
    if !cfg.enabled {
        return Ok(());
    }

    let geo = {
        let s = store.lock().unwrap();
        load_geometry(&s)
    };

    let win = match WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("float.html".into()))
        .title("任务通 · 悬浮提醒")
        .inner_size(DEFAULT_W, DEFAULT_H)
        .min_inner_size(180.0, 120.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(cfg.always_on_top)
        .skip_taskbar(true)
        .resizable(true)
        .shadow(false)
        .visible(false)
        .build()
    {
        Ok(w) => w,
        Err(e) => {
            log_warn!("float", "创建悬浮窗失败: {e}");
            return Err(e.to_string());
        }
    };
    log_info!("float", "悬浮窗已创建");

    match geo {
        Some(g) => {
            let _ = win.set_size(PhysicalSize::new(g.width.max(120), g.height.max(80)));
            let _ = win.set_position(PhysicalPosition::new(g.x, g.y));
        }
        None => default_position(&win),
    }
    clamp_to_monitor(&win);
    win.show().map_err(|e| e.to_string())?;
    log_info!("float", "悬浮窗已显示");
    Ok(())
}

/// 运行期调用（命令 / 托盘事件可能运行在主线程）：把窗口的创建/显隐/置顶放到独立线程执行。
/// 关键：绝不能在主线程同步调用 `WebviewWindowBuilder::build()`，否则 Windows 上会阻塞事件循环、
/// 导致界面卡死且窗口不显示（设置已保存，重启后由 setup 创建才出现）。
pub fn ensure(app: &AppHandle, store: &Arc<Mutex<Store>>, cfg: &FloatConfig) {
    let app = app.clone();
    let store = store.clone();
    let cfg = cfg.clone();
    std::thread::spawn(move || {
        if let Err(e) = ensure_now(&app, &store, &cfg) {
            log_warn!("float", "应用悬浮窗设置失败: {e}");
        }
    });
}

/// 隐藏悬浮窗（窗口保留，便于快速再显示）。
pub fn hide(app: &AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(LABEL) {
        win.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 从悬浮窗点击任务：唤起主窗口并打开该任务详情。
pub fn open_task_in_main(app: &AppHandle, task_id: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    let _ = app.emit_to("main", "open-task", serde_json::json!({ "id": task_id }));
}

/// 默认位置：主显示器右上角，留 24px（逻辑）边距。
fn default_position(win: &WebviewWindow) {
    if let Ok(Some(m)) = win.primary_monitor() {
        let p = m.position();
        let s = m.size();
        let scale = m.scale_factor();
        let w = (DEFAULT_W * scale) as i32;
        let margin = (24.0 * scale) as i32;
        let x = p.x + s.width as i32 - w - margin;
        let y = p.y + margin;
        let _ = win.set_position(PhysicalPosition::new(x.max(p.x), y.max(p.y)));
    }
}

/// 把窗口拉回可见区域，避免换显示器/分辨率后跑到屏外。
fn clamp_to_monitor(win: &WebviewWindow) {
    let Ok(pos) = win.outer_position() else { return };
    let Ok(size) = win.outer_size() else { return };
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    let Some(m) = monitor else { return };
    let mp = m.position();
    let ms = m.size();
    let (mx, my, mw, mh) = (mp.x, mp.y, ms.width as i32, ms.height as i32);
    let max_x = (mx + mw - size.width as i32).max(mx);
    let max_y = (my + mh - size.height as i32).max(my);
    let nx = pos.x.clamp(mx, max_x);
    let ny = pos.y.clamp(my, max_y);
    if nx != pos.x || ny != pos.y {
        let _ = win.set_position(PhysicalPosition::new(nx, ny));
    }
}

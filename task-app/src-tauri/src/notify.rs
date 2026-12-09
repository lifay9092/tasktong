//! 到期提醒调度：后台定时扫描任务，在"预警时间"和"到期时间"各通知一次。
//!
//! 关键点：
//! - 逻辑抽成纯函数 `classify`，便于单元测试（不依赖系统时间/通知 API）
//! - 已发送记录存 kv `notify_sent`（每任务每到期时刻只提醒一次，避免刷屏）
//! - 前台/托盘不需要打开窗口，后台循环即可触发

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use chrono::{Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

use crate::db::Store;
use crate::models::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyKind {
    /// 到期前预警
    Upcoming,
    /// 已到期
    Due,
}

impl NotifyKind {
    pub fn label(&self) -> &'static str {
        match self {
            NotifyKind::Upcoming => "即将到期",
            NotifyKind::Due => "已到期",
        }
    }
    /// 去重键。offset 区分同一任务的多档预警（None 表示到期事件）
    pub fn key(&self, task_id: &str, due_epoch: i64, offset: Option<i64>) -> String {
        let kind = match self {
            NotifyKind::Upcoming => "upcoming",
            NotifyKind::Due => "due",
        };
        match offset {
            Some(off) => format!("{task_id}|{kind}|{due_epoch}|{off}"),
            None => format!("{task_id}|{kind}|{due_epoch}"),
        }
    }
}

/// 解析任务的到期时间点（无 due_time 时默认当天 23:59）
/// 支持 "HH:mm:ss" 与 "HH:mm" 两种格式
pub fn task_due_at(task: &Task) -> Option<NaiveDateTime> {
    let date_s = task.due_date.as_deref()?;
    let date = NaiveDate::parse_from_str(date_s, "%Y-%m-%d").ok()?;
    let time = task
        .due_time
        .as_deref()
        .and_then(parse_time)
        .unwrap_or_else(|| NaiveTime::from_hms_opt(23, 59, 0).unwrap());
    Some(NaiveDateTime::new(date, time))
}

/// 宽松解析时间：先尝试带秒，再尝试不带秒
fn parse_time(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s.trim(), "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(s.trim(), "%H:%M"))
        .ok()
}

/// 判断该任务在 `now` 时刻应触发哪类提醒
/// 兼容旧测试的简化封装：按默认配置取第一个事件
#[cfg(test)]
pub fn classify(task: &Task, now: NaiveDateTime) -> Option<(NotifyKind, NaiveDateTime)> {
    events(task, now, &ReminderConfig::default())
        .into_iter()
        .map(|(k, d, _)| (k, d))
        .next()
}

/// 该任务当前应触发的事件列表：(类型, 到期时刻, 提前分钟 offset)
/// - 到期事件 offset = 0
/// - 预警事件：任务显式设置 remind_before 则只用它；否则用全局多档 offsets
pub fn events(task: &Task, now: NaiveDateTime, cfg: &ReminderConfig) -> Vec<(NotifyKind, NaiveDateTime, i64)> {
    if task.deleted || matches!(task.status, TaskStatus::Done) {
        return vec![];
    }
    let Some(due) = task_due_at(task) else { return vec![] };
    // 过期超过 24 小时不再提醒（避免陈旧任务天天响）
    if now > due + Duration::hours(24) {
        return vec![];
    }

    let mut out = Vec::new();
    if now >= due {
        out.push((NotifyKind::Due, due, 0));
        return out;
    }
    if task.remind_enabled {
        let offsets: Vec<i64> = match task.remind_before {
            Some(b) => vec![b.max(0)],
            None => cfg.offsets.iter().map(|o| (*o).max(0)).collect(),
        };
        // 只触发"最接近到期"的那一档，避免同一次扫描连环弹多条
        let nearest = offsets
            .into_iter()
            .filter(|off| now >= due - Duration::minutes(*off))
            .min();
        if let Some(off) = nearest {
            out.push((NotifyKind::Upcoming, due, off));
        }
    }
    out
}

/// 是否处于免打扰时段（支持跨午夜：start > end）
pub fn in_dnd(now_time: NaiveTime, cfg: &ReminderConfig) -> bool {
    if !cfg.dnd_enabled {
        return false;
    }
    let (Some(s), Some(e)) = (parse_time(&cfg.dnd_start), parse_time(&cfg.dnd_end)) else {
        return false;
    };
    if s == e {
        return false; // 起止相同视为未设置
    }
    if s < e {
        now_time >= s && now_time < e
    } else {
        now_time >= s || now_time < e // 跨午夜
    }
}

fn epoch_of(naive: NaiveDateTime) -> i64 {
    Local
        .from_local_datetime(&naive)
        .single()
        .map(|dt| dt.timestamp())
        .unwrap_or_else(|| chrono::Utc::now().timestamp())
}

fn load_sent(store: &Store) -> HashSet<String> {
    store
        .get_kv("notify_sent")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

fn save_sent(store: &Store, sent: &HashSet<String>) {
    // 只保留最近 500 条，避免无限增长
    let mut v: Vec<String> = sent.iter().cloned().collect();
    v.sort();
    if v.len() > 500 {
        v = v.split_off(v.len() - 500);
    }
    if let Ok(json) = serde_json::to_string(&v) {
        let _ = store.set_kv("notify_sent", &json);
    }
}

/// 扫描一次：返回本次新触发的通知（不发送，便于测试/复用）
/// 返回 (任务 id, 类型, 任务名, 提前分钟 offset)
pub fn scan(store: &Store, now: NaiveDateTime) -> Vec<(String, NotifyKind, String, i64)> {
    let cfg = store.get_settings().map(|s| s.reminder).unwrap_or_default();

    // 免打扰时段：不发送、也不记为已发送（结束后仍会照常提醒）
    if in_dnd(now.time(), &cfg) {
        return vec![];
    }

    let tasks = match store.list_tasks() {
        Ok(t) => t,
        Err(_) => return vec![],
    };
    let sent = load_sent(store);
    let mut out = Vec::new();
    let mut newly = HashSet::new();

    for task in &tasks {
        for (kind, due, off) in events(task, now, &cfg) {
            let offset = if matches!(kind, NotifyKind::Due) { None } else { Some(off) };
            let key = kind.key(&task.id, epoch_of(due), offset);
            if sent.contains(&key) || newly.contains(&key) {
                continue;
            }
            newly.insert(key);
            out.push((task.id.clone(), kind, task.name.clone(), off));
        }
    }

    if !newly.is_empty() {
        let mut next = sent;
        next.extend(newly);
        save_sent(store, &next);
    }
    out
}

/// 人类可读的提前量文案
fn offset_text(off: i64) -> String {
    if off <= 0 {
        "即将到期".into()
    } else if off % 1440 == 0 {
        format!("还有 {} 天到期", off / 1440)
    } else if off % 60 == 0 {
        format!("还有 {} 小时到期", off / 60)
    } else {
        format!("还有 {} 分钟到期", off)
    }
}

/// 后台循环：每 30 秒扫描一次并推送系统通知
pub fn spawn(app: AppHandle, store: Arc<Mutex<Store>>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        loop {
            let now = Local::now().naive_local();
            let pending = {
                let s = store.lock().unwrap();
                scan(&s, now)
            };
            let had_pending = !pending.is_empty();

            for (task_id, kind, name, off) in pending {
                let body = match kind {
                    NotifyKind::Upcoming => format!("「{}」{}", name, offset_text(off)),
                    NotifyKind::Due => format!("「{}」已到期，记得处理", name),
                };
                let title = format!("☁️ 任务通 · {}", kind.label());
                let _ = app
                    .notification()
                    .builder()
                    .title(&title)
                    .body(&body)
                    .show();
                // 写入通知中心历史（未读）
                {
                    let s = store.lock().unwrap();
                    let _ = s.add_notification(&task_id, &format!("{kind:?}"), &title, &body);
                    // 顺手清理 90 天前的历史，避免无限增长
                    let cutoff = (chrono::Local::now() - chrono::Duration::days(90))
                        .format("%Y-%m-%dT%H:%M:%S%.3f%:z").to_string();
                    let _ = s.prune_notifications(&cutoff);
                }
                // 让前端有机会刷新（例如把过期任务标红）
                let _ = app.emit_to(
                    "main",
                    "task-reminder",
                    serde_json::json!({ "taskId": task_id, "kind": format!("{:?}", kind) }),
                );
            }

            // 有任务状态变化时通知各窗口（悬浮窗据此刷新）
            if had_pending {
                let _ = app.emit("tasks-changed", ());
            }

            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task_with(due_date: &str, due_time: Option<&str>, before: Option<i64>, enabled: bool) -> Task {
        let mut t: Task = serde_json::from_str(r#"{"name":"测试任务"}"#).unwrap();
        t.due_date = Some(due_date.into());
        t.due_time = due_time.map(|s| s.to_string());
        t.remind_before = before;
        t.remind_enabled = enabled;
        t
    }

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDateTime::new(
            NaiveDate::from_ymd_opt(y, m, d).unwrap(),
            NaiveTime::from_hms_opt(h, min, 0).unwrap(),
        )
    }

    #[test]
    fn no_due_date_never_notifies() {
        let t: Task = serde_json::from_str(r#"{"name":"无期限"}"#).unwrap();
        assert!(classify(&t, at(2026, 11, 24, 12, 0)).is_none());
    }

    #[test]
    fn upcoming_fires_at_remind_time() {
        let t = task_with("2026-11-24", Some("18:00"), Some(30), true);
        // 17:29 还不该提醒
        assert!(classify(&t, at(2026, 11, 24, 17, 29)).is_none());
        // 17:30 触发预警
        let (kind, _) = classify(&t, at(2026, 11, 24, 17, 30)).unwrap();
        assert_eq!(kind, NotifyKind::Upcoming);
        // 17:45 仍是预警
        assert_eq!(classify(&t, at(2026, 11, 24, 17, 45)).unwrap().0, NotifyKind::Upcoming);
    }

    #[test]
    fn due_fires_at_due_time() {
        let t = task_with("2026-11-24", Some("18:00"), Some(30), true);
        assert_eq!(classify(&t, at(2026, 11, 24, 18, 0)).unwrap().0, NotifyKind::Due);
        assert_eq!(classify(&t, at(2026, 11, 24, 20, 0)).unwrap().0, NotifyKind::Due);
        // 超过 24h 不再提醒
        assert!(classify(&t, at(2026, 11, 25, 19, 0)).is_none());
    }

    #[test]
    fn disabled_reminder_still_notifies_on_due() {
        let t = task_with("2026-11-24", Some("18:00"), None, false);
        assert!(classify(&t, at(2026, 11, 24, 17, 30)).is_none());
        assert_eq!(classify(&t, at(2026, 11, 24, 18, 0)).unwrap().0, NotifyKind::Due);
    }

    #[test]
    fn done_task_is_skipped() {
        let mut t = task_with("2026-11-24", Some("18:00"), Some(30), true);
        t.status = TaskStatus::Done;
        assert!(classify(&t, at(2026, 11, 24, 18, 0)).is_none());
    }

    #[test]
    fn default_time_is_end_of_day() {
        let t = task_with("2026-11-24", None, None, false);
        let due = task_due_at(&t).unwrap();
        assert_eq!(due.time(), NaiveTime::from_hms_opt(23, 59, 0).unwrap());
    }

    #[test]
    fn parses_seconds_precision() {
        let t = task_with("2026-11-24", Some("18:30:45"), None, false);
        let due = task_due_at(&t).unwrap();
        assert_eq!(due.time(), NaiveTime::from_hms_opt(18, 30, 45).unwrap());
        // 精确到秒的到期判定
        assert!(classify(&t, at(2026, 11, 24, 18, 30)).is_none());
        let later = NaiveDateTime::new(
            NaiveDate::from_ymd_opt(2026, 11, 24).unwrap(),
            NaiveTime::from_hms_opt(18, 30, 45).unwrap(),
        );
        assert_eq!(classify(&t, later).unwrap().0, NotifyKind::Due);
    }

    /// 旧的 HH:mm 数据仍然要能工作（向后兼容）
    #[test]
    fn parses_hh_mm_still_works() {
        let t = task_with("2026-11-24", Some("08:05"), None, false);
        assert_eq!(task_due_at(&t).unwrap().time(), NaiveTime::from_hms_opt(8, 5, 0).unwrap());
    }

    #[test]
    fn scan_dedupes_repeated_runs() {
        let mut p = std::env::temp_dir();
        p.push(format!("taskapp-notify-{}.db", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_file(&p);
        let store = Store::open(&p).unwrap();

        let mut t: Task = serde_json::from_str(r#"{"name":"交报告"}"#).unwrap();
        t.due_date = Some("2026-11-24".into());
        t.due_time = Some("18:00".into());
        t.remind_enabled = true;
        t.remind_before = Some(30);
        store.upsert_task(t).unwrap();

        let now = at(2026, 11, 24, 17, 40);
        assert_eq!(scan(&store, now).len(), 1, "首次扫描应触发预警");
        assert_eq!(scan(&store, now).len(), 0, "重复扫描不应再触发");

        // 到期时刻是新事件，应再触发一次
        assert_eq!(scan(&store, at(2026, 11, 24, 18, 1)).len(), 1);
        assert_eq!(scan(&store, at(2026, 11, 24, 18, 2)).len(), 0);

        drop(store);
        let _ = std::fs::remove_file(p);
    }

    /// 多档提前：任务未设单档时，用全局 offsets，且只触发最接近的一档
    #[test]
    fn multi_offsets_pick_nearest() {
        let cfg = ReminderConfig {
            offsets: vec![60, 10],
            ..Default::default()
        };
        let mut t = task_with("2026-11-24", Some("18:00"), None, true);
        t.remind_before = None;

        // 90 分钟前：还没进任何档位
        assert!(events(&t, at(2026, 11, 24, 16, 30), &cfg).is_empty());
        // 55 分钟前：命中 60 档
        let e = events(&t, at(2026, 11, 24, 17, 5), &cfg);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].2, 60);
        // 5 分钟前：命中最近的 10 档（不是同时弹 60 和 10）
        let e = events(&t, at(2026, 11, 24, 17, 55), &cfg);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].2, 10);
        // 到期：只弹到期
        let e = events(&t, at(2026, 11, 24, 18, 0), &cfg);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].0, NotifyKind::Due);
    }

    /// 任务显式设置 remind_before 时，忽略全局 offsets
    #[test]
    fn task_override_ignores_global_offsets() {
        let cfg = ReminderConfig {
            offsets: vec![60, 10],
            ..Default::default()
        };
        let t = task_with("2026-11-24", Some("18:00"), Some(5), true);
        // 15 分钟前：全局 60 档不生效（被任务覆盖为 5 档）
        assert!(events(&t, at(2026, 11, 24, 17, 45), &cfg).is_empty());
        // 4 分钟前：命中任务的 5 档
        let e = events(&t, at(2026, 11, 24, 17, 56), &cfg);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].2, 5);
    }

    #[test]
    fn dnd_window_non_wrapping() {
        let cfg = ReminderConfig {
            dnd_enabled: true,
            dnd_start: "12:00".into(),
            dnd_end: "14:00".into(),
            ..Default::default()
        };
        assert!(in_dnd(NaiveTime::from_hms_opt(13, 0, 0).unwrap(), &cfg));
        assert!(!in_dnd(NaiveTime::from_hms_opt(14, 0, 0).unwrap(), &cfg));
        assert!(!in_dnd(NaiveTime::from_hms_opt(11, 59, 0).unwrap(), &cfg));
    }

    #[test]
    fn dnd_window_wrapping_midnight() {
        let cfg = ReminderConfig {
            dnd_enabled: true,
            dnd_start: "22:00".into(),
            dnd_end: "08:00".into(),
            ..Default::default()
        };
        assert!(in_dnd(NaiveTime::from_hms_opt(23, 30, 0).unwrap(), &cfg));
        assert!(in_dnd(NaiveTime::from_hms_opt(7, 59, 0).unwrap(), &cfg));
        assert!(!in_dnd(NaiveTime::from_hms_opt(8, 0, 0).unwrap(), &cfg));
        assert!(!in_dnd(NaiveTime::from_hms_opt(12, 0, 0).unwrap(), &cfg));
    }

    /// 免打扰期间不发送，且不消耗事件（结束后仍能提醒）
    #[test]
    fn dnd_suppresses_without_consuming() {
        let mut p = std::env::temp_dir();
        p.push(format!("taskapp-dnd-{}.db", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_file(&p);
        let store = Store::open(&p).unwrap();

        // 配置免打扰 22:00-08:00
        let mut settings = store.get_settings().unwrap();
        settings.reminder.dnd_enabled = true;
        settings.reminder.dnd_start = "22:00".into();
        settings.reminder.dnd_end = "08:00".into();
        store.set_settings(&settings).unwrap();

        let mut t: Task = serde_json::from_str(r#"{"name":"夜间任务"}"#).unwrap();
        t.due_date = Some("2026-11-24".into());
        t.due_time = Some("23:30".into());
        t.remind_enabled = true;
        store.upsert_task(t).unwrap();

        // 23:20 属于免打扰 → 不发
        assert_eq!(scan(&store, at(2026, 11, 24, 23, 20)).len(), 0);
        // 到期 23:30 仍在免打扰 → 不发
        assert_eq!(scan(&store, at(2026, 11, 24, 23, 31)).len(), 0);

        // 关闭免打扰后，到期事件应补发（未在 DND 中被消耗）
        let mut s2 = store.get_settings().unwrap();
        s2.reminder.dnd_enabled = false;
        store.set_settings(&s2).unwrap();
        assert_eq!(scan(&store, at(2026, 11, 24, 23, 32)).len(), 1);

        drop(store);
        let _ = std::fs::remove_file(p);
    }
}
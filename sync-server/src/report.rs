//! 周报/月报日志统计：基于服务端 `changes` 表（全端共享的权威变更时间线）聚合每日任务情况。
//!
//! - 数据源：服务端 `changes`（含所有端推送的变更、客户端本地时刻 timestamp、完整 payload 快照）
//! - 时区：按客户端传入的 `tz_offset_minutes` 把 UTC 变更时刻换算为当地日期分组
//! - 动作判定：按 `entity_id` 追踪历史，区分 created / updated / completed / deleted / restored
//! - 修改摘要：与同实体上一条 payload 对比关键字段

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use rusqlite::Connection;
use serde_json::Value;

use crate::models::{ReportChange, ReportDay, ReportResponse, ReportTotals};

/// 动作判定所需的最小实体上下文
#[derive(Clone)]
struct PrevState {
    payload: Value,
    deleted: bool,
    status: String,
}

fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(|s| s.to_string())
}

fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

/// 生成人类可读的字段变化摘要
fn diff_summary(prev: &Value, cur: &Value, action: &str) -> Vec<String> {
    if action == "created" || action == "deleted" || action == "restored" {
        return vec![];
    }
    let mut out = Vec::new();
    let labels = [
        ("name", "名称"),
        ("status", "状态"),
        ("priority", "优先级"),
        ("due_date", "到期日"),
        ("due_time", "到期时间"),
        ("category_id", "分类"),
        ("directory_id", "目录"),
        ("description", "描述"),
    ];
    for (key, label) in labels {
        let a = str_of(prev, key).unwrap_or_default();
        let b = str_of(cur, key).unwrap_or_default();
        if a == b {
            continue;
        }
        let fmt = |s: &str| -> String {
            match key {
                "status" => match s {
                    "todo" => "待办".into(),
                    "doing" => "进行中".into(),
                    "done" => "已完成".into(),
                    "expired" => "已过期".into(),
                    _ => s.to_string(),
                },
                "priority" => match s {
                    "high" => "高".into(),
                    "medium" => "中".into(),
                    "low" => "低".into(),
                    _ => s.to_string(),
                },
                _ if s.is_empty() => "（空）".into(),
                _ => s.to_string(),
            }
        };
        out.push(format!("{} {}→{}", label, fmt(&a), fmt(&b)));
    }
    // 子任务完成状态变化单独提示
    if let (Some(a), Some(b)) = (prev.get("subtasks").and_then(|x| x.as_array()), cur.get("subtasks").and_then(|x| x.as_array())) {
        let da = a.iter().filter(|s| s.get("done").and_then(|d| d.as_bool()) == Some(true)).count();
        let db = b.iter().filter(|s| s.get("done").and_then(|d| d.as_bool()) == Some(true)).count();
        if da != db {
            out.push(format!("子任务完成 {da}→{db}"));
        }
    }
    out
}

/// 查询并聚合周报/月报数据。
///
/// - `start_date` / `end_date`：`YYYY-MM-DD`（客户端当地日期，闭区间）
/// - `tz_offset_minutes`：客户端当地时区相对 UTC 的偏移分钟数（如东八区 = 480）
/// - `category_id` / `directory_id` / `keyword`：可选过滤
pub fn query_report(
    conn: &Connection,
    start_date: &str,
    end_date: &str,
    tz_offset_minutes: i32,
    category_id: Option<&str>,
    directory_id: Option<&str>,
    keyword: Option<&str>,
) -> Result<ReportResponse, String> {
    let start = NaiveDate::parse_from_str(start_date, "%Y-%m-%d")
        .map_err(|_| format!("无效的开始日期：{start_date}"))?;
    let end = NaiveDate::parse_from_str(end_date, "%Y-%m-%d")
        .map_err(|_| format!("无效的结束日期：{end_date}"))?;
    if end < start {
        return Err("结束日期不能早于开始日期".into());
    }
    let offset = FixedOffset::east_opt(tz_offset_minutes).ok_or("无效的时区偏移")?;
    let start_utc = offset
        .from_local_datetime(&start.and_hms_opt(0, 0, 0).unwrap())
        .single()
        .ok_or("无法换算开始日期")?
        .with_timezone(&Utc);
    let end_utc = offset
        .from_local_datetime(&(end + Duration::days(1)).and_hms_opt(0, 0, 0).unwrap())
        .single()
        .ok_or("无法换算结束日期")?
        .with_timezone(&Utc);

    let mut stmt = conn
        .prepare(
            "SELECT id, entity_id, op, payload, timestamp
             FROM changes WHERE entity_type = 'task' ORDER BY rev ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut states: HashMap<String, PrevState> = HashMap::new();
    let mut days: HashMap<String, ReportDay> = HashMap::new();
    let mut touched: HashSet<String> = HashSet::new();
    let mut earliest_log_at: Option<String> = None;

    for row in rows {
        let (id, entity_id, op, payload_str, timestamp) = row.map_err(|e| e.to_string())?;
        if earliest_log_at.is_none() {
            earliest_log_at = Some(timestamp.clone());
        }
        let Some(ts) = parse_ts(&timestamp) else { continue };
        let Ok(payload) = serde_json::from_str::<Value>(&payload_str) else { continue };

        let deleted = op == "delete" || payload.get("deleted").and_then(|v| v.as_bool()) == Some(true);
        let status = str_of(&payload, "status").unwrap_or_else(|| "todo".into());
        let prev = states.get(&entity_id).cloned();
        let is_new = prev.is_none();

        // 判定动作
        let action = if is_new {
            "created"
        } else if deleted {
            "deleted"
        } else if prev.as_ref().map(|p| p.deleted).unwrap_or(false) {
            "restored"
        } else if prev.as_ref().map(|p| p.status.as_str()) != Some(status.as_str()) && status == "done" {
            "completed"
        } else {
            "updated"
        };

        // 更新状态供后续变更使用
        states.insert(
            entity_id.clone(),
            PrevState {
                payload: payload.clone(),
                deleted,
                status,
            },
        );

        // 区间过滤
        if ts < start_utc || ts >= end_utc {
            continue;
        }
        // 可选过滤（按最新 payload）
        if let Some(cat) = category_id {
            if str_of(&payload, "category_id").as_deref() != Some(cat) {
                continue;
            }
        }
        if let Some(dir) = directory_id {
            if str_of(&payload, "directory_id").as_deref() != Some(dir) {
                continue;
            }
        }
        if let Some(kw) = keyword {
            let kw = kw.to_lowercase();
            let name = str_of(&payload, "name").unwrap_or_default().to_lowercase();
            let desc = str_of(&payload, "description").unwrap_or_default().to_lowercase();
            if !name.contains(&kw) && !desc.contains(&kw) {
                continue;
            }
        }

        let local_date = ts.with_timezone(&offset).format("%Y-%m-%d").to_string();
        let changes = prev
            .as_ref()
            .map(|p| diff_summary(&p.payload, &payload, action))
            .unwrap_or_default();

        let item = ReportChange {
            id,
            entity_id: entity_id.clone(),
            timestamp: timestamp.clone(),
            action: action.to_string(),
            task_name: str_of(&payload, "name").unwrap_or_else(|| "未命名任务".into()),
            category_id: str_of(&payload, "category_id"),
            directory_id: str_of(&payload, "directory_id"),
            priority: str_of(&payload, "priority").unwrap_or_else(|| "medium".into()),
            // 服务端 changes 表不记录 origin，统一视为全端变更
            origin: "all".into(),
            changes,
        };

        let day = days.entry(local_date.clone()).or_insert_with(|| ReportDay {
            date: local_date.clone(),
            created: 0,
            updated: 0,
            completed: 0,
            deleted: 0,
            items: vec![],
        });
        match action {
            "created" => day.created += 1,
            "completed" => day.completed += 1,
            "deleted" => day.deleted += 1,
            _ => day.updated += 1,
        }
        day.items.push(item);
        touched.insert(entity_id.clone());
    }

    let mut day_list: Vec<ReportDay> = days.into_values().collect();
    day_list.sort_by(|a, b| a.date.cmp(&b.date));

    let totals = ReportTotals {
        created: day_list.iter().map(|d| d.created).sum(),
        updated: day_list.iter().map(|d| d.updated).sum(),
        completed: day_list.iter().map(|d| d.completed).sum(),
        deleted: day_list.iter().map(|d| d.deleted).sum(),
        tasks: touched.len(),
        active_days: day_list.len(),
    };

    Ok(ReportResponse {
        start_date: start_date.to_string(),
        end_date: end_date.to_string(),
        totals,
        days: day_list,
        earliest_log_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ChangeOp, EntityType, IncomingChange, PushRequest};
    use crate::store::Store;
    use serde_json::json;

    fn change(id: &str, entity_id: &str, ts: &str, payload: Value) -> IncomingChange {
        IncomingChange {
            id: id.into(),
            entity_type: EntityType::Task,
            entity_id: entity_id.into(),
            op: ChangeOp::Update,
            base_rev: 0,
            payload,
            timestamp: ts.into(),
        }
    }

    /// 模拟多端变更：设备 A 新建并修改，设备 B 完成；按东八区分组
    #[test]
    fn report_aggregates_multi_device_changes_by_local_date() {
        let mut p = std::env::temp_dir();
        p.push(format!("tasktong-report-{}.db", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_file(&p);
        let mut store = Store::open(&p).unwrap();

        // 2026-12-15 01:00 UTC = 12-15 09:00 +08:00
        let c1 = change("c1", "t1", "2026-12-15T01:00:00Z", json!({
            "id": "t1", "name": "写周报", "status": "todo", "priority": "medium",
            "created_at": "2026-12-15T01:00:00Z", "updated_at": "2026-12-15T01:00:00Z"
        }));
        // 2026-12-15 06:30 UTC = 12-15 14:30 +08:00，改优先级
        let mut c2 = change("c2", "t1", "2026-12-15T06:30:00Z", json!({
            "id": "t1", "name": "写周报", "status": "todo", "priority": "high",
            "created_at": "2026-12-15T01:00:00Z", "updated_at": "2026-12-15T06:30:00Z"
        }));
        c2.base_rev = 1;
        // 2026-12-16 10:00 UTC = 12-16 18:00 +08:00，完成
        let mut c3 = change("c3", "t1", "2026-12-16T10:00:00Z", json!({
            "id": "t1", "name": "写周报", "status": "done", "priority": "high",
            "created_at": "2026-12-15T01:00:00Z", "updated_at": "2026-12-16T10:00:00Z"
        }));
        c3.base_rev = 2;

        store.push(&PushRequest { device_id: "devA".into(), changes: vec![c1] }).unwrap();
        store.push(&PushRequest { device_id: "devA".into(), changes: vec![c2] }).unwrap();
        store.push(&PushRequest { device_id: "devB".into(), changes: vec![c3] }).unwrap();

        let r = store.report("2026-12-15", "2026-12-16", 480, None, None, None).unwrap();
        assert_eq!(r.totals.created, 1);
        assert_eq!(r.totals.updated, 1);
        assert_eq!(r.totals.completed, 1);
        assert_eq!(r.totals.tasks, 1);
        assert_eq!(r.totals.active_days, 2);

        assert_eq!(r.days[0].date, "2026-12-15");
        assert_eq!(r.days[0].items[0].action, "created");
        assert_eq!(r.days[0].items[1].action, "updated");
        assert_eq!(r.days[0].items[1].changes, vec!["优先级 中→高"]);
        assert_eq!(r.days[1].date, "2026-12-16");
        assert_eq!(r.days[1].items[0].action, "completed");
        assert!(r.days[1].items[0].changes.contains(&"状态 待办→已完成".to_string()));

        drop(store);
        let _ = std::fs::remove_file(&p);
    }

    /// 窗口之前的旧任务被修改，应判为 updated 而非 created
    #[test]
    fn old_task_update_is_not_created() {
        let mut p = std::env::temp_dir();
        p.push(format!("tasktong-report-old-{}.db", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_file(&p);
        let mut store = Store::open(&p).unwrap();

        let c1 = change("c1", "t9", "2026-12-01T02:00:00Z", json!({
            "id": "t9", "name": "旧任务", "status": "todo",
            "created_at": "2026-12-01T02:00:00Z", "updated_at": "2026-12-01T02:00:00Z"
        }));
        let mut c2 = change("c2", "t9", "2026-12-20T02:00:00Z", json!({
            "id": "t9", "name": "旧任务改名", "status": "todo",
            "created_at": "2026-12-01T02:00:00Z", "updated_at": "2026-12-20T02:00:00Z"
        }));
        c2.base_rev = 1;
        store.push(&PushRequest { device_id: "d1".into(), changes: vec![c1] }).unwrap();
        store.push(&PushRequest { device_id: "d1".into(), changes: vec![c2] }).unwrap();

        let r = store.report("2026-12-15", "2026-12-21", 480, None, None, None).unwrap();
        assert_eq!(r.totals.created, 0);
        assert_eq!(r.totals.updated, 1);
        assert_eq!(r.days[0].items[0].changes, vec!["名称 旧任务→旧任务改名"]);

        drop(store);
        let _ = std::fs::remove_file(&p);
    }
}

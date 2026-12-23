//! WebDAV legacy 模式下的周报/月报统计：从本地 change_logs 聚合。
//! HTTP 模式以服务端 `changes` 表为准（见 sync-server/src/report.rs），全端共享。

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use rusqlite::Connection;
use serde_json::Value;

use crate::models::{ReportChange, ReportDay, ReportResponse, ReportTotals};

fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(|s| s.to_string())
}

fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

#[derive(Clone)]
struct PrevState {
    payload: Value,
    deleted: bool,
    status: String,
}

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
    if let (Some(a), Some(b)) = (
        prev.get("subtasks").and_then(|x| x.as_array()),
        cur.get("subtasks").and_then(|x| x.as_array()),
    ) {
        let da = a.iter().filter(|s| s.get("done").and_then(|d| d.as_bool()) == Some(true)).count();
        let db = b.iter().filter(|s| s.get("done").and_then(|d| d.as_bool()) == Some(true)).count();
        if da != db {
            out.push(format!("子任务完成 {da}→{db}"));
        }
    }
    out
}

/// 从本地 change_logs 聚合周报/月报（WebDAV legacy 模式）。
pub fn query_local_report(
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
            "SELECT id, entity_id, op, payload, timestamp, origin
             FROM change_logs WHERE entity_type = 'task' ORDER BY seq ASC",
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
                r.get::<_, String>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut states: HashMap<String, PrevState> = HashMap::new();
    let mut days: HashMap<String, ReportDay> = HashMap::new();
    let mut touched: HashSet<String> = HashSet::new();
    let mut earliest_log_at: Option<String> = None;

    for row in rows {
        let (id, entity_id, op, payload_str, timestamp, origin) = row.map_err(|e| e.to_string())?;
        if earliest_log_at.is_none() {
            earliest_log_at = Some(timestamp.clone());
        }
        let Some(ts) = parse_ts(&timestamp) else { continue };
        let Ok(payload) = serde_json::from_str::<Value>(&payload_str) else { continue };

        let deleted = op == "delete" || payload.get("deleted").and_then(|v| v.as_bool()) == Some(true);
        let status = str_of(&payload, "status").unwrap_or_else(|| "todo".into());
        let prev = states.get(&entity_id).cloned();
        let action = if prev.is_none() {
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

        states.insert(
            entity_id.clone(),
            PrevState { payload: payload.clone(), deleted, status },
        );

        if ts < start_utc || ts >= end_utc {
            continue;
        }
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
            origin,
            changes,
        };

        let day = days.entry(local_date.clone()).or_insert_with(|| ReportDay {
            date: local_date,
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
        touched.insert(entity_id);
    }

    let mut day_list: Vec<ReportDay> = days.into_values().collect();
    day_list.sort_by(|a, b| a.date.cmp(&b.date));

    Ok(ReportResponse {
        start_date: start_date.to_string(),
        end_date: end_date.to_string(),
        totals: ReportTotals {
            created: day_list.iter().map(|d| d.created).sum(),
            updated: day_list.iter().map(|d| d.updated).sum(),
            completed: day_list.iter().map(|d| d.completed).sum(),
            deleted: day_list.iter().map(|d| d.deleted).sum(),
            tasks: touched.len(),
            active_days: day_list.len(),
        },
        days: day_list,
        earliest_log_at,
        source: "webdav".into(),
    })
}

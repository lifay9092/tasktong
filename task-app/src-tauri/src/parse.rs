//! 从粘贴的文本里提取任务信息（会议邀请、日程等）。
//!
//! 规则刻意保持"保守 + 可解释"：只提取高置信字段，其余交给用户修正。
//! - 会议识别：出现「腾讯会议 / 会议号 / 会议时间」或 3-3-3 会议号
//! - 时间识别：`YYYY-MM-DD HH:MM`、`MM-DD HH:MM`、`M月D日 HH:MM`、带「上午/下午」
//! - 名称：第一行有效文本（去掉纯链接/纯数字），会议默认「会议」
//! - 描述：会议号/入会链接

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct ParsedTask {
    pub name: String,
    pub description: Option<String>,
    /// 建议分类名（如「会议」）
    pub category_hint: Option<String>,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
}

fn two(n: u32) -> String {
    format!("{n:02}")
}

/// 从文本中提取会议号（如 123-456-789 / 529-8469-2602 / 123456789）。
/// 规则：
/// - 仅允许数字与 `-` 组成连续块，遇到其他字符（含空格、中文、冒号）即结束当前块；
/// - 块内数字须为 9~11 位，且含 `-` 时第一段固定 3 位（腾讯会议号特征），
///   避免把 `2026-12-05` 这类日期误判为会议号；
/// - **原样保留**匹配到的会议号，不截断、不重新分组。
fn find_meeting_id(text: &str) -> Option<String> {
    let mut buf = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() || ch == '-' {
            buf.push(ch);
        } else {
            if let Some(id) = valid_meeting_id(&buf) {
                return Some(id);
            }
            buf.clear();
        }
    }
    valid_meeting_id(&buf)
}

/// 校验并返回原样会议号（去掉首尾多余 `-`）
fn valid_meeting_id(buf: &str) -> Option<String> {
    let raw = buf.trim_matches('-');
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    let len = digits.len();
    if !(9..=11).contains(&len) {
        return None;
    }
    // 带分隔符时第一段须为 3 位（腾讯会议号 3-3-3 / 3-4-4 / 3-4-3 等）
    if raw.contains('-') {
        let first_len = raw.split('-').next()?.len();
        if first_len != 3 {
            return None;
        }
    }
    Some(raw.to_string())
}

fn find_time(text: &str) -> Option<(i32, u32, u32, u32, u32)> {
    let re = regex::Regex::new(
        r"(?:(20\d{2})[-/年])?(\d{1,2})[-/月](\d{1,2})日?\s*(上午|下午|晚上|中午)?\s*(\d{1,2})[:：](\d{2})",
    )
    .ok()?;
    let caps = re.captures(text)?;
    let year: i32 = caps.get(1).map(|m| m.as_str().parse().unwrap_or(0)).unwrap_or(0);
    let month: u32 = caps.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let day: u32 = caps.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut hour: u32 = caps.get(5).and_then(|m| m.as_str().parse().ok())?;
    let minute: u32 = caps.get(6).and_then(|m| m.as_str().parse().ok())?;
    if minute > 59 {
        return None;
    }
    // 下午/晚上/中午 12 小时制换算
    let ampm = caps.get(4).map(|m| m.as_str()).unwrap_or("");
    if matches!(ampm, "下午" | "晚上") && hour < 12 {
        hour += 12;
    } else if ampm == "中午" && hour < 11 {
        hour += 12;
    }
    if hour > 23 {
        return None;
    }

    // 年份缺省时用当前年份（在前端也可提示用户确认）
    let year = if year == 0 {
        chrono::Local::now().format("%Y").to_string().parse().unwrap_or(2026)
    } else {
        year
    };
    Some((year, month, day, hour, minute))
}

/// 主解析入口
pub fn parse_task_text(text: &str) -> ParsedTask {
    let text = text.trim();
    let mut out = ParsedTask::default();
    if text.is_empty() {
        return out;
    }

    let lower = text.to_lowercase();
    let is_meeting =
        text.contains("腾讯会议") || text.contains("会议号") || text.contains("会议时间") || lower.contains("tencent meeting");
    let meeting_id = find_meeting_id(text);

    // ---- 名称 ----
    let first_line = text
        .lines()
        .map(|l| l.trim())
        .find(|l| {
            !l.is_empty()
                && !l.starts_with("http")
                && !l.contains("会议号")
                && !l.chars().all(|c| c.is_ascii_digit() || c == '-' || c == ' ')
        })
        .unwrap_or("");

    // 去掉「主题：」「题目：」前缀
    let cleaned = first_line
        .trim_start_matches(|c: char| c == '#' || c == '-' || c == '*' || c == ' ')
        .trim();

    out.name = if is_meeting {
        // 会议：优先取"会议主题"里更像主题的内容，否则用「会议」
        let candidate = text
            .lines()
            .find_map(|l| {
                let l = l.trim();
                for key in ["主题：", "主题:", "会议主题：", "会议主题:"] {
                    if let Some(rest) = l.strip_prefix(key) {
                        if !rest.trim().is_empty() {
                            return Some(rest.trim().to_string());
                        }
                    }
                }
                None
            })
            .unwrap_or_else(|| {
                if cleaned.is_empty() || cleaned.contains("腾讯会议") {
                    "会议".to_string()
                } else {
                    cleaned.to_string()
                }
            });
        candidate
    } else if cleaned.is_empty() {
        "未命名任务".to_string()
    } else {
        cleaned.to_string()
    };
    if out.name.chars().count() > 60 {
        out.name = out.name.chars().take(60).collect::<String>() + "…";
    }

    // ---- 分类建议 ----
    if is_meeting {
        out.category_hint = Some("会议".to_string());
    }

    // ---- 时间 ----
    if let Some((y, m, d, h, mi)) = find_time(text) {
        out.due_date = Some(format!("{}-{}-{}", y, two(m), two(d)));
        out.due_time = Some(format!("{}:{}", two(h), two(mi)));
    }

    // ---- 描述 ----
    let mut desc_parts: Vec<String> = Vec::new();
    if let Some(id) = meeting_id {
        desc_parts.push(format!("会议号：{id}"));
    }
    if let Some(url) = text
        .lines()
        .map(|l| l.trim())
        .find(|l| l.starts_with("http://") || l.starts_with("https://"))
    {
        desc_parts.push(url.to_string());
    }
    if !desc_parts.is_empty() {
        out.description = Some(desc_parts.join("\n"));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_tencent_meeting() {
        let text = "主题：产品周会\n腾讯会议：123-456-789\n会议时间：2026-11-28 14:00-15:00\nhttps://meeting.tencent.com/dm/abc";
        let p = parse_task_text(text);
        assert_eq!(p.name, "产品周会");
        assert_eq!(p.category_hint.as_deref(), Some("会议"));
        assert_eq!(p.due_date.as_deref(), Some("2026-11-28"));
        assert_eq!(p.due_time.as_deref(), Some("14:00"));
        let desc = p.description.unwrap();
        assert!(desc.contains("123-456-789"));
        assert!(desc.contains("https://meeting.tencent.com/dm/abc"));
    }

    #[test]
    fn meeting_without_subject_falls_back() {
        let p = parse_task_text("腾讯会议\n会议号：987654321\n时间 11月28日 下午3:30");
        assert_eq!(p.name, "会议");
        assert_eq!(p.due_date.as_deref().map(|s| s.ends_with("-11-28")), Some(true));
        assert_eq!(p.due_time.as_deref(), Some("15:30"));
    }

    #[test]
    fn plain_note_no_time() {
        let p = parse_task_text("买牛奶\n顺便买鸡蛋");
        assert_eq!(p.name, "买牛奶");
        assert!(p.due_date.is_none());
        assert!(p.category_hint.is_none());
        assert!(p.description.is_none());
    }

    #[test]
    fn parse_month_day_time() {
        let p = parse_task_text("客户回访 12月5日 09:30");
        assert_eq!(p.name, "客户回访 12月5日 09:30"); // 名称保留原文，时间另行填充
        assert!(p.due_date.as_deref().unwrap().ends_with("-12-05"));
        assert_eq!(p.due_time.as_deref(), Some("09:30"));
    }

    #[test]
    fn empty_text() {
        let p = parse_task_text("   ");
        assert!(p.name.is_empty());
    }

    /// 回归：11 位会议号 529-8469-2602 曾被截断为 529-846-926
    #[test]
    fn meeting_id_11_digits_preserved_verbatim() {
        let text = "下午5点周例会，还请准时参加\n会议时间：12月22日 17:00\n腾讯会议：529-8469-2602";
        let p = parse_task_text(text);
        assert_eq!(p.description.as_deref(), Some("会议号：529-8469-2602"));
        assert_eq!(p.due_time.as_deref(), Some("17:00"));
        assert!(p.due_date.as_deref().unwrap().ends_with("-12-22"));
    }

    /// 日期/时间不应被误判为会议号
    #[test]
    fn date_and_time_not_mistaken_for_meeting_id() {
        let text = "主题：产品评审会\n腾讯会议：123-456-789\n会议时间：2026-12-05 14:00-15:30\nhttps://meeting.tencent.com/dm/abcdef";
        let p = parse_task_text(text);
        assert_eq!(p.name, "产品评审会");
        assert_eq!(p.description.as_deref(), Some("会议号：123-456-789\nhttps://meeting.tencent.com/dm/abcdef"));
    }

    /// 无分隔符 9 位会议号仍可识别并原样保留
    #[test]
    fn plain_digits_meeting_id() {
        let p = parse_task_text("会议号：987654321");
        assert_eq!(p.description.as_deref(), Some("会议号：987654321"));
    }
}
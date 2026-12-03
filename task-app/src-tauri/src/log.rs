//! 轻量文件日志：输出到应用数据目录 logs/task-app.log。
//! - 按天轮转：日志跨天或超过 5 MB 时重命名为 task-app.<日期>.log
//! - 最多保留 5 个历史文件，避免无限增长
//! - 所有写入失败静默忽略，绝不影响主流程

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static LOG_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
const MAX_BYTES: u64 = 5 * 1024 * 1024;
const KEEP_FILES: usize = 5;

/// 在 setup 中调用一次，传入 app_data_dir
pub fn init(data_dir: &Path) {
    let logs = data_dir.join("logs");
    if fs::create_dir_all(&logs).is_err() {
        return;
    }
    *LOG_PATH.lock().unwrap() = Some(logs.join("task-app.log"));
}

/// 供前端查询日志文件路径
pub fn log_path() -> Option<String> {
    LOG_PATH.lock().unwrap().as_ref().map(|p| p.to_string_lossy().into_owned())
}

fn local_date_of_secs(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn local_date() -> String {
    // 用 UTC 日期做轮转标识即可（日志内容带时间，便于追溯）
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    local_date_of_secs(secs)
}

/// Howard Hinnant 的 days-from-civil 逆运算，避免引入 chrono
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

fn timestamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let days = (secs.as_secs() / 86400) as i64;
    let rem = secs.as_secs() % 86400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{:03}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60,
        secs.subsec_millis()
    )
}

fn rotate_if_needed(path: &Path, date: &str) {
    let Ok(meta) = fs::metadata(path) else { return };
    let modified_day = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| local_date_of_secs(d.as_secs()));
    let stale = modified_day.as_deref() != Some(date);
    if meta.len() < MAX_BYTES && !stale {
        return;
    }
    let archived = path.with_file_name(format!("task-app.{date}.log"));
    let _ = fs::rename(path, archived);
    // 清理旧日志：保留最近 KEEP_FILES 个
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut olds: Vec<_> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("task-app."))
        .collect();
    if olds.len() > KEEP_FILES {
        olds.sort_by_key(|e| e.file_name());
        for old in olds.iter().take(olds.len() - KEEP_FILES) {
            let _ = fs::remove_file(old.path());
        }
    }
}

/// 写一条日志。level: INFO / WARN / ERROR
pub fn write(level: &str, target: &str, message: &str) {
    let Some(path) = LOG_PATH.lock().unwrap().clone() else { return };
    let date = local_date();
    rotate_if_needed(&path, &date);
    let line = format!("[{}] [{level}] [{target}] {message}\n", timestamp());
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// 读取最近 max_lines 行日志（供 UI 展示/导出）
pub fn read_recent(max_lines: usize) -> Vec<String> {
    let Some(path) = LOG_PATH.lock().unwrap().clone() else { return vec![] };
    let Ok(content) = fs::read_to_string(path) else { return vec![] };
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].iter().map(|s| (*s).to_string()).collect()
}

#[macro_export]
macro_rules! log_info {
    ($target:expr, $($arg:tt)*) => {
        $crate::log::write("INFO", $target, &format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_warn {
    ($target:expr, $($arg:tt)*) => {
        $crate::log::write("WARN", $target, &format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_error {
    ($target:expr, $($arg:tt)*) => {
        $crate::log::write("ERROR", $target, &format!($($arg)*))
    };
}

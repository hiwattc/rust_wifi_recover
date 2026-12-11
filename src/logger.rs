//! 아주 작은 파일 로거: `wifi_recover.log` (1 MB 넘으면 `.log.1`로 교체) + 최근 줄 메모리 보관(트레이 메뉴용).

use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_BYTES: u64 = 1024 * 1024;
const RECENT: usize = 15;

struct Inner {
    path: Option<PathBuf>,
    recent: VecDeque<String>,
    echo: bool,
}

static LOG: Mutex<Inner> = Mutex::new(Inner { path: None, recent: VecDeque::new(), echo: false });

pub fn log_path() -> PathBuf {
    crate::config::app_dir().join("wifi_recover.log")
}

pub fn init(echo_to_stdout: bool) {
    let dir = crate::config::app_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    g.path = Some(log_path());
    g.echo = echo_to_stdout;
}

pub fn write(level: &str, msg: &str) {
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let line = format!("{now} [{level}] {msg}");
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if g.echo {
        println!("{line}");
    }
    if let Some(path) = g.path.clone() {
        if std::fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false) {
            let _ = std::fs::rename(&path, path.with_extension("log.1"));
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{line}");
        }
    }
    // 메뉴에는 날짜를 빼고 시:분:초만
    let short = format!("{} {}", chrono::Local::now().format("%H:%M:%S"), msg);
    g.recent.push_back(short);
    while g.recent.len() > RECENT {
        g.recent.pop_front();
    }
}

/// 최근 로그 (오래된 것 → 최신 순)
pub fn recent() -> Vec<String> {
    let g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    g.recent.iter().cloned().collect()
}

#[macro_export]
macro_rules! info { ($($t:tt)*) => { $crate::logger::write("INFO", &format!($($t)*)) } }
#[macro_export]
macro_rules! warn { ($($t:tt)*) => { $crate::logger::write("WARN", &format!($($t)*)) } }
#[macro_export]
macro_rules! error { ($($t:tt)*) => { $crate::logger::write("ERROR", &format!($($t)*)) } }

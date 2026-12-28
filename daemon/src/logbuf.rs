use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LINES: usize = 300;
const LOG_PATH: &str = "/data/thor_tuner_rs/daemon.log";

static BUF: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

fn buf() -> &'static Mutex<VecDeque<String>> {
    BUF.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_LINES)))
}

fn timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

pub fn log(msg: &str) {
    let line = format!("{} {}", timestamp(), msg);
    if let Ok(mut q) = buf().lock() {
        if q.len() >= MAX_LINES {
            q.pop_front();
        }
        q.push_back(line.clone());
    }
    let _ = fs::create_dir_all("/data/thor_tuner_rs");
    if fs::metadata(LOG_PATH).map(|m| m.len() > 524_288).unwrap_or(false) {
        let _ = fs::rename(LOG_PATH, format!("{}.1", LOG_PATH));
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(LOG_PATH) {
        let _ = writeln!(f, "{}", line);
    }
}

pub fn recent(limit: usize) -> Vec<String> {
    if let Ok(q) = buf().lock() {
        let skip = q.len().saturating_sub(limit);
        q.iter().skip(skip).cloned().collect()
    } else {
        Vec::new()
    }
}

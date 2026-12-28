use crate::config;
use crate::logbuf;
use crate::sysfs::{self, json_escape, read_i64};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static DRAIN_CACHE: OnceLock<Mutex<Option<(Instant, String)>>> = OnceLock::new();

const BATT_HIST: &str = "/data/thor_tuner_rs/batt_hist.tsv";
const SLEEP_LOG: &str = "/data/thor_tuner_rs/sleep_log.tsv";

static SLEEP_START: Mutex<Option<(u64, i32, bool)>> = Mutex::new(None);

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn record_sleep_start(pct: i32, charging: bool) {
    if let Ok(mut g) = SLEEP_START.lock() {
        *g = Some((now_s(), pct, charging));
    }
}

pub fn record_sleep_end(pct_end: i32, charging_now: bool) {
    let Some((t0, p0, chg0)) = SLEEP_START.lock().ok().and_then(|mut g| g.take()) else {
        return;
    };
    let t1 = now_s();
    let dur = t1.saturating_sub(t0);
    if dur < 60 {
        return;
    }
    let chg = if chg0 || charging_now { 1 } else { 0 };
    let _ = fs::create_dir_all(config::DATA_DIR);
    let mut lines: Vec<String> = fs::read_to_string(SLEEP_LOG)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|s| s.to_string())
        .collect();
    lines.push(format!("{}\t{}\t{}\t{}\t{}\t{}", t0, t1, p0, pct_end, chg, read_wake_cause()));
    while lines.len() > 40 {
        lines.remove(0);
    }
    let _ = fs::write(SLEEP_LOG, lines.join("\n") + "\n");
    logbuf::log(&format!(
        "battery: sleep {}m ({}% -> {}%, chg={})",
        dur / 60,
        p0,
        pct_end,
        chg
    ));
}

pub fn parse_wake_reason(line: &str) -> &'static str {
    if line.contains("WAKE_REASON_POWER_BUTTON") {
        "power_button"
    } else if line.contains("WAKE_REASON_LID") {
        "lid"
    } else if line.contains("WAKE_REASON_PLUGGED_IN") {
        "charger"
    } else if line.contains("WAKE_REASON_WAKE_KEY") {
        "button"
    } else if line.contains("WAKE_REASON_APPLICATION") {
        "app"
    } else {
        "unknown"
    }
}

fn read_wake_cause() -> &'static str {
    let out = sysfs::sh("logcat -d -b system -s PowerGroup:I PowerManagerService:I 2>/dev/null | grep 'Waking up' | tail -n 1");
    parse_wake_reason(&out)
}

pub fn record_capacity_snapshot() {
    let full_mah = read_i64("/sys/class/power_supply/battery/charge_full", 0) / 1000;
    let design_mah = read_i64("/sys/class/power_supply/battery/charge_full_design", 0) / 1000;
    if full_mah <= 0 {
        return;
    }
    let day = now_s() / 86_400;
    let existing = fs::read_to_string(BATT_HIST).unwrap_or_default();
    if let Some(last) = existing.lines().last() {
        if last.starts_with(&format!("{}\t", day)) {
            return;
        }
    }
    let _ = fs::create_dir_all(config::DATA_DIR);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(BATT_HIST) {
        let _ = writeln!(f, "{}\t{}\t{}", day, full_mah, design_mah);
    }
}

pub fn report_json() -> String {
    record_capacity_snapshot();
    let base = crate::filters::battery_json();
    let mut sleeps = String::from("[");
    let stxt = fs::read_to_string(SLEEP_LOG).unwrap_or_default();
    let slines: Vec<&str> = stxt.lines().filter(|l| !l.trim().is_empty()).rev().take(12).collect();
    let mut first_s = true;
    for line in &slines {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 5 { continue; }
        let t0: u64 = f[0].parse().unwrap_or(0);
        let t1: u64 = f[1].parse().unwrap_or(0);
        let p0: i32 = f[2].parse().unwrap_or(0);
        let p1: i32 = f[3].parse().unwrap_or(0);
        let chg = f[4] == "1";
        let wake = f.get(5).copied().unwrap_or("unknown");
        let hrs = (t1.saturating_sub(t0) as f32 / 3600.0).max(0.01);
        let pct_hr = if chg || p1 >= p0 { 0.0 } else { (p0 - p1) as f32 / hrs };
        if !first_s { sleeps.push(','); }
        first_s = false;
        sleeps.push_str(&format!(
            "{{\"t0\":{},\"t1\":{},\"p0\":{},\"p1\":{},\"chg\":{},\"wake\":{},\"pct_hr\":{:.2}}}",
            t0, t1, p0, p1, chg, json_escape(wake), pct_hr
        ));
    }
    sleeps.push(']');

    let mut hist = String::from("[");
    let htxt = fs::read_to_string(BATT_HIST).unwrap_or_default();
    let mut first_h = true;
    for line in htxt.lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 3 { continue; }
        let (Ok(day), Ok(full), Ok(design)) = (
            f[0].trim().parse::<u64>(),
            f[1].trim().parse::<i64>(),
            f[2].trim().parse::<i64>(),
        ) else {
            continue;
        };
        if !first_h { hist.push(','); }
        first_h = false;
        hist.push_str(&format!(
            "{{\"day\":{},\"full\":{},\"design\":{}}}",
            day, full, design
        ));
    }
    hist.push(']');

    // Cached bounded background CPU check (avoids blocking ~1s on every Sleep tab open)
    let dcache = DRAIN_CACHE.get_or_init(|| Mutex::new(None));
    let cached_opt = dcache.lock().ok().and_then(|g| {
        g.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(15)).map(|(_, s)| s.clone())
    });
    let dr_arr = if let Some(cached) = cached_opt {
        cached
    } else {
        let drain = sysfs::sh("timeout 1 top -b -n 1 -o PID,USER,%CPU,ARGS 2>/dev/null | grep -E '^[[:space:]]*[0-9]+[[:space:]]+u0_a' | head -n 5");
        let mut arr = String::from("[");
        let mut first_d = true;
        for line in drain.lines() {
            let t = line.trim();
            if t.is_empty() { continue; }
            if !first_d { arr.push(','); }
            first_d = false;
            arr.push_str(&json_escape(t));
        }
        arr.push(']');
        if let Ok(mut g) = dcache.lock() {
            *g = Some((Instant::now(), arr.clone()));
        }
        arr
    };

    format!(
        "{{\"ok\":true,\"bat\":{},\"sleeps\":{},\"hist\":{},\"drain\":{}}}",
        base, sleeps, hist, dr_arr
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wake_reasons() {
        assert_eq!(parse_wake_reason("Waking up uid=1000 reason=WAKE_REASON_LID"), "lid");
        assert_eq!(parse_wake_reason("Waking up reason=WAKE_REASON_POWER_BUTTON"), "power_button");
        assert_eq!(parse_wake_reason("Waking up reason=WAKE_REASON_PLUGGED_IN"), "charger");
        assert_eq!(parse_wake_reason("Waking up reason=WAKE_REASON_APPLICATION"), "app");
        assert_eq!(parse_wake_reason("something else"), "unknown");
    }
}

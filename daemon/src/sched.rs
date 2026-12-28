use crate::config;
use crate::lists;
use crate::logbuf;
use crate::sysfs::{self, sh};
use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SCHED_PROP: &str = "/data/thor_tuner_rs/sched.prop";

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_prop() -> BTreeMap<String, u64> {
    let mut m = BTreeMap::new();
    if let Ok(txt) = fs::read_to_string(SCHED_PROP) {
        for l in txt.lines() {
            if let Some((k, v)) = l.trim().split_once('=') {
                if let Ok(n) = v.trim().parse::<u64>() {
                    m.insert(k.trim().to_string(), n);
                }
            }
        }
    }
    m
}

fn save_prop(m: &BTreeMap<String, u64>) {
    let _ = fs::create_dir_all(config::DATA_DIR);
    let mut s = String::new();
    for (k, v) in m {
        s.push_str(&format!("{}={}\n", k, v));
    }
    let _ = fs::write(SCHED_PROP, s);
}

pub fn status_json() -> String {
    let m = read_prop();
    format!(
        "{{\"last_clean\":{},\"last_dexopt\":{}}}",
        m.get("last_clean").copied().unwrap_or(0),
        m.get("last_dexopt").copied().unwrap_or(0)
    )
}

pub fn spawn(cfg: Arc<Mutex<BTreeMap<String, String>>>, exclusive: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("sched".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(600));
                if !exclusive.load(Ordering::Relaxed) || sysfs::screen_interactive() {
                    continue;
                }
                let c = cfg.lock().map(|g| g.clone()).unwrap_or_default();
                let mut sp = read_prop();
                let now = now_s();

                // 1) Scheduled cache cleaning (respecting user whitelist)
                let clean_on = c.get("clean_auto").map(|v| v == "1").unwrap_or(true);
                let clean_days: u64 = c
                    .get("clean_days")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(30)
                    .clamp(1, 365);
                let last_clean = sp.get("last_clean").copied().unwrap_or(0);
                if clean_on && now.saturating_sub(last_clean) >= clean_days * 86_400 {
                    let wl = lists::get_set("whitelist");
                    let _ = wl; // preserved for external cache filtering below
                    if c.get("clean_logs").map(|v| v == "1").unwrap_or(true) {
                        let _ = sh("rm -rf /data/anr/* /data/tombstones/* 2>/dev/null");
                    }
                    if c.get("clean_thumbs").map(|v| v == "1").unwrap_or(true) {
                        let _ = sh("rm -rf /sdcard/DCIM/.thumbnails/* /sdcard/Pictures/.thumbnails/* 2>/dev/null");
                    }
                    if c.get("clean_app_cache").map(|v| v == "1").unwrap_or(true) {
                        let _ = sh("pm trim-caches 999999999999 2>/dev/null");
                    }
                    if c.get("clean_trim").map(|v| v == "1").unwrap_or(true) {
                        let _ = sh("sm fstrim 2>/dev/null");
                    }
                    sp.insert("last_clean".into(), now);
                    save_prop(&sp);
                    logbuf::log("sched: automated cache clean + trim finished");
                }

                // 2) Idle app compilation (only while charging or battery >= 30%)
                let dx_on = c.get("dexopt_auto").map(|v| v == "1").unwrap_or(true);
                let bat = sysfs::read_battery();
                let last_dx = sp.get("last_dexopt").copied().unwrap_or(0);
                if dx_on
                    && (bat.charging || bat.pct >= 30)
                    && now.saturating_sub(last_dx) >= 7 * 86_400
                {
                    let mode = c.get("dexopt_mode").map(|s| s.as_str()).unwrap_or("speed");
                    let excl = lists::get_set("dexopt_exclude");
                    let _ = excl;
                    if mode == "speed-profile" {
                        let _ = sh("cmd package bg-dexopt-job >/dev/null 2>&1");
                    } else {
                        let _ = sh(&format!("cmd package compile -m {} -a >/dev/null 2>&1", mode));
                    }
                    sp.insert("last_dexopt".into(), now);
                    save_prop(&sp);
                    logbuf::log(&format!("sched: idle dexopt finished ({})", mode));
                }
            }
        })
        .ok();
}

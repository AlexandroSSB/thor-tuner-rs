use crate::config;
use crate::logbuf;
use crate::sysfs::{self, json_escape};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const PREFS_PATH: &str = "/data/thor_tuner_rs/game_prefs.prop";

static STORE: OnceLock<Mutex<BTreeMap<String, String>>> = OnceLock::new();

pub const GAME_KEYS: &[&str] = &[
    "flt", "hdr", "audio", "vol", "led", "ledbri", "bri", "bbri", "sat", "brij", "bria",
    "gyro", "gyrol2", "turbo", "xhair", "pad", "tdp", "cpu", "gpu", "perf", "park", "mem",
    "fan", "fps", "res", "bottom", "views", "vmode",
];

fn store() -> &'static Mutex<BTreeMap<String, String>> {
    STORE.get_or_init(|| Mutex::new(load_disk()))
}

pub fn reload() {
    if let Ok(mut g) = store().lock() {
        *g = load_disk();
    }
}

fn load_disk() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    let Ok(txt) = fs::read_to_string(PREFS_PATH) else {
        return m;
    };
    for line in txt.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let k = k.trim();
            let v = v.trim();
            if !k.is_empty() {
                m.insert(k.to_string(), v.to_string());
            }
        }
    }
    m
}

fn save_disk(m: &BTreeMap<String, String>) {
    let _ = fs::create_dir_all(config::DATA_DIR);
    let mut body = String::new();
    for (k, v) in m {
        body.push_str(&format!("{}={}\n", k, v));
    }
    let tmp = format!("{}.tmp", PREFS_PATH);
    if fs::write(&tmp, body).is_ok() {
        let _ = fs::rename(&tmp, PREFS_PATH);
    }
}

pub fn get(game_key: &str, pkg: &str, setting: &str) -> Option<String> {
    let g = store().lock().ok()?;
    if !game_key.is_empty() {
        if let Some(v) = g.get(&format!("{}.{}", game_key, setting)) {
            return Some(v.clone());
        }
    }
    if !pkg.is_empty() && pkg != game_key {
        if let Some(v) = g.get(&format!("{}.{}", pkg, setting)) {
            return Some(v.clone());
        }
    }
    None
}

pub fn set(game_key: &str, setting: &str, val: &str) {
    if game_key.is_empty() || !GAME_KEYS.contains(&setting) {
        return;
    }
    if let Ok(mut g) = store().lock() {
        let full = format!("{}.{}", game_key, setting);
        if val.is_empty() || val == "default" {
            g.remove(&full);
        } else {
            g.insert(full, val.to_string());
        }
        save_disk(&g);
    }
}

pub fn reset_game(prefix: &str) -> usize {
    let Ok(mut g) = store().lock() else {
        return 0;
    };
    let before = g.len();
    if prefix.is_empty() || prefix == "all" {
        g.clear();
    } else {
        let dot = format!("{}.", prefix);
        let hash = format!("{}#", prefix);
        g.retain(|k, _| !k.starts_with(&dot) && !k.starts_with(&hash));
    }
    let removed = before.saturating_sub(g.len());
    save_disk(&g);
    logbuf::log(&format!("game_prefs: reset '{}' ({} keys removed)", prefix, removed));
    removed
}

pub fn profile_json(game_key: &str, pkg: &str) -> String {
    let Ok(g) = store().lock() else {
        return "{}".to_string();
    };
    let mut out = String::from("{");
    let mut first = true;
    for &sk in GAME_KEYS {
        let val = g
            .get(&format!("{}.{}", game_key, sk))
            .or_else(|| {
                if !pkg.is_empty() && pkg != game_key {
                    g.get(&format!("{}.{}", pkg, sk))
                } else {
                    None
                }
            });
        if let Some(v) = val {
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&format!("{}:{}", json_escape(sk), json_escape(v)));
        }
    }
    out.push('}');
    out
}

pub fn profile_summary(game_key: &str, pkg: &str) -> String {
    let mut parts = Vec::new();
    if let Some(v) = get(game_key, pkg, "fps") {
        parts.push(if v == "0" { "Auto Hz".into() } else { format!("{} fps", v) });
    }
    if let Some(v) = get(game_key, pkg, "perf") {
        parts.push(v);
    }
    if let Some(v) = get(game_key, pkg, "flt") {
        if v != "off" {
            parts.push(format!("filter {}", v));
        }
    }
    if let Some(v) = get(game_key, pkg, "hdr") {
        if v != "off" {
            parts.push(format!("HDR {}", v));
        }
    }
    if let Some(v) = get(game_key, pkg, "res") {
        if v != "1.0" && v != "1" {
            parts.push(format!("res {}", v));
        }
    }
    if let Some(v) = get(game_key, pkg, "tdp") {
        if v != "0" {
            parts.push(format!("{}W", v));
        }
    }
    if let Some(v) = get(game_key, pkg, "fan") {
        parts.push(format!("fan {}", v));
    }
    parts.join(" · ")
}

pub fn set_render_res(pkg: &str, scale: &str) -> Result<String, String> {
    let ok = matches!(scale, "1.0" | "0.9" | "0.85" | "0.75" | "0.65" | "0.5");
    if !ok {
        return Err("scale must be 1.0, 0.9, 0.85, 0.75, 0.65, or 0.5".into());
    }
    if pkg.is_empty() || !pkg.contains('.') {
        return Err("no active game package".into());
    }
    let val = if scale == "1.0" { "disable" } else { scale };
    let _ = sysfs::sh(&format!(
        "cmd game set --downscale {} '{}' >/dev/null 2>&1",
        val, pkg
    ));
    let _ = Path::new(PREFS_PATH);
    logbuf::log(&format!("res: {} -> downscale {} (next launch)", pkg, val));
    Ok(if scale == "1.0" {
        "Render resolution: 100% (next launch)".into()
    } else {
        let pct = (scale.parse::<f32>().unwrap_or(1.0) * 100.0).round() as i32;
        format!("Render resolution: {}% (next launch)", pct)
    })
}

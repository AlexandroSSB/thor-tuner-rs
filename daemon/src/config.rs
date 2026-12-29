use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub const DATA_DIR: &str = "/data/thor_tuner_rs";
pub const CFG_PATH: &str = "/data/thor_tuner_rs/config.prop";
pub const CFG_THOR_PATH: &str = "/data/thor_tuner_rs/config_thor.prop";
pub const CFG_AYN_PATH: &str = "/data/thor_tuner_rs/config_ayn.prop";

static CFG_REV: AtomicU64 = AtomicU64::new(1);

pub fn rev() -> u64 {
    CFG_REV.load(Ordering::Relaxed)
}

pub fn bump_rev() {
    CFG_REV.fetch_add(1, Ordering::Relaxed);
}

pub fn defaults() -> BTreeMap<String, String> {
    let pairs: &[(&str, &str)] = &[
        ("engine_mode", "thor"),
        ("speaker", "1"),
        ("wifi_lowlatency", "1"),
        ("tcp_tune", "1"),
        ("fq_codel", "1"),
        ("io_sched", "1"),
        ("io_tune", "1"),
        ("art_props", "1"),
        ("dexopt_install", "0"),
        ("dexopt_auto", "1"),
        ("dexopt_mode", "speed"),
        ("clean_auto", "1"),
        ("clean_days", "30"),
        ("clean_app_cache", "1"),
        ("clean_ext_cache", "1"),
        ("clean_logs", "1"),
        ("clean_thumbs", "1"),
        ("clean_empty_dirs", "0"),
        ("clean_trim", "1"),
        ("gov", "1"),
        ("perf_style", "thor"),
        ("gov_hz", "1"),
        ("gov_fan", "1"),
        ("fan_profile", "cool"),
        ("temp_limit", "85"),
        ("gov_sleep", "1"),
        ("sleep_saver", "1"),
        ("sleep_freeze", "1"),
        ("lid_guard", "1"),
        ("lid_charge", "1"),
        ("charge_cap", "0"),
        ("sleep_poweroff", "0"),
        ("bottom_blank", "1"),
        ("bottom_pause", "1"),
        ("bottom_dash", "1"),
        ("bottom_apps", "1"),
        ("bottom_delay", "2"),
        ("ayn_dash", "1"),
        ("bottom_keys", "1"),
        ("home_kill", "0"),
        ("core_park", "1"),
        ("game_prio", "1"),
        ("mem_tune", "1"),
        ("pad_layout", "1"),
        ("chord_shortcuts", "1"),
        ("gov_floor", "0"),
        ("ram_boost", "1"),
        ("standby", "1"),
        ("launch_boost", "1"),
        ("standby_s", "15"),
        ("led_mode", "ambient"),
        ("led_game", "same"),
        ("led_c1", "ff8a33"),
        ("led_c2", "ff8a33"),
        ("led_c3", "none"),
        ("led_c4", "none"),
        ("led_link", "1"),
        ("led_speed", "5"),
        ("led_bri", "40"),
        ("led_lowbatt", "1"),
        ("led_heat", "0"),
        ("led_charge", "0"),
        ("panel_order", "perf,fan,ram,led,hz,blk_bot,blk_top,shot,wifi,bt,clip,dsp,pad,xhair,night,standby,focus,direct_pwr,vib"),
        ("panel_hidden", ""),
        ("wizard_done", "0"),
        ("replay_games_only", "0"),
        ("theme_style", "amoled"),
        ("theme_surface", "oled"),
        ("theme_sys", "1"),
        ("theme_sync_led", "0"),
    ];
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

pub fn defaults_for(mode: &str) -> BTreeMap<String, String> {
    let mut map = defaults();
    if mode == "ayn" {
        map.insert("engine_mode".into(), "ayn".into());
        map.insert("perf_style".into(), "ayn".into());
        map.insert("gov".into(), "0".into());
        map.insert("gov_fan".into(), "0".into());
        map.insert("gov_hz".into(), "0".into());
        map.insert("gov_sleep".into(), "0".into());
        map.insert("gov_floor".into(), "0".into());
        map.insert("fan_profile".into(), "balanced".into());
        map.insert("led_mode".into(), "system".into());
        map.insert("ayn_dash".into(), "1".into());
        map.insert("bottom_keys".into(), "0".into());
        map.insert("pad_layout".into(), "0".into());
        map.insert("core_park".into(), "0".into());
        map.insert("game_prio".into(), "0".into());
        map.insert("launch_boost".into(), "0".into());
        map.insert("ram_boost".into(), "0".into());
        map.insert(
            "panel_order".into(),
            "focus,perf,fan,ram,pad,direct_pwr,vib,led,hz,wifi,bt,shot,clip,blk_bot,blk_top,night,standby".into(),
        );
    }
    map
}

fn profile_path(mode: &str) -> &'static str {
    if mode == "ayn" { CFG_AYN_PATH } else { CFG_THOR_PATH }
}

fn write_file_atomic(path: &str, map: &BTreeMap<String, String>) -> Result<(), String> {
    fs::create_dir_all(DATA_DIR).map_err(|e| e.to_string())?;
    let tmp = format!("{}.tmp", path);
    let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    for (k, v) in map {
        writeln!(f, "{}={}", k, v).map_err(|e| e.to_string())?;
    }
    let _ = f.sync_all();
    drop(f);
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn read_into(path: &str, map: &mut BTreeMap<String, String>) {
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if map.contains_key(k) && validate(k, v) {
                    map.insert(k.to_string(), v.to_string());
                }
            }
        }
    }
}

pub fn load() -> BTreeMap<String, String> {
    let mut map = defaults();
    // Migrate initial user preferences from original Thor Tuner if our config doesn't exist yet.
    let src = if Path::new(CFG_PATH).exists() {
        CFG_PATH
    } else if Path::new("/data/adb/thor_tuner/config.prop").exists() {
        "/data/adb/thor_tuner/config.prop"
    } else {
        return map;
    };
    read_into(src, &mut map);
    let mode = map.get("engine_mode").map(|s| s.as_str()).unwrap_or("thor");
    let ppath = profile_path(mode);
    if !Path::new(ppath).exists() {
        let _ = write_file_atomic(ppath, &map);
    }
    map
}

pub fn save(map: &BTreeMap<String, String>) -> Result<(), String> {
    let mode = map.get("engine_mode").map(|s| s.as_str()).unwrap_or("thor");
    write_file_atomic(profile_path(mode), map)?;
    write_file_atomic(CFG_PATH, map)?;
    bump_rev();
    Ok(())
}

pub fn switch_profile(current: &mut BTreeMap<String, String>, target: &str) -> Result<(), String> {
    let target = if target == "ayn" { "ayn" } else { "thor" };
    let wiz = current.get("wizard_done").cloned().unwrap_or_else(|| "1".into());
    let cur_mode = current
        .get("engine_mode")
        .map(|s| s.as_str())
        .unwrap_or("thor")
        .to_string();
    if cur_mode != target {
        let _ = write_file_atomic(profile_path(&cur_mode), current);
    }
    let mut next = defaults_for(target);
    let ppath = profile_path(target);
    if Path::new(ppath).exists() {
        read_into(ppath, &mut next);
    }
    next.insert("engine_mode".into(), target.into());
    if wiz == "1" {
        next.insert("wizard_done".into(), "1".into());
    }
    for tk in ["theme_style", "theme_surface", "theme_sys", "theme_sync_led"] {
        if let Some(v) = current.get(tk) {
            next.insert(tk.into(), v.clone());
        }
    }
    save(&next)?;
    *current = next;
    Ok(())
}

pub fn backup_to(dst: &str) -> Result<String, String> {
    let mut present: Vec<String> = Vec::new();
    for f in [
        "config.prop",
        "config_thor.prop",
        "config_ayn.prop",
        "gov_learn.prop",
        "game_prefs.prop",
        "frosty.prop",
        "theme",
        "views.prop",
        "deck.prop",
    ] {
        if Path::new(&format!("{}/{}", DATA_DIR, f)).exists() {
            present.push(f.to_string());
        }
    }
    if let Ok(entries) = fs::read_dir(DATA_DIR) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".txt") && !present.contains(&name) {
                present.push(name);
            }
        }
    }
    if present.is_empty() {
        return Err("No config files to back up".into());
    }
    if let Some(parent) = Path::new(dst).parent() {
        let _ = fs::create_dir_all(parent);
    }
    let out = std::process::Command::new("/system/bin/tar")
        .args(["-czf", dst, "-C", DATA_DIR])
        .args(&present)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(format!("Backup saved ({} files): {}", present.len(), dst))
    } else {
        Err(format!("Backup failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

pub fn restore_from(src: &str) -> Result<String, String> {
    if !Path::new(src).exists() {
        return Err(format!("Backup not found: {}", src));
    }
    let _ = fs::create_dir_all(DATA_DIR);
    let out = std::process::Command::new("/system/bin/tar")
        .args(["-xzf", src, "-C", DATA_DIR])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        bump_rev();
        Ok(format!("Backup restored from {}", src))
    } else {
        Err(format!("Restore failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

pub fn validate(key: &str, val: &str) -> bool {
    match key {
        "engine_mode" => matches!(val, "thor" | "ayn"),
        "temp_limit" => in_range(val, 60, 85),
        "standby_s" => in_range(val, 5, 600),
        "bottom_delay" => in_range(val, 1, 30),
        "clean_days" => in_range(val, 1, 365),
        "led_speed" => in_range(val, 1, 10),
        "led_bri" => in_range(val, 0, 100),
        "dexopt_mode" => matches!(val, "speed" | "speed-profile" | "everything"),
        "perf_style" => matches!(val, "thor" | "ayn" | "both"),
        "theme_style" => matches!(val, "amoled" | "tonal" | "vibrant" | "mono"),
        "theme_surface" => matches!(val, "oled" | "tinted" | "slate"),
        "charge_cap" => matches!(val, "0" | "70" | "80" | "85" | "90"),
        "sleep_poweroff" => matches!(val, "0" | "3" | "5" | "10"),
        "panel_order" | "panel_hidden" => {
            val.len() <= 160
                && val.bytes().all(|b| b.is_ascii_lowercase() || b == b'_' || b == b',')
        }
        "fan_profile" => matches!(val, "off" | "quiet" | "balanced" | "cool" | "max"),
        "led_mode" => matches!(
            val,
            "system" | "off" | "static" | "breath" | "rainbow" | "cycle" | "ambient" | "temp" | "battery" | "fps"
        ),
        "led_game" => matches!(
            val,
            "same" | "off" | "static" | "breath" | "rainbow" | "cycle" | "ambient" | "temp" | "battery" | "fps"
        ),
        "led_c1" | "led_c2" | "led_c3" | "led_c4" => {
            val == "none"
                || (val.len() == 6 && val.bytes().all(|b| b.is_ascii_hexdigit()))
        }
        _ => matches!(val, "0" | "1"),
    }
}

fn in_range(s: &str, lo: i64, hi: i64) -> bool {
    s.parse::<i64>().map(|n| n >= lo && n <= hi).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_accepts_expected_and_rejects_bad() {
        assert!(validate("engine_mode", "thor"));
        assert!(validate("engine_mode", "ayn"));
        assert!(!validate("engine_mode", "other"));
        assert!(validate("temp_limit", "60"));
        assert!(validate("temp_limit", "85"));
        assert!(!validate("temp_limit", "95"));
        assert!(validate("led_c1", "ff8a33"));
        assert!(validate("led_c1", "none"));
        assert!(!validate("led_c1", "zz0000"));
        assert!(validate("fan_profile", "cool"));
        assert!(!validate("fan_profile", "turbo"));
        assert!(validate("gov", "0"));
        assert!(validate("gov", "1"));
        assert!(!validate("gov", "2"));
        assert!(validate("panel_order", "focus,perf,fan,ram"));
        assert!(validate("panel_hidden", ""));
        assert!(!validate("panel_order", "bad;rm -rf"));
        assert!(validate("wizard_done", "0"));
        assert!(validate("replay_games_only", "1"));
    }

    #[test]
    fn defaults_for_separates_thor_and_ayn() {
        let thor = defaults_for("thor");
        let ayn = defaults_for("ayn");
        assert_eq!(thor.get("engine_mode").map(String::as_str), Some("thor"));
        assert_eq!(thor.get("gov").map(String::as_str), Some("1"));
        assert_eq!(thor.get("gov_fan").map(String::as_str), Some("1"));
        assert_eq!(thor.get("led_mode").map(String::as_str), Some("ambient"));
        assert_eq!(ayn.get("engine_mode").map(String::as_str), Some("ayn"));
        assert_eq!(ayn.get("gov").map(String::as_str), Some("0"));
        assert_eq!(ayn.get("gov_fan").map(String::as_str), Some("0"));
        assert_eq!(ayn.get("led_mode").map(String::as_str), Some("system"));
        assert_eq!(ayn.get("perf_style").map(String::as_str), Some("ayn"));
    }
}

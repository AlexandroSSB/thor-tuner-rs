use crate::config;
use crate::logbuf;
use crate::sysfs::{json_escape, put_setting, sh, write_raw};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const FROSTY_PATH: &str = "/data/thor_tuner_rs/frosty.prop";
const LEGACY_FROSTY: &str = "/data/adb/thor_tuner/frosty/config/user_prefs";
const LEGACY_FROSTY_SH: &str = "/data/thor_tuner/frosty/scripts/frosty.sh";
static FROSTY_BUSY: AtomicBool = AtomicBool::new(false);

const DEFAULTS: &[(&str, &str)] = &[
    ("ENABLE_KERNEL_TWEAKS", "1"),
    ("ENABLE_SYSTEM_PROPS", "0"),
    ("ENABLE_BLUR_DISABLE", "1"),
    ("ENABLE_LOG_KILLING", "0"),
    ("ENABLE_KILL_TRACKING", "1"),
    ("ENABLE_RAM_OPTIMIZER", "1"),
    ("RAM_OPT_LEVEL", "moderate"),
    ("MULTITASK_ENABLED", "1"),
    ("MULTITASK_PROFILE", "performance"),
    ("ENABLE_DEEP_DOZE", "0"),
    ("DEEP_DOZE_LEVEL", "moderate"),
    ("DEEP_DOZE_ALWAYS", "0"),
    ("ENABLE_CUSTOM_APP_DOZE", "0"),
    ("ENABLE_SCREEN_OFF_OPT", "1"),
    ("SOO_KILL_WIFI", "0"),
    ("SOO_KILL_BT", "0"),
    ("SOO_KILL_DATA", "0"),
    ("SOO_KILL_NFC", "0"),
    ("SOO_KILL_LOCATION", "0"),
    ("SOO_KILL_SENSORS", "1"),
    ("SOO_KILL_PANEL_LPM", "0"),
    ("SOO_CONN_DELAY", "5"),
    ("SOO_RESTORE_ON_UNLOCK", "1"),
    ("DISABLE_TELEMETRY", "1"),
    ("DISABLE_BACKGROUND", "0"),
    ("DISABLE_LOCATION", "0"),
    ("DISABLE_CONNECTIVITY", "0"),
    ("DISABLE_CLOUD", "0"),
    ("DISABLE_PAYMENTS", "0"),
    ("DISABLE_WEARABLES", "1"),
    ("DISABLE_GAMES", "0"),
];

pub fn load() -> BTreeMap<String, String> {
    let mut m: BTreeMap<String, String> = DEFAULTS
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    let src = if Path::new(FROSTY_PATH).exists() {
        FROSTY_PATH
    } else if Path::new(LEGACY_FROSTY).exists() {
        LEGACY_FROSTY
    } else {
        return m;
    };
    if let Ok(txt) = fs::read_to_string(src) {
        for line in txt.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if m.contains_key(k) && validate(k, v) {
                    m.insert(k.to_string(), v.to_string());
                }
            }
        }
    }
    m
}

fn save(m: &BTreeMap<String, String>) -> Result<(), String> {
    fs::create_dir_all(config::DATA_DIR).map_err(|e| e.to_string())?;
    let mut body = String::new();
    for (k, v) in m {
        body.push_str(&format!("{}={}\n", k, v));
    }
    let tmp = format!("{}.tmp", FROSTY_PATH);
    fs::write(&tmp, body).map_err(|e| e.to_string())?;
    fs::rename(&tmp, FROSTY_PATH).map_err(|e| e.to_string())
}

fn validate(key: &str, val: &str) -> bool {
    match key {
        "RAM_OPT_LEVEL" => matches!(val, "moderate" | "maximum"),
        "MULTITASK_PROFILE" => matches!(val, "performance" | "balanced" | "powersaving"),
        "DEEP_DOZE_LEVEL" => matches!(val, "minimum" | "moderate" | "maximum"),
        "SOO_CONN_DELAY" => val.parse::<i64>().map(|n| (1..=60).contains(&n)).unwrap_or(false),
        _ => matches!(val, "0" | "1"),
    }
}

pub fn get_json() -> String {
    let m = load();
    let mut out = String::from("{");
    for (i, (k, v)) in m.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("{}:{}", json_escape(k), json_escape(v)));
    }
    out.push('}');
    out
}

pub fn set_key(key: &str, val: &str) -> Result<String, String> {
    let mut m = load();
    if !m.contains_key(key) {
        return Err(format!("unknown frosty key: {}", key));
    }
    if !validate(key, val) {
        return Err("bad value".to_string());
    }
    m.insert(key.to_string(), val.to_string());
    save(&m)?;
    apply_key(key, val, &m);
    logbuf::log(&format!("frosty: {}={}", key, val));
    Ok(format!("{} = {}", key, val))
}

fn apply_key(key: &str, val: &str, m: &BTreeMap<String, String>) {
    match key {
        "ENABLE_KERNEL_TWEAKS" => {
            if val == "1" {
                write_raw("/proc/sys/vm/dirty_ratio", "15");
                write_raw("/proc/sys/vm/dirty_background_ratio", "5");
                write_raw("/proc/sys/vm/dirty_expire_centisecs", "500");
                write_raw("/proc/sys/kernel/sched_migration_cost_ns", "500000");
            } else {
                write_raw("/proc/sys/vm/dirty_ratio", "20");
                write_raw("/proc/sys/vm/dirty_background_ratio", "10");
                write_raw("/proc/sys/vm/dirty_expire_centisecs", "3000");
            }
        }
        "ENABLE_BLUR_DISABLE" => {
            let dis = if val == "1" { "1" } else { "0" };
            // Runtime setting only (skip persist.sys.sf.disable_blurs to avoid SurfaceFlinger glitches across reboots)
            put_setting("global", "disable_window_blurs", dis);
        }
        "ENABLE_LOG_KILLING" => {
            // Safe ring-buffer resize instead of persistent persist.log.tag=S
            let sz = if val == "1" { "256K" } else { "1M" };
            let _ = sh(&format!("logcat -G {} >/dev/null 2>&1", sz));
        }
        "ENABLE_RAM_OPTIMIZER" | "RAM_OPT_LEVEL" => {
            let on = m.get("ENABLE_RAM_OPTIMIZER").map(|v| v == "1").unwrap_or(true);
            let max = m.get("RAM_OPT_LEVEL").map(|v| v == "maximum").unwrap_or(false);
            if on {
                write_raw("/proc/sys/vm/swappiness", if max { "100" } else { "60" });
                write_raw("/proc/sys/vm/vfs_cache_pressure", if max { "150" } else { "100" });
                write_raw("/proc/sys/vm/watermark_scale_factor", if max { "25" } else { "10" });
            } else {
                write_raw("/proc/sys/vm/swappiness", "60");
                write_raw("/proc/sys/vm/vfs_cache_pressure", "100");
                write_raw("/proc/sys/vm/watermark_scale_factor", "10");
            }
        }
        "MULTITASK_ENABLED" | "MULTITASK_PROFILE" => {
            let on = m.get("MULTITASK_ENABLED").map(|v| v == "1").unwrap_or(true);
            let prof = m
                .get("MULTITASK_PROFILE")
                .map(|s| s.as_str())
                .unwrap_or("performance");
            let max_p = if !on {
                "32"
            } else {
                match prof {
                    "performance" => "48",
                    "powersaving" => "20",
                    _ => "32",
                }
            };
            let _ = sh(&format!(
                "device_config put activity_manager max_cached_processes {} >/dev/null 2>&1",
                max_p
            ));
        }
        "ENABLE_KILL_TRACKING" => {
            let dis = if val == "1" { "0" } else { "1" };
            put_setting("global", "send_action_app_error", dis);
            put_setting("global", "upload_apk_enable", dis);
            put_setting("global", "multi_cb", dis);
        }
        "ENABLE_DEEP_DOZE" | "DEEP_DOZE_LEVEL" => {
            let on = m.get("ENABLE_DEEP_DOZE").map(|v| v == "1").unwrap_or(false);
            if !on {
                let _ = sh("settings delete global device_idle_constants >/dev/null 2>&1");
            } else {
                let lvl = m.get("DEEP_DOZE_LEVEL").map(|s| s.as_str()).unwrap_or("moderate");
                // Safe constants: never force-idle while awake or break Wi-Fi DHCP.
                let val_str = match lvl {
                    "maximum" => "inactive_to=30000,sensing_to=0,locating_to=0,location_accuracy=20.0,motion_inactive_to=0,idle_after_inactive_to=0,idle_pending_to=30000,max_idle_pending_to=60000,idle_pending_factor=2.0,idle_to=3600000,max_idle_to=21600000,idle_factor=2.0",
                    "minimum" => "inactive_to=600000,motion_inactive_to=60000,idle_after_inactive_to=600000,idle_to=1800000,max_idle_to=10800000",
                    _ => "inactive_to=120000,motion_inactive_to=30000,idle_after_inactive_to=120000,idle_to=3600000,max_idle_to=21600000",
                };
                put_setting("global", "device_idle_constants", val_str);
            }
        }
        "SOO_KILL_SENSORS" | "SOO_KILL_WIFI" | "SOO_KILL_BT" | "SOO_KILL_DATA"
        | "SOO_KILL_NFC" | "SOO_KILL_LOCATION" | "SOO_KILL_PANEL_LPM" | "SOO_RESTORE_ON_UNLOCK"
        | "SOO_CONN_DELAY" | "ENABLE_SCREEN_OFF_OPT" | "ENABLE_SYSTEM_PROPS"
        | "DEEP_DOZE_ALWAYS" | "ENABLE_CUSTOM_APP_DOZE" => {
            // Persisted in frosty.prop; Wi-Fi/BT/Doze force-idle kept safe by sleep.rs.
        }
        k if k.starts_with("DISABLE_") => {
            if FROSTY_BUSY.swap(true, Ordering::SeqCst) {
                logbuf::log("frosty: category toggle skipped (another job running)");
                return;
            }
            let cat = k.trim_start_matches("DISABLE_").to_ascii_lowercase();
            let enable_freeze = val == "1";
            std::thread::spawn(move || {
                let action = if enable_freeze {
                    "freeze_category"
                } else {
                    "unfreeze_category"
                };
                if Path::new(LEGACY_FROSTY_SH).exists() {
                    let _ = sh(&format!(
                        "sh {} {} {} >/dev/null 2>&1",
                        LEGACY_FROSTY_SH, action, cat
                    ));
                } else {
                    let pkgs: &[&str] = match cat.as_str() {
                        "wearables" => &["com.google.android.wearable.app"],
                        "payments" => &["com.google.android.apps.walletnfcrel"],
                        "games" => &["com.google.android.play.games"],
                        _ => &[],
                    };
                    for p in pkgs {
                        if enable_freeze {
                            let _ = sh(&format!("pm disable-user --user 0 {} >/dev/null 2>&1", p));
                        } else {
                            let _ = sh(&format!("pm enable {} >/dev/null 2>&1", p));
                        }
                    }
                }
                FROSTY_BUSY.store(false, Ordering::SeqCst);
            });
        }
        _ => {}
    }
}

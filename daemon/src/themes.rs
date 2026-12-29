use crate::config;
use crate::dsp;
use crate::logbuf;
use crate::sysfs::{json_escape, put_setting, read_i64, sh, write_raw};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static SYS_CACHE: OnceLock<Mutex<Option<(Instant, String)>>> = OnceLock::new();
static PENDING_SYS: OnceLock<Mutex<BTreeMap<String, (Instant, String)>>> = OnceLock::new();

pub fn invalidate_cache() {
    if let Some(m) = SYS_CACHE.get() {
        if let Ok(mut g) = m.lock() {
            *g = None;
        }
    }
}

pub fn record_pending_sys(key: &str, val: &str) {
    let m = PENDING_SYS.get_or_init(|| Mutex::new(BTreeMap::new()));
    if let Ok(mut g) = m.lock() {
        g.insert(key.to_string(), (Instant::now(), val.to_string()));
    }
    invalidate_cache();
}

fn pending_sys_snapshot() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(m) = PENDING_SYS.get() {
        if let Ok(mut g) = m.lock() {
            let now = Instant::now();
            g.retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(5));
            for (k, (_, v)) in g.iter() {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

pub fn validate_sys(key: &str, val: &str) -> Result<String, String> {
    match key {
        "anim" => {
            let fval: f64 = val.parse().map_err(|_| "bad value".to_string())?;
            if !(0.0..=1.5).contains(&fval) {
                return Err("anim must be 0..1.5".into());
            }
        }
        "timeout" => {
            let fval: f64 = val.parse().map_err(|_| "bad value".to_string())?;
            if !(5000.0..=1_800_000.0).contains(&fval) {
                return Err("timeout out of range".into());
            }
        }
        "font" => {
            let fval: f64 = val.parse().map_err(|_| "bad value".to_string())?;
            if !(0.85..=1.3).contains(&fval) {
                return Err("font must be 0.85..1.3".into());
            }
        }
        "hold" => {
            if !matches!(val, "400" | "1000" | "1500") {
                return Err("hold must be 400, 1000, or 1500".into());
            }
        }
        "dual_mode" => {
            if !matches!(val, "0" | "1" | "2") {
                return Err("dual_mode must be 0, 1, or 2".into());
            }
        }
        "focus_lock" => {
            if !matches!(val, "0" | "1" | "2") {
                return Err("focus_lock must be 0, 1, or 2".into());
            }
        }
        "trigger_mode" => {
            if !matches!(val, "0" | "1" | "2") {
                return Err("trigger_mode must be 0, 1, or 2".into());
            }
        }
        "sec_vol" => {
            val.parse::<f64>().map_err(|_| "bad value".to_string())?;
        }
        "night" | "loc" | "battpct" | "touch" | "haptic" | "stayon" | "rotate" | "secs"
        | "locknotif" | "mono" | "chgsnd" | "locksnd" | "syskey_focus_lock" | "floating_icon"
        | "ayn_ime_bot" | "force_land" | "home_guard" | "hdmi_close" | "direct_pwr"
        | "charge_80" | "charge_5v" | "soh_protect" | "ultra_black" | "pad_mouse"
        | "key_adapter" | "touch_lock" => {}
        _ => return Err(format!("unknown sys key: {}", key)),
    }
    Ok(format!("{} = {}", key, val))
}

const THEME_FILE: &str = "/data/thor_tuner_rs/theme";
const LEGACY_THEME_FILE: &str = "/data/adb/thor_tuner/theme";
const THEME_DEX: &str = "/data/thor_tuner_rs/thortheme.dex";
const THEME_TMP_DEX: &str = "/data/local/tmp/thortheme_rs.dex";
const TONES: &[&str] = &[
    "0", "10", "50", "100", "200", "300", "400", "500", "600", "700", "800", "900", "1000",
];
static THEME_BUSY: AtomicBool = AtomicBool::new(false);

struct BusyGuard;
impl Drop for BusyGuard {
    fn drop(&mut self) {
        THEME_BUSY.store(false, Ordering::SeqCst);
    }
}

fn normalize_theme_name(name: &str) -> Option<String> {
    let norm = name.trim().to_ascii_lowercase();
    if !thor_core::theme::is_valid_theme_name(&norm) {
        return None;
    }
    if let Some(argb) = thor_core::theme::parse_hex_color(&norm) {
        return Some(format!("#{}", thor_core::theme::hex6(argb)));
    }
    Some(norm)
}

fn effective_style<'a>(name: &str, style: &'a str) -> &'a str {
    if name == "oled" { "mono" } else { style }
}

pub fn current_theme() -> String {
    let p = if Path::new(THEME_FILE).exists() {
        THEME_FILE
    } else if Path::new(LEGACY_THEME_FILE).exists() {
        LEGACY_THEME_FILE
    } else {
        // v6.2.1 fix: return "material" when unset so OLED can be explicitly selected on first install.
        return "material".to_string();
    };
    fs::read_to_string(p)
        .map(|s| {
            let t = s.trim();
            if t.is_empty() { "material".to_string() } else { t.to_string() }
        })
        .unwrap_or_else(|_| "material".to_string())
}

// Asynchronous, paced fabricated-overlay theme switcher backed by thor-core algorithmic Monet.
pub fn apply_theme(name: &str, style: &str, apply_sys: bool) -> Result<String, String> {
    let Some(norm) = normalize_theme_name(name) else {
        return Err(format!("unknown theme: {}", name));
    };
    let _ = fs::create_dir_all(config::DATA_DIR);
    let _ = fs::write(THEME_FILE, format!("{}\n", norm));
    invalidate_cache();
    if !apply_sys {
        logbuf::log(&format!("theme: app-only {} (system overlay skipped)", norm));
        return Ok(format!("App theme: {}", norm));
    }
    if THEME_BUSY.swap(true, Ordering::SeqCst) {
        return Err("Theme update already running".to_string());
    }
    let owned = norm.clone();
    let owned_style = effective_style(&norm, style).to_string();
    std::thread::Builder::new()
        .name("theme-apply".into())
        .spawn(move || {
            let _guard = BusyGuard;
            apply_theme_worker(&owned, &owned_style);
        })
        .map_err(|e| {
            THEME_BUSY.store(false, Ordering::SeqCst);
            e.to_string()
        })?;
    Ok(format!("Applying theme: {}", norm))
}

fn enabled_oled_overlays() -> BTreeSet<String> {
    let out = sh("cmd overlay list android 2>/dev/null");
    let mut set = BTreeSet::new();
    for line in out.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("[x] ") {
            let name = rest.trim();
            if name.starts_with("com.android.shell:oled_") {
                set.insert(name.to_string());
            }
        }
    }
    set
}

fn run_atomic_thor_theme(args: &[&str]) -> Result<String, String> {
    if !Path::new(THEME_DEX).exists() {
        return Err("thortheme.dex missing".to_string());
    }
    fs::copy(THEME_DEX, THEME_TMP_DEX).map_err(|e| e.to_string())?;
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(THEME_TMP_DEX) {
            let mut perms = meta.permissions();
            perms.set_mode(0o644);
            let _ = fs::set_permissions(THEME_TMP_DEX, perms);
        }
    }
    let out = std::process::Command::new("/system/bin/app_process")
        .arg("/")
        .arg("ThorTheme")
        .args(args)
        .env("CLASSPATH", THEME_TMP_DEX)
        .output()
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() && stdout.starts_with("OK") {
        Ok(stdout)
    } else {
        Err(format!("status={:?} out={} err={}", out.status.code(), stdout, stderr))
    }
}

fn apply_theme_worker(name: &str, style: &str) {
    let t0 = std::time::Instant::now();
    if name == "material" {
        match run_atomic_thor_theme(&["material"]) {
            Ok(msg) => {
                logbuf::log(&format!("theme: material atomic ({} ms, {})", t0.elapsed().as_millis(), msg));
                return;
            }
            Err(e) => {
                logbuf::log(&format!("theme: atomic material fallback ({})", e));
            }
        }
        let already = enabled_oled_overlays();
        for ov in &already {
            let _ = sh(&format!("cmd overlay disable '{}' >/dev/null 2>&1", ov));
        }
        logbuf::log(&format!("theme: material ({} overlays disabled)", already.len()));
        return;
    }

    let seed = thor_core::theme::accent_color(name);
    let spec = thor_core::theme::monet_spec(seed, style);

    // Fast path: ONE atomic FabricatedOverlay containing all 65 colors (~120 ms, zero freeze!)
    match run_atomic_thor_theme(&["apply", &spec]) {
        Ok(msg) => {
            if name == "oled" {
                let _ = sh("cmd uimode night yes >/dev/null 2>&1");
            }
            let actual = sh("cmd overlay lookup android android:color/system_accent1_200 2>/dev/null");
            logbuf::log(&format!(
                "theme: {} ({}) atomic in {} ms ({}, accent1_200={})",
                name,
                style,
                t0.elapsed().as_millis(),
                msg,
                actual.trim()
            ));
            return;
        }
        Err(e) => {
            logbuf::log(&format!("theme: atomic apply failed ({}), falling back", e));
        }
    }

    // Legacy fallback if thortheme.dex unavailable
    let already = enabled_oled_overlays();
    let mut fab_script = String::with_capacity(6000);
    let mut to_enable: Vec<(String, usize)> = Vec::new();
    for (gi, entry) in spec.split(';').enumerate() {
        let Some((group, csv)) = entry.split_once(':') else { continue };
        for (tone, hex) in TONES.iter().zip(csv.split(',')) {
            let short = format!("oled_{}_{}", group, tone);
            let full = format!("com.android.shell:{}", short);
            fab_script.push_str(&format!(
                "cmd overlay fabricate --target android --name {} android:color/system_{}_{} 0x1c 0x{} >/dev/null 2>&1\n",
                short, group, tone, hex
            ));
            if !already.contains(&full) {
                to_enable.push((full, gi));
            }
        }
    }
    let _ = sh(&fab_script);
    for (full, _) in to_enable {
        let _ = sh(&format!(
            "cmd overlay enable '{f}' >/dev/null 2>&1; cmd overlay set-priority '{f}' highest >/dev/null 2>&1",
            f = full
        ));
    }
    if name == "oled" {
        let _ = sh("cmd uimode night yes >/dev/null 2>&1");
    }
    let actual = sh("cmd overlay lookup android android:color/system_accent1_500 2>/dev/null");
    logbuf::log(&format!("theme: {} applied (accent1_500={})", name, actual));
}

pub fn restore_on_boot() {
    std::thread::sleep(Duration::from_secs(3));
    let cfg = config::load();
    if cfg.get("theme_sys").map(|s| s.as_str()) == Some("0") {
        return;
    }
    let th = current_theme();
    if th == "material" {
        return;
    }
    let style = cfg.get("theme_style").map(|s| s.as_str()).unwrap_or("amoled");
    let eff = effective_style(&th, style);
    let want = thor_core::theme::accent1_500_hex(thor_core::theme::accent_color(&th), eff);
    let cur = sh("cmd overlay lookup android android:color/system_accent1_500 2>/dev/null");
    if !cur.trim().eq_ignore_ascii_case(&format!("#{}", want)) {
        logbuf::log(&format!("theme: restoring {} ({}) on boot (was {})", th, eff, cur));
        let _ = apply_theme(&th, eff, true);
    }
}

fn read_all_settings() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let txt = sh("echo __G; settings list global 2>/dev/null; echo __S; settings list system 2>/dev/null; echo __C; settings list secure 2>/dev/null");
    let mut prefix = "g";
    for line in txt.lines() {
        let t = line.trim();
        match t {
            "__G" => { prefix = "g"; continue; }
            "__S" => { prefix = "s"; continue; }
            "__C" => { prefix = "c"; continue; }
            _ => {}
        }
        if let Some((k, v)) = t.split_once('=') {
            out.insert(format!("{}:{}", prefix, k.trim()), v.trim().to_string());
        }
    }
    out
}

pub fn sys_get_json() -> String {
    let cache = SYS_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(g) = cache.lock() {
        if let Some((at, ref json)) = *g {
            if at.elapsed() < Duration::from_secs(5) {
                return json.clone();
            }
        }
    }
    let m = read_all_settings();
    let pend = pending_sys_snapshot();

    let g = |pk: &str, k: &str, d: &'static str| -> String {
        if let Some(v) = pend.get(pk) {
            return v.clone();
        }
        m.get(k).cloned().unwrap_or_else(|| d.to_string())
    };
    let night = pend.get("night").cloned().unwrap_or_else(|| {
        if m.get("c:ui_night_mode").map(|s| s.as_str()).unwrap_or("1") == "2" { "1".into() } else { "0".into() }
    });
    let loc = pend.get("loc").cloned().unwrap_or_else(|| {
        if m.get("c:location_mode").map(|s| s.as_str()).unwrap_or("0").parse::<i32>().unwrap_or(0) != 0 {
            "1".into()
        } else {
            "0".into()
        }
    });
    let stayon = pend.get("stayon").cloned().unwrap_or_else(|| {
        if m.get("g:stay_on_while_plugged_in").map(|s| s.as_str()).unwrap_or("0").parse::<i32>().unwrap_or(0) != 0 {
            "1".into()
        } else {
            "0".into()
        }
    });
    let th = current_theme();
    let preset = dsp::get_preset();
    let dsp_on = dsp::dsp_running();
    let charge_80 = pend.get("charge_80").cloned().unwrap_or_else(|| {
        if read_i64("/sys/class/qcom-battery/limit_capacity_charge", 0) != 0 { "1".into() } else { "0".into() }
    });
    let charge_5v = pend.get("charge_5v").cloned().unwrap_or_else(|| {
        if read_i64("/sys/class/qcom-battery/force_5v", 0) != 0 { "1".into() } else { "0".into() }
    });
    let soh_protect = pend.get("soh_protect").cloned().unwrap_or_else(|| {
        if read_i64("/sys/class/qcom-battery/soh_protect", 0) != 0 { "1".into() } else { "0".into() }
    });
    let ultra_black = pend.get("ultra_black").cloned().unwrap_or_else(|| {
        if read_i64("/sys/class/enhance_color_class/enhance_color_device/enhance_color", 0) != 0 { "1".into() } else { "0".into() }
    });

    let json = format!(
        "{{\"anim\":{},\"timeout\":{},\"font\":{},\"night\":{},\"battpct\":{},\"touch\":{},\"haptic\":{},\"stayon\":{},\"rotate\":{},\"secs\":{},\"locknotif\":{},\"mono\":{},\"chgsnd\":{},\"locksnd\":{},\"hold\":{},\"loc\":{},\"theme\":{},\"dsp_preset\":{},\"dsp_running\":{},\"focus_lock\":{},\"syskey_focus_lock\":{},\"floating_icon\":{},\"ayn_ime_bot\":{},\"force_land\":{},\"home_guard\":{},\"hdmi_close\":{},\"dual_mode\":{},\"direct_pwr\":{},\"charge_80\":{},\"charge_5v\":{},\"soh_protect\":{},\"ultra_black\":{},\"trigger_mode\":{},\"pad_mouse\":{},\"key_adapter\":{},\"sec_vol\":{}}}",
        json_escape(&g("anim", "g:window_animation_scale", "1")),
        json_escape(&g("timeout", "s:screen_off_timeout", "60000")),
        json_escape(&g("font", "s:font_scale", "1.0")),
        json_escape(&night),
        json_escape(&g("battpct", "s:status_bar_show_battery_percent", "0")),
        json_escape(&g("touch", "s:sound_effects_enabled", "1")),
        json_escape(&g("haptic", "s:haptic_feedback_enabled", "1")),
        json_escape(&stayon),
        json_escape(&g("rotate", "s:accelerometer_rotation", "0")),
        json_escape(&g("secs", "c:clock_seconds", "0")),
        json_escape(&g("locknotif", "c:lock_screen_show_notifications", "1")),
        json_escape(&g("mono", "s:master_mono", "0")),
        json_escape(&g("chgsnd", "c:charging_sounds_enabled", "1")),
        json_escape(&g("locksnd", "s:lockscreen_sounds_enabled", "1")),
        json_escape(&g("hold", "c:long_press_timeout", "400")),
        json_escape(&loc),
        json_escape(&th),
        json_escape(&preset),
        dsp_on,
        json_escape(&g("focus_lock", "s:screen_focus_lock", "0")),
        json_escape(&g("syskey_focus_lock", "s:enable_system_key_focus_lock", "0")),
        json_escape(&g("floating_icon", "s:is_show_floatingIcon", "1")),
        json_escape(&g("ayn_ime_bot", "s:ime_show_on_second", "1")),
        json_escape(&g("force_land", "s:force_landscape", "1")),
        json_escape(&g("home_guard", "s:prevent_press_home_accidentally", "0")),
        json_escape(&g("hdmi_close", "s:close_screen_when_output_video", "1")),
        json_escape(&g("dual_mode", "s:dual_screen_display_mode", "0")),
        json_escape(&g("direct_pwr", "s:is_charging_separation", "0")),
        json_escape(&charge_80),
        json_escape(&charge_5v),
        json_escape(&soh_protect),
        json_escape(&ultra_black),
        json_escape(&g("trigger_mode", "s:trigger_input_mode", "2")),
        json_escape(&g("pad_mouse", "s:global_gamepad_to_mouse_mode", "0")),
        json_escape(&g("key_adapter", "s:key_adapter_enable", "1")),
        json_escape(&g("sec_vol", "s:secondary_screen_volume_level", "7")),
    );
    if let Ok(mut cg) = cache.lock() {
        *cg = Some((Instant::now(), json.clone()));
    }
    json
}

pub fn sys_set(key: &str, val: &str) -> Result<String, String> {
    match key {
        "anim" => {
            let fval: f64 = val.parse().map_err(|_| "bad value".to_string())?;
            if !(0.0..=1.5).contains(&fval) {
                return Err("anim must be 0..1.5".into());
            }
            for k in [
                "window_animation_scale",
                "transition_animation_scale",
                "animator_duration_scale",
            ] {
                put_setting("global", k, val);
            }
        }
        "timeout" => {
            let fval: f64 = val.parse().map_err(|_| "bad value".to_string())?;
            if !(5000.0..=1_800_000.0).contains(&fval) {
                return Err("timeout out of range".into());
            }
            put_setting("system", "screen_off_timeout", val);
        }
        "font" => {
            let fval: f64 = val.parse().map_err(|_| "bad value".to_string())?;
            if !(0.85..=1.3).contains(&fval) {
                return Err("font must be 0.85..1.3".into());
            }
            put_setting("system", "font_scale", val);
        }
        "hold" => {
            if !matches!(val, "400" | "1000" | "1500") {
                return Err("hold must be 400, 1000, or 1500".into());
            }
            put_setting("secure", "long_press_timeout", val);
        }
        "night" => {
            let _ = sh(&format!(
                "cmd uimode night {} >/dev/null 2>&1",
                if val == "1" { "yes" } else { "no" }
            ));
        }
        "loc" => {
            let _ = sh(&format!(
                "cmd location set-location-enabled {} >/dev/null 2>&1",
                if val == "1" { "true" } else { "false" }
            ));
        }
        "battpct" => put_setting("system", "status_bar_show_battery_percent", val),
        "touch" => put_setting("system", "sound_effects_enabled", val),
        "haptic" => {
            let v = if val == "1" { "1" } else { "0" };
            put_setting("system", "haptic_feedback_enabled", v);
            put_setting("system", "vibrate_on", v);
        }
        "stayon" => put_setting("global", "stay_on_while_plugged_in", if val == "1" { "7" } else { "0" }),
        "rotate" => put_setting("system", "accelerometer_rotation", val),
        "secs" => put_setting("secure", "clock_seconds", val),
        "locknotif" => put_setting("secure", "lock_screen_show_notifications", val),
        "mono" => put_setting("system", "master_mono", val),
        "chgsnd" => put_setting("secure", "charging_sounds_enabled", val),
        "locksnd" => put_setting("system", "lockscreen_sounds_enabled", val),
        "focus_lock" => {
            if !matches!(val, "0" | "1" | "2") {
                return Err("focus_lock must be 0, 1, or 2".into());
            }
            put_setting("system", "screen_focus_lock", val);
        }
        "syskey_focus_lock" => put_setting("system", "enable_system_key_focus_lock", if val == "1" { "1" } else { "0" }),
        "floating_icon" => put_setting("system", "is_show_floatingIcon", if val == "1" { "1" } else { "0" }),
        "ayn_ime_bot" => put_setting("system", "ime_show_on_second", if val == "1" { "1" } else { "0" }),
        "force_land" => put_setting("system", "force_landscape", if val == "1" { "1" } else { "0" }),
        "home_guard" => put_setting("system", "prevent_press_home_accidentally", if val == "1" { "1" } else { "0" }),
        "hdmi_close" => put_setting("system", "close_screen_when_output_video", if val == "1" { "1" } else { "0" }),
        "dual_mode" => {
            if !matches!(val, "0" | "1" | "2") {
                return Err("dual_mode must be 0, 1, or 2".into());
            }
            put_setting("system", "dual_screen_display_mode", val);
        }
        "direct_pwr" => {
            let on = val == "1";
            put_setting("system", "is_charging_separation", if on { "1" } else { "0" });
            write_raw("/sys/class/qcom-battery/usb_charge_now", if on { "0" } else { "1" });
        }
        "charge_80" => {
            let on = val == "1";
            put_setting("system", "percent_80_charge_limit", if on { "1" } else { "0" });
            write_raw("/sys/class/qcom-battery/limit_capacity_charge", if on { "1" } else { "0" });
        }
        "charge_5v" => {
            let on = val == "1";
            put_setting("system", "charging_limit_power_limit", if on { "1" } else { "0" });
            write_raw("/sys/class/qcom-battery/force_5v", if on { "1" } else { "0" });
        }
        "soh_protect" => {
            let on = val == "1";
            put_setting("system", "charging_limit_power_limit", if on { "0" } else { "1" });
            write_raw("/sys/class/qcom-battery/soh_protect", if on { "1" } else { "0" });
        }
        "ultra_black" => {
            // Odin OLED Mura / Ultra Black driver expects hex prefix "0x1" / "0x0"
            let v = if val == "1" { "0x1" } else { "0x0" };
            write_raw("/sys/class/enhance_color_class/enhance_color_device/enhance_color", v);
        }
        "trigger_mode" => {
            if !matches!(val, "0" | "1" | "2") {
                return Err("trigger_mode must be 0, 1, or 2".into());
            }
            put_setting("system", "trigger_input_mode", val);
        }
        "pad_mouse" => put_setting("system", "global_gamepad_to_mouse_mode", if val == "1" { "1" } else { "0" }),
        "key_adapter" => put_setting("system", "key_adapter_enable", if val == "1" { "1" } else { "0" }),
        "sec_vol" => {
            let fval: f64 = val.parse().map_err(|_| "bad value".to_string())?;
            let v = fval.round().clamp(0.0, 15.0) as i32;
            put_setting("system", "secondary_screen_volume_level", &v.to_string());
        }
        "touch_lock" => {
            let prop = match val {
                "bot" | "1" => "0,1",
                "top" => "1,0",
                _ => "0,0",
            };
            let _ = sh(&format!("setprop sys.temp.disabled.touch {}", prop));
        }
        _ => return Err(format!("unknown sys key: {}", key)),
    }
    invalidate_cache();
    logbuf::log(&format!("sys: {}={}", key, val));
    Ok(format!("{} = {}", key, val))
}

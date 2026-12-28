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

fn theme_palette(name: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match name {
        "oled" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff2f2f2,ffe6e6e6,ffcccccc,ffb3b3b3,ff909090,ff707070,ff4a4a4a,ff1f1f1f,ff000000,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff2f2f2,ffe6e6e6,ffcccccc,ffb3b3b3,ff909090,ff707070,ff4a4a4a,ff1f1f1f,ff000000,ff000000,ff000000"),
            ("accent1",  "ffffffff,ffffffff,ffffffff,ffffffff,ffffffff,ffe0e0e0,ffbdbdbd,ff9e9e9e,ff757575,ff424242,ff1a1a1a,ff000000,ff000000"),
            ("accent2",  "ffffffff,ffffffff,ffffffff,ffffffff,ffffffff,ffe0e0e0,ffbdbdbd,ff9e9e9e,ff757575,ff424242,ff1a1a1a,ff000000,ff000000"),
            ("accent3",  "ffffffff,ffffffff,ffffffff,ffffffff,ffffffff,ffe0e0e0,ffbdbdbd,ff9e9e9e,ff757575,ff424242,ff1a1a1a,ff000000,ff000000"),
        ]),
        "blue" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff1f2f4,ffe3e5e8,ffc7cbd1,ffabb1ba,ff858e9b,ff656e7b,ff434951,ff1c1e22,ff0a0b0d,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff0f2f4,ffe1e5ea,ffc4cbd4,ffa6b0bf,ff7e8da2,ff5e6d82,ff3e4856,ff1a1e23,ff0a0b0d,ff000000,ff000000"),
            ("accent1",  "ffffffff,fffafcff,ffdbeafe,ff9ec5fb,ff6aa5f8,ff4c90f0,ff2e7bf0,ff1d73ed,ff105cc6,ff0b428e,ff072755,ff03142a,ff000000"),
            ("accent2",  "ffffffff,fffcfcfd,ffeef2f7,ffbfd4f2,ff8cb3ea,ff6b98dc,ff5180c9,ff3b6bb5,ff2d5491,ff213d67,ff15273e,ff0b141f,ff000000"),
            ("accent3",  "ffffffff,fffdfbfe,fff4ebfa,ffe8d6f5,ffd6b6ed,ffbf8de2,ffa864d8,ff913bce,ff762bab,ff541f7a,ff321249,ff190925,ff000000"),
        ]),
        "cyan" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff1f3f4,ffe3e7e8,ffc7cfd1,ffabb8ba,ff85979b,ff65787b,ff434f51,ff1c2122,ff0a0c0d,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff0f4f4,ffe1e8ea,ffc4d1d4,ffa6bbbf,ff7e9ca2,ff5e7c82,ff3e5256,ff1a2223,ff0a0d0d,ff000000,ff000000"),
            ("accent1",  "ffffffff,fffafeff,ffd8f6fc,ff8ae8fa,ff4ddbf5,ff22c7e6,ff14b6d6,ff0ea5c6,ff0a88a6,ff086880,ff054252,ff022129,ff000000"),
            ("accent2",  "ffffffff,fffcfdfd,ffeef5f7,ffbbe7ef,ff82d3e2,ff55bece,ff3ca7b8,ff2b8fa0,ff227382,ff195460,ff11353e,ff081b1f,ff000000"),
            ("accent3",  "ffffffff,fffbfbfe,ffedebfa,ffdbd6f5,ffbfb6ed,ff9b8de2,ff7764d8,ff543bce,ff402bab,ff2e1f7a,ff1c1249,ff0e0925,ff000000"),
        ]),
        "green" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff1f4f2,ffe3e8e6,ffc7d1cc,ffabbab2,ff859b90,ff657b70,ff43514a,ff1c221f,ff0a0d0b,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff0f4f2,ffe1eae6,ffc4d4cc,ffa6bfb2,ff7ea290,ff5e8270,ff3e564a,ff1a231f,ff0a0d0b,ff000000,ff000000"),
            ("accent1",  "ffffffff,fffafffc,ffd7fce9,ff8cf5c0,ff4de89e,ff34d399,ff1dc47d,ff10b968,ff0c9452,ff086e3c,ff054726,ff022413,ff000000"),
            ("accent2",  "ffffffff,fffcfdfc,ffeef7f2,ffbcead3,ff82d9b0,ff56c493,ff3eb07d,ff2b9967,ff227c53,ff195c3d,ff113a27,ff081d13,ff000000"),
            ("accent3",  "ffffffff,fffbfcfe,ffebf2fa,ffd6e5f5,ffb6d1ed,ff8db8e2,ff649ed8,ff3b85ce,ff2b6bab,ff1f4c7a,ff122e49,ff091725,ff000000"),
        ]),
        "purple" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff2f1f4,ffe6e3e8,ffccc7d1,ffb2abba,ff90859b,ff70657b,ff4a4351,ff1f1c22,ff0b0a0d,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff2f0f4,ffe6e1ea,ffccc4d4,ffb2a6bf,ff907ea2,ff705e82,ff4a3e56,ff1f1a23,ff0b0a0d,ff000000,ff000000"),
            ("accent1",  "ffffffff,fffcfaff,ffece0fd,ffcca8fc,ffa974fa,ff9b5cff,ff8940f5,ff7c3aed,ff6325c9,ff481896,ff2c0e5e,ff16072f,ff000000"),
            ("accent2",  "ffffffff,fffcfcfd,fff2eef7,ffd8c3f2,ffb592e6,ff9972d4,ff8359c2,ff6f44ad,ff58348c,ff402567,ff291842,ff140c21,ff000000"),
            ("accent3",  "ffffffff,fffefbfc,fffaebf2,fff5d6e6,ffedb6d1,ffe28db8,ffd8649e,ffce3b85,ffab2b6b,ff7a1f4d,ff49122e,ff250917,ff000000"),
        ]),
        "pink" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff4f1f2,ffe8e3e6,ffd1c7cc,ffbaabb2,ff9b8590,ff7b6570,ff51434a,ff221c1f,ff0d0a0b,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff4f0f2,ffeae1e6,ffd4c4cc,ffbfa6b2,ffa27e90,ff825e70,ff563e4a,ff231a1f,ff0d0a0b,ff000000,ff000000"),
            ("accent1",  "ffffffff,fffffafc,fffddcec,ffff9ecd,ffff6eb2,ffff5ca8,fff53d96,ffed1d85,ffc6106b,ff8e0b4d,ff55072e,ff2a0317,ff000000"),
            ("accent2",  "ffffffff,fffdfcfc,fff7eef2,fff2bdd6,ffe58bb6,ffd6699d,ffc45288,ffaf3e73,ff8f2f5c,ff672242,ff3e1428,ff1f0a14,ff000000"),
            ("accent3",  "ffffffff,fffefcfb,fffaf2eb,fff5e6d6,ffedd1b6,ffe2b88d,ffd89e64,ffce853b,ffab6b2b,ff7a4c1f,ff492e12,ff251709,ff000000"),
        ]),
        "red" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff4f1f1,ffe8e3e3,ffd1c7c7,ffbaabab,ff9b8585,ff7b6565,ff514343,ff221c1c,ff0d0a0a,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff4f0f0,ffeae1e1,ffd4c4c4,ffbfa6a6,ffa27e7e,ff825e5e,ff563e3e,ff231a1a,ff0d0a0a,ff000000,ff000000"),
            ("accent1",  "ffffffff,fffffafa,fffddcdc,ffffa09e,ffff6e6b,ffff5a4f,fff53835,ffed1d1d,ffc61010,ff8e0b0b,ff550707,ff2a0303,ff000000"),
            ("accent2",  "ffffffff,fffdfcfc,fff7eeee,fff2bcbc,ffe58a8a,ffd66969,ffc45252,ffaf3e3e,ff8f2f2f,ff672222,ff3e1414,ff1f0a0a,ff000000"),
            ("accent3",  "ffffffff,fffefefb,fffafaeb,fff5f5d6,ffededb6,ffe2e28d,ffd8d864,ffcece3b,ffabab2b,ff7a7a1f,ff494912,ff252509,ff000000"),
        ]),
        "orange" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff4f2f1,ffe8e5e3,ffd1ccc7,ffbab2ab,ff9b8f85,ff7b6f65,ff514943,ff221e1c,ff0d0b0a,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff4f2f0,ffeae5e1,ffd4cbc4,ffbfb2a6,ffa28f7e,ff826f5e,ff56493e,ff231e1a,ff0d0b0a,ff000000,ff000000"),
            ("accent1",  "ffffffff,fffffcfa,fffdecd9,ffffc48c,ffff9e4d,ffff8a33,fff57f22,ffed7e1d,ffc66510,ff8e480b,ff552b07,ff2a1603,ff000000"),
            ("accent2",  "ffffffff,fffdfcfc,fff7f2ee,fff2d4b8,ffe5ae80,ffd6935c,ffc47d43,ffaf6b33,ff8f5425,ff673c1a,ff3e240f,ff1f1208,ff000000"),
            ("accent3",  "ffffffff,fffdfefb,fff3faeb,ffe7f5d6,ffd3edb6,ffbae28d,ffa2d864,ff89ce3b,ff6fab2b,ff507a1f,ff304912,ff182509,ff000000"),
        ]),
        "gold" => Some(&[
            ("neutral1", "ffffffff,ffffffff,fff4f3f1,ffe8e7e3,ffd1cfc7,ffbab6ab,ff9b9685,ff7b7665,ff514e43,ff22201c,ff0d0c0a,ff000000,ff000000"),
            ("neutral2", "ffffffff,ffffffff,fff4f3f0,ffeae8e1,ffd4d0c4,ffbfb9a6,ffa2997e,ff82795e,ff56503e,ff23211a,ff0d0c0a,ff000000,ff000000"),
            ("accent1",  "ffffffff,fffffefa,fffdf4d4,ffffe48a,ffffd43b,fff5c116,fff0b712,ffedb91d,ffc69910,ff8e6d0b,ff554107,ff2a2103,ff000000"),
            ("accent2",  "ffffffff,fffdfdfc,fff7f4ee,fff2e5b8,ffe5cc80,ffd6b85c,ffc4a543,ffaf9033,ff8f7425,ff67531a,ff3e320f,ff1f1908,ff000000"),
            ("accent3",  "ffffffff,fffcfefb,ffeefaeb,ffdef5d6,ffc3edb6,ffa2e28d,ff81d864,ff60ce3b,ff4bab2b,ff367a1f,ff204912,ff102509,ff000000"),
        ]),
        _ => None,
    }
}

fn accent1_500(name: &str) -> Option<&'static str> {
    let pal = theme_palette(name)?;
    for (g, csv) in pal {
        if *g == "accent1" {
            return csv.split(',').nth(7);
        }
    }
    None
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

// Asynchronous, paced fabricated-overlay theme switcher.
// AYN Odin Android 13 ignores theme_customization_overlay_packages; real system color
// changes require `cmd overlay fabricate`. Safe now because:
//  1) MainActivity no longer tears down Display 4 RemotePresentation on overlay broadcasts.
//  2) DaemonClient never retries writes on timeout.
//  3) We fabricate first, only enable overlays not already enabled, and pace 25 ms per group.
pub fn apply_theme(name: &str) -> Result<String, String> {
    if name != "material" && theme_palette(name).is_none() {
        return Err(format!("unknown theme: {}", name));
    }
    if THEME_BUSY.swap(true, Ordering::SeqCst) {
        return Err("Theme update already running".to_string());
    }
    let _ = fs::create_dir_all(config::DATA_DIR);
    let _ = fs::write(THEME_FILE, format!("{}\n", name));
    invalidate_cache();
    let owned = name.to_string();
    std::thread::Builder::new()
        .name("theme-apply".into())
        .spawn(move || {
            let _guard = BusyGuard;
            apply_theme_worker(&owned);
        })
        .map_err(|e| {
            THEME_BUSY.store(false, Ordering::SeqCst);
            e.to_string()
        })?;
    Ok(format!("Applying theme: {}", name))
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

fn apply_theme_worker(name: &str) {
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

    let Some(pal) = theme_palette(name) else {
        return;
    };

    // Fast path: ONE atomic FabricatedOverlay containing all 65 colors (~120 ms, zero freeze!)
    let mut spec = String::with_capacity(700);
    for (i, (group, csv)) in pal.iter().enumerate() {
        if i > 0 {
            spec.push(';');
        }
        spec.push_str(group);
        spec.push(':');
        spec.push_str(csv);
    }

    match run_atomic_thor_theme(&["apply", &spec]) {
        Ok(msg) => {
            if name == "oled" {
                let _ = sh("cmd uimode night yes >/dev/null 2>&1");
            }
            let actual = sh("cmd overlay lookup android android:color/system_accent1_200 2>/dev/null");
            logbuf::log(&format!(
                "theme: {} atomic in {} ms ({}, accent1_200={})",
                name,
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
    for (gi, (group, csv)) in pal.iter().enumerate() {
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
    let th = current_theme();
    if th == "material" {
        return;
    }
    let Some(want) = accent1_500(&th) else {
        return;
    };
    let cur = sh("cmd overlay lookup android android:color/system_accent1_500 2>/dev/null");
    if !cur.trim().eq_ignore_ascii_case(&format!("#{}", want)) {
        logbuf::log(&format!("theme: restoring {} on boot (was {})", th, cur));
        let _ = apply_theme(&th);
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

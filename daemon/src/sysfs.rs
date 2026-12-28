use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub fn mono_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

const MAX_CACHED_FDS: usize = 64;
static FD_CACHE: OnceLock<Mutex<HashMap<String, File>>> = OnceLock::new();

fn fd_cache() -> &'static Mutex<HashMap<String, File>> {
    FD_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

// Reads a /sys/ attribute via a cached read-only FD using pread(offset=0) to skip open/close churn.
// Ephemeral /proc/<pid>/ paths are never cached so FD usage stays strictly bounded.
pub fn read_cached_str(path: &str) -> Option<String> {
    let mut buf = [0u8; 512];
    let mut cache = fd_cache().lock().ok()?;
    if let Some(f) = cache.get(path) {
        if let Ok(n) = f.read_at(&mut buf, 0) {
            if n == buf.len() {
                return fs::read_to_string(path).ok().map(|s| s.trim().to_string());
            }
            return std::str::from_utf8(&buf[..n]).ok().map(|s| s.trim().to_string());
        }
        cache.remove(path);
    }
    if cache.len() >= MAX_CACHED_FDS {
        return fs::read_to_string(path).ok().map(|s| s.trim().to_string());
    }
    let f = File::open(path).ok()?;
    let n = f.read_at(&mut buf, 0).ok()?;
    let val = if n == buf.len() {
        fs::read_to_string(path).ok().map(|s| s.trim().to_string())
    } else {
        std::str::from_utf8(&buf[..n]).ok().map(|s| s.trim().to_string())
    };
    cache.insert(path.to_string(), f);
    val
}

pub fn read_str(path: &str) -> Option<String> {
    if path.starts_with("/sys/") {
        return read_cached_str(path);
    }
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

pub const CPU_POLICIES: [usize; 3] = [0, 3, 7];
pub const KGSL: &str = "/sys/class/kgsl/kgsl-3d0/";
pub const FAN_DIR: &str = "/sys/class/gpio5_pwm2/";
pub const DDR_CUR: &str = "/sys/devices/system/cpu/bus_dcvs/DDR/cur_freq";
pub const DDR_BW: &str = "/sys/devices/system/cpu/bus_dcvs/DDR/24091000.qcom,bwmon-ddr/min_freq";
pub const MSM_MIN: &str = "/sys/kernel/msm_performance/parameters/cpu_min_freq";
pub const MSM_MAX: &str = "/sys/kernel/msm_performance/parameters/cpu_max_freq";
pub const BAT_DIR: &str = "/sys/class/power_supply/battery/";
pub const LED_L: &str = "/sys/class/sn3112l/led/";
pub const LED_R: &str = "/sys/class/sn3112r/led/";
pub const BL0: &str = "/sys/class/backlight/panel0-backlight/brightness";
pub const BL1: &str = "/sys/class/backlight/panel1-backlight/brightness";
pub const CORE_CTL_MID: &str = "/sys/devices/system/cpu/cpu3/core_ctl/";
pub const CORE_CTL_BIG: &str = "/sys/devices/system/cpu/cpu7/core_ctl/";
pub const BOOT_START: &str = "/data/boot_start.sh";
pub const RS_BOOT_SH: &str = "/data/thor_tuner_rs/boot.sh";
pub const LEGACY_BOOT_SH: &str = "/data/thor_tuner/boot_nomagisk.sh";

pub fn read_i64(path: &str, def: i64) -> i64 {
    read_str(path)
        .and_then(|s| s.split_whitespace().next()?.parse::<i64>().ok())
        .unwrap_or(def)
}

pub fn write_raw(path: &str, val: &str) -> bool {
    if let Ok(mut f) = File::create(path) {
        if f.write_all(val.as_bytes()).is_ok() {
            return true;
        }
    }
    if path.starts_with("/sys/") {
        if let Ok(meta) = fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o664);
            let _ = fs::set_permissions(path, perms);
        }
        if let Ok(mut f) = File::create(path) {
            return f.write_all(val.as_bytes()).is_ok();
        }
    }
    false
}

pub fn sh(cmd: &str) -> String {
    Command::new("/system/bin/sh")
        .arg("-c")
        .arg(cmd)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

pub fn drop_caches() {
    write_raw("/proc/sys/vm/drop_caches", "3");
}

// Permanently disables Android 13's 32-child Phantom Process Killer so DroidDeck / Steam /
// Wine / FEX / Winlator / emulators never get slaughtered while loading heavy games.
pub fn disable_phantom_killer() {
    let _ = Command::new("/system/bin/device_config")
        .args(["set_sync_disabled_for_tests", "persistent"])
        .status();
    let _ = Command::new("/system/bin/device_config")
        .args(["put", "activity_manager", "max_phantom_processes", "2147483647"])
        .status();
    put_setting("global", "settings_enable_monitor_phantom_procs", "false");
    let _ = Command::new("/system/bin/setprop")
        .args(["persist.sys.fflag.override.settings_enable_monitor_phantom_procs", "false"])
        .status();
}

// Looks up an app's Linux UID from /data/system/packages.list in pure Rust (zero forks).
pub fn pkg_uid(pkg: &str) -> Option<u32> {
    if pkg.is_empty() {
        return None;
    }
    let txt = fs::read_to_string("/data/system/packages.list").ok()?;
    for line in txt.lines() {
        let mut it = line.split_whitespace();
        if it.next() == Some(pkg) {
            return it.next().and_then(|u| u.parse::<u32>().ok());
        }
    }
    None
}

// Shields every process of a Linux UID against LMKD/OOM by locking /proc/<pid>/oom_score_adj.
// Uses stat().uid() on /proc/<pid> directly (zero /proc/<pid>/status file opens, ~0.2ms scan).
pub fn protect_uid_oom(uid: u32, adj: i32) -> usize {
    use std::os::unix::fs::MetadataExt;
    let adj_str = adj.to_string();
    let mut protected = 0usize;
    let Ok(entries) = fs::read_dir("/proc") else {
        return 0;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let pid = name.to_string_lossy();
        if !pid.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(meta) = e.metadata() else {
            continue;
        };
        if meta.uid() != uid {
            continue;
        }
        let adj_path = format!("/proc/{}/oom_score_adj", pid);
        let cur = read_i64(&adj_path, 0) as i32;
        if cur > adj && write_raw(&adj_path, &adj_str) {
            protected += 1;
        }
    }
    protected
}

pub fn protect_pkg_oom(pkg: &str) -> usize {
    let Some(uid) = pkg_uid(pkg) else {
        return 0;
    };
    protect_uid_oom(uid, -500)
}

pub fn set_odin_perf_mode(mode: i32) {
    let clamped = mode.clamp(0, 2);
    let m = clamped.to_string();
    put_setting("system", "performance_mode", &m);
    let _ = Command::new("/system/bin/setprop")
        .args(["persist.vendor.debug.mode", &m])
        .status();
    // Vendor perfservice raises kgsl min_pwrlevel to 1 on High (2) but does not always
    // lower it back when returning to Standard (0) or Medium (1). Reset GPU floor cleanly.
    if clamped < 2 {
        let gpu_cnt = read_str(&format!("{}gpu_available_frequencies", KGSL))
            .unwrap_or_default()
            .split_whitespace()
            .count();
        if gpu_cnt > 0 {
            let bot = (gpu_cnt - 1).to_string();
            std::thread::sleep(std::time::Duration::from_millis(80));
            write_raw(&format!("{}min_pwrlevel", KGSL), &bot);
            write_raw(&format!("{}max_pwrlevel", KGSL), "0");
        }
    }
}

pub fn get_setting(ns: &str, key: &str) -> String {
    let out = Command::new("/system/bin/settings")
        .args(["get", ns, key])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    if out == "null" {
        String::new()
    } else {
        out
    }
}

pub fn put_setting(ns: &str, key: &str, val: &str) {
    let _ = Command::new("/system/bin/settings")
        .args(["put", ns, key, val])
        .status();
}

pub struct ThermalZones {
    pub cpu: Vec<String>,
    pub gpu: Vec<String>,
    pub skin: Vec<String>,
    pub battery: Vec<String>,
}

impl ThermalZones {
    pub fn discover() -> Self {
        let mut cpu = Vec::new();
        let mut gpu = Vec::new();
        let mut skin = Vec::new();
        let mut battery = Vec::new();
        if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
            for e in entries.flatten() {
                let p = e.path();
                let tpath = p.join("type");
                if let Ok(t) = fs::read_to_string(&tpath) {
                    let t = t.trim();
                    let temp = p.join("temp").to_string_lossy().to_string();
                    if t == "cpu-0-1" || t.starts_with("cpuss-") {
                        cpu.push(temp);
                    } else if t.starts_with("gpuss-") {
                        gpu.push(temp);
                    } else if matches!(t, "xo-therm" | "quiet-therm" | "skin-msm-therm") {
                        skin.push(temp);
                    } else if t == "battery" {
                        battery.push(temp);
                    }
                }
            }
        }
        Self { cpu, gpu, skin, battery }
    }

    pub fn cpu_temp(&self) -> i32 {
        max_temp(&self.cpu)
    }

    pub fn gpu_temp(&self) -> i32 {
        max_temp(&self.gpu)
    }

    pub fn skin_temp(&self) -> i32 {
        max_temp(&self.skin)
    }

    pub fn bat_temp(&self) -> i32 {
        max_temp(&self.battery)
    }
}

fn max_temp(paths: &[String]) -> i32 {
    let mut m = 0i32;
    for p in paths {
        let raw = read_i64(p, 0);
        let c = if raw.abs() >= 1000 {
            raw / 1000
        } else if raw.abs() >= 150 {
            raw / 10
        } else {
            raw
        };
        if (-20..=150).contains(&c) && (c as i32) > m {
            m = c as i32;
        }
    }
    m
}

#[derive(Default, Clone)]
pub struct MemStats {
    pub total_mb: u64,
    pub avail_mb: u64,
    pub used_mb: u64,
    pub swap_used_mb: u64,
    pub psi_some_avg10: f32,
}

pub fn read_mem() -> MemStats {
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;
    if let Ok(txt) = fs::read_to_string("/proc/meminfo") {
        for line in txt.lines() {
            let mut it = line.split_whitespace();
            let k = it.next().unwrap_or("");
            let v: u64 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            match k {
                "MemTotal:" => total_kb = v,
                "MemAvailable:" => avail_kb = v,
                "SwapTotal:" => swap_total = v,
                "SwapFree:" => swap_free = v,
                _ => {}
            }
        }
    }
    let mut psi = 0.0f32;
    if let Ok(txt) = fs::read_to_string("/proc/pressure/memory") {
        if let Some(first) = txt.lines().next() {
            for tok in first.split_whitespace() {
                if let Some(v) = tok.strip_prefix("avg10=") {
                    psi = v.parse().unwrap_or(0.0);
                }
            }
        }
    }
    MemStats {
        total_mb: total_kb / 1024,
        avail_mb: avail_kb / 1024,
        used_mb: total_kb.saturating_sub(avail_kb) / 1024,
        swap_used_mb: swap_total.saturating_sub(swap_free) / 1024,
        psi_some_avg10: psi,
    }
}

#[derive(Default, Clone)]
pub struct BatteryStats {
    pub pct: i32,
    pub temp_c: i32,
    pub watts: f32,
    pub charging: bool,
    pub discharging: bool,
}

pub fn read_battery() -> BatteryStats {
    let pct = read_i64(&format!("{}capacity", BAT_DIR), 100) as i32;
    let temp_c = (read_i64(&format!("{}temp", BAT_DIR), 300) / 10) as i32;
    let status = read_str(&format!("{}status", BAT_DIR)).unwrap_or_else(|| "Unknown".into());
    let cur_ua = read_i64(&format!("{}current_now", BAT_DIR), 0);
    let volt_uv = read_i64(&format!("{}voltage_now", BAT_DIR), 4_000_000);
    let watts = ((cur_ua.abs() as f64) * (volt_uv as f64) / 1e12) as f32;
    let charging = status.starts_with("Charging") || status.starts_with("Full");
    let discharging = status.starts_with("Discharging");
    BatteryStats {
        pct,
        temp_c,
        watts,
        charging,
        discharging,
    }
}

pub fn process_running(needle: &str) -> bool {
    if let Ok(entries) = fs::read_dir("/proc") {
        for e in entries.flatten() {
            let name = e.file_name();
            let s = name.to_string_lossy();
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Ok(cmd) = fs::read(e.path().join("cmdline")) {
                let text = String::from_utf8_lossy(&cmd).replace('\0', " ");
                if text.contains(needle) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn kill_matching(needles: &[&str], sig: &str) -> usize {
    let my_pid = std::process::id().to_string();
    let mut pids = Vec::new();
    if let Ok(entries) = fs::read_dir("/proc") {
        for e in entries.flatten() {
            let name = e.file_name();
            let s = name.to_string_lossy();
            if !s.bytes().all(|b| b.is_ascii_digit()) || s == my_pid {
                continue;
            }
            if let Ok(cmd) = fs::read(e.path().join("cmdline")) {
                let text = String::from_utf8_lossy(&cmd).replace('\0', " ");
                if needles.iter().any(|n| text.contains(n)) {
                    pids.push(s.to_string());
                }
            }
        }
    }
    let mut killed = 0usize;
    for pid in pids {
        if Command::new("/system/bin/kill")
            .args([sig, &pid])
            .status()
            .map(|st| st.success())
            .unwrap_or(false)
        {
            killed += 1;
        }
    }
    killed
}

pub fn screen_interactive() -> bool {
    // Fast direct check: panel0 backlight > 0 means screen is on (avoids spawning dumpsys power!).
    if Path::new(BL0).exists() {
        return read_i64(BL0, 1) > 0;
    }
    true
}

pub fn data_free_gb() -> f32 {
    let out = sh("df -k /data | awk 'NR==2{print $4}'");
    let kb: f64 = out.parse().unwrap_or(0.0);
    (kb / (1024.0 * 1024.0)) as f32
}

pub fn read_hz() -> i32 {
    let s = get_setting("system", "peak_refresh_rate");
    let hz: f32 = s.parse().unwrap_or(120.0);
    if hz >= 90.0 {
        120
    } else if hz >= 50.0 {
        60
    } else {
        120
    }
}

pub fn set_hz(hz: i32) {
    let v = if hz <= 60 { "60.0" } else { "120.0" };
    let cur_peak = get_setting("system", "peak_refresh_rate");
    let cur_min = get_setting("system", "min_refresh_rate");
    if cur_peak == v && cur_min == v {
        return;
    }
    let was: f32 = cur_peak.parse().unwrap_or(120.0);
    // v6.1.0 safety: never leave min_refresh_rate above peak_refresh_rate
    if (hz as f32) < was {
        if cur_min != v { put_setting("system", "min_refresh_rate", v); }
        if cur_peak != v { put_setting("system", "peak_refresh_rate", v); }
    } else {
        if cur_peak != v { put_setting("system", "peak_refresh_rate", v); }
        if cur_min != v { put_setting("system", "min_refresh_rate", v); }
    }
}

pub fn panel_hz_now() -> i32 {
    let out = sh("dumpsys SurfaceFlinger --latency 2>/dev/null | head -n1");
    let p: f64 = out.trim().parse().unwrap_or(0.0);
    if p <= 0.0 {
        0
    } else if 1e9 / p > 90.0 {
        120
    } else {
        60
    }
}

pub fn read_pgpgin_kb() -> i64 {
    if let Ok(txt) = fs::read_to_string("/proc/vmstat") {
        for line in txt.lines() {
            if let Some(rest) = line.strip_prefix("pgpgin ") {
                if let Ok(kb) = rest.trim().parse::<i64>() {
                    return kb;
                }
            }
        }
    }
    -1
}

pub fn proc_age_ms(pkg: &str) -> u64 {
    if pkg.is_empty() {
        return u64::MAX;
    }
    let up_s: f64 = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .unwrap_or(0.0);
    if up_s <= 0.0 {
        return u64::MAX;
    }
    let mut oldest = u64::MAX;
    if let Ok(entries) = fs::read_dir("/proc") {
        for e in entries.flatten() {
            let name = e.file_name();
            let s = name.to_string_lossy();
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Ok(cmd) = fs::read(e.path().join("cmdline")) {
                let first = cmd.split(|&b| b == 0).next().unwrap_or(&[]);
                if first == pkg.as_bytes() {
                    if let Ok(stat) = fs::read_to_string(e.path().join("stat")) {
                        if let Some(rp) = stat.rfind(')') {
                            let fields: Vec<&str> = stat.get(rp + 2..).unwrap_or("").split_whitespace().collect();
                            if let Some(st) = fields.get(19).and_then(|x| x.parse::<u64>().ok()) {
                                oldest = oldest.min(st);
                            }
                        }
                    }
                }
            }
        }
    }
    if oldest == u64::MAX {
        0 // process just starting
    } else {
        let up_ms = (up_s * 1000.0) as u64;
        up_ms.saturating_sub(oldest.saturating_mul(10))
    }
}

pub fn set_wifi_game_ll(on: bool) {
    let mode = if on { "enabled" } else { "disabled" };
    let _ = Command::new("/system/bin/cmd")
        .args(["wifi", "force-low-latency-mode", mode])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

// AynRamScript 9.5 proactive memory prep on heavy game launch:
// checks /proc/swaps zram headroom, drops clean page caches, trims cache pressure.
pub fn proactive_ram_room(avail_mb: u64) {
    let zram_tight = fs::read_to_string("/proc/swaps")
        .map(|txt| {
            let mut tot = 0u64;
            let mut used = 0u64;
            for l in txt.lines().skip(1) {
                let c: Vec<&str> = l.split_whitespace().collect();
                if c.len() >= 4 {
                    tot += c[2].parse::<u64>().unwrap_or(0);
                    used += c[3].parse::<u64>().unwrap_or(0);
                }
            }
            tot > 0 && used * 100 / tot >= 80
        })
        .unwrap_or(false);
    if zram_tight {
        // Prefer keeping clean file cache slightly longer when swap is tight (HOLD_CACHE)
        write_raw("/proc/sys/vm/vfs_cache_pressure", "50");
    } else if avail_mb < 1600 {
        // EARLY_ROOM: flush reclaimable page cache before heavy allocations hit
        write_raw("/proc/sys/vm/compact_memory", "1");
        drop_caches();
        write_raw("/proc/sys/vm/vfs_cache_pressure", "120");
    }
}

// Restores normal CPU/GPU/DDR/core_ctl/fan limits when daemon exits or receives SIGTERM/SIGINT.
pub fn gov_unpin_all() {
    let mut msm_max = String::new();
    let mut msm_min = String::new();
    let ranges = [(0..=2, 0), (3..=6, 1), (7..=7, 2)];
    for (range, idx) in ranges {
        let pol = CPU_POLICIES[idx];
        let table_path = format!(
            "/sys/devices/system/cpu/cpufreq/policy{}/scaling_available_frequencies",
            pol
        );
        let freqs: Vec<i64> = read_str(&table_path)
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|s| s.parse::<i64>().ok())
            .collect();
        let lo = freqs.iter().copied().min().unwrap_or(300_000);
        let hi = freqs.iter().copied().max().unwrap_or(2_016_000);
        write_raw(
            &format!("/sys/devices/system/cpu/cpufreq/policy{}/scaling_max_freq", pol),
            &hi.to_string(),
        );
        for cpu in range {
            if !msm_max.is_empty() {
                msm_max.push(' ');
                msm_min.push(' ');
            }
            msm_max.push_str(&format!("{}:{}", cpu, hi));
            msm_min.push_str(&format!("{}:{}", cpu, lo));
        }
    }
    if !msm_max.is_empty() {
        write_raw(MSM_MAX, &msm_max);
        write_raw(MSM_MIN, &msm_min);
    }
    let gpu_cnt = read_str(&format!("{}gpu_available_frequencies", KGSL))
        .unwrap_or_default()
        .split_whitespace()
        .count();
    if gpu_cnt > 0 {
        let bot = (gpu_cnt - 1).to_string();
        write_raw(&format!("{}min_pwrlevel", KGSL), &bot);
        write_raw(&format!("{}max_pwrlevel", KGSL), "0");
        write_raw(&format!("{}thermal_pwrlevel", KGSL), "0");
    }
    write_raw(&format!("{}max_cpus", CORE_CTL_MID), "4");
    write_raw(&format!("{}max_cpus", CORE_CTL_BIG), "1");
    write_raw(DDR_BW, "547000");
    write_raw("/dev/cpuctl/top-app/cpu.uclamp.latency_sensitive", "0");
    write_raw("/dev/cpuctl/background/cpu.shares", "1024");
    set_wifi_game_ll(false);
    put_setting("system", "fan_mode", "4");
}

pub fn read_bri_top() -> i32 {
    let raw: f64 = get_setting("system", "screen_brightness")
        .trim()
        .parse()
        .unwrap_or(128.0);
    ((raw / 255.0) * 100.0).round().clamp(0.0, 100.0) as i32
}

static BRI_MODE_MANUAL: AtomicBool = AtomicBool::new(false);

pub fn set_bri_top(pct: i32) {
    let p = pct.clamp(1, 100);
    if !BRI_MODE_MANUAL.swap(true, Ordering::Relaxed)
        && get_setting("system", "screen_brightness_mode") != "0"
    {
        put_setting("system", "screen_brightness_mode", "0");
    }
    let raw = ((p as f64 / 100.0) * 255.0).round().clamp(1.0, 255.0) as i32;
    put_setting("system", "screen_brightness", &raw.to_string());
}

pub fn read_bri_bot() -> i32 {
    let raw = read_i64(BL1, 0).clamp(0, 4095) as f64;
    if raw <= 0.0 {
        0
    } else {
        ((raw / 4095.0).sqrt() * 100.0).round().clamp(1.0, 100.0) as i32
    }
}

pub fn set_bri_bot(pct: i32) {
    let p = pct.clamp(0, 100);
    let raw = if p <= 0 {
        0
    } else {
        (4095.0 * (p as f64 / 100.0).powi(2))
            .round()
            .clamp(16.0, 4095.0) as i32
    };
    write_raw(BL1, &raw.to_string());
}

pub fn set_radio(kind: &str, enable: bool) {
    match kind {
        "wifi" => {
            let next = if enable { "enabled" } else { "disabled" };
            let _ = sh(&format!("cmd wifi set-wifi-enabled {} >/dev/null 2>&1", next));
        }
        "bt" => {
            let next = if enable { "enable" } else { "disable" };
            let _ = sh(&format!("svc bluetooth {} >/dev/null 2>&1", next));
        }
        _ => {}
    }
}

#[allow(dead_code)]
pub fn toggle_radio(kind: &str) -> Result<String, String> {
    match kind {
        "wifi" => {
            let on = get_setting("global", "wifi_on") == "1";
            set_radio("wifi", !on);
            Ok(if on { "Wi-Fi off".into() } else { "Wi-Fi on".into() })
        }
        "bt" => {
            let on = get_setting("global", "bluetooth_on") == "1";
            set_radio("bt", !on);
            Ok(if on { "Bluetooth off".into() } else { "Bluetooth on".into() })
        }
        _ => Err("radio must be wifi or bt".into()),
    }
}

fn parse_hwc_display_id(out: &str, hwc_idx: u8, fallback: &str) -> String {
    let needle = format!("(HWC display {})", hwc_idx);
    for line in out.lines() {
        if line.contains(&needle) {
            if let Some(rest) = line.trim().strip_prefix("Display ") {
                if let Some(id) = rest.split_whitespace().next() {
                    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
                        return id.to_string();
                    }
                }
            }
        }
    }
    fallback.to_string()
}

pub fn top_display_id() -> String {
    static TOP_ID: OnceLock<String> = OnceLock::new();
    TOP_ID.get_or_init(|| {
        let out = sh("dumpsys SurfaceFlinger --display-id 2>/dev/null");
        parse_hwc_display_id(&out, 0, "4630946441858561667")
    }).clone()
}

pub fn bot_display_id() -> String {
    static BOT_ID: OnceLock<String> = OnceLock::new();
    BOT_ID.get_or_init(|| {
        let out = sh("dumpsys SurfaceFlinger --display-id 2>/dev/null");
        let id = parse_hwc_display_id(&out, 3, "");
        if !id.is_empty() {
            return id;
        }
        // Fallback: second listed Display ID that differs from top display
        let top = top_display_id();
        for line in out.lines() {
            if let Some(rest) = line.trim().strip_prefix("Display ") {
                if let Some(d) = rest.split_whitespace().next() {
                    if d != top && !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()) {
                        return d.to_string();
                    }
                }
            }
        }
        "4630946482288158084".to_string()
    }).clone()
}

pub fn boot_mode() -> String {
    let txt = fs::read_to_string(BOOT_START).unwrap_or_default();
    if txt.contains("thor_tuner_rs/boot.sh") {
        "rs".to_string()
    } else if txt.contains("thor_tuner/boot_nomagisk.sh") {
        "legacy".to_string()
    } else {
        "none".to_string()
    }
}

pub fn set_boot_mode(mode: &str) -> Result<String, String> {
    if mode != "rs" && mode != "legacy" {
        return Err("mode must be rs or legacy".to_string());
    }
    if mode == "rs" {
        let _ = fs::create_dir_all("/data/thor_tuner_rs");
        let boot_script = "#!/system/bin/sh\n\
            i=0\n\
            while [ \"$(getprop sys.boot_completed)\" != \"1\" ] && [ $i -lt 60 ]; do\n\
              sleep 1; i=$((i+1))\n\
            done\n\
            pgrep -f '/data/thor_tuner_rs/thortuner-d' >/dev/null 2>&1 && exit 0\n\
            TOK=\"$(cat /data/thor_tuner_rs/token 2>/dev/null)\"\n\
            [ -n \"$TOK\" ] || TOK=thortuner-local\n\
            setsid /data/thor_tuner_rs/thortuner-d --token \"$TOK\" --exclusive </dev/null >/dev/null 2>&1 &\n";
        fs::write(RS_BOOT_SH, boot_script).map_err(|e| e.to_string())?;
        if let Ok(meta) = fs::metadata(RS_BOOT_SH) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(RS_BOOT_SH, perms);
        }
    }

    let existing = fs::read_to_string(BOOT_START).unwrap_or_default();
    let mut lines: Vec<String> = existing
        .lines()
        .filter(|l| !l.contains(LEGACY_BOOT_SH) && !l.contains(RS_BOOT_SH))
        .map(|s| s.to_string())
        .collect();
    if mode == "rs" {
        lines.push(format!("sh {} &", RS_BOOT_SH));
    } else {
        lines.push(format!("sh {} &", LEGACY_BOOT_SH));
    }
    let body = lines.join("\n") + "\n";
    let tmp = format!("{}.tmp", BOOT_START);
    fs::write(&tmp, body).map_err(|e| e.to_string())?;
    if let Ok(meta) = fs::metadata(&tmp) {
        let mut perms = meta.permissions();
        perms.set_mode(0o755);
        let _ = fs::set_permissions(&tmp, perms);
    }
    fs::rename(&tmp, BOOT_START).map_err(|e| e.to_string())?;
    Ok(if mode == "rs" {
        "Boot autostart set to Thor Tuner RS".to_string()
    } else {
        "Boot autostart set to Legacy Thor Tuner".to_string()
    })
}

pub struct CpuUtilTracker {
    prev: [(u64, u64); 8], // (busy, total)
}

impl CpuUtilTracker {
    pub fn new() -> Self {
        Self { prev: [(0, 0); 8] }
    }

    pub fn sample(&mut self) -> [f32; 3] {
        let mut cur = [(0u64, 0u64); 8];
        if let Ok(txt) = fs::read_to_string("/proc/stat") {
            for line in txt.lines() {
                if !line.starts_with("cpu") {
                    continue;
                }
                let rest = &line[3..];
                let Some(ch) = rest.bytes().next() else {
                    continue;
                };
                if !ch.is_ascii_digit() {
                    continue;
                }
                let idx = (ch - b'0') as usize;
                if idx >= 8 {
                    continue;
                }
                let mut it = line.split_whitespace().skip(1);
                let mut vals = [0u64; 8];
                for v in &mut vals {
                    *v = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                }
                let idle = vals[3] + vals[4];
                let total: u64 = vals.iter().sum();
                let busy = total.saturating_sub(idle);
                cur[idx] = (busy, total);
            }
        }

        let mut per_cpu = [0.0f32; 8];
        for i in 0..8 {
            let db = cur[i].0.saturating_sub(self.prev[i].0);
            let dt = cur[i].1.saturating_sub(self.prev[i].1);
            if dt > 0 {
                per_cpu[i] = (db as f32 / dt as f32).clamp(0.0, 1.0);
            }
            self.prev[i] = cur[i];
        }
        [
            (per_cpu[0] + per_cpu[1] + per_cpu[2]) / 3.0,
            (per_cpu[3] + per_cpu[4] + per_cpu[5] + per_cpu[6]) / 4.0,
            per_cpu[7],
        ]
    }
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

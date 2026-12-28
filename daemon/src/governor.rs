use crate::fps::FpsTracker;
use crate::game::{self, ActiveGame, PadLayout};
use crate::history::{self, LearnedEntry, SessionBuilder};
use crate::logbuf;
use crate::sysfs::{
    self, put_setting, read_i64, read_str, write_raw, CpuUtilTracker, ThermalZones, CORE_CTL_BIG,
    CORE_CTL_MID, CPU_POLICIES, DDR_BW, DDR_CUR, FAN_DIR, KGSL, MSM_MAX, MSM_MIN,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Overrides {
    pub fan_manual: AtomicI32,    // -1 = Auto PWM curve, 0..=100 = manual %
    pub perf_mode: Mutex<String>, // "auto" | "cool" | "max" | "standard" | "performance" | "high"
    pub cpu_mode: Mutex<String>,  // "auto" | "cool" | "max" | "ayn"
    pub gpu_mode: Mutex<String>,  // "auto" | "cool" | "max" | "ayn"
    pub pad_override: AtomicI32,  // -1 = Auto, 0 = Xbox, 1 = Nintendo, 2 = Off
    pub game_paused: AtomicBool,
    pub power_limit_w: AtomicI32, // 0 = Off, 3..=15 = Watts ceiling on battery
    pub fps_cap: AtomicI32,       // 0 = Auto, 30 / 40 / 60 / 120
    pub bri_top_hint: AtomicI32,  // -1 = read sysfs, 0..=100 = instant hint after SET_BRI
    pub hz_hint: AtomicI32,       // -1 = read sysfs, 60/120 = instant hint after SET_HZ/SET_FPS_CAP
    pub wifi_hint: AtomicI32,     // -1 = read sysfs, 0/1 = instant hint after TOGGLE_RADIO
    pub bt_hint: AtomicI32,       // -1 = read sysfs, 0/1 = instant hint after TOGGLE_RADIO
    pub direct_pwr_hint: AtomicI32, // -1 = read sysfs, 0/1 = instant hint after TOGGLE_DIRECT_PWR
    pub vib_hint: AtomicI32,      // -1 = read sysfs, 0/1 = instant hint after TOGGLE_VIB
    pub focus_lock_hint: AtomicI32, // -1 = read sysfs, 0/1 = instant hint after TOGGLE_FOCUS_LOCK
    pub auto_heat_dim: AtomicBool,  // bria: dim BL0/BL1 smoothly near temp_limit
    pub render_res: Mutex<String>,  // current game downscale ("1.0", "0.85", "0.75", "0.65", "0.5")
    pub boot_hint: Mutex<String>, // empty = read sysfs
    pub dirty_slow: AtomicBool,   // force immediate slow-cache refresh on next tick
    pub hint_lock_until_ms: AtomicU64, // monotonic deadline guarding recent IPC hints from slow-tick clobber
}

impl Overrides {
    pub fn lock_hints(&self, hold_ms: u64) {
        let until = sysfs::mono_ms().saturating_add(hold_ms);
        self.hint_lock_until_ms.fetch_max(until, Ordering::Relaxed);
    }

    pub fn new() -> Self {
        Self {
            fan_manual: AtomicI32::new(-1),
            perf_mode: Mutex::new("auto".to_string()),
            cpu_mode: Mutex::new("auto".to_string()),
            gpu_mode: Mutex::new("auto".to_string()),
            pad_override: AtomicI32::new(-1),
            game_paused: AtomicBool::new(false),
            power_limit_w: AtomicI32::new(0),
            fps_cap: AtomicI32::new(0),
            bri_top_hint: AtomicI32::new(-1),
            hz_hint: AtomicI32::new(-1),
            wifi_hint: AtomicI32::new(-1),
            bt_hint: AtomicI32::new(-1),
            direct_pwr_hint: AtomicI32::new(-1),
            vib_hint: AtomicI32::new(-1),
            focus_lock_hint: AtomicI32::new(-1),
            auto_heat_dim: AtomicBool::new(true),
            render_res: Mutex::new("1.0".to_string()),
            boot_hint: Mutex::new(String::new()),
            dirty_slow: AtomicBool::new(false),
            hint_lock_until_ms: AtomicU64::new(0),
        }
    }
}

pub const FAN_MIN: f64 = 4000.0;
pub const FAN_MAX: f64 = 50000.0;
const DDR_STEPS: [i64; 4] = [547_000, 1_708_000, 2_092_000, 2_736_000];
const CPUCTL_LAT: &str = "/dev/cpuctl/top-app/cpu.uclamp.latency_sensitive";
const CPUCTL_BG_SHARES: &str = "/dev/cpuctl/background/cpu.shares";

#[derive(Clone, Default)]
pub struct Telemetry {
    pub cpu_temp: i32,
    pub gpu_temp: i32,
    pub board_temp: i32,
    pub max_temp: i32,
    pub cpu_mhz: [i32; 3],
    pub cpu_max_mhz: [i32; 3],
    pub cpu_cap_mhz: [i32; 3],
    pub cpu_util: [i32; 3],
    pub gpu_mhz: i32,
    pub gpu_max_mhz: i32,
    pub gpu_busy: i32,
    pub ddr_mhz: i32,
    pub fan_pct: i32,
    pub fan_rpm: i32,
    pub bat_pct: i32,
    pub bat_temp: i32,
    pub bat_watts: f32,
    pub bat_charging: bool,
    pub bat_discharging: bool,
    pub ram_used_mb: u64,
    pub ram_avail_mb: u64,
    pub ram_total_mb: u64,
    pub swap_used_mb: u64,
    pub psi: f32,
    pub screen_on: bool,
    pub led_shown: String,
    pub data_free_gb: f32,
    pub qdisc: String,
    pub io_sched: String,
    pub legacy_thorgov: bool,
    pub exclusive: bool,
    pub thermal_clamped: bool,
    pub boot_ms: u64,
    pub pkg: String,
    pub game_name: String,
    pub fps: f32,
    pub target_fps: i32,
    pub hz: i32,
    pub bound: String,
    pub boot_mode: String,
    pub dsp_running: bool,
    pub dsp_preset: String,
    pub theme: String,
    pub bri_top: i32,
    pub bri_bot: i32,
    pub fan_manual: i32,
    pub pad_mode: i32,
    pub pad_ovr: i32,
    pub perf_mode: String,
    pub cpu_mode: String,
    pub gpu_mode: String,
    pub game_paused: bool,
    pub wifi_on: bool,
    pub bt_on: bool,
    pub ft_avg: f32,
    pub ft_worst: f32,
    pub power_limit_w: i32,
    pub fps_cap: i32,
    pub filter: String,
    pub sat: i32,
    pub crosshair: String,
    pub recording: bool,
    pub direct_power: bool,
    pub vib_on: bool,
    pub focus_lock: bool,
    pub focus_lock_mode: i32,
    pub net_kbps: f32,
    pub cpu_cap_err: [bool; 3],
    pub gpu_cap_err: bool,
    pub loading: bool,
    pub loading_why: String,
    pub stalled: bool,
    pub auto_heat_dim: bool,
    pub render_res: String,
    pub has_game_profile: bool,
}

pub struct Governor {
    zones: ThermalZones,
    cpu_tables: [Vec<i64>; 3],
    gpu_table: Vec<i64>, // descending Hz (pwrlevel 0 = max)
    prev_raw_temp: i32,
    t_smooth: f64,
    up_temp: f64,
    fan_duty: f64,
    fan_written: i64,
    fan_owned: bool,
    fan_last_at: Instant,
    fan_fix_at: Instant,
    tceil_cpu: [usize; 3],
    tceil_gpu: usize,
    ap_cpu: [usize; 3],
    ap_gpu: usize,
    ddr_lvl: usize,
    parked_mid: usize,
    parked_big: usize,
    orig_mid_min: i64,
    orig_big_min: i64,
    prio_applied: bool,
    tstep_at: Instant,
    slow_at: Instant,
    game_scan_at: Instant,
    game_started_at: Instant,
    autopilot_at: Instant,
    save_at: Instant,
    prio_at: Instant,
    ram_flush_at: Instant,
    oom_shield_at: Instant,
    self_shield_at: Instant,
    self_app_uid: Option<u32>,
    cpu_util: CpuUtilTracker,
    fps_tracker: FpsTracker,
    pad: PadLayout,
    active_game: Option<ActiveGame>,
    session: Option<SessionBuilder>,
    last_fps: f32,
    target_fps: i32,
    cur_hz: i32,
    base_hz: i32,
    bound: String,
    steady60_ticks: u32,
    low_fps_ticks: u32,
    headroom_ticks: u32,
    cached_free_gb: f32,
    cached_qdisc: String,
    cached_io: String,
    cached_legacy: bool,
    cached_boot_mode: String,
    cached_dsp_on: bool,
    cached_dsp_preset: String,
    cached_theme: String,
    cached_bri_top: i32,
    cached_wifi_on: bool,
    cached_bt_on: bool,
    cached_direct_pwr: bool,
    cached_vib_on: bool,
    cached_focus_lock: i32,
    ayn_fan_applied: Option<String>,
    fps_stale_ticks: u32,
    sleep_clamped: bool,
    sleep_frozen_pkg: Option<String>,
    floor_active: bool,
    auto_blanked_bot: bool,
    token: String,
    prev_net_bytes: u64,
    prev_net_at: Instant,
    last_net_kbps: f32,
    last_ft_avg: f32,
    last_ft_worst: f32,
    boot_ms: u64,
    // Phase 1 (v6.1.0/v5.5.0): Smart Loading, Verified Clock Read-Back, Stall Guard, Hz Plan
    last_tick_at: Instant,
    stalled: bool,
    cpu_cap_err: [bool; 3],
    gpu_cap_err: bool,
    cap_retry_at: Instant,
    boost_until: Option<Instant>,
    boost_at: Instant,
    boost_ok_at: Option<Instant>,
    boost_for: String,
    boost_in_game: bool,
    boost_cut: usize,
    boost_cut_at: Instant,
    boost_hold_pin: bool,
    boost_low_batt: bool,
    boost_why: String,
    boost_saved_cpu: Option<[usize; 3]>,
    boost_saved_gpu: Option<usize>,
    load_budget_s: f64,
    load_last_at: Instant,
    load_cpu_streak: u32,
    load_cpu_block_until: Option<Instant>,
    load_cpu_end_at: Option<Instant>,
    load_end_at: Option<Instant>,
    dk_prev_kb: i64,
    dk_prev_at: Instant,
    dk_mbs: f64,
    top_changed_at: Instant,
    hz_set_at: Instant,
    wifi_ll_active: bool,
    cap60_probed: bool,
    // Phase 2: warning cooldowns & heat dim
    warn_at: Instant,
    warn_batt_lvl: i32,
    warn_ram_at: Instant,
    warn_heat_at: Instant,
    heat_dim_active: bool,
    saved_bri_top: i32,
    saved_bri_bot: i32,
    has_game_profile: bool,
    hz_changed_in_game: bool,
    prev_gov_on: bool,
    prev_cpu_mode: String,
    prev_gpu_mode: String,
    prev_ayn_perf: bool,
}

impl Governor {
    pub fn new(boot_ms: u64, token: String) -> Self {
        PadLayout::recover_on_boot();
        let zones = ThermalZones::discover();
        let cpu_tables = [
            read_freq_table(CPU_POLICIES[0]),
            read_freq_table(CPU_POLICIES[1]),
            read_freq_table(CPU_POLICIES[2]),
        ];
        let gpu_table = read_gpu_table();
        let top_cpu = [
            cpu_tables[0].len().saturating_sub(1),
            cpu_tables[1].len().saturating_sub(1),
            cpu_tables[2].len().saturating_sub(1),
        ];
        let orig_mid_min = read_i64(&format!("{}min_cpus", CORE_CTL_MID), 2).clamp(1, 4);
        let orig_big_min = read_i64(&format!("{}min_cpus", CORE_CTL_BIG), 0).clamp(0, 1);
        let hz = sysfs::read_hz();
        let now = Instant::now();
        Self {
            zones,
            cpu_tables,
            gpu_table,
            prev_raw_temp: -1,
            t_smooth: -1.0,
            up_temp: 0.0,
            fan_duty: -1.0,
            fan_written: -1,
            fan_owned: false,
            fan_last_at: now,
            fan_fix_at: now - Duration::from_secs(30),
            tceil_cpu: top_cpu,
            tceil_gpu: 0,
            ap_cpu: top_cpu,
            ap_gpu: 0,
            ddr_lvl: 0,
            parked_mid: 0,
            parked_big: 0,
            orig_mid_min,
            orig_big_min,
            prio_applied: false,
            tstep_at: now,
            slow_at: now - Duration::from_secs(60),
            game_scan_at: now - Duration::from_secs(10),
            game_started_at: now,
            autopilot_at: now,
            save_at: now,
            prio_at: now - Duration::from_secs(10),
            ram_flush_at: now - Duration::from_secs(120),
            oom_shield_at: now - Duration::from_secs(10),
            self_shield_at: now - Duration::from_secs(10),
            self_app_uid: sysfs::pkg_uid("dev.thortuner.rs"),
            cpu_util: CpuUtilTracker::new(),
            fps_tracker: FpsTracker::new(),
            pad: PadLayout::new(),
            active_game: None,
            session: None,
            last_fps: 0.0,
            target_fps: hz,
            cur_hz: hz,
            base_hz: hz,
            bound: String::new(),
            steady60_ticks: 0,
            low_fps_ticks: 0,
            headroom_ticks: 0,
            cached_free_gb: 0.0,
            cached_qdisc: String::new(),
            cached_io: String::new(),
            cached_legacy: false,
            cached_boot_mode: sysfs::boot_mode(),
            cached_dsp_on: crate::dsp::dsp_running(),
            cached_dsp_preset: crate::dsp::get_preset(),
            cached_theme: crate::themes::current_theme(),
            cached_bri_top: sysfs::read_bri_top(),
            cached_wifi_on: sysfs::get_setting("global", "wifi_on") == "1",
            cached_bt_on: sysfs::get_setting("global", "bluetooth_on") == "1",
            cached_direct_pwr: sysfs::get_setting("system", "is_charging_separation") == "1",
            cached_vib_on: sysfs::get_setting("system", "vibrate_on") != "0",
            cached_focus_lock: sysfs::get_setting("system", "screen_focus_lock")
                .parse::<i32>()
                .unwrap_or(0)
                .clamp(0, 2),
            ayn_fan_applied: None,
            fps_stale_ticks: 0,
            sleep_clamped: false,
            sleep_frozen_pkg: None,
            floor_active: false,
            auto_blanked_bot: false,
            token,
            prev_net_bytes: read_wlan_bytes(),
            prev_net_at: now,
            last_net_kbps: 0.0,
            last_ft_avg: 0.0,
            last_ft_worst: 0.0,
            boot_ms,
            last_tick_at: now,
            stalled: false,
            cpu_cap_err: [false; 3],
            gpu_cap_err: false,
            cap_retry_at: now,
            boost_until: None,
            boost_at: now,
            boost_ok_at: None,
            boost_for: String::new(),
            boost_in_game: false,
            boost_cut: 0,
            boost_cut_at: now,
            boost_hold_pin: false,
            boost_low_batt: false,
            boost_why: String::new(),
            boost_saved_cpu: None,
            boost_saved_gpu: None,
            load_budget_s: 90.0,
            load_last_at: now,
            load_cpu_streak: 0,
            load_cpu_block_until: None,
            load_cpu_end_at: None,
            load_end_at: None,
            dk_prev_kb: sysfs::read_pgpgin_kb(),
            dk_prev_at: now,
            dk_mbs: 0.0,
            top_changed_at: now - Duration::from_secs(10),
            hz_set_at: now - Duration::from_secs(10),
            wifi_ll_active: false,
            cap60_probed: false,
            warn_at: now - Duration::from_secs(60),
            warn_batt_lvl: 100,
            warn_ram_at: now - Duration::from_secs(120),
            warn_heat_at: now - Duration::from_secs(120),
            heat_dim_active: false,
            saved_bri_top: -1,
            saved_bri_bot: -1,
            has_game_profile: false,
            hz_changed_in_game: false,
            prev_gov_on: true,
            prev_cpu_mode: "auto".to_string(),
            prev_gpu_mode: "auto".to_string(),
            prev_ayn_perf: false,
        }
    }

    pub fn tick(
        &mut self,
        cfg: &BTreeMap<String, String>,
        exclusive: bool,
        led_shown: &str,
        learned: &Arc<Mutex<BTreeMap<String, LearnedEntry>>>,
        ovr: &Overrides,
    ) -> Telemetry {
        let now = Instant::now();
        // v6.1.0 Stall Guard: if daemon or Android froze > 5 s, never poison learned clocks.
        if now.duration_since(self.last_tick_at) > Duration::from_secs(5) {
            self.stalled = true;
            logbuf::log("stall-guard: detected >5s gap, skipping learned clock save");
        }
        self.last_tick_at = now;
        let cpu_t = self.zones.cpu_temp();
        let gpu_t = self.zones.gpu_temp();
        let raw = cpu_t.max(gpu_t);
        let temp = if self.prev_raw_temp < 0 {
            raw
        } else {
            raw.min(self.prev_raw_temp)
        };
        self.prev_raw_temp = raw;

        let screen = sysfs::screen_interactive();
        let limit = cfg
            .get("temp_limit")
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(85)
            .clamp(60, 85);

        if (now.duration_since(self.slow_at) >= Duration::from_secs(10) && screen)
            || ovr.dirty_slow.swap(false, Ordering::Relaxed)
        {
            self.slow_at = now;
            self.self_app_uid = sysfs::pkg_uid("dev.thortuner.rs");
            self.cached_free_gb = sysfs::data_free_gb();
            self.cached_qdisc = read_qdisc();
            self.cached_io = read_io_sched();
            self.cached_legacy = sysfs::process_running("app_process / ThorGov");
            self.cached_boot_mode = sysfs::boot_mode();
            self.cur_hz = sysfs::read_hz();
            self.cached_dsp_on = crate::dsp::dsp_running();
            self.cached_dsp_preset = crate::dsp::get_preset();
            self.cached_theme = crate::themes::current_theme();
            self.cached_bri_top = sysfs::read_bri_top();
            // Batch all 5 settings reads into a single shell fork
            let s_blob = sysfs::sh(
                "echo \"$(settings get global wifi_on 2>/dev/null)|$(settings get global bluetooth_on 2>/dev/null)|$(settings get system is_charging_separation 2>/dev/null)|$(settings get system vibrate_on 2>/dev/null)|$(settings get system screen_focus_lock 2>/dev/null)\""
            );
            let mut sp = s_blob.trim().split('|');
            self.cached_wifi_on = sp.next().unwrap_or("") == "1";
            self.cached_bt_on = sp.next().unwrap_or("") == "1";
            self.cached_direct_pwr = sp.next().unwrap_or("") == "1";
            self.cached_vib_on = sp.next().unwrap_or("1") != "0";
            self.cached_focus_lock = sp.next().unwrap_or("0").parse::<i32>().unwrap_or(0).clamp(0, 2);
            let hints_locked = sysfs::mono_ms() < ovr.hint_lock_until_ms.load(Ordering::Relaxed);
            if !hints_locked {
                ovr.bri_top_hint.store(-1, Ordering::Relaxed);
                ovr.hz_hint.store(-1, Ordering::Relaxed);
                ovr.wifi_hint.store(-1, Ordering::Relaxed);
                ovr.bt_hint.store(-1, Ordering::Relaxed);
                ovr.direct_pwr_hint.store(-1, Ordering::Relaxed);
                ovr.vib_hint.store(-1, Ordering::Relaxed);
                ovr.focus_lock_hint.store(-1, Ordering::Relaxed);
            }
            if let Ok(mut b) = ovr.boot_hint.lock() {
                b.clear();
            }
        }

        if exclusive && self.cached_legacy {
            self.cached_legacy = sysfs::process_running("app_process / ThorGov");
        }
        let own = exclusive && !self.cached_legacy;
        let bat = sysfs::read_battery();
        let mem = sysfs::read_mem();
        let util = self.cpu_util.sample();
        let dt_net = now.duration_since(self.prev_net_at).as_secs_f32();
        if dt_net >= 0.4 {
            let nb = read_wlan_bytes();
            let diff = nb.saturating_sub(self.prev_net_bytes);
            self.last_net_kbps = (diff as f32 / 1024.0) / dt_net;
            self.prev_net_bytes = nb;
            self.prev_net_at = now;
        }
        let cpu_util_pct = [
            (util[0] * 100.0).round() as i32,
            (util[1] * 100.0).round() as i32,
            (util[2] * 100.0).round() as i32,
        ];

        let gpu_hz = read_i64(&format!("{}devfreq/cur_freq", KGSL), 0);
        let gpu_mhz = if gpu_hz > 0 {
            (gpu_hz / 1_000_000) as i32
        } else {
            (read_i64(&format!("{}gpuclk", KGSL), 0) / 1_000_000) as i32
        };
        let gpu_max_mhz = (*self.gpu_table.first().unwrap_or(&680_000_000) / 1_000_000) as i32;
        let gpu_busy = read_i64(&format!("{}gpu_busy_percentage", KGSL), 0) as i32;
        let ddr_mhz = (read_i64(DDR_CUR, 0) / 1000) as i32;

        // Resume sleep-frozen game immediately on wake
        if screen {
            if let Some(fpkg) = self.sleep_frozen_pkg.take() {
                if game::is_droiddeck_pkg(&fpkg) {
                    let _ = sysfs::kill_matching(&[".exe", "wine", "gamescope"], "-CONT");
                } else {
                    let _ = sysfs::kill_matching(&[&fpkg], "-CONT");
                }
                logbuf::log(&format!("sleep_freeze: resumed {}", fpkg));
            }
        }

        // Active game detection (every 1.2s while screen is on)
        if screen && now.duration_since(self.game_scan_at) >= Duration::from_millis(1200) {
            self.game_scan_at = now;
            let known_keys: BTreeSet<String> = learned
                .lock()
                .map(|m| m.values().map(|e| e.key.clone()).collect())
                .unwrap_or_default();
            let detected = game::detect_active_game(|| self.fps_tracker.list_layers(), &known_keys);
            if detected != self.active_game {
                self.on_game_change(detected, cfg, own, screen, &bat, &mem, learned, ovr);
            }
        } else if !screen && self.active_game.is_some() {
            if own && cfg.get("sleep_freeze").map(|v| v == "1").unwrap_or(false) {
                if let Some(g) = &self.active_game {
                    if game::is_droiddeck_pkg(&g.pkg) {
                        let _ = sysfs::kill_matching(&[".exe", "wine", "gamescope"], "-STOP");
                    } else {
                        let _ = sysfs::kill_matching(&[&g.pkg], "-STOP");
                    }
                    logbuf::log(&format!("sleep_freeze: paused {}", g.pkg));
                    self.sleep_frozen_pkg = Some(g.pkg.clone());
                }
            }
            self.on_game_change(None, cfg, own, screen, &bat, &mem, learned, ovr);
        }

        // Auto heat dimming (bria): smoothly dim screens near temp_limit, restore when cool (ONLY while screen is on!)
        let bria = ovr.auto_heat_dim.load(Ordering::Relaxed);
        if own && screen && bria && temp >= limit - 4 {
            if !self.heat_dim_active {
                self.heat_dim_active = true;
                let bh = ovr.bri_top_hint.load(Ordering::Relaxed);
                self.saved_bri_top = if bh >= 0 { bh } else { self.cached_bri_top };
                self.saved_bri_bot = sysfs::read_bri_bot();
                let dt = (self.saved_bri_top * 70 / 100).max(15);
                let db = (self.saved_bri_bot * 70 / 100).max(0);
                sysfs::set_bri_top(dt);
                if self.saved_bri_bot > 0 { sysfs::set_bri_bot(db); }
                ovr.bri_top_hint.store(dt, Ordering::Relaxed);
                logbuf::log(&format!("heat-dim: {}C -> dimmed screens to 70%", temp));
            }
        } else if self.heat_dim_active && screen && (temp <= limit - 7 || !bria || !own) {
            self.heat_dim_active = false;
            if self.saved_bri_top >= 0 {
                sysfs::set_bri_top(self.saved_bri_top);
                ovr.bri_top_hint.store(self.saved_bri_top, Ordering::Relaxed);
            }
            if self.saved_bri_bot >= 0 {
                sysfs::set_bri_bot(self.saved_bri_bot);
            }
            logbuf::log(&format!("heat-dim: {}C -> restored brightness", temp));
        }

        // Top-screen pill warnings (every 5 s check, 90 s cooldown on RAM & heat to avoid spawning am repeatedly)
        if own && screen && now.duration_since(self.warn_at) >= Duration::from_secs(5) {
            self.warn_at = now;
            if bat.discharging {
                let lvl = if bat.pct <= 5 { 5 } else if bat.pct <= 10 { 10 } else if bat.pct <= 15 { 15 } else { 100 };
                if lvl < self.warn_batt_lvl {
                    self.warn_batt_lvl = lvl;
                    send_banner(&self.token, &format!("Battery {}%", bat.pct), true);
                }
            } else {
                self.warn_batt_lvl = 100;
            }
            if mem.avail_mb > 0 && mem.avail_mb < 500 && self.active_game.is_some()
                && now.duration_since(self.warn_ram_at) >= Duration::from_secs(90)
            {
                self.warn_ram_at = now;
                send_banner(&self.token, &format!("Low RAM ({} MB free)", mem.avail_mb), true);
            }
            if temp >= limit - 1 && now.duration_since(self.warn_heat_at) >= Duration::from_secs(90) {
                self.warn_heat_at = now;
                send_banner(&self.token, &format!("Heat guard: {}°C", temp), true);
            }
        }

        // Bottom screen auto-blank in single-screen games after bottom_delay seconds
        let want_blank = own && screen && cfg.get("bottom_blank").map(|v| v == "1").unwrap_or(false);
        if want_blank {
            if let Some(g) = &self.active_game {
                let keep = crate::lists::get_set("bottom_keep");
                if !self.auto_blanked_bot && !is_dual_screen_game(&g.pkg) && !keep.contains(&g.pkg) {
                    let delay = cfg
                        .get("bottom_delay")
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(2)
                        .clamp(1, 30);
                    if now.duration_since(self.game_started_at) >= Duration::from_secs(delay) {
                        self.auto_blanked_bot = true;
                        send_blank_bot(&self.token, "on");
                        logbuf::log(&format!("bottom_blank: blanked Display 4 for {}", g.name));
                    }
                }
            } else if self.auto_blanked_bot {
                self.auto_blanked_bot = false;
                send_blank_bot(&self.token, "off");
            }
        } else if self.auto_blanked_bot {
            self.auto_blanked_bot = false;
            send_blank_bot(&self.token, "off");
        }

        // Keep Thor Tuner RS app + :overlay + :keys unkillable by LMKD/OOM (every 5s to save /proc scans)
        if now.duration_since(self.self_shield_at) >= Duration::from_secs(5) {
            self.self_shield_at = now;
            if let Some(uid) = self.self_app_uid {
                let _ = sysfs::protect_uid_oom(uid, -900);
            }
        }

        // Pad layout auto-switching (respects manual Thor Manager override)
        let pad_on = cfg.get("pad_layout").map(|v| v == "1").unwrap_or(true);
        let pad_ovr = ovr.pad_override.load(Ordering::Relaxed);
        if own && pad_ovr < 0 {
            self.pad.update(self.active_game.as_ref(), pad_on && screen);
        }

        // Fan control (manual override OR Rust PWM curve OR native AYN Stock fan_mode)
        let gov_fan = cfg.get("gov_fan").map(|v| v == "1").unwrap_or(true);
        let fan_man = ovr.fan_manual.load(Ordering::Relaxed);
        if own && fan_man >= 0 {
            self.ayn_fan_applied = None;
            self.tick_fan_manual(now, temp, screen, limit, fan_man);
        } else if own && gov_fan {
            self.ayn_fan_applied = None;
            self.tick_fan(now, temp, screen, limit, cfg);
        } else if own && !gov_fan {
            if self.fan_owned {
                self.release_fan();
            }
            let prof = cfg.get("fan_profile").map(|s| s.as_str()).unwrap_or("balanced");
            if prof == "max" {
                if self.ayn_fan_applied.as_deref() != Some("max") {
                    put_setting("system", "fan_mode", "6");
                    put_setting("system", "fan_speed", "50000");
                    put_setting("system", "fan_speed_percent", "100");
                    write_raw(&format!("{}state", FAN_DIR), "1");
                    write_raw(&format!("{}duty", FAN_DIR), "50000");
                    self.ayn_fan_applied = Some("max".to_string());
                    logbuf::log("fan: AYN Stock max (fan_mode=6, duty=50000)");
                }
            } else {
                let ayn_code = match prof {
                    "off" => "0",
                    "quiet" => "1",
                    "balanced" => "4",
                    _ => "5", // "cool" (Sport / Turbo cooling) -> AYN Sport (5)
                };
                if self.ayn_fan_applied.as_deref() != Some(ayn_code) {
                    put_setting("system", "fan_mode", ayn_code);
                    self.ayn_fan_applied = Some(ayn_code.to_string());
                    logbuf::log(&format!("fan: AYN Stock {} (fan_mode={})", prof, ayn_code));
                }
            }
        }

        // Sleep clocks (drop CPU/GPU ceilings to minimum while screen is off)
        let gov_sleep = cfg.get("gov_sleep").map(|v| v == "1").unwrap_or(true);
        if own && !screen && gov_sleep {
            if !self.sleep_clamped {
                self.sleep_clamped = true;
                self.apply_sleep_clocks();
                logbuf::log("sleep: clocks dropped to minimum");
            }
        } else if self.sleep_clamped {
            self.sleep_clamped = false;
            self.apply_caps();
            logbuf::log("wake: clocks restored");
        }

        // Thermal clamp guard + Thor Tuner & AYN Stock perf/CPU/GPU modes
        let hands_off = self
            .active_game
            .as_ref()
            .map(|g| crate::lists::get_set("gov_handsoff").contains(&g.pkg))
            .unwrap_or(false);
        let gov_on = cfg.get("gov").map(|v| v == "1").unwrap_or(true) && !hands_off;
        let perf_mode = ovr
            .perf_mode
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "auto".into());
        let cpu_mode = ovr
            .cpu_mode
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "auto".into());
        let gpu_mode = ovr
            .gpu_mode
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "auto".into());
        let ayn_perf = matches!(perf_mode.as_str(), "standard" | "performance" | "high");
        let want_floor = cfg.get("gov_floor").map(|v| v == "1").unwrap_or(false) && self.active_game.is_some();
        let floor_changed = want_floor != self.floor_active;
        self.floor_active = want_floor;
        if own && self.prev_gov_on && !gov_on {
            // Release all kernel CPU/GPU caps & core parking when switching to AYN mode or disabling gov
            self.reset_autopilot_hw(true);
        }
        self.prev_gov_on = gov_on;
        let mut thermal_clamped = false;
        if own && gov_on && screen {
            thermal_clamped = self.tick_thermal(now, temp, limit);
            let mut need_apply = floor_changed;
            if ayn_perf {
                if !self.prev_ayn_perf {
                    for i in 0..3 {
                        self.ap_cpu[i] = self.cpu_tables[i].len().saturating_sub(1);
                    }
                    self.ap_gpu = 0;
                    need_apply = true;
                }
            } else {
                if cpu_mode == "cool" {
                    for i in 0..3 {
                        self.ap_cpu[i] = ((self.cpu_tables[i].len().saturating_sub(1)) * 65 / 100).max(1);
                    }
                    need_apply = true;
                } else if cpu_mode == "max" || cpu_mode == "ayn"
                    || (cpu_mode == "auto" && self.prev_cpu_mode != "auto" && self.active_game.is_none())
                {
                    for i in 0..3 {
                        self.ap_cpu[i] = self.cpu_tables[i].len().saturating_sub(1);
                    }
                    need_apply = true;
                }
                if gpu_mode == "cool" {
                    self.ap_gpu = (self.gpu_table.len() * 35 / 100).min(self.gpu_table.len().saturating_sub(1));
                    need_apply = true;
                } else if gpu_mode == "max" || gpu_mode == "ayn"
                    || (gpu_mode == "auto" && self.prev_gpu_mode != "auto" && self.active_game.is_none())
                {
                    self.ap_gpu = 0;
                    need_apply = true;
                }
            }
            self.prev_ayn_perf = ayn_perf;
            self.prev_cpu_mode = cpu_mode.clone();
            self.prev_gpu_mode = gpu_mode.clone();
            if need_apply {
                self.apply_caps();
            }

            // Optional battery Power Limit ceiling (3-15 W)
            let plim = ovr.power_limit_w.load(Ordering::Relaxed);
            if plim >= 3 && bat.discharging {
                if bat.watts > plim as f32 + 0.4 {
                    if gpu_busy >= 60 && self.ap_gpu + 1 < self.gpu_table.len() {
                        self.ap_gpu += 1;
                    } else if self.ap_cpu[2] > 1 {
                        self.ap_cpu[2] -= 1;
                    } else if self.ap_cpu[1] > 1 {
                        self.ap_cpu[1] -= 1;
                    }
                    self.apply_caps();
                } else if bat.watts < plim as f32 - 0.8 && perf_mode == "auto" {
                    if self.ap_gpu > 0 {
                        self.ap_gpu -= 1;
                    }
                    if self.ap_cpu[2] + 1 < self.cpu_tables[2].len() {
                        self.ap_cpu[2] += 1;
                    }
                    self.apply_caps();
                }
            }
        }

        // Per-game OOM/LMKD shield, FPS sampling, history recording, Autopilot, core_ctl, DDR floor, RAM boost
        if let Some(game) = self.active_game.clone() {
            if own && now.duration_since(self.oom_shield_at) >= Duration::from_secs(2) {
                self.oom_shield_at = now;
                let n = sysfs::protect_pkg_oom(&game.pkg);
                if n > 0 {
                    logbuf::log(&format!("oom-shield: protected {} procs of {}", n, game.pkg));
                }
            }
            let sample = self.fps_tracker.sample(&game);
            if !sample.stale && sample.fps > 0.5 {
                self.fps_stale_ticks = 0;
                self.last_fps = sample.fps;
                self.last_ft_avg = 1000.0 / sample.fps;
                if sample.worst_ms > 0.0 {
                    self.last_ft_worst = sample.worst_ms;
                }
            } else if sample.stale {
                self.fps_stale_ticks = self.fps_stale_ticks.saturating_add(1);
                if self.fps_stale_ticks >= 3 {
                    self.last_fps = 0.0;
                    self.last_ft_avg = 0.0;
                    self.last_ft_worst = 0.0;
                }
            }

            let max_cpu_u = util[0].max(util[1]).max(util[2]);
            if gpu_busy >= 88 && max_cpu_u >= 0.85 {
                self.bound = "Both".to_string();
            } else if gpu_busy >= 88 {
                self.bound = "GPU".to_string();
            } else if max_cpu_u >= 0.85 {
                self.bound = "CPU".to_string();
            }

            if let Some(sess) = self.session.as_mut() {
                sess.record_tick(
                    self.last_fps,
                    &sample.frame_times_ms,
                    temp,
                    bat.watts,
                    bat.charging,
                    &self.bound,
                );
            }

            if own && gov_on && !ayn_perf && (cpu_mode == "auto" || gpu_mode == "auto") {
                self.tick_autopilot(
                    now,
                    &game,
                    &sample,
                    util,
                    gpu_busy,
                    &mem,
                    thermal_clamped,
                    cfg,
                    learned,
                );
            }
        } else {
            self.last_fps = 0.0;
            self.last_ft_avg = 0.0;
            self.last_ft_worst = 0.0;
            self.bound.clear();
            ovr.game_paused.store(false, Ordering::Relaxed);
        }

        // Read live CPU frequencies (capped by Qualcomm LMh dcvsh_freq_limit so throttling isn't hidden!)
        let mut cpu_mhz = [0i32; 3];
        let mut cpu_max_mhz = [0i32; 3];
        let mut cpu_cap_mhz = [0i32; 3];
        for (i, pol) in CPU_POLICIES.iter().enumerate() {
            let cur_khz = read_i64(&format!("/sys/devices/system/cpu/cpufreq/policy{}/scaling_cur_freq", pol), 0);
            let dcvsh_khz = read_i64(&format!("/sys/devices/system/cpu/cpu{}/dcvsh_freq_limit", pol), 0);
            let eff_khz = if dcvsh_khz > 0 && dcvsh_khz < cur_khz { dcvsh_khz } else { cur_khz };
            cpu_mhz[i] = (eff_khz / 1000) as i32;
            cpu_cap_mhz[i] =
                (read_i64(&format!("/sys/devices/system/cpu/cpufreq/policy{}/scaling_max_freq", pol), 0)
                    / 1000) as i32;
            cpu_max_mhz[i] = (*self.cpu_tables[i].last().unwrap_or(&0) / 1000) as i32;
        }

        let cur_duty = if self.fan_owned && self.fan_duty >= 0.0 {
            self.fan_duty.round() as i32
        } else {
            read_i64(&format!("{}duty", FAN_DIR), 0) as i32
        };
        let fan_pct = duty_to_pct(cur_duty);
        let fan_rpm = duty_to_rpm(cur_duty);

        let (pkg, game_name) = match &self.active_game {
            Some(g) => (g.pkg.clone(), g.name.clone()),
            None => (String::new(), String::new()),
        };
        crate::replay_ring::on_game_state(cfg, !pkg.is_empty());

        Telemetry {
            cpu_temp: cpu_t,
            gpu_temp: gpu_t,
            board_temp: self.zones.skin_temp(),
            max_temp: temp,
            cpu_mhz,
            cpu_max_mhz,
            cpu_cap_mhz,
            cpu_util: cpu_util_pct,
            gpu_mhz,
            gpu_max_mhz,
            gpu_busy,
            ddr_mhz,
            fan_pct,
            fan_rpm,
            bat_pct: bat.pct,
            bat_temp: bat.temp_c,
            bat_watts: bat.watts,
            bat_charging: bat.charging,
            bat_discharging: bat.discharging,
            ram_used_mb: mem.used_mb,
            ram_avail_mb: mem.avail_mb,
            ram_total_mb: mem.total_mb,
            swap_used_mb: mem.swap_used_mb,
            psi: mem.psi_some_avg10,
            screen_on: screen,
            led_shown: led_shown.to_string(),
            data_free_gb: self.cached_free_gb,
            qdisc: self.cached_qdisc.clone(),
            io_sched: self.cached_io.clone(),
            legacy_thorgov: self.cached_legacy,
            exclusive: own,
            thermal_clamped,
            boot_ms: self.boot_ms,
            pkg,
            game_name,
            fps: self.last_fps,
            target_fps: if self.active_game.is_some() { self.target_fps } else { 0 },
            hz: {
                let h = ovr.hz_hint.load(Ordering::Relaxed);
                if h > 0 { h } else { self.cur_hz }
            },
            bound: self.bound.clone(),
            boot_mode: {
                let bh = ovr.boot_hint.lock().map(|s| s.clone()).unwrap_or_default();
                if !bh.is_empty() { bh } else { self.cached_boot_mode.clone() }
            },
            dsp_running: self.cached_dsp_on,
            dsp_preset: crate::dsp::get_preset(),
            theme: crate::themes::current_theme(),
            bri_top: {
                let bh = ovr.bri_top_hint.load(Ordering::Relaxed);
                if bh >= 0 { bh } else { self.cached_bri_top }
            },
            bri_bot: sysfs::read_bri_bot(),
            fan_manual: fan_man,
            pad_mode: if pad_ovr >= 0 { pad_ovr } else { game::pad_mode() },
            pad_ovr,
            perf_mode,
            cpu_mode,
            gpu_mode,
            game_paused: ovr.game_paused.load(Ordering::Relaxed),
            wifi_on: {
                let wh = ovr.wifi_hint.load(Ordering::Relaxed);
                if wh >= 0 { wh == 1 } else { self.cached_wifi_on }
            },
            bt_on: {
                let bh = ovr.bt_hint.load(Ordering::Relaxed);
                if bh >= 0 { bh == 1 } else { self.cached_bt_on }
            },
            ft_avg: self.last_ft_avg,
            ft_worst: self.last_ft_worst,
            power_limit_w: ovr.power_limit_w.load(Ordering::Relaxed),
            fps_cap: ovr.fps_cap.load(Ordering::Relaxed),
            filter: crate::filters::current_filter(),
            sat: crate::filters::current_sat(),
            crosshair: crate::filters::current_crosshair(),
            recording: crate::gallery::is_recording(),
            direct_power: {
                let dh = ovr.direct_pwr_hint.load(Ordering::Relaxed);
                if dh >= 0 { dh == 1 } else { self.cached_direct_pwr }
            },
            vib_on: {
                let vh = ovr.vib_hint.load(Ordering::Relaxed);
                if vh >= 0 { vh == 1 } else { self.cached_vib_on }
            },
            focus_lock: {
                let fh = ovr.focus_lock_hint.load(Ordering::Relaxed);
                let fm = if fh >= 0 { fh } else { self.cached_focus_lock };
                fm != 0
            },
            focus_lock_mode: {
                let fh = ovr.focus_lock_hint.load(Ordering::Relaxed);
                if fh >= 0 { fh } else { self.cached_focus_lock }
            },
            net_kbps: self.last_net_kbps,
            cpu_cap_err: self.cpu_cap_err,
            gpu_cap_err: self.gpu_cap_err,
            loading: self.boost_until.is_some(),
            loading_why: self.boost_why.clone(),
            stalled: self.stalled,
            auto_heat_dim: ovr.auto_heat_dim.load(Ordering::Relaxed),
            render_res: ovr.render_res.lock().map(|s| s.clone()).unwrap_or_else(|_| "1.0".into()),
            has_game_profile: self.has_game_profile,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_game_change(
        &mut self,
        next: Option<ActiveGame>,
        cfg: &BTreeMap<String, String>,
        own: bool,
        screen: bool,
        bat: &sysfs::BatteryStats,
        mem: &sysfs::MemStats,
        learned: &Arc<Mutex<BTreeMap<String, LearnedEntry>>>,
        ovr: &Overrides,
    ) {
        let now = Instant::now();
        let was_none = self.active_game.is_none();
        // Finish previous game session & save learned clocks
        if let Some(prev) = self.active_game.take() {
            let ran_s = now.duration_since(self.game_started_at).as_secs();
            if let Some(sess) = self.session.take() {
                let _ = sess.finish(bat.pct);
            }
            if own && ran_s >= 20 && !self.is_thermal_clamped() && !self.stalled {
                self.save_current_learned(&prev.key, learned);
            }
            self.boost_end(now, "left");
            self.stalled = false;
            self.cap60_probed = false;
            self.top_changed_at = now;
            if self.wifi_ll_active {
                self.wifi_ll_active = false;
                std::thread::spawn(|| sysfs::set_wifi_game_ll(false));
            }
            if self.auto_blanked_bot {
                self.auto_blanked_bot = false;
                send_blank_bot(&self.token, "off");
            }
            if own && screen && next.is_none() && cfg.get("home_kill").map(|v| v == "1").unwrap_or(false) {
                let kill_pkg = prev.pkg.clone();
                std::thread::spawn(move || {
                    let _ = sysfs::sh(&format!("am force-stop '{}' >/dev/null 2>&1", kill_pkg));
                    logbuf::log(&format!("home_kill: closed {}", kill_pkg));
                });
            }
            if self.has_game_profile && next.is_none() {
                if crate::game_prefs::get(&prev.key, &prev.pkg, "hdr").is_some() {
                    let _ = crate::filters::set_hdr("off");
                }
                if crate::game_prefs::get(&prev.key, &prev.pkg, "turbo").is_some() {
                    let _ = crate::controls::set_turbo("off");
                }
                if crate::game_prefs::get(&prev.key, &prev.pkg, "gyro").is_some() {
                    let _ = crate::controls::set_gyro("off");
                }
            }
            self.has_game_profile = false;
            self.reset_autopilot_hw(own);
            logbuf::log(&format!("game end: {} ({}s)", prev.name, ran_s));
        }

        self.fps_tracker.reset();
        self.fps_stale_ticks = 0;
        self.last_fps = 0.0;
        self.bound.clear();
        self.steady60_ticks = 0;
        self.low_fps_ticks = 0;
        self.headroom_ticks = 0;

        if let Some(g) = next {
            self.cur_hz = sysfs::read_hz();
            if was_none {
                self.base_hz = self.cur_hz;
                self.hz_changed_in_game = false;
            }
            self.target_fps = self.cur_hz;
            self.game_started_at = now;
            self.top_changed_at = now;
            self.stalled = false;
            self.cap60_probed = false;
            self.autopilot_at = now;
            self.save_at = now;
            self.session = Some(SessionBuilder::new(&g.pkg, &g.key, &g.name, bat.pct, self.cur_hz));

            // Apply learned starting caps if present, else max clocks
            self.ap_cpu = [
                self.cpu_tables[0].len().saturating_sub(1),
                self.cpu_tables[1].len().saturating_sub(1),
                self.cpu_tables[2].len().saturating_sub(1),
            ];
            self.ap_gpu = 0;
            let lk = format!("{}@{}", g.key, self.cur_hz);
            let mut learned_cap60 = false;
            if let Ok(map) = learned.lock() {
                if let Some(e) = map.get(&lk) {
                    learned_cap60 = e.cap60;
                    for i in 0..3 {
                        if e.cpu_khz[i] > 0 {
                            self.ap_cpu[i] = nearest_cpu_idx(&self.cpu_tables[i], e.cpu_khz[i]);
                        }
                    }
                    if e.gpu_hz > 0 {
                        let want_hz = if e.gpu_hz > 1_000_000 {
                            e.gpu_hz
                        } else {
                            e.gpu_hz * 1000
                        };
                        self.ap_gpu = nearest_gpu_idx(&self.gpu_table, want_hz);
                    }
                }
            }

            if own {
                // Honor user-editable gov_hz list override (pkg=60 or pkg=120)
                if let Some(ohz) = crate::lists::get_hz_override(&g.pkg) {
                    sysfs::set_hz(ohz);
                    self.cur_hz = ohz;
                    self.target_fps = ohz;
                    self.hz_changed_in_game = true;
                }
                // Apply saved per-game profile settings & summary banner
                if let Some(hdr) = crate::game_prefs::get(&g.key, &g.pkg, "hdr") {
                    let _ = crate::filters::set_hdr(&hdr);
                }
                if let Some(tb) = crate::game_prefs::get(&g.key, &g.pkg, "turbo") {
                    let _ = crate::controls::set_turbo(&tb);
                }
                if let Some(gy) = crate::game_prefs::get(&g.key, &g.pkg, "gyro") {
                    let _ = crate::controls::set_gyro(&gy);
                }
                if let Some(gl2) = crate::game_prefs::get(&g.key, &g.pkg, "gyrol2") {
                    crate::controls::set_gyro_l2(gl2 == "1");
                }
                if let Some(bria) = crate::game_prefs::get(&g.key, &g.pkg, "bria") {
                    ovr.auto_heat_dim.store(bria != "0", Ordering::Relaxed);
                }
                let summary = crate::game_prefs::profile_summary(&g.key, &g.pkg);
                self.has_game_profile = !summary.is_empty();
                if self.has_game_profile {
                    send_banner(&self.token, &format!("{}: {}", g.name, summary), false);
                }
                let launch_on = cfg.get("launch_boost").map(|v| v == "1").unwrap_or(true);
                if launch_on {
                    let is_launcher = g.is_droiddeck || g.pkg.contains("gamehub") || g.pkg.contains("gamenative");
                    let age_ms = sysfs::proc_age_ms(&g.pkg);
                    if is_launcher || age_ms < 15_000 {
                        let dur_s = if is_launcher { 45 } else { 90 };
                        self.boost_start(now, &g.key, false, dur_s, bat, "launch");
                    }
                }
                let pkg_for_shield = g.pkg.clone();
                let do_ram = cfg.get("ram_boost").map(|v| v == "1").unwrap_or(true);
                let avail_mb = mem.avail_mb;
                let wifi_ll = cfg.get("wifi_lowlatency").map(|v| v == "1").unwrap_or(true);
                if wifi_ll {
                    self.wifi_ll_active = true;
                }
                if do_ram && avail_mb < 1600 {
                    self.ram_flush_at = now;
                }
                self.oom_shield_at = now;
                std::thread::spawn(move || {
                    sysfs::disable_phantom_killer();
                    let n = sysfs::protect_pkg_oom(&pkg_for_shield);
                    if wifi_ll {
                        sysfs::set_wifi_game_ll(true);
                    }
                    if do_ram {
                        sysfs::proactive_ram_room(avail_mb);
                    }
                    logbuf::log(&format!(
                        "game-shield: protected {} procs of {} (phantom-killer off, wifi_ll={}, ram_prep={})",
                        n, pkg_for_shield, wifi_ll, do_ram
                    ));
                });
                if learned_cap60 && self.cur_hz >= 120 && cfg.get("gov_hz").map(|v| v == "1").unwrap_or(true) {
                    self.cap60_probed = true;
                    logbuf::log(&format!("hz: {} learned cap60, single 120Hz check this session", g.name));
                }
            }

            logbuf::log(&format!(
                "game start: {} ({}) hz={} no_park={}",
                g.name, g.key, self.cur_hz, g.no_park
            ));
            self.active_game = Some(g);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tick_autopilot(
        &mut self,
        now: Instant,
        game: &ActiveGame,
        fps: &crate::fps::FpsSample,
        util: [f32; 3],
        gpu_busy: i32,
        mem: &sysfs::MemStats,
        thermal_clamped: bool,
        cfg: &BTreeMap<String, String>,
        learned: &Arc<Mutex<BTreeMap<String, LearnedEntry>>>,
    ) {
        let launch_boost = cfg.get("launch_boost").map(|v| v == "1").unwrap_or(true);
        let limit = cfg
            .get("temp_limit")
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(85)
            .clamp(60, 85);
        let cur_temp = self.zones.cpu_temp().max(self.zones.gpu_temp());
        let dk_mbs = self.sample_disk_mbs(now);
        let max_cu = util[0].max(util[1]).max(util[2]);

        // Smart Loading budget refill (9 s/min) + in-game loading detector
        let dt_ld = now.duration_since(self.load_last_at).as_secs_f64().clamp(0.0, 5.0);
        self.load_last_at = now;
        self.load_budget_s = (self.load_budget_s + dt_ld * 0.15).min(90.0);

        if launch_boost && self.boost_until.is_none() && self.load_budget_s >= 5.0 {
            let cool_ok = self.load_end_at.map(|t| now.duration_since(t) >= Duration::from_secs(5)).unwrap_or(true);
            let tgt_f = self.target_fps.max(30) as f32;
            let low_disk = dk_mbs >= 20.0 && (fps.stale || fps.fps < tgt_f * 0.6);
            let cpu_blocked = self.load_cpu_block_until.map(|t| now < t).unwrap_or(false);
            let low_cpu = !cpu_blocked && max_cu >= 0.85 && (fps.stale || fps.fps < tgt_f * 0.5);
            self.load_cpu_streak = if low_cpu { self.load_cpu_streak + 1 } else { 0 };
            if cool_ok && (low_disk || self.load_cpu_streak >= 4) {
                if self.load_cpu_streak >= 4 {
                    if let Some(prev_end) = self.load_cpu_end_at {
                        if now.duration_since(prev_end) < Duration::from_secs(20) {
                            self.load_cpu_block_until = Some(now + Duration::from_secs(300));
                            self.load_cpu_streak = 0;
                        }
                    }
                }
                if self.load_cpu_block_until.map(|t| now >= t).unwrap_or(true) {
                    let bat = sysfs::read_battery();
                    let why = if low_disk { "disk-load" } else { "cpu-load" };
                    self.boost_start(now, &game.key, true, 30, &bat, why);
                    self.load_cpu_streak = 0;
                }
            }
        }

        // Game priority (every 4 s)
        let prio_on = cfg.get("game_prio").map(|v| v == "1").unwrap_or(true);
        if prio_on && now.duration_since(self.prio_at) >= Duration::from_secs(4) {
            self.prio_at = now;
            write_raw(CPUCTL_LAT, "1");
            write_raw(CPUCTL_BG_SHARES, "64");
            self.prio_applied = true;
        } else if !prio_on && self.prio_applied {
            write_raw(CPUCTL_LAT, "0");
            write_raw(CPUCTL_BG_SHARES, "1024");
            self.prio_applied = false;
        }

        // Mid-game RAM boost under pressure
        let ram_on = cfg.get("ram_boost").map(|v| v == "1").unwrap_or(true);
        if ram_on
            && (mem.psi_some_avg10 > 0.5 || mem.avail_mb < 900)
            && now.duration_since(self.ram_flush_at) >= Duration::from_secs(60)
        {
            self.ram_flush_at = now;
            let avail_now = mem.avail_mb;
            std::thread::spawn(move || {
                sysfs::proactive_ram_room(avail_now);
                logbuf::log(&format!("ram_boost: proactive room (avail={}MB)", avail_now));
            });
        }

        // Active Smart Loading phase: open caps, pin min only for first 2.5s (unless low battery), gradual thermal cut
        if let Some(until) = self.boost_until {
            let elapsed = now.duration_since(self.boost_at);
            if self.boost_hold_pin && elapsed >= Duration::from_millis(2500) {
                self.boost_hold_pin = false;
            }
            if cur_temp >= limit - 6 && now.duration_since(self.boost_cut_at) >= Duration::from_secs(1) && self.boost_cut < 5 {
                self.boost_cut += 1;
                self.boost_cut_at = now;
            } else if self.boost_cut > 0 && cur_temp < limit - 10 && now.duration_since(self.boost_cut_at) >= Duration::from_secs(3) {
                self.boost_cut -= 1;
                self.boost_cut_at = now;
            }
            let frames_ok = !fps.stale && fps.fps >= 20.0;
            let calm = max_cu < 0.40;
            let done_now = dk_mbs < 8.0 && (calm || frames_ok);
            if !done_now {
                self.boost_ok_at = None;
            } else if self.boost_ok_at.is_none() {
                self.boost_ok_at = Some(now);
            }
            let steady_req = if self.boost_in_game {
                Duration::from_millis(1500)
            } else if !fps.stale && fps.fps < (self.target_fps.max(30) as f32) * 0.6 {
                Duration::from_secs(8)
            } else {
                Duration::from_secs(3)
            };
            let min_dur = if self.boost_in_game { Duration::from_millis(1500) } else { Duration::from_secs(4) };
            let loaded = self.boost_ok_at.map(|t| now.duration_since(t) >= steady_req).unwrap_or(false) && elapsed >= min_dur;
            if now >= until || loaded || cur_temp >= limit - 1 {
                let why = if loaded { "loaded" } else if cur_temp >= limit - 1 { "heat" } else { "time" };
                self.boost_end(now, why);
            } else {
                for i in 0..3 {
                    let top = self.cpu_tables[i].len().saturating_sub(1);
                    let cut_steps = (top * self.boost_cut).div_ceil(10);
                    self.ap_cpu[i] = top.saturating_sub(cut_steps);
                }
                self.ap_gpu = (self.gpu_table.len().saturating_sub(1) * self.boost_cut / 10).min(self.gpu_table.len().saturating_sub(1));
                self.unpark_all();
                self.apply_caps();
                return;
            }
        }

        // Deadlock-safe Adaptive Hz: avoid writes within 3s of app change & verify panel rate first
        if !fps.stale && self.cur_hz >= 120 && now.duration_since(self.top_changed_at) >= Duration::from_secs(3) {
            if (55.0..=63.0).contains(&fps.fps) {
                self.steady60_ticks += 1;
                if self.steady60_ticks >= 12 && self.target_fps != 60 {
                    self.target_fps = 60;
                    if cfg.get("gov_hz").map(|v| v == "1").unwrap_or(true)
                        && now.duration_since(self.hz_set_at) >= Duration::from_secs(3)
                    {
                        let real = sysfs::panel_hz_now();
                        if real != 60 {
                            sysfs::set_hz(60);
                        }
                        self.cur_hz = 60;
                        self.hz_set_at = now;
                        self.cap60_probed = true;
                        self.hz_changed_in_game = true;
                        logbuf::log(&format!("hz: {} locked to 60Hz (cap60)", game.name));
                    }
                }
            } else if fps.fps > 66.0 {
                self.steady60_ticks = 0;
                self.target_fps = self.cur_hz;
            }
        }

        // Periodically retry unaccepted clock caps (verified read-back backoff)
        if (self.cpu_cap_err.iter().any(|&e| e) || self.gpu_cap_err) && now >= self.cap_retry_at {
            self.cap_retry_at = now + Duration::from_secs(3);
            self.apply_caps();
        }

        let mut changed = false;
        let tgt = self.target_fps.max(30) as f32;

        if !fps.stale && fps.fps > 10.0 && fps.fps < tgt * 0.92 {
            self.low_fps_ticks += 1;
            self.headroom_ticks = 0;
            if self.low_fps_ticks >= 2 && now.duration_since(self.autopilot_at) >= Duration::from_secs(1) {
                self.autopilot_at = now;
                let mut raised = false;
                if gpu_busy >= 75 && self.ap_gpu > 0 {
                    self.ap_gpu -= 1;
                    raised = true;
                }
                for i in 0..3 {
                    let top = self.cpu_tables[i].len().saturating_sub(1);
                    if util[i] >= 0.65 && self.ap_cpu[i] < top {
                        self.ap_cpu[i] += 1;
                        raised = true;
                    }
                }
                if !raised {
                    if self.ap_gpu > 0 {
                        self.ap_gpu -= 1;
                        raised = true;
                    }
                    for i in 0..3 {
                        let top = self.cpu_tables[i].len().saturating_sub(1);
                        if self.ap_cpu[i] < top {
                            self.ap_cpu[i] += 1;
                            raised = true;
                        }
                    }
                }
                if self.parked_mid > 0 || self.parked_big > 0 {
                    self.unpark_all();
                }
                if !raised && self.ddr_lvl + 1 < DDR_STEPS.len() {
                    self.ddr_lvl += 1;
                    write_raw(DDR_BW, &DDR_STEPS[self.ddr_lvl].to_string());
                    logbuf::log(&format!("ddr floor -> {} kHz", DDR_STEPS[self.ddr_lvl]));
                }
                changed = raised;
            }
        } else if !fps.stale && fps.fps >= tgt * 0.97 {
            self.low_fps_ticks = 0;
            self.headroom_ticks += 1;
            if self.headroom_ticks >= 6 && now.duration_since(self.autopilot_at) >= Duration::from_secs(3) {
                self.autopilot_at = now;
                self.headroom_ticks = 0;
                if gpu_busy < 70 && self.ap_gpu + 1 < self.gpu_table.len() {
                    self.ap_gpu += 1;
                    changed = true;
                }
                for i in 0..3 {
                    if util[i] < 0.65 && self.ap_cpu[i] > 1 {
                        self.ap_cpu[i] -= 1;
                        changed = true;
                    }
                }
                // Core parking (never for DroidDeck / Switch / PC translators)
                let park_on = cfg.get("core_park").map(|v| v == "1").unwrap_or(true) && !game.no_park;
                if park_on {
                    if util[1] < 0.35 && self.parked_mid < 2 {
                        self.parked_mid += 1;
                        let max_m = 4 - self.parked_mid as i64;
                        let min_m = self.orig_mid_min.min(max_m);
                        write_raw(&format!("{}max_cpus", CORE_CTL_MID), &max_m.to_string());
                        write_raw(&format!("{}min_cpus", CORE_CTL_MID), &min_m.to_string());
                    }
                    if util[2] < 0.25 && self.parked_big == 0 {
                        self.parked_big = 1;
                        write_raw(&format!("{}max_cpus", CORE_CTL_BIG), "0");
                        write_raw(&format!("{}min_cpus", CORE_CTL_BIG), "0");
                    }
                }
                if self.ddr_lvl > 0 && gpu_busy < 75 && util[0].max(util[1]).max(util[2]) < 0.75 {
                    self.ddr_lvl -= 1;
                    write_raw(DDR_BW, &DDR_STEPS[self.ddr_lvl].to_string());
                }
            }
        } else {
            self.low_fps_ticks = 0;
            self.headroom_ticks = 0;
        }

        if changed {
            self.apply_caps();
        }

        if !thermal_clamped && !self.stalled && now.duration_since(self.save_at) >= Duration::from_secs(30) {
            self.save_at = now;
            self.save_current_learned(&game.key, learned);
        }
    }

    fn sample_disk_mbs(&mut self, now: Instant) -> f64 {
        let dt = now.duration_since(self.dk_prev_at).as_secs_f64();
        if dt < 1.0 && self.dk_prev_kb >= 0 {
            return self.dk_mbs;
        }
        let kb = sysfs::read_pgpgin_kb();
        if kb >= 0 && self.dk_prev_kb >= 0 && dt > 0.0 {
            self.dk_mbs = ((kb - self.dk_prev_kb).max(0) as f64) / 1024.0 / dt;
        } else {
            self.dk_mbs = 0.0;
        }
        self.dk_prev_kb = kb;
        self.dk_prev_at = now;
        self.dk_mbs
    }

    fn boost_start(&mut self, now: Instant, key: &str, in_game: bool, dur_s: u64, bat: &sysfs::BatteryStats, why: &str) {
        self.boost_saved_cpu = Some(self.ap_cpu);
        self.boost_saved_gpu = Some(self.ap_gpu);
        self.boost_at = now;
        self.boost_until = Some(now + Duration::from_secs(dur_s));
        self.boost_ok_at = None;
        self.boost_for = key.to_string();
        self.boost_in_game = in_game;
        self.boost_cut = 0;
        self.boost_cut_at = now;
        self.boost_low_batt = bat.discharging && bat.pct <= 15;
        self.boost_hold_pin = !in_game && !self.boost_low_batt;
        self.boost_why = why.to_string();
        if self.boost_hold_pin {
            write_raw(DDR_BW, &DDR_STEPS[DDR_STEPS.len() - 1].to_string());
        }
        logbuf::log(&format!("smart-load: start {} ({}, max {}s, low_batt={})", key, why, dur_s, self.boost_low_batt));
    }

    fn boost_end(&mut self, now: Instant, why: &str) {
        let Some(_) = self.boost_until.take() else { return; };
        let dur_s = now.duration_since(self.boost_at).as_secs_f64();
        if let Some(c) = self.boost_saved_cpu.take() { self.ap_cpu = c; }
        if let Some(g) = self.boost_saved_gpu.take() { self.ap_gpu = g; }
        if self.boost_in_game {
            self.load_end_at = Some(now);
            if self.boost_why == "cpu-load" {
                self.load_cpu_end_at = Some(now);
            }
            self.load_budget_s = (self.load_budget_s - dur_s).max(0.0);
        }
        self.boost_hold_pin = false;
        self.boost_cut = 0;
        self.boost_why.clear();
        self.apply_caps();
        logbuf::log(&format!("smart-load: end {} ({:.1}s, budget={:.0}s)", why, dur_s, self.load_budget_s));
    }

    fn save_current_learned(
        &self,
        key: &str,
        learned: &Arc<Mutex<BTreeMap<String, LearnedEntry>>>,
    ) {
        if self.stalled {
            return;
        }
        let entry = LearnedEntry {
            key: key.to_string(),
            hz: self.cur_hz,
            cpu_khz: [
                *self.cpu_tables[0].get(self.ap_cpu[0]).unwrap_or(&0),
                *self.cpu_tables[1].get(self.ap_cpu[1]).unwrap_or(&0),
                *self.cpu_tables[2].get(self.ap_cpu[2]).unwrap_or(&0),
            ],
            gpu_hz: *self.gpu_table.get(self.ap_gpu).unwrap_or(&0),
            park: [0, self.parked_mid, self.parked_big],
            bound: self.bound.clone(),
            searching: false,
            cap60: self.cap60_probed || self.cur_hz == 60,
        };
        if let Ok(mut map) = learned.lock() {
            map.insert(format!("{}@{}", key, self.cur_hz), entry);
            history::save_learned(&map);
        }
    }

    fn unpark_all(&mut self) {
        if self.parked_mid > 0 {
            write_raw(&format!("{}max_cpus", CORE_CTL_MID), "4");
            write_raw(&format!("{}min_cpus", CORE_CTL_MID), &self.orig_mid_min.to_string());
            self.parked_mid = 0;
        }
        if self.parked_big > 0 {
            write_raw(&format!("{}max_cpus", CORE_CTL_BIG), "1");
            write_raw(&format!("{}min_cpus", CORE_CTL_BIG), &self.orig_big_min.to_string());
            self.parked_big = 0;
        }
    }

    fn reset_autopilot_hw(&mut self, own: bool) {
        self.ap_cpu = [
            self.cpu_tables[0].len().saturating_sub(1),
            self.cpu_tables[1].len().saturating_sub(1),
            self.cpu_tables[2].len().saturating_sub(1),
        ];
        self.ap_gpu = 0;
        if own {
            self.unpark_all();
            if self.ddr_lvl > 0 {
                self.ddr_lvl = 0;
                write_raw(DDR_BW, &DDR_STEPS[0].to_string());
            }
            if self.prio_applied {
                write_raw(CPUCTL_LAT, "0");
                write_raw(CPUCTL_BG_SHARES, "1024");
                self.prio_applied = false;
            }
            if self.hz_changed_in_game && self.cur_hz != self.base_hz {
                sysfs::set_hz(self.base_hz);
                self.cur_hz = self.base_hz;
                self.hz_changed_in_game = false;
            }
            self.apply_caps();
        }
    }

    fn is_thermal_clamped(&self) -> bool {
        self.tceil_gpu > 0
            || (0..3).any(|i| self.tceil_cpu[i] < self.cpu_tables[i].len().saturating_sub(1))
    }

    fn tick_fan_manual(&mut self, now: Instant, temp: i32, screen: bool, limit: i32, pct: i32) {
        if !self.fan_owned {
            put_setting("system", "fan_mode", "6");
            self.fan_owned = true;
        }
        // Safety override: if approaching thermal limit, ramp to 100%
        let eff_pct = if !screen && temp < limit - 10 {
            0
        } else if temp >= limit - 2 {
            100
        } else {
            pct.clamp(0, 100)
        };
        let target: i64 = if eff_pct <= 0 {
            0
        } else {
            (FAN_MIN + (eff_pct as f64 / 100.0) * (FAN_MAX - FAN_MIN)).round() as i64
        };
        self.fan_duty = target as f64;
        let rb = read_i64(&format!("{}duty", FAN_DIR), -1);
        if self.fan_written != target || (rb - target).abs() > 600 {
            if (rb - target).abs() > 600 && now.duration_since(self.fan_fix_at) > Duration::from_secs(10) {
                put_setting("system", "fan_mode", "6");
                self.fan_fix_at = now;
            }
            write_raw(&format!("{}state", FAN_DIR), if target > 0 { "1" } else { "0" });
            write_raw(&format!("{}duty", FAN_DIR), &target.to_string());
            self.fan_written = target;
        }
    }

    fn tick_fan(
        &mut self,
        now: Instant,
        temp: i32,
        screen: bool,
        limit: i32,
        cfg: &BTreeMap<String, String>,
    ) {
        if !self.fan_owned {
            put_setting("system", "fan_mode", "6");
            self.fan_owned = true;
            self.fan_duty = -1.0;
            self.fan_written = -1;
            logbuf::log("fan: Rust PWM control active (fan_mode=6)");
        }
        let dt = now.duration_since(self.fan_last_at).as_secs_f64().clamp(0.05, 5.0);
        self.fan_last_at = now;
        self.t_smooth = if self.t_smooth < 0.0 {
            temp as f64
        } else {
            self.t_smooth + 0.35 * (temp as f64 - self.t_smooth)
        };
        let prof = cfg.get("fan_profile").map(|s| s.as_str()).unwrap_or("cool");
        let mut want = match prof {
            "off" => {
                if temp >= limit - 2 {
                    FAN_MAX
                } else {
                    0.0
                }
            }
            "max" => {
                if !screen && temp < limit - 10 {
                    0.0
                } else {
                    FAN_MAX
                }
            }
            _ => {
                let (lo, mut hi): (f64, f64) = match prof {
                    "cool" => (45.0, 72.0),
                    "balanced" => (50.0, 78.0),
                    _ => (55.0, 82.0),
                };
                hi = hi.min((limit - 3) as f64);
                if self.t_smooth >= hi {
                    FAN_MAX
                } else if self.t_smooth < lo {
                    if !screen && self.t_smooth < 45.0 {
                        0.0
                    } else {
                        FAN_MIN
                    }
                } else {
                    FAN_MIN + (self.t_smooth - lo) / (hi - lo) * (FAN_MAX - FAN_MIN)
                }
            }
        };
        // Board (xo-therm) & Li-Po battery safety guards (Voimathor-calibrated: active in EVERY mode incl. Off & lid-closed)
        let board_c = self.zones.skin_temp();
        let bat_c = self.zones.bat_temp();
        let guard_pct = guard_fan_pct(board_c, bat_c);
        if guard_pct > 0 {
            want = want.max((guard_pct as f64 / 100.0) * FAN_MAX);
        }
        if temp >= limit - 2 {
            want = FAN_MAX;
        }
        let d = if !screen && temp < limit - 10 && guard_pct == 0 {
            self.up_temp = self.t_smooth;
            0.0
        } else {
            let next = ramp_fan_duty(self.fan_duty, want, dt);
            if want >= self.fan_duty || self.fan_duty < 0.0 {
                self.up_temp = self.t_smooth;
            }
            next
        };

        let rb = read_i64(&format!("{}duty", FAN_DIR), -1);
        let rb_state = read_i64(&format!("{}state", FAN_DIR), 1);
        let want_state = if d.round() as i64 > 0 { 1 } else { 0 };
        let other = (self.fan_written >= 0 && (rb - self.fan_written).abs() > 600)
            || (self.fan_written >= 0 && rb_state != want_state);
        self.fan_duty = d;
        let target = d.round() as i64;
        if self.fan_written < 0
            || (target - self.fan_written).abs() >= 500
            || other
            || (target == 0) != (self.fan_written == 0)
        {
            if other && now.duration_since(self.fan_fix_at) > Duration::from_secs(10) {
                put_setting("system", "fan_mode", "6");
                self.fan_fix_at = now;
            }
            write_raw(&format!("{}state", FAN_DIR), if target > 0 { "1" } else { "0" });
            write_raw(&format!("{}duty", FAN_DIR), &target.to_string());
            self.fan_written = target;
        }
    }

    fn release_fan(&mut self) {
        put_setting("system", "fan_mode", "4");
        self.fan_owned = false;
        self.fan_duty = -1.0;
        self.fan_written = -1;
        logbuf::log("fan: handed back to Odin Smart (fan_mode=4)");
    }

    fn tick_thermal(&mut self, now: Instant, temp: i32, limit: i32) -> bool {
        let mut changed = false;
        if temp >= limit - 2 && now.duration_since(self.tstep_at) >= Duration::from_millis(1500) {
            if self.tceil_cpu[1] > 1 {
                self.tceil_cpu[1] -= 1;
                changed = true;
            }
            if self.tceil_cpu[2] > 1 {
                self.tceil_cpu[2] -= 1;
                changed = true;
            }
            if temp >= limit && self.tceil_cpu[0] > 1 {
                self.tceil_cpu[0] -= 1;
                changed = true;
            }
            let gpu_max_idx = self.gpu_table.len().saturating_sub(2);
            if temp >= limit && self.tceil_gpu < gpu_max_idx {
                self.tceil_gpu += 1;
                changed = true;
            }
            if changed {
                self.tstep_at = now;
                self.apply_caps();
                logbuf::log(&format!(
                    "thermal clamp {}C: cpu=[{},{},{}]MHz gpu={}MHz",
                    temp,
                    self.cpu_tables[0].get(self.tceil_cpu[0]).unwrap_or(&0) / 1000,
                    self.cpu_tables[1].get(self.tceil_cpu[1]).unwrap_or(&0) / 1000,
                    self.cpu_tables[2].get(self.tceil_cpu[2]).unwrap_or(&0) / 1000,
                    self.gpu_table.get(self.tceil_gpu).unwrap_or(&0) / 1_000_000
                ));
            }
        } else if temp < limit - 6 && now.duration_since(self.tstep_at) >= Duration::from_secs(6) {
            for i in 0..3 {
                let top = self.cpu_tables[i].len().saturating_sub(1);
                if self.tceil_cpu[i] < top {
                    self.tceil_cpu[i] += 1;
                    changed = true;
                }
            }
            if self.tceil_gpu > 0 {
                self.tceil_gpu -= 1;
                changed = true;
            }
            if changed {
                self.tstep_at = now;
                self.apply_caps();
            }
        }
        self.is_thermal_clamped()
    }

    fn apply_sleep_clocks(&self) {
        let mut msm_max = String::new();
        let mut msm_min = String::new();
        let ranges = [(0..=2, 0), (3..=6, 1), (7..=7, 2)];
        for (range, idx) in ranges {
            let low_f = *self.cpu_tables[idx].first().unwrap_or(&0);
            if low_f > 0 {
                let pol = CPU_POLICIES[idx];
                write_raw(
                    &format!("/sys/devices/system/cpu/cpufreq/policy{}/scaling_max_freq", pol),
                    &low_f.to_string(),
                );
                for cpu in range {
                    if !msm_max.is_empty() {
                        msm_max.push(' ');
                        msm_min.push(' ');
                    }
                    msm_max.push_str(&format!("{}:{}", cpu, low_f));
                    msm_min.push_str(&format!("{}:{}", cpu, low_f));
                }
            }
        }
        if !msm_max.is_empty() {
            write_raw(MSM_MAX, &msm_max);
            write_raw(MSM_MIN, &msm_min);
        }
        if !self.gpu_table.is_empty() {
            let bottom = self.gpu_table.len() - 1;
            write_raw(&format!("{}min_pwrlevel", KGSL), &bottom.to_string());
            write_raw(&format!("{}max_pwrlevel", KGSL), &bottom.to_string());
        }
    }

    fn apply_caps(&mut self) {
        let mut msm_max = String::new();
        let mut msm_min = String::new();
        let ranges = [(0..=2, 0), (3..=6, 1), (7..=7, 2)];
        let mut want_cpu = [0i64; 3];
        for (range, idx) in ranges {
            let eff_idx = self.ap_cpu[idx].min(self.tceil_cpu[idx]);
            let max_f = *self.cpu_tables[idx].get(eff_idx).unwrap_or(&0);
            want_cpu[idx] = max_f;
            let floor_idx = if self.boost_hold_pin && self.boost_cut == 0 && !self.boost_low_batt {
                eff_idx
            } else if self.floor_active && idx >= 1 {
                (eff_idx * 45 / 100).min(eff_idx)
            } else {
                0
            };
            let min_f = *self.cpu_tables[idx].get(floor_idx).unwrap_or(&0);
            if max_f > 0 {
                let pol = CPU_POLICIES[idx];
                write_raw(
                    &format!("/sys/devices/system/cpu/cpufreq/policy{}/scaling_max_freq", pol),
                    &max_f.to_string(),
                );
                for cpu in range {
                    if !msm_max.is_empty() {
                        msm_max.push(' ');
                        msm_min.push(' ');
                    }
                    msm_max.push_str(&format!("{}:{}", cpu, max_f));
                    msm_min.push_str(&format!("{}:{}", cpu, min_f));
                }
            }
        }
        if !msm_max.is_empty() {
            write_raw(MSM_MAX, &msm_max);
            write_raw(MSM_MIN, &msm_min);
        }
        // Verified kernel clock read-back (v5.5.0 parity)
        for (idx, pol) in CPU_POLICIES.iter().enumerate() {
            if want_cpu[idx] > 0 {
                let rb = read_i64(
                    &format!("/sys/devices/system/cpu/cpufreq/policy{}/scaling_max_freq", pol),
                    want_cpu[idx],
                );
                self.cpu_cap_err[idx] = rb > want_cpu[idx] + 50_000;
            }
        }
        if !self.gpu_table.is_empty() {
            let bottom = self.gpu_table.len() - 1;
            let eff_gpu = self.ap_gpu.max(self.tceil_gpu).min(bottom);
            // Keep GPU >= 200 MHz while a game is active so bursty 60 FPS frames don't stall at 125 MHz
            let floor_gpu = if self.active_game.is_some() {
                self.gpu_table
                    .iter()
                    .rposition(|&hz| hz >= 200_000_000)
                    .unwrap_or(bottom)
                    .max(eff_gpu)
            } else {
                bottom
            };
            write_raw(&format!("{}min_pwrlevel", KGSL), &floor_gpu.to_string());
            write_raw(&format!("{}max_pwrlevel", KGSL), &eff_gpu.to_string());
            write_raw(&format!("{}thermal_pwrlevel", KGSL), &eff_gpu.to_string());
            let rb_gpu = read_i64(&format!("{}max_pwrlevel", KGSL), eff_gpu as i64);
            self.gpu_cap_err = rb_gpu < eff_gpu as i64;
        }
    }
}

fn is_dual_screen_game(pkg: &str) -> bool {
    let p = pkg.to_ascii_lowercase();
    p.contains("citra")
        || p.contains("azahar")
        || p.contains("lime3ds")
        || p.contains("melonds")
        || p.contains("drastic")
        || p.contains("cemu")
        || p.contains("mandarine")
        || p.contains("borked3ds")
}

fn send_banner(token: &str, msg: &str, warn: bool) {
    let tok = token.to_string();
    let m = msg.to_string();
    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new("/system/bin/am");
        cmd.args([
            "start-foreground-service",
            "--user",
            "0",
            "-n",
            "dev.thortuner.rs/.OverlayService",
            "-a",
            "BANNER",
            "--es",
            "msg",
            &m,
            "--es",
            "tok",
            &tok,
        ]);
        if warn {
            cmd.args(["--ez", "warn", "true"]);
        }
        let _ = cmd
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    });
}

fn send_blank_bot(token: &str, mode: &str) {
    let tok = token.to_string();
    let m = mode.to_string();
    std::thread::spawn(move || {
        let _ = std::process::Command::new("/system/bin/am")
            .args([
                "start-foreground-service",
                "--user",
                "0",
                "-n",
                "dev.thortuner.rs/.OverlayService",
                "-a",
                "BLANK_BOT",
                "--es",
                "force",
                &m,
                "--es",
                "tok",
                &tok,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    });
}

#[allow(clippy::too_many_arguments)]
pub fn spawn(
    cfg: Arc<Mutex<BTreeMap<String, String>>>,
    tel: Arc<Mutex<Telemetry>>,
    exclusive: Arc<AtomicBool>,
    led_shown: Arc<Mutex<String>>,
    learned: Arc<Mutex<BTreeMap<String, LearnedEntry>>>,
    ovr: Arc<Overrides>,
    boot_ms: u64,
    token: String,
) {
    std::thread::Builder::new()
        .name("gov".into())
        .spawn(move || {
            let mut gov = Governor::new(boot_ms, token);
            loop {
                let c = cfg.lock().map(|g| g.clone()).unwrap_or_default();
                let ex = exclusive.load(Ordering::Relaxed);
                let ls = led_shown.lock().map(|s| s.clone()).unwrap_or_else(|_| "system".into());
                let snap = gov.tick(&c, ex, &ls, &learned, &ovr);
                if let Ok(mut t) = tel.lock() {
                    *t = snap;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        })
        .ok();
}

fn read_freq_table(policy: usize) -> Vec<i64> {
    let base = format!("/sys/devices/system/cpu/cpufreq/policy{}", policy);
    let max_f = read_i64(&format!("{}/cpuinfo_max_freq", base), 0);
    let mut v: Vec<i64> = Vec::new();
    for leaf in ["scaling_available_frequencies", "scaling_boost_frequencies"] {
        if let Some(txt) = read_str(&format!("{}/{}", base, leaf)) {
            for s in txt.split_whitespace() {
                if let Ok(f) = s.parse::<i64>() {
                    if max_f <= 0 || f <= max_f {
                        v.push(f);
                    }
                }
            }
        }
    }
    if max_f > 0 {
        v.push(max_f);
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// Voimathor-calibrated board (`xo-therm` 70->77°C) & battery (40->46°C) fan guard percentages.
pub fn guard_fan_pct(board_c: i32, bat_c: i32) -> i32 {
    let board_pct = if board_c >= 77 {
        100
    } else if board_c >= 70 {
        40 + (board_c - 70) * 60 / 7
    } else {
        0
    };
    let bat_pct = if bat_c >= 46 {
        100
    } else if bat_c >= 40 {
        30 + (bat_c - 40) * 70 / 6
    } else {
        0
    };
    board_pct.max(bat_pct)
}

/// Asymmetric ramp (+18%/s up, -8%/s down) with zero-RPM stall floor at 20% (`10000` duty).
pub fn ramp_fan_duty(cur: f64, want: f64, dt: f64) -> f64 {
    const STALL_FLOOR: f64 = 10_000.0;
    const RAMP_UP: f64 = 9_000.0;
    const RAMP_DOWN: f64 = 4_000.0;
    if cur < 0.0 {
        return want.clamp(0.0, FAN_MAX);
    }
    let next = if want > cur {
        let base = if cur == 0.0 && want > 0.0 { STALL_FLOOR.min(want) } else { cur };
        (base + RAMP_UP * dt).min(want)
    } else {
        (cur - RAMP_DOWN * dt).max(want)
    };
    if want == 0.0 && next < STALL_FLOOR {
        0.0
    } else {
        next.clamp(0.0, FAN_MAX)
    }
}

#[cfg(test)]
mod pack1_tests {
    use super::*;

    #[test]
    fn guards_and_fan_ramp() {
        assert_eq!(guard_fan_pct(65, 32), 0);
        assert!(guard_fan_pct(72, 32) >= 55);
        assert_eq!(guard_fan_pct(77, 32), 100);
        assert!(guard_fan_pct(50, 42) >= 50);
        assert_eq!(guard_fan_pct(50, 46), 100);
        // Zero-RPM jump to stall floor on spin-up & clean drop below floor on spin-down
        assert!(ramp_fan_duty(0.0, 25_000.0, 0.5) >= 10_000.0);
        assert_eq!(ramp_fan_duty(11_000.0, 0.0, 0.5), 0.0);
    }
}

fn read_gpu_table() -> Vec<i64> {
    let mut v: Vec<i64> = read_str(&format!("{}gpu_available_frequencies", KGSL))
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|s| s.parse::<i64>().ok())
        .collect();
    v.sort_unstable_by(|a, b| b.cmp(a)); // descending: pwrlevel 0 = highest
    v
}

fn nearest_cpu_idx(table: &[i64], khz: i64) -> usize {
    if table.is_empty() {
        return 0;
    }
    table
        .iter()
        .enumerate()
        .min_by_key(|(_, &f)| (f - khz).abs())
        .map(|(i, _)| i)
        .unwrap_or(table.len() - 1)
}

fn nearest_gpu_idx(table: &[i64], hz: i64) -> usize {
    if table.is_empty() {
        return 0;
    }
    table
        .iter()
        .enumerate()
        .min_by_key(|(_, &f)| (f - hz).abs())
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn duty_to_pct(duty: i32) -> i32 {
    if duty <= 0 {
        0
    } else {
        (1.0 + (duty as f64 - FAN_MIN) * 99.0 / (FAN_MAX - FAN_MIN))
            .round()
            .clamp(1.0, 100.0) as i32
    }
}

fn duty_to_rpm(duty: i32) -> i32 {
    if duty <= 0 {
        0
    } else {
        (2100.0 + (duty as f64 - FAN_MIN) * 10200.0 / (FAN_MAX - FAN_MIN))
            .round()
            .max(0.0) as i32
    }
}

fn read_qdisc() -> String {
    let out = sysfs::sh("tc qdisc show dev wlan0 2>/dev/null | awk '/parent/{print $2; exit}'");
    if out.is_empty() {
        "default".into()
    } else {
        out
    }
}

fn read_io_sched() -> String {
    let s = read_str("/sys/block/sda/queue/scheduler").unwrap_or_default();
    if let (Some(a), Some(b)) = (s.find('['), s.find(']')) {
        if b > a + 1 {
            return s[a + 1..b].to_string();
        }
    }
    s
}

fn read_wlan_bytes() -> u64 {
    let Ok(txt) = std::fs::read_to_string("/proc/net/dev") else {
        return 0;
    };
    for line in txt.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("wlan0:") {
            let cols: Vec<&str> = rest.split_whitespace().collect();
            let rx = cols.first().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let tx = cols.get(8).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            return rx.saturating_add(tx);
        }
    }
    0
}

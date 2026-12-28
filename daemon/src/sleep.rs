use crate::battery;
use crate::logbuf;
use crate::sysfs::{self, sh};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static LID_CLOSED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChargeAction {
    None,
    Engage,
    Release,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct LimitState {
    pub engaged: bool,
    pub armed: bool,
}

/// Voimathor-style 5% hysteresis charge limiter driving `is_charging_separation`.
pub fn charge_limit_step(
    cap: i32,
    s: LimitState,
    plugged: bool,
    pct: i32,
    direct_pwr: bool,
) -> (LimitState, ChargeAction) {
    let release = if s.engaged && direct_pwr {
        ChargeAction::Release
    } else {
        ChargeAction::None
    };
    if cap <= 0 || !plugged {
        return (LimitState { engaged: false, armed: true }, release);
    }
    if pct <= cap - 5 {
        return (LimitState { engaged: false, armed: true }, release);
    }
    if s.armed && pct >= cap && !direct_pwr {
        return (LimitState { engaged: true, armed: false }, ChargeAction::Engage);
    }
    (s, ChargeAction::None)
}

fn is_docked() -> bool {
    let out = sh("dumpsys SurfaceFlinger --display-id 2>/dev/null | grep -c 'HWC display'");
    out.trim().parse::<i32>().unwrap_or(0) > 2
}

fn find_hall_device() -> Option<String> {
    let entries = fs::read_dir("/sys/class/input").ok()?;
    for e in entries.flatten() {
        let fname = e.file_name().to_string_lossy().to_string();
        if !fname.starts_with("event") {
            continue;
        }
        if let Ok(n) = fs::read_to_string(e.path().join("device/name")) {
            if n.trim() == "hall_switch" {
                return Some(format!("/dev/input/{}", fname));
            }
        }
    }
    None
}

fn spawn_lid_guard(cfg: Arc<Mutex<BTreeMap<String, String>>>, exclusive: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("lid-guard".into())
        .spawn(move || {
            let mut buf = [0u8; 24];
            loop {
                let Some(path) = find_hall_device() else {
                    std::thread::sleep(Duration::from_secs(10));
                    continue;
                };
                let Ok(mut file) = File::open(&path) else {
                    std::thread::sleep(Duration::from_secs(10));
                    continue;
                };
                logbuf::log(&format!("lid-guard: watching {} (hall_switch)", path));
                loop {
                    if file.read_exact(&mut buf).is_err() {
                        std::thread::sleep(Duration::from_secs(2));
                        break;
                    }
                    let ev_type = u16::from_le_bytes([buf[16], buf[17]]);
                    let code = u16::from_le_bytes([buf[18], buf[19]]);
                    let value = i32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]);
                    if ev_type == 5 && code == 0 {
                        let closed = value != 0;
                        LID_CLOSED.store(closed, Ordering::Relaxed);
                        let guard_on = cfg
                            .lock()
                            .ok()
                            .and_then(|c| c.get("lid_guard").cloned())
                            .map(|v| v == "1")
                            .unwrap_or(true);
                        let lid_chg = cfg
                            .lock()
                            .ok()
                            .and_then(|c| c.get("lid_charge").cloned())
                            .map(|v| v == "1")
                            .unwrap_or(true);
                        if exclusive.load(Ordering::Relaxed) {
                            if closed && guard_on && !is_docked() {
                                if lid_chg && sysfs::get_setting("system", "is_charging_separation") == "1" {
                                    sysfs::put_setting("system", "is_charging_separation", "0");
                                    logbuf::log("lid-guard: lid closed -> charging enabled");
                                }
                                let _ = sh("input keyevent KEYCODE_SLEEP >/dev/null 2>&1");
                                logbuf::log("lid-guard: lid closed -> sleep");
                            } else if closed && is_docked() {
                                logbuf::log("lid-guard: external display detected -> staying awake");
                            }
                        }
                    }
                }
            }
        })
        .ok();
}

// Wi-Fi-safe sleep monitor: never disables Wi-Fi, never enables airplane mode,
// never calls `dumpsys deviceidle force-idle`, and always unforces Doze on wake.
pub fn spawn(cfg: Arc<Mutex<BTreeMap<String, String>>>, exclusive: Arc<AtomicBool>) {
    spawn_lid_guard(Arc::clone(&cfg), Arc::clone(&exclusive));
    std::thread::Builder::new()
        .name("sleep".into())
        .spawn(move || {
            let mut off_since: Option<Instant> = None;
            let mut slept = false;
            let mut did_sensors = false;
            let mut did_saver = false;
            let mut lim_state = LimitState { engaged: false, armed: true };
            let mut cap_tick = 0u32;
            const SLEEP_MOD_FILE: &str = "/data/thor_tuner_rs/sleep.mod";
            if std::path::Path::new(SLEEP_MOD_FILE).exists() {
                let prev = std::fs::read_to_string(SLEEP_MOD_FILE).unwrap_or_default();
                let _ = sh("service call sensor_privacy 9 i32 0");
                if prev.contains("saver=1") {
                    let _ = sh("cmd power set-mode 0");
                }
                let _ = std::fs::remove_file(SLEEP_MOD_FILE);
                logbuf::log("sleep: recovered sensors/power after daemon restart");
            }

            loop {
                std::thread::sleep(Duration::from_secs(1));
                if !exclusive.load(Ordering::Relaxed) {
                    continue;
                }
                let (saver_on, guard_on, charge_cap, sleep_off_pct) = cfg
                    .lock()
                    .ok()
                    .map(|c| {
                        (
                            c.get("sleep_saver").map(|v| v == "1").unwrap_or(true),
                            c.get("lid_guard").map(|v| v == "1").unwrap_or(true),
                            c.get("charge_cap").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0),
                            c.get("sleep_poweroff").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0),
                        )
                    })
                    .unwrap_or((true, true, 0, 0));

                // Custom charge limit (70/80/85/90% with 5% hysteresis), checked every 10s
                cap_tick = cap_tick.wrapping_add(1);
                if cap_tick.is_multiple_of(10) && (charge_cap > 0 || lim_state.engaged) {
                    let bat = sysfs::read_battery();
                    let plugged = !bat.discharging;
                    let dp_on = sysfs::get_setting("system", "is_charging_separation") == "1";
                    let (next_s, act) = charge_limit_step(charge_cap, lim_state, plugged, bat.pct, dp_on);
                    lim_state = next_s;
                    match act {
                        ChargeAction::Engage => {
                            sysfs::put_setting("system", "is_charging_separation", "1");
                            logbuf::log(&format!("charge-cap: {}% reached -> bypass ON", bat.pct));
                        }
                        ChargeAction::Release => {
                            sysfs::put_setting("system", "is_charging_separation", "0");
                            logbuf::log(&format!("charge-cap: {}% -> bypass OFF (charging)", bat.pct));
                        }
                        ChargeAction::None => {}
                    }
                }

                let screen = sysfs::screen_interactive();

                if screen && guard_on && LID_CLOSED.load(Ordering::Relaxed) && !is_docked() {
                    let _ = sh("input keyevent KEYCODE_SLEEP >/dev/null 2>&1");
                    continue;
                }

                if !screen {
                    let start = *off_since.get_or_insert_with(|| {
                        let bat = sysfs::read_battery();
                        battery::record_sleep_start(bat.pct, bat.charging);
                        Instant::now()
                    });
                    // Auto power-off when sleeping on battery at or below picked level (3/5/10%)
                    if sleep_off_pct > 0 && cap_tick.is_multiple_of(30) && start.elapsed() >= Duration::from_secs(60) {
                        let bat = sysfs::read_battery();
                        if bat.discharging && bat.pct <= sleep_off_pct {
                            logbuf::log(&format!("sleep-poweroff: {}% <= {}% -> shutting down", bat.pct, sleep_off_pct));
                            let _ = sh("reboot -p");
                        }
                    }
                    if !slept && saver_on && start.elapsed() >= Duration::from_secs(5) {
                        slept = true;
                        let bat = sysfs::read_battery();
                        let _ = sh("service call sensor_privacy 9 i32 1");
                        did_sensors = true;
                        if !bat.charging && sysfs::get_setting("global", "low_power") == "0" {
                            let _ = sh("cmd power set-mode 1");
                            did_saver = true;
                        }
                        let _ = std::fs::write(
                            SLEEP_MOD_FILE,
                            format!("sensors=1\nsaver={}\n", if did_saver { 1 } else { 0 }),
                        );
                        logbuf::log("sleep: sensors off (Wi-Fi & Doze kept safe)");
                    }
                } else {
                    if off_since.is_some() {
                        off_since = None;
                        let bat = sysfs::read_battery();
                        battery::record_sleep_end(bat.pct, bat.charging);
                        let _ = sh("dumpsys deviceidle unforce");
                    }
                    if slept {
                        slept = false;
                        if did_sensors {
                            let _ = sh("service call sensor_privacy 9 i32 0");
                            did_sensors = false;
                        }
                        if did_saver {
                            let _ = sh("cmd power set-mode 0");
                            did_saver = false;
                        }
                        let _ = std::fs::remove_file(SLEEP_MOD_FILE);
                        logbuf::log("wake: sensors/power restored");
                    }
                }
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_limit_hysteresis() {
        let s0 = LimitState { engaged: false, armed: true };
        // At 79% with 80% cap -> stay armed, do nothing
        let (s1, a1) = charge_limit_step(80, s0, true, 79, false);
        assert_eq!(a1, ChargeAction::None);
        assert!(s1.armed);
        // Hit 80% -> engage bypass
        let (s2, a2) = charge_limit_step(80, s1, true, 80, false);
        assert_eq!(a2, ChargeAction::Engage);
        assert!(s2.engaged && !s2.armed);
        // Drop to 77% (above 75%) -> stay engaged
        let (_, a3) = charge_limit_step(80, s2, true, 77, true);
        assert_eq!(a3, ChargeAction::None);
        // Drop to 75% -> release bypass & re-arm
        let (s4, a4) = charge_limit_step(80, s2, true, 75, true);
        assert_eq!(a4, ChargeAction::Release);
        assert!(!s4.engaged && s4.armed);
    }
}

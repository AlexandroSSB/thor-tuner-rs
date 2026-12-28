use crate::logbuf;
use crate::sysfs::{put_setting, sh, write_raw};
use std::collections::BTreeMap;

pub fn apply_key(key: &str, val: &str) {
    match key {
        "led_bri" => {
            if let Ok(v) = val.parse::<u32>() {
                let pct = (v.min(100) as f64) / 100.0;
                put_setting("system", "led_light_brightness_percent", &format!("{:.2}", pct));
            }
        }
        "wifi_lowlatency" => apply_wifi_lowlatency(val == "1"),
        "tcp_tune" => apply_tcp_tune(val == "1"),
        "fq_codel" => apply_fq_codel(val == "1"),
        "io_sched" => apply_io_sched(val == "1"),
        "io_tune" => apply_io_tune(val == "1"),
        "mem_tune" => apply_mem_tune(val == "1"),
        "bottom_keys" => apply_bottom_keys(val == "1"),
        "ayn_dash" => apply_ayn_dash(val == "1"),
        _ => {}
    }
}

fn apply_ayn_dash(on: bool) {
    if on {
        // Keep stock AYN Control Center disabled while Thor Manager RS owns the AYN button (no double popup).
        let _ = sh(
            "pm disable com.odin.dualscreen.assistant/com.odin.dualscreen.assistant.services.TccServices >/dev/null 2>&1; \
             am stopservice --user 0 -n com.odin.dualscreen.assistant/.services.TccServices >/dev/null 2>&1",
        );
        logbuf::log("ayn-btn: Thor Manager RS active (TccServices disabled)");
    } else {
        // Re-enable and start stock AYN Control Center so the physical AYN button opens it cleanly.
        let _ = sh(
            "pm enable com.odin.dualscreen.assistant/com.odin.dualscreen.assistant.services.TccServices >/dev/null 2>&1; \
             am start-service --user 0 -n com.odin.dualscreen.assistant/.services.TccServices >/dev/null 2>&1",
        );
        logbuf::log("ayn-btn: handed to stock AYN Control Center (TccServices enabled & started)");
    }
}

fn apply_bottom_keys(on: bool) {
    let k = "dev.thortuner.rs/.KeysIme";
    let prev_file = "/data/thor_tuner_rs/ime_prev";
    let cur = crate::sysfs::get_setting("secure", "default_input_method");
    if on {
        let _ = sh("appops set dev.thortuner.rs SYSTEM_ALERT_WINDOW allow >/dev/null 2>&1");
        if cur == k {
            return;
        }
        if !cur.is_empty() && cur != "null" {
            let _ = std::fs::write(prev_file, &cur);
        }
        let _ = sh(&format!("ime enable {k} >/dev/null 2>&1; ime set {k} >/dev/null 2>&1", k = k));
        logbuf::log(&format!("keyboard: Thor Keys RS enabled (was {})", cur));
    } else if cur == k {
        let prev = std::fs::read_to_string(prev_file).unwrap_or_default();
        let prev = prev.trim();
        if !prev.is_empty() {
            let _ = sh(&format!("ime set '{}' >/dev/null 2>&1", prev));
        }
        let _ = sh(&format!("ime disable {k} >/dev/null 2>&1", k = k));
        logbuf::log(&format!("keyboard: restored {}", prev));
    }
}

pub fn apply_boot_tweaks(cfg: &BTreeMap<String, String>) {
    crate::sysfs::disable_phantom_killer();
    write_raw("/proc/sys/vm/watermark_scale_factor", "10");
    for k in [
        "wifi_lowlatency",
        "tcp_tune",
        "fq_codel",
        "io_sched",
        "io_tune",
        "mem_tune",
        "led_bri",
        "bottom_keys",
        "ayn_dash",
    ] {
        if let Some(v) = cfg.get(k) {
            apply_key(k, v);
        }
    }
    logbuf::log("boot tweaks + phantom-process protection applied in Rust");
}

fn apply_wifi_lowlatency(on: bool) {
    let _ = sh("cmd wifi force-low-latency-mode disabled; cmd wifi force-hi-perf-mode disabled");
    if on {
        put_setting("global", "wifi_scan_always_enabled", "0");
        put_setting("global", "ble_scan_always_enabled", "0");
    } else {
        put_setting("global", "wifi_scan_always_enabled", "1");
    }
}

fn apply_tcp_tune(on: bool) {
    let vals: &[(&str, &str)] = if on {
        &[
            ("/proc/sys/net/ipv4/tcp_rmem", "4096 1048576 16777216"),
            ("/proc/sys/net/ipv4/tcp_wmem", "4096 1048576 16777216"),
            ("/proc/sys/net/core/rmem_max", "16777216"),
            ("/proc/sys/net/core/wmem_max", "16777216"),
            ("/proc/sys/net/ipv4/tcp_notsent_lowat", "16384"),
            ("/proc/sys/net/core/netdev_max_backlog", "5000"),
            ("/proc/sys/net/ipv4/tcp_slow_start_after_idle", "0"),
            ("/proc/sys/net/ipv4/tcp_fastopen", "3"),
            ("/proc/sys/net/ipv4/tcp_mtu_probing", "1"),
        ]
    } else {
        &[
            ("/proc/sys/net/ipv4/tcp_notsent_lowat", "4294967295"),
            ("/proc/sys/net/core/netdev_max_backlog", "1000"),
            ("/proc/sys/net/ipv4/tcp_slow_start_after_idle", "1"),
            ("/proc/sys/net/ipv4/tcp_fastopen", "1"),
            ("/proc/sys/net/ipv4/tcp_mtu_probing", "0"),
        ]
    };
    for (p, v) in vals {
        write_raw(p, v);
    }
}

fn apply_fq_codel(on: bool) {
    let q = if on { "fq_codel" } else { "pfifo_fast" };
    write_raw("/proc/sys/net/core/default_qdisc", q);
    let _ = sh("tc qdisc replace dev wlan0 root handle 1: mq 2>/dev/null");
}

fn apply_io_sched(on: bool) {
    let want = if on { "mq-deadline" } else { "none" };
    write_raw("/sys/block/sda/queue/scheduler", want);
}

fn apply_io_tune(on: bool) {
    write_raw("/sys/block/sda/queue/read_ahead_kb", if on { "512" } else { "128" });
    write_raw("/sys/block/sda/queue/iostats", if on { "0" } else { "1" });
}

fn apply_mem_tune(on: bool) {
    write_raw("/sys/kernel/mm/lru_gen/enabled", if on { "y" } else { "0x0007" });
    write_raw("/proc/sys/vm/page-cluster", if on { "0" } else { "3" });
}

pub fn run_action(action: &str, cfg: &BTreeMap<String, String>) -> String {
    match action {
        "clean" => {
            let do_trim = cfg.get("clean_trim").map(|v| v == "1").unwrap_or(true);
            std::thread::spawn(move || {
                logbuf::log("clean: clearing app caches and temp files");
                let _ = sh("pm trim-caches 999999999999 2>/dev/null; rm -rf /data/anr/* /data/tombstones/* 2>/dev/null");
                if do_trim {
                    let _ = sh("sm fstrim 2>/dev/null");
                }
                logbuf::log("clean: done");
            });
            "Cache clean started".into()
        }
        "trim" => {
            std::thread::spawn(|| {
                logbuf::log("trim: running fstrim");
                let _ = sh("sm fstrim 2>/dev/null");
                logbuf::log("trim: done");
            });
            "Storage TRIM started".into()
        }
        "dexopt" => {
            let mode = cfg
                .get("dexopt_mode")
                .cloned()
                .unwrap_or_else(|| "speed".to_string());
            let mode_bg = mode.clone();
            std::thread::spawn(move || {
                logbuf::log(&format!("dexopt: compiling apps ({})", mode_bg));
                if mode_bg == "speed-profile" {
                    let _ = sh("cmd package bg-dexopt-job 2>/dev/null");
                } else {
                    let _ = sh(&format!("cmd package compile -m {} -a 2>/dev/null", mode_bg));
                }
                logbuf::log("dexopt: done");
            });
            format!("App compile started ({})", mode)
        }
        "ramboost" => {
            crate::sysfs::drop_caches();
            logbuf::log("ramboost: dropped page caches");
            "RAM caches flushed".into()
        }
        "unforce_doze" => {
            let _ = sh("dumpsys deviceidle unforce 2>/dev/null");
            logbuf::log("doze: unforced");
            "Doze unforced".into()
        }
        _ => format!("unknown action: {}", action),
    }
}

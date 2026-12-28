use crate::governor::Telemetry;
use crate::sysfs::{self, json_escape, LED_L, FAN_DIR, KGSL};
use std::path::Path;

pub fn report_json(tel: &Telemetry) -> String {
    let items = vec![
        (
            "Daemon",
            true,
            format!("Rust thortuner-d (boot {} ms, root via pservice)", tel.boot_ms),
        ),
        (
            "Engine Control",
            tel.exclusive,
            if tel.exclusive {
                "Rust daemon owns fan, thermal guard, and LEDs".into()
            } else if tel.legacy_thorgov {
                "Standby mode: legacy ThorGov is running (tap Take Over to switch)".into()
            } else {
                "Passive mode".into()
            },
        ),
        (
            "Thermal Sensors",
            tel.cpu_temp > 0 && tel.gpu_temp > 0,
            format!("CPU {}C, GPU {}C, Board {}C (trip 78C)", tel.cpu_temp, tel.gpu_temp, tel.board_temp),
        ),
        {
            let conflicts = find_conflicts();
            (
                "App Conflicts",
                conflicts.is_empty(),
                if conflicts.is_empty() {
                    "No competing power/sleep/DSP apps detected".into()
                } else {
                    format!("Found: {}", conflicts.join(", "))
                },
            )
        },
        (
            "Fan PWM",
            Path::new(&format!("{}duty", FAN_DIR)).exists(),
            format!("{}% ({} rpm)", tel.fan_pct, tel.fan_rpm),
        ),
        (
            "GPU Control",
            Path::new(&format!("{}gpu_available_frequencies", KGSL)).exists(),
            format!("{} / {} MHz ({}% busy)", tel.gpu_mhz, tel.gpu_max_mhz, tel.gpu_busy),
        ),
        (
            "Stick LEDs",
            Path::new(&format!("{}brightness", LED_L)).exists(),
            format!("sn3112 ready (now {})", tel.led_shown),
        ),
        (
            "Network Queue",
            tel.qdisc == "fq_codel",
            format!("wlan0 qdisc: {}", tel.qdisc),
        ),
        (
            "Storage I/O",
            !tel.io_sched.is_empty(),
            format!("sda scheduler: {}, {:.1} GB free", tel.io_sched, tel.data_free_gb),
        ),
        {
            let net = sysfs::sh("echo $(settings get global wifi_on 2>/dev/null),$(settings get global airplane_mode_on 2>/dev/null)");
            let (wifi_v, air_v) = net.split_once(',').unwrap_or(("0", "0"));
            (
                "Wi-Fi & Doze",
                wifi_v.trim() == "1",
                format!("wifi_on={}, airplane={}", wifi_v.trim(), air_v.trim()),
            )
        },
        (
            "Speaker DSP",
            true,
            if crate::dsp::dsp_running() {
                format!("ThorDsp active (preset: {})", crate::dsp::get_preset())
            } else {
                "Idle / standby (toggle in System & Themes)".into()
            },
        ),
    ];

    let mut out = String::from("[");
    for (i, (name, ok, detail)) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"name\":{},\"ok\":{},\"detail\":{}}}",
            json_escape(name),
            ok,
            json_escape(detail)
        ));
    }
    out.push(']');
    out
}

pub fn find_conflicts() -> Vec<&'static str> {
    const KNOWN: &[(&str, &str)] = &[
        ("com.kei.pulse", "PULSE"),
        ("com.aure.clustertune", "ClusterTune"),
        ("fi.voima.thor", "Voimathor"),
        ("com.med.sleepmanager", "SleepManager"),
        ("io.github.acrylicus.bettersuspend", "BetterSuspend"),
        ("com.stormpanda.betterdualscreenassistant", "BDSA"),
        ("james.dsp", "JamesDSP"),
        ("me.timschneeberger.rootlessjamesdsp", "RootlessJamesDSP"),
    ];
    let txt = std::fs::read_to_string("/data/system/packages.list").unwrap_or_default();
    let mut found = Vec::new();
    for (pkg, label) in KNOWN {
        if txt.lines().any(|l| l.split_whitespace().next() == Some(*pkg)) {
            found.push(*label);
        }
    }
    found
}

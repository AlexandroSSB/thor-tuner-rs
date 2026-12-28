use crate::logbuf;
use crate::sysfs::{json_escape, read_i64, read_str};
use std::process::Command;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

// All 20 Thor Tuner screen filters (exact colour matrices from ThorGov / Pokefan531)
// applied directly via SurfaceFlinger transact 1015 (hardware colour matrix, 0% CPU/GPU)
// plus SurfaceFlinger transact 1022 (hardware saturation) and synced Crosshair state.
const LR: f32 = 0.2126;
const LG: f32 = 0.7152;
const LB: f32 = 0.0722;

static CUR_FILTER: Mutex<String> = Mutex::new(String::new());
static CUR_HDR: Mutex<String> = Mutex::new(String::new());
static CUR_CROSSHAIR: Mutex<String> = Mutex::new(String::new());
static CUR_SAT: AtomicI32 = AtomicI32::new(100);
static MATRIX_DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MATRIX_WORKER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// Adaptive HDR live state (pivot black point, highlight gain, saturation boost)
static HDR_STATE: Mutex<(f32, f32, f32)> = Mutex::new((0.0, 1.0, 0.0));

fn schedule_matrix_apply() {
    MATRIX_DIRTY.store(true, Ordering::SeqCst);
    if MATRIX_WORKER.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        loop {
            MATRIX_DIRTY.store(false, Ordering::SeqCst);
            apply_combined_matrix();
            if !MATRIX_DIRTY.load(Ordering::SeqCst) {
                break;
            }
        }
        MATRIX_WORKER.store(false, Ordering::SeqCst);
        if MATRIX_DIRTY.load(Ordering::SeqCst) {
            schedule_matrix_apply();
        }
    });
}

pub fn current_hdr() -> String {
    let g = CUR_HDR.lock().map(|s| s.clone()).unwrap_or_default();
    if g.is_empty() { "off".into() } else { g }
}

pub fn set_hdr(mode: &str) -> Result<String, String> {
    if !matches!(mode, "off" | "auto" | "low" | "med" | "high") {
        return Err(format!("bad hdr mode: {}", mode));
    }
    if let Ok(mut g) = CUR_HDR.lock() {
        *g = mode.to_string();
    }
    if mode == "off" {
        if let Ok(mut h) = HDR_STATE.lock() {
            *h = (0.0, 1.0, 0.0);
        }
        schedule_matrix_apply();
    } else if mode != "auto" {
        let (p, g, s) = match mode {
            "low" => (0.02, 1.06, 0.08),
            "high" => (0.06, 1.16, 0.20),
            _ => (0.04, 1.11, 0.14),
        };
        if let Ok(mut h) = HDR_STATE.lock() {
            *h = (p, g, s);
        }
        schedule_matrix_apply();
    }
    logbuf::log(&format!("hdr -> {}", mode));
    Ok(format!("Adaptive HDR: {}", mode))
}

// Called from leds.rs shared Display 0 screencap buffer (~1 Hz or faster when active).
// Ports upstream hdrStats + hdrScene + hdrPivot math in pure Rust.
pub fn update_hdr_from_frame(buf: &[u8], w: usize, h: usize, temp_c: i32, temp_limit: i32) {
    let mode = current_hdr();
    if mode != "auto" {
        return;
    }
    if temp_c >= temp_limit - 8 {
        if let Ok(mut hs) = HDR_STATE.lock() {
            if hs.0 != 0.0 || (hs.1 - 1.0).abs() > 0.002 || hs.2 != 0.0 {
                *hs = (0.0, 1.0, 0.0);
                drop(hs);
                apply_combined_matrix();
            }
        }
        return;
    }
    let nx = 24usize;
    let ny = 14usize;
    let mut sum_l = 0.0f64;
    let mut sum_sat = 0.0f64;
    let mut bright = 0u32;
    let mut dark = 0u32;
    let mut count = 0u32;
    for gy in 0..ny {
        let y = ((gy * h) / ny).min(h - 1);
        for gx in 0..nx {
            let x = ((gx * w) / nx).min(w - 1);
            let off = 16 + (y * w + x) * 4;
            if off + 3 >= buf.len() { continue; }
            let r = buf[off] as f64 / 255.0;
            let g = buf[off + 1] as f64 / 255.0;
            let b = buf[off + 2] as f64 / 255.0;
            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let cmax = r.max(g).max(b);
            let cmin = r.min(g).min(b);
            let s = if cmax > 0.01 { (cmax - cmin) / cmax } else { 0.0 };
            sum_l += l;
            sum_sat += s;
            if l > 0.75 { bright += 1; }
            if l < 0.15 { dark += 1; }
            count += 1;
        }
    }
    if count == 0 { return; }
    let apl = sum_l / count as f64;
    let avg_sat = sum_sat / count as f64;
    let hl_frac = bright as f64 / count as f64;
    let dk_frac = dark as f64 / count as f64;

    // Pop highlights in dark/mixed scenes, tame glare in overly bright scenes, boost dull saturation
    let target_g = if apl > 0.68 {
        0.96
    } else if hl_frac > 0.08 && dk_frac > 0.20 {
        1.14
    } else if apl < 0.30 {
        1.06
    } else {
        1.09
    };
    let target_p = if dk_frac > 0.30 { 0.05 } else { 0.025 };
    let target_s = if avg_sat < 0.32 { 0.18 } else { 0.08 };

    let mut changed = false;
    if let Ok(mut hs) = HDR_STATE.lock() {
        let np = hs.0 + (target_p - hs.0) * 0.25;
        let ng = hs.1 + (target_g - hs.1) * 0.25;
        let ns = hs.2 + (target_s - hs.2) * 0.25;
        if (np - hs.0).abs() > 0.004 || (ng - hs.1).abs() > 0.006 || (ns - hs.2).abs() > 0.008 {
            *hs = (np, ng, ns);
            changed = true;
        }
    }
    if changed {
        apply_combined_matrix();
    }
}

fn hdr_mat(p: f32, g: f32) -> Option<[f32; 12]> {
    if p < 0.002 && (g - 1.0).abs() < 0.002 {
        return None;
    }
    let a = g / (1.0 - p).max(0.1);
    Some(diag(a, a, a, -g * p / (1.0 - p).max(0.1)))
}

fn apply_combined_matrix() {
    let name = current_filter();
    let (hp, hg, hs) = HDR_STATE.lock().map(|g| *g).unwrap_or((0.0, 1.0, 0.0));
    let mut mat = filter_matrix(&name);
    if hs > 0.004 {
        let sm = sat_mat(1.0 + hs);
        mat = Some(match mat { Some(m) => mul(sm, m), None => sm });
    }
    if let Some(hm) = hdr_mat(hp, hg) {
        mat = Some(match mat { Some(m) => mul(hm, m), None => hm });
    }
    if let Some(m) = mat {
        let mut args: Vec<String> = vec![
            "call".into(),
            "SurfaceFlinger".into(),
            "1015".into(),
            "i32".into(),
            "1".into(),
        ];
        for c in 0..4 {
            for r in 0..4 {
                let v = if r < 3 {
                    m[r * 4 + c]
                } else if c == 3 {
                    1.0
                } else {
                    0.0
                };
                args.push("f".into());
                args.push(format!("{:.5}", v));
            }
        }
        let _ = Command::new("/system/bin/service").args(&args).output();
    } else {
        let _ = Command::new("/system/bin/service")
            .args(["call", "SurfaceFlinger", "1015", "i32", "0"])
            .output();
    }
}

pub const FILTER_IDS: &[&str] = &[
    "off", "vivid", "crt", "aperture", "shadow", "softcrt", "scan", "vhs", "lcd", "dot",
    "gb", "pocket", "gblight", "gba", "nds", "psp", "film", "warm", "bw", "sepia",
];

fn mul(a: [f32; 12], b: [f32; 12]) -> [f32; 12] {
    let mut o = [0.0f32; 12];
    for r in 0..3 {
        for c in 0..4 {
            let mut v = if c == 3 { a[r * 4 + 3] } else { 0.0 };
            for k in 0..3 {
                v += a[r * 4 + k] * b[k * 4 + c];
            }
            o[r * 4 + c] = v;
        }
    }
    o
}

fn diag(r: f32, g: f32, b: f32, off: f32) -> [f32; 12] {
    [r, 0.0, 0.0, off, 0.0, g, 0.0, off, 0.0, 0.0, b, off]
}

fn sat_mat(s: f32) -> [f32; 12] {
    let i = 1.0 - s;
    [
        LR * i + s, LG * i,     LB * i,     0.0,
        LR * i,     LG * i + s, LB * i,     0.0,
        LR * i,     LG * i,     LB * i + s, 0.0,
    ]
}

fn con(k: f32) -> [f32; 12] {
    diag(k, k, k, 0.5 * (1.0 - k))
}

fn gain(g: f32) -> [f32; 12] {
    diag(g, g, g, 0.0)
}

fn pal(dark: u32, light: u32) -> [f32; 12] {
    let mut o = [0.0f32; 12];
    for r in 0..3 {
        let d = ((dark >> (16 - 8 * r)) & 255) as f32 / 255.0;
        let k = ((light >> (16 - 8 * r)) & 255) as f32 / 255.0 - d;
        o[r * 4] = k * LR;
        o[r * 4 + 1] = k * LG;
        o[r * 4 + 2] = k * LB;
        o[r * 4 + 3] = d;
    }
    o
}

fn filter_matrix(name: &str) -> Option<[f32; 12]> {
    match name {
        "vivid" => Some(mul(con(1.08), sat_mat(1.45))),
        "crt" => Some(mul(gain(1.12), mul(con(1.06), sat_mat(1.20)))),
        "scan" => Some(mul(gain(1.08), sat_mat(1.10))),
        "lcd" => Some(mul(gain(1.06), mul(diag(1.0, 1.0, 0.96, 0.0), sat_mat(0.90)))),
        "gb" => Some(mul(con(1.10), pal(0x0F380F, 0x9BBC0F))),
        "pocket" => Some(mul(con(1.08), pal(0x2A2E26, 0xC5CBB5))),
        "gblight" => Some(mul(con(1.05), pal(0x00382B, 0x29D9A6))),
        "gba" => Some(mul(gain(0.94), [
            0.82, 0.24, -0.06, 0.0,
            0.125, 0.665, 0.21, 0.0,
            0.195, 0.075, 0.73, 0.0,
        ])),
        "nds" => Some(mul(gain(0.89), [
            0.87, 0.255, -0.125, 0.0,
            0.10, 0.645, 0.255, 0.0,
            0.10, 0.17, 0.73, 0.0,
        ])),
        "psp" => Some([
            0.98, 0.20, -0.18, 0.0,
            0.04, 0.795, 0.165, 0.0,
            0.01, 0.01, 0.98, 0.0,
        ]),
        "aperture" => Some(mul(gain(1.14), mul(con(1.05), sat_mat(1.15)))),
        "shadow" => Some(mul(gain(1.16), mul(con(1.04), sat_mat(1.15)))),
        "softcrt" => Some(mul(gain(1.06), mul(con(1.04), sat_mat(1.10)))),
        "vhs" => Some(mul(diag(1.03, 1.0, 0.92, 0.035), mul(con(0.92), sat_mat(0.80)))),
        "dot" => Some(mul(gain(1.12), sat_mat(0.95))),
        "film" => Some(mul(diag(1.04, 1.0, 0.90, 0.0), mul(diag(0.92, 0.92, 0.92, 0.03), sat_mat(0.88)))),
        "warm" => Some(diag(1.0, 0.85, 0.62, 0.0)),
        "bw" => Some(mul(con(1.10), sat_mat(0.0))),
        "sepia" => Some([
            0.393, 0.769, 0.189, 0.0,
            0.349, 0.686, 0.168, 0.0,
            0.272, 0.534, 0.131, 0.0,
        ]),
        _ => None,
    }
}

pub fn current_filter() -> String {
    let g = CUR_FILTER.lock().map(|s| s.clone()).unwrap_or_default();
    if g.is_empty() { "off".into() } else { g }
}

pub fn current_sat() -> i32 {
    CUR_SAT.load(Ordering::Relaxed)
}

pub fn current_crosshair() -> String {
    let g = CUR_CROSSHAIR.lock().map(|s| s.clone()).unwrap_or_default();
    if g.is_empty() { "off".into() } else { g }
}

pub fn set_crosshair(mode: &str) -> Result<String, String> {
    if !matches!(mode, "off" | "dot" | "cross" | "circle") {
        return Err(format!("bad crosshair: {}", mode));
    }
    if let Ok(mut g) = CUR_CROSSHAIR.lock() {
        *g = mode.to_string();
    }
    logbuf::log(&format!("crosshair -> {}", mode));
    Ok(format!("Crosshair: {}", mode))
}

pub fn set_filter(name: &str) -> Result<String, String> {
    if !FILTER_IDS.contains(&name) {
        return Err(format!("unknown filter: {}", name));
    }
    if let Ok(mut g) = CUR_FILTER.lock() {
        *g = name.to_string();
    }
    schedule_matrix_apply();
    logbuf::log(&format!("filter -> {}", name));
    Ok(format!("Filter: {}", name))
}

static SAT_DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SAT_WORKER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn schedule_sat_apply() {
    SAT_DIRTY.store(true, Ordering::SeqCst);
    if SAT_WORKER.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        loop {
            SAT_DIRTY.store(false, Ordering::SeqCst);
            let p = CUR_SAT.load(Ordering::Relaxed);
            let f = format!("{:.3}", p as f32 / 100.0);
            let _ = Command::new("/system/bin/service")
                .args(["call", "SurfaceFlinger", "1022", "f", &f])
                .output();
            if !SAT_DIRTY.load(Ordering::SeqCst) {
                break;
            }
        }
        SAT_WORKER.store(false, Ordering::SeqCst);
        if SAT_DIRTY.load(Ordering::SeqCst) {
            schedule_sat_apply();
        }
    });
}

pub fn set_saturation(pct: i32) -> Result<String, String> {
    let p = pct.clamp(50, 160);
    CUR_SAT.store(p, Ordering::Relaxed);
    schedule_sat_apply();
    logbuf::log(&format!("saturation -> {}%", p));
    Ok(format!("Saturation: {}%", p))
}

// Detailed Battery info from /sys/class/power_supply/battery
pub fn battery_json() -> String {
    let b = "/sys/class/power_supply/battery";
    let cap = read_i64(&format!("{}/capacity", b), 0);
    let status = read_str(&format!("{}/status", b)).unwrap_or_else(|| "Unknown".into());
    let health = read_str(&format!("{}/health", b)).unwrap_or_else(|| "Good".into());
    let temp_c = read_i64(&format!("{}/temp", b), 0) as f32 / 10.0;
    let volt_v = read_i64(&format!("{}/voltage_now", b), 0) as f32 / 1_000_000.0;
    let curr_ma = (read_i64(&format!("{}/current_now", b), 0) as f32 / 1000.0).abs();
    let watts = (volt_v * curr_ma) / 1000.0;
    let cycles = read_i64(&format!("{}/cycle_count", b), -1);
    let full_mah = read_i64(&format!("{}/charge_full", b), 0) / 1000;
    let design_mah = read_i64(&format!("{}/charge_full_design", b), 0) / 1000;
    let health_pct = if design_mah > 0 && full_mah > 0 {
        ((full_mah as f32 * 100.0) / design_mah as f32).min(100.0)
    } else {
        100.0
    };
    // Estimated remaining hours at current draw (when discharging > 0.5W)
    let rem_wh = (full_mah.max(5000) as f32 * 3.85 / 1000.0) * (cap as f32 / 100.0);
    let est_h = if status == "Discharging" && watts > 0.5 {
        rem_wh / watts
    } else {
        0.0
    };
    format!(
        "{{\"pct\":{},\"status\":{},\"health\":{},\"temp\":{:.1},\"volt\":{:.2},\"ma\":{:.0},\"watts\":{:.1},\"cycles\":{},\"full_mah\":{},\"design_mah\":{},\"health_pct\":{:.1},\"est_h\":{:.1}}}",
        cap,
        json_escape(&status),
        json_escape(&health),
        temp_c,
        volt_v,
        curr_ma,
        watts,
        cycles,
        full_mah,
        design_mah,
        health_pct,
        est_h
    )
}

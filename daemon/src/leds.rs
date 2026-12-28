use crate::governor::Telemetry;
use crate::sysfs::{get_setting, top_display_id, write_raw, LED_L, LED_R};
use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static FLASH_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

pub fn trigger_flash() {
    FLASH_UNTIL_MS.store(now_ms() + 450, Ordering::Relaxed);
}
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LEDF: [&str; 2] = [LED_L, LED_R];

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn parse_hex(s: Option<&String>, def: u32) -> u32 {
    s.and_then(|v| u32::from_str_radix(v.trim().trim_start_matches('#'), 16).ok())
        .map(|v| v & 0xFFFFFF)
        .unwrap_or(def)
}

fn hsv(mut h: f64) -> u32 {
    h = ((h % 360.0) + 360.0) % 360.0;
    let x = 1.0 - ((h / 60.0) % 2.0 - 1.0).abs();
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    ((r * 255.0).round() as u32) << 16
        | ((g * 255.0).round() as u32) << 8
        | ((b * 255.0).round() as u32)
}

fn lmix(a: u32, b: u32, f: f64) -> u32 {
    let f = f.clamp(0.0, 1.0);
    let mut r = 0u32;
    for sh in [0, 8, 16] {
        let ca = ((a >> sh) & 255) as f64;
        let cb = ((b >> sh) & 255) as f64;
        let v = (ca + f * (cb - ca)).round().clamp(0.0, 255.0) as u32;
        r |= v << sh;
    }
    r
}

fn lscale(c: u32, f: f64) -> u32 {
    lmix(0, c, f)
}

fn wave(ms: u64, period_s: f64) -> f64 {
    let p_ms = (period_s * 1000.0).max(100.0);
    0.5 - 0.5 * (2.0 * PI * ((ms as f64) % p_ms) / p_ms).cos()
}

fn led_bri_val() -> f64 {
    let s = get_setting("system", "led_light_brightness_percent");
    s.parse::<f64>()
        .ok()
        .filter(|d| !d.is_nan() && *d >= 0.0)
        .map(|d| d.min(1.0))
        .unwrap_or(0.4)
}

fn led_sys_en() -> [bool; 2] {
    let s = get_setting("system", "joystick_light_enabled");
    if s.is_empty() {
        return [true, true];
    }
    let parts: Vec<&str> = s.split(',').collect();
    let e0 = parts.first().map(|x| x.trim() != "0").unwrap_or(true);
    let e1 = parts.get(1).map(|x| x.trim() != "0").unwrap_or(e0);
    [e0, e1]
}

fn read_sys_colors() -> ([u32; 2], [bool; 2], f64, String) {
    let en = led_sys_en();
    let bri = led_bri_val();
    let raw = get_setting("system", "joystick_led_light_picker_color");
    if raw.is_empty() {
        return ([0xFF8A33, 0xFF8A33], en, bri, "system".into());
    }
    let parts: Vec<&str> = raw.split(',').collect();
    let mut cols = [0u32; 2];
    let mut hex = [String::new(), String::new()];
    let mut any_on = false;
    for k in 0..2 {
        let cs = parts.get(k).or_else(|| parts.first()).copied().unwrap_or("ff8a33");
        let c = u32::from_str_radix(cs.trim().trim_start_matches('#'), 16)
            .map(|v| v & 0xFFFFFF)
            .unwrap_or(0xFF8A33);
        cols[k] = c;
        if en[k] {
            any_on = true;
            let r = (((c >> 16) & 255) as f64 * bri).min(255.0) as u8;
            let g = (((c >> 8) & 255) as f64 * bri).min(255.0) as u8;
            let b = ((c & 255) as f64 * bri).min(255.0) as u8;
            hex[k] = format!("{:02x}{:02x}{:02x}", r, g, b);
        } else {
            hex[k] = "000000".into();
        }
    }
    let shown = if any_on {
        format!("{},{}", hex[0], hex[1])
    } else {
        "off".into()
    };
    (cols, en, bri, shown)
}

fn restore_odin_color(shown: &Arc<Mutex<String>>) {
    let (cols, en, bri, sh_str) = read_sys_colors();
    for k in 0..2 {
        if en[k] {
            let r = (((cols[k] >> 16) & 255) as f64 * bri).min(255.0) as u8;
            let g = (((cols[k] >> 8) & 255) as f64 * bri).min(255.0) as u8;
            let b = ((cols[k] & 255) as f64 * bri).min(255.0) as u8;
            write_raw(&format!("{}brightness", LEDF[k]), &format!("1-{}:{}:{}", r, g, b));
        }
    }
    if let Ok(mut g) = shown.lock() {
        *g = sh_str;
    }
}

fn effective_mode<'a>(cfg: &'a BTreeMap<String, String>, tel: &Telemetry) -> &'a str {
    let base = cfg.get("led_mode").map(|s| s.as_str()).unwrap_or("ambient");
    if !tel.pkg.is_empty() {
        if let Some(gm) = cfg.get("led_game") {
            if gm != "same" && !gm.is_empty() {
                return gm.as_str();
            }
        }
    }
    base
}

fn amb_half(buf: &[u8], w: usize, h: usize, x0: usize, x1: usize) -> u32 {
    let mut sr = 0.0f64;
    let mut sg = 0.0f64;
    let mut sb = 0.0f64;
    let mut sw = 0.0f64;
    let mut ar = 0.0f64;
    let mut ag = 0.0f64;
    let mut ab = 0.0f64;
    let mut lit = 0.0f64;

    let nx = 16usize;
    let ny = 18usize;
    let span_x = x1.saturating_sub(x0).max(1);
    for gy in 0..ny {
        let y = ((gy * h) / ny).min(h - 1);
        for gx in 0..nx {
            let x = (x0 + (gx * span_x) / nx).min(w - 1);
            let off = 16 + (y * w + x) * 4;
            if off + 3 >= buf.len() {
                continue;
            }
            let r = buf[off] as f64;
            let g = buf[off + 1] as f64;
            let b = buf[off + 2] as f64;
            let mx = r.max(g).max(b);
            if mx < 64.0 {
                continue;
            }
            let mn = r.min(g).min(b);
            let sat = (mx - mn) / mx;
            let wt = sat * sat * sat;
            sr += r * wt;
            sg += g * wt;
            sb += b * wt;
            sw += wt;
            ar += r;
            ag += g;
            ab += b;
            lit += 1.0;
        }
    }

    if lit <= 0.0 {
        return 0;
    }
    let grey = {
        let gr = (ar / lit).clamp(0.0, 255.0);
        let gg = (ag / lit).clamp(0.0, 255.0);
        let gb = (ab / lit).clamp(0.0, 255.0);
        ((gr.round() as u32) << 16) | ((gg.round() as u32) << 8) | (gb.round() as u32)
    };
    if sw <= 0.0 {
        return grey;
    }
    let f = ((sw / lit - 0.002) / 0.015).clamp(0.0, 1.0);
    let mut cr = sr / sw;
    let mut cg = sg / sw;
    let mut cb = sb / sw;
    // Strip 85% of grey floor and normalize peak to 255 for vivid dark-OLED color
    let cmin = cr.min(cg).min(cb);
    let floor = cmin * 0.85;
    cr = (cr - floor).max(0.0);
    cg = (cg - floor).max(0.0);
    cb = (cb - floor).max(0.0);
    let cmax = cr.max(cg).max(cb);
    let vivid = if cmax > 1.0 {
        let sc = 255.0 / cmax;
        (((cr * sc).round().clamp(0.0, 255.0) as u32) << 16)
            | (((cg * sc).round().clamp(0.0, 255.0) as u32) << 8)
            | ((cb * sc).round().clamp(0.0, 255.0) as u32)
    } else {
        grey
    };
    lmix(grey, vivid, f)
}

fn spawn_ambient_sampler(
    cfg: Arc<Mutex<BTreeMap<String, String>>>,
    tel: Arc<Mutex<Telemetry>>,
    exclusive: Arc<AtomicBool>,
    amb_cols: Arc<Mutex<[u32; 2]>>,
) {
    std::thread::Builder::new()
        .name("led-amb".into())
        .spawn(move || {
            let mut top_id = top_display_id();
            let mut id_at = Instant::now();
            loop {
                let c = cfg.lock().map(|g| g.clone()).unwrap_or_default();
                let t = tel.lock().map(|g| g.clone()).unwrap_or_default();
                let ex = exclusive.load(Ordering::Relaxed) && !t.legacy_thorgov;
                let mode = effective_mode(&c, &t);
                let hdr_on = crate::filters::current_hdr() == "auto";
                if !ex || !t.screen_on || (mode != "ambient" && !hdr_on) {
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
                if id_at.elapsed() >= Duration::from_secs(60) {
                    top_id = top_display_id();
                    id_at = Instant::now();
                }
                if let Ok(out) = Command::new("/system/bin/screencap")
                    .args(["-d", &top_id])
                    .output()
                {
                    let buf = &out.stdout;
                    if buf.len() >= 16 {
                        let w = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
                        let h = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
                        let fmt = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
                        if fmt == 1 && w >= 64 && h >= 64 && buf.len() >= 16 + w * h * 4 {
                            if mode == "ambient" {
                                let l = amb_half(buf, w, h, 0, w / 2);
                                let r = amb_half(buf, w, h, w / 2, w);
                                if let Ok(mut g) = amb_cols.lock() {
                                    *g = [l, r];
                                }
                            }
                            if hdr_on {
                                let lim = c.get("temp_limit").and_then(|s| s.parse().ok()).unwrap_or(85);
                                crate::filters::update_hdr_from_frame(buf, w, h, t.max_temp, lim);
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(if hdr_on { 350 } else { 1000 }));
            }
        })
        .ok();
}

fn mode_colors(
    m: &str,
    cfg: &BTreeMap<String, String>,
    tel: &Telemetry,
    ms: u64,
    amb: [u32; 2],
) -> [u32; 2] {
    let sp = cfg
        .get("led_speed")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(5.0)
        .clamp(1.0, 10.0);
    let link = cfg.get("led_link").map(|s| s != "0").unwrap_or(true);
    let c1 = parse_hex(cfg.get("led_c1"), 0xFF8A33);
    let c2 = if link { c1 } else { parse_hex(cfg.get("led_c2"), c1) };
    match m {
        "breath" => {
            let f = 0.12 + 0.88 * wave(ms, 7.0 - 0.6 * sp);
            [lscale(c1, f), lscale(c2, f)]
        }
        "rainbow" => {
            let h = (ms as f64) / 1000.0 * 12.0 * sp;
            [hsv(h), hsv(if link { h } else { h + 180.0 })]
        }
        "cycle" => {
            let mut pal = vec![c1, parse_hex(cfg.get("led_c2"), c1)];
            for k in ["led_c3", "led_c4"] {
                if let Some(s) = cfg.get(k) {
                    if s != "none" && !s.is_empty() {
                        pal.push(parse_hex(Some(s), c1));
                    }
                }
            }
            let n = pal.len();
            let per = (6.5 - 0.5 * sp).max(0.5);
            let t = (ms as f64) / 1000.0 / per;
            let i = (t as usize) % n;
            let c = lmix(pal[i], pal[(i + 1) % n], ((t - t.floor()) * 2.5).min(1.0));
            [c, c]
        }
        "temp" => {
            let lim = cfg
                .get("temp_limit")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(85.0)
                .clamp(60.0, 85.0);
            let f = ((tel.max_temp as f64 - 40.0) / (lim - 40.0).max(5.0)).clamp(0.0, 1.0);
            let c = hsv(120.0 * (1.0 - f));
            [c, c]
        }
        "battery" => {
            let f = ((tel.bat_pct as f64 - 15.0) / 70.0).clamp(0.0, 1.0);
            let c = hsv(120.0 * f);
            [c, c]
        }
        "fps" => {
            if tel.fps > 1.0 && tel.target_fps > 0 {
                let r = tel.fps / tel.target_fps as f32;
                let c = if r >= 0.95 {
                    0x20FF60
                } else if r >= 0.80 {
                    0xFFCC10
                } else {
                    0xFF2218
                };
                [c, c]
            } else {
                let d = lscale(c1, 0.35);
                [d, d]
            }
        }
        "ambient" => amb,
        _ => [c1, c2],
    }
}

pub fn spawn(
    cfg: Arc<Mutex<BTreeMap<String, String>>>,
    tel: Arc<Mutex<Telemetry>>,
    exclusive: Arc<AtomicBool>,
    led_shown: Arc<Mutex<String>>,
) {
    let amb_cols = Arc::new(Mutex::new([0xFF8A33u32, 0xFF8A33u32]));
    spawn_ambient_sampler(
        Arc::clone(&cfg),
        Arc::clone(&tel),
        Arc::clone(&exclusive),
        Arc::clone(&amb_cols),
    );
    std::thread::Builder::new()
        .name("leds".into())
        .spawn(move || {
            let mut amb_on = false;
            let mut led_dark = false;
            let mut was_show = false;
            let mut cur = [[0.0f32; 3]; 2];
            let mut last_w = [[-1i32; 3]; 2];
            let mut led_fds: [Option<std::fs::File>; 2] = [None, None];
            let mut bri = led_bri_val();
            let mut bri_at = Instant::now() - Duration::from_secs(10);
            let mut sys_at = Instant::now() - Duration::from_secs(10);
            let mut wrote_at = Instant::now() - Duration::from_secs(10);
            let mut rewrite_at: Option<Instant> = None;

            loop {
                let now = Instant::now();
                let ms = now_ms();
                let c = cfg.lock().map(|g| g.clone()).unwrap_or_default();
                let t = tel.lock().map(|g| g.clone()).unwrap_or_default();
                let ex = exclusive.load(Ordering::Relaxed) && !t.legacy_thorgov;

                if !ex {
                    // Passive mode: only keep live sysLedShown accurate for Preview UI
                    if now.duration_since(sys_at) > Duration::from_secs(2) {
                        sys_at = now;
                        let (_, _, _, sh_str) = read_sys_colors();
                        if let Ok(mut g) = led_shown.lock() {
                            *g = sh_str;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }

                let show = crate::sysfs::screen_interactive();
                let woke = show && !was_show;
                was_show = show;
                let mode = effective_mode(&c, &t);

                let mut warn: Option<(u32, f64)> = None;
                if show {
                    let lim = c
                        .get("temp_limit")
                        .and_then(|s| s.parse::<i32>().ok())
                        .unwrap_or(85);
                    if ms < FLASH_UNTIL_MS.load(Ordering::Relaxed) {
                        warn = Some((0x34D399, 0.3));
                    } else if c.get("led_lowbatt").map(|s| s == "1").unwrap_or(false)
                        && t.bat_discharging
                        && t.bat_pct < 15
                    {
                        warn = Some((0xFF1A10, 1.4));
                    } else if c.get("led_heat").map(|s| s == "1").unwrap_or(false)
                        && t.max_temp >= lim - 2
                    {
                        warn = Some((0xFF7A00, 0.7));
                    } else if c.get("led_charge").map(|s| s == "1").unwrap_or(false)
                        && t.bat_charging
                    {
                        warn = Some((0x20FF50, 3.2));
                    }
                }

                let act = show && (warn.is_some() || mode != "system");
                if !act {
                    if amb_on {
                        amb_on = false;
                        if show {
                            if led_dark {
                                led_dark = false;
                                let en = led_sys_en();
                                for k in 0..2 {
                                    write_raw(&format!("{}enable", LEDF[k]), if en[k] { "1" } else { "0" });
                                }
                            }
                            restore_odin_color(&led_shown);
                        } else if !led_dark {
                            led_dark = true;
                            for f in &mut led_fds { *f = None; }
                            for d in &LEDF {
                                write_raw(&format!("{}enable", d), "0");
                            }
                            last_w = [[-1; 3]; 2];
                        }
                    } else if !show && !led_dark && mode != "system" {
                        led_dark = true;
                        for f in &mut led_fds { *f = None; }
                        for d in &LEDF {
                            write_raw(&format!("{}enable", d), "0");
                        }
                        last_w = [[-1; 3]; 2];
                    }
                    if now.duration_since(sys_at) > Duration::from_secs(2) || woke {
                        sys_at = now;
                        let (_, _, _, sh_str) = read_sys_colors();
                        if let Ok(mut g) = led_shown.lock() {
                            *g = if !show { "off".into() } else { sh_str };
                        }
                    }
                    std::thread::sleep(Duration::from_millis(400));
                    continue;
                }

                let mut bri_chg = false;
                if now.duration_since(bri_at) > Duration::from_millis(500) || woke {
                    bri_at = now;
                    let nb = led_bri_val();
                    if (nb - bri).abs() > 0.001 {
                        bri = nb;
                        bri_chg = true;
                        last_w = [[-1; 3]; 2];
                        rewrite_at = Some(now + Duration::from_millis(350));
                    }
                }
                if woke {
                    last_w = [[-1; 3]; 2];
                    rewrite_at = Some(now + Duration::from_millis(600));
                }

                if warn.is_none() && mode == "off" {
                    let due = rewrite_at.map(|r| now >= r).unwrap_or(false);
                    if !led_dark || woke || bri_chg || due {
                        for f in &LEDF {
                            write_raw(&format!("{}enable", f), "0");
                        }
                        led_dark = true;
                        if due {
                            rewrite_at = None;
                        }
                    }
                    amb_on = true;
                    if let Ok(mut g) = led_shown.lock() {
                        *g = "off".into();
                    }
                    std::thread::sleep(Duration::from_millis(if rewrite_at.is_some() { 200 } else { 400 }));
                    continue;
                }

                let wake_dark = led_dark;
                let anim = warn.is_some() || matches!(mode, "breath" | "rainbow" | "cycle");
                if !wake_dark && !woke {
                    std::thread::sleep(Duration::from_millis(if anim { 66 } else { 200 }));
                }
                let cols = if let Some((wc, wp)) = warn {
                    let sc = lscale(wc, 0.15 + 0.85 * wave(ms, wp));
                    [sc, sc]
                } else {
                    let amb = amb_cols.lock().map(|g| *g).unwrap_or([0xFF8A33, 0xFF8A33]);
                    mode_colors(mode, &c, &t, ms, amb)
                };

                amb_on = true;
                let due = rewrite_at.map(|r| now >= r).unwrap_or(false);
                if due {
                    rewrite_at = None;
                }
                let force = wake_dark || woke || due || now.duration_since(wrote_at) > Duration::from_secs(5);
                let ease = if anim || wake_dark || woke { 1.0f32 } else { 0.35f32 };

                let mut hex_out = [String::new(), String::new()];
                let stick_en = led_sys_en();
                for k in 0..2 {
                    let tgt = [
                        ((cols[k] >> 16) & 255) as f32,
                        ((cols[k] >> 8) & 255) as f32,
                        (cols[k] & 255) as f32,
                    ];
                    let mut o = [0i32; 3];
                    let mut moved = false;
                    for j in 0..3 {
                        cur[k][j] += (tgt[j] - cur[k][j]) * ease;
                        o[j] = ((cur[k][j] as f64) * bri).round().clamp(0.0, 255.0) as i32;
                        if (o[j] - last_w[k][j]).abs() >= if anim { 1 } else { 2 } {
                            moved = true;
                        }
                    }
                    // Skip writing to a powered-off stick (avoids 13 failed I2C retries in kernel log per frame)
                    if !stick_en[k] && !wake_dark {
                        hex_out[k] = "000000".into();
                        continue;
                    }
                    if wake_dark {
                        write_raw(&format!("{}enable", LEDF[k]), "1");
                    }
                    if moved || force {
                        use std::io::Write;
                        if led_fds[k].is_none() {
                            led_fds[k] = std::fs::OpenOptions::new()
                                .write(true)
                                .open(format!("{}brightness", LEDF[k]))
                                .ok();
                        }
                        let payload = format!("1-{}:{}:{}", o[0], o[1], o[2]);
                        let wrote = if let Some(f) = led_fds[k].as_mut() {
                            f.write_all(payload.as_bytes()).is_ok()
                        } else {
                            false
                        };
                        if !wrote {
                            led_fds[k] = None;
                            write_raw(&format!("{}brightness", LEDF[k]), &payload);
                        }
                        last_w[k] = o;
                    }
                    let shown_o = if last_w[k][0] >= 0 { last_w[k] } else { o };
                    hex_out[k] = format!("{:02x}{:02x}{:02x}", shown_o[0], shown_o[1], shown_o[2]);
                }
                if wake_dark {
                    led_dark = false;
                }
                if force {
                    wrote_at = Instant::now();
                }
                if let Ok(mut g) = led_shown.lock() {
                    *g = format!("{},{}", hex_out[0], hex_out[1]);
                }
            }
        })
        .ok();
}

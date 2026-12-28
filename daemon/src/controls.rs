use crate::logbuf;
use crate::sysfs;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// Bitmask for Turbo buttons: A=1, B=2, X=4, Y=8, L1=16, R1=32
static TURBO_MASK: AtomicU32 = AtomicU32::new(0);
static GYRO_MODE: Mutex<String> = Mutex::new(String::new());
static GYRO_L2: AtomicBool = AtomicBool::new(false);

const TURBO_KEYS: [(u16, u32, &str); 6] = [
    (304, 1, "A"),   // BTN_SOUTH
    (305, 2, "B"),   // BTN_EAST
    (307, 4, "X"),   // BTN_NORTH
    (308, 8, "Y"),   // BTN_WEST
    (310, 16, "L1"), // BTN_TL
    (311, 32, "R1"), // BTN_TR
];

// Linux uinput ioctl constants (aarch64)
const UI_SET_EVBIT: u64 = 0x4004_5564;
const UI_SET_KEYBIT: u64 = 0x4004_5565;
const UI_SET_ABSBIT: u64 = 0x4004_5567;
const UI_DEV_CREATE: u64 = 0x5501;
const UI_DEV_DESTROY: u64 = 0x5502;
const UI_DEV_SETUP: u64 = 0x405c_5503;
const UI_ABS_SETUP: u64 = 0x401c_5504;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const EV_ABS: u16 = 3;
const REL_X: u16 = 0;
const REL_Y: u16 = 1;
const REL_HWHEEL: u16 = 6;
const REL_WHEEL: u16 = 8;
const BTN_LEFT: u16 = 272;
const BTN_RIGHT: u16 = 273;
const BTN_SELECT: u16 = 314;
const BTN_START: u16 = 315;
const BTN_THUMBL: u16 = 317;
const BTN_THUMBR: u16 = 318;
const ABS_RX: u16 = 3;
const ABS_RY: u16 = 4;
const UI_SET_RELBIT: u64 = 0x4004_5566;

static MOUSE_DEV: Mutex<Option<File>> = Mutex::new(None);

fn open_uinput_mouse() -> Option<File> {
    let f = OpenOptions::new().write(true).open("/dev/uinput").ok()?;
    let fd = f.as_raw_fd();
    unsafe {
        if ioctl(fd, UI_SET_EVBIT, EV_KEY as i32) < 0
            || ioctl(fd, UI_SET_EVBIT, EV_REL as i32) < 0
            || ioctl(fd, UI_SET_KEYBIT, BTN_LEFT as i32) < 0
            || ioctl(fd, UI_SET_KEYBIT, BTN_RIGHT as i32) < 0
            || ioctl(fd, UI_SET_RELBIT, REL_X as i32) < 0
            || ioctl(fd, UI_SET_RELBIT, REL_Y as i32) < 0
            || ioctl(fd, UI_SET_RELBIT, REL_WHEEL as i32) < 0
            || ioctl(fd, UI_SET_RELBIT, REL_HWHEEL as i32) < 0
        {
            return None;
        }
        let mut name = [0u8; 80];
        let label = b"ThorMouseRS";
        name[..label.len()].copy_from_slice(label);
        let setup = UinputSetup {
            id_bustype: 0x03,
            id_vendor: 0x18d1,
            id_product: 0x4e44,
            id_version: 1,
            name,
            ff_effects_max: 0,
        };
        if ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup) < 0 {
            return None;
        }
        if ioctl(fd, UI_DEV_CREATE) < 0 {
            return None;
        }
    }
    logbuf::log("controls: created /dev/uinput virtual mouse ThorMouseRS");
    Some(f)
}

pub fn mouse_move(dx: i32, dy: i32) {
    if let Ok(mut g) = MOUSE_DEV.lock() {
        if g.is_none() { *g = open_uinput_mouse(); }
        if let Some(ref mut f) = *g {
            if dx != 0 { let _ = f.write_all(&make_ev(EV_REL, REL_X, dx)); }
            if dy != 0 { let _ = f.write_all(&make_ev(EV_REL, REL_Y, dy)); }
            let _ = f.write_all(&make_ev(EV_SYN, 0, 0));
        }
    }
}

pub fn mouse_button(left: bool, down: bool) {
    if let Ok(mut g) = MOUSE_DEV.lock() {
        if g.is_none() { *g = open_uinput_mouse(); }
        if let Some(ref mut f) = *g {
            let code = if left { BTN_LEFT } else { BTN_RIGHT };
            let _ = f.write_all(&make_ev(EV_KEY, code, if down { 1 } else { 0 }));
            let _ = f.write_all(&make_ev(EV_SYN, 0, 0));
        }
    }
}

pub fn mouse_wheel(horizontal: bool, steps: i32) {
    if steps == 0 { return; }
    if let Ok(mut g) = MOUSE_DEV.lock() {
        if g.is_none() { *g = open_uinput_mouse(); }
        if let Some(ref mut f) = *g {
            let code = if horizontal { REL_HWHEEL } else { REL_WHEEL };
            let _ = f.write_all(&make_ev(EV_REL, code, steps));
            let _ = f.write_all(&make_ev(EV_SYN, 0, 0));
        }
    }
}

#[repr(C)]
struct InputAbsinfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
struct UinputAbsSetup {
    code: u16,
    pad: u16,
    absinfo: InputAbsinfo,
}

static GYRO_DEV: Mutex<Option<File>> = Mutex::new(None);

fn open_uinput_gyro() -> Option<File> {
    let f = OpenOptions::new().write(true).open("/dev/uinput").ok()?;
    let fd = f.as_raw_fd();
    unsafe {
        if ioctl(fd, UI_SET_EVBIT, EV_ABS as i32) < 0 {
            return None;
        }
        for code in [ABS_RX, ABS_RY] {
            if ioctl(fd, UI_SET_ABSBIT, code as i32) < 0 {
                return None;
            }
            let abs = UinputAbsSetup {
                code,
                pad: 0,
                absinfo: InputAbsinfo {
                    value: 0,
                    minimum: -32767,
                    maximum: 32767,
                    fuzz: 0,
                    flat: 128,
                    resolution: 0,
                },
            };
            if ioctl(fd, UI_ABS_SETUP, &abs as *const UinputAbsSetup) < 0 {
                return None;
            }
        }
        let mut name = [0u8; 80];
        let label = b"ThorGyroRS";
        name[..label.len()].copy_from_slice(label);
        let setup = UinputSetup {
            id_bustype: 0x03,
            id_vendor: 0x18d1,
            id_product: 0x4e43,
            id_version: 1,
            name,
            ff_effects_max: 0,
        };
        if ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup) < 0 {
            return None;
        }
        if ioctl(fd, UI_DEV_CREATE) < 0 {
            return None;
        }
    }
    logbuf::log("controls: created /dev/uinput device ThorGyroRS");
    Some(f)
}

pub fn set_gyro_stick(rx: i32, ry: i32) {
    let rx = rx.clamp(-32767, 32767);
    let ry = ry.clamp(-32767, 32767);
    if let Ok(mut g) = GYRO_DEV.lock() {
        if g.is_none() && (rx != 0 || ry != 0) {
            *g = open_uinput_gyro();
        }
        if let Some(ref mut f) = *g {
            let _ = f.write_all(&make_ev(EV_ABS, ABS_RX, rx));
            let _ = f.write_all(&make_ev(EV_ABS, ABS_RY, ry));
            let _ = f.write_all(&make_ev(EV_SYN, 0, 0));
        }
    }
}

#[repr(C)]
struct UinputSetup {
    id_bustype: u16,
    id_vendor: u16,
    id_product: u16,
    id_version: u16,
    name: [u8; 80],
    ff_effects_max: u32,
}

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

fn open_uinput_turbo() -> Option<File> {
    let f = OpenOptions::new().write(true).open("/dev/uinput").ok()?;
    let fd = f.as_raw_fd();
    unsafe {
        if ioctl(fd, UI_SET_EVBIT, 1i32) < 0 {
            return None;
        }
        for &(code, _, _) in &TURBO_KEYS {
            if ioctl(fd, UI_SET_KEYBIT, code as i32) < 0 {
                return None;
            }
        }
        let mut name = [0u8; 80];
        let label = b"ThorTurboRS";
        name[..label.len()].copy_from_slice(label);
        let setup = UinputSetup {
            id_bustype: 0x03, // BUS_USB
            id_vendor: 0x18d1,
            id_product: 0x4e42,
            id_version: 1,
            name,
            ff_effects_max: 0,
        };
        if ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup) < 0 {
            return None;
        }
        if ioctl(fd, UI_DEV_CREATE) < 0 {
            return None;
        }
    }
    logbuf::log("controls: created /dev/uinput device ThorTurboRS");
    Some(f)
}

pub fn set_turbo(csv: &str) -> Result<String, String> {
    let mut mask = 0u32;
    let mut names = Vec::new();
    for tok in csv.split(',') {
        let t = tok.trim().to_ascii_uppercase();
        if t.is_empty() || t == "OFF" || t == "NONE" {
            continue;
        }
        for &(_, bit, name) in &TURBO_KEYS {
            if t == name {
                mask |= bit;
                names.push(name);
            }
        }
    }
    TURBO_MASK.store(mask, Ordering::Relaxed);
    let msg = if names.is_empty() {
        "Turbo: Off".to_string()
    } else {
        format!("Turbo: {}", names.join(", "))
    };
    logbuf::log(&format!("controls: {}", msg));
    Ok(msg)
}

pub fn turbo_csv() -> String {
    let m = TURBO_MASK.load(Ordering::Relaxed);
    let mut out = Vec::new();
    for &(_, bit, name) in &TURBO_KEYS {
        if m & bit != 0 {
            out.push(name);
        }
    }
    out.join(",")
}

pub fn set_gyro(mode: &str) -> Result<String, String> {
    if !matches!(mode, "off" | "low" | "med" | "high") {
        return Err("gyro must be off, low, med, or high".into());
    }
    if let Ok(mut g) = GYRO_MODE.lock() {
        *g = mode.to_string();
    }
    if mode == "off" {
        if let Ok(mut dev) = GYRO_DEV.lock() {
            if let Some(f) = dev.take() {
                unsafe { ioctl(f.as_raw_fd(), UI_DEV_DESTROY); }
            }
        }
    }
    logbuf::log(&format!("controls: gyro aim -> {}", mode));
    Ok(format!("Gyro aim: {}", mode))
}

pub fn gyro_mode() -> String {
    let g = GYRO_MODE.lock().map(|s| s.clone()).unwrap_or_default();
    if g.is_empty() { "off".into() } else { g }
}

pub fn set_gyro_l2(on: bool) {
    GYRO_L2.store(on, Ordering::Relaxed);
}

pub fn gyro_l2() -> bool {
    GYRO_L2.load(Ordering::Relaxed)
}

fn find_gamepad() -> Option<String> {
    let entries = fs::read_dir("/sys/class/input").ok()?;
    for e in entries.flatten() {
        let fname = e.file_name().to_string_lossy().to_string();
        if !fname.starts_with("event") {
            continue;
        }
        if let Ok(n) = fs::read_to_string(e.path().join("device/name")) {
            let n = n.trim();
            if n.contains("Odin Controller") || n.contains("Thor Controller") {
                return Some(format!("/dev/input/{}", fname));
            }
        }
    }
    None
}

fn make_ev(ev_type: u16, code: u16, value: i32) -> [u8; 24] {
    let mut b = [0u8; 24];
    b[16..18].copy_from_slice(&ev_type.to_le_bytes());
    b[18..20].copy_from_slice(&code.to_le_bytes());
    b[20..24].copy_from_slice(&value.to_le_bytes());
    b
}

pub fn spawn(cfg: Arc<Mutex<BTreeMap<String, String>>>, exclusive: Arc<AtomicBool>) {
    // 1) Turbo & Chord Shortcut watcher (physical Odin Controller read -> isolated /dev/uinput injector)
    let cfg_chord = Arc::clone(&cfg);
    let ex_chord = Arc::clone(&exclusive);
    std::thread::Builder::new()
        .name("turbo".into())
        .spawn(move || {
            let held_mask = Arc::new(AtomicU32::new(0));
            let hm_inj = Arc::clone(&held_mask);

            std::thread::Builder::new()
                .name("turbo-inj".into())
                .spawn(move || {
                    let mut udev: Option<File> = None;
                    let mut pulse = false;
                    loop {
                        let m = TURBO_MASK.load(Ordering::Relaxed) & hm_inj.load(Ordering::Relaxed);
                        if m == 0 {
                            if pulse {
                                if let Some(ref mut f) = udev {
                                    for &(code, _, _) in &TURBO_KEYS {
                                        let _ = f.write_all(&make_ev(1, code, 0));
                                    }
                                    let _ = f.write_all(&make_ev(0, 0, 0));
                                }
                                pulse = false;
                            }
                            if TURBO_MASK.load(Ordering::Relaxed) == 0 {
                                if let Some(f) = udev.take() {
                                    unsafe { ioctl(f.as_raw_fd(), UI_DEV_DESTROY); }
                                }
                            }
                            std::thread::sleep(Duration::from_millis(60));
                            continue;
                        }
                        if udev.is_none() {
                            udev = open_uinput_turbo();
                        }
                        pulse = !pulse;
                        if let Some(ref mut f) = udev {
                            let v = if pulse { 1 } else { 0 };
                            for &(code, bit, _) in &TURBO_KEYS {
                                if m & bit != 0 {
                                    let _ = f.write_all(&make_ev(1, code, v));
                                }
                            }
                            let _ = f.write_all(&make_ev(0, 0, 0));
                        }
                        std::thread::sleep(Duration::from_millis(42));
                    }
                })
                .ok();

            let mut buf = [0u8; 24];
            loop {
                let Some(path) = find_gamepad() else {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                };
                let Ok(mut f) = File::open(&path) else {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                };
                logbuf::log(&format!("controls: watching {} for Turbo & Chords", path));
                let mut chord_mask = 0u32; // bit0=Select, bit1=Start, bit2=L3, bit3=R3
                let mut last_chord = std::time::Instant::now() - Duration::from_secs(10);
                loop {
                    if f.read_exact(&mut buf).is_err() {
                        std::thread::sleep(Duration::from_secs(2));
                        break;
                    }
                    let ev_type = u16::from_le_bytes([buf[16], buf[17]]);
                    if ev_type != 1 {
                        continue;
                    }
                    let code = u16::from_le_bytes([buf[18], buf[19]]);
                    let value = i32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]);
                    for &(kc, bit, _) in &TURBO_KEYS {
                        if kc == code {
                            if value == 1 {
                                held_mask.fetch_or(bit, Ordering::Relaxed);
                            } else if value == 0 {
                                held_mask.fetch_and(!bit, Ordering::Relaxed);
                            }
                        }
                    }
                    // Controller chord shortcuts (0% idle CPU on existing blocked evdev read)
                    let cbit = match code {
                        BTN_SELECT => 1u32,
                        BTN_START => 2u32,
                        BTN_THUMBL => 4u32,
                        BTN_THUMBR => 8u32,
                        _ => 0,
                    };
                    if cbit != 0 {
                        if value == 1 { chord_mask |= cbit; }
                        else if value == 0 { chord_mask &= !cbit; }
                        let on = ex_chord.load(Ordering::Relaxed)
                            && cfg_chord.lock().ok().and_then(|c| c.get("chord_shortcuts").cloned()).map(|v| v == "1").unwrap_or(true);
                        if on && last_chord.elapsed() >= Duration::from_millis(1500) {
                            if chord_mask == 3 {
                                last_chord = std::time::Instant::now();
                                std::thread::spawn(|| {
                                    let _ = crate::gallery::save_replay_clip("Chord");
                                    logbuf::log("chord: Select+Start -> save replay clip");
                                });
                            } else if chord_mask == 12 {
                                last_chord = std::time::Instant::now();
                                std::thread::spawn(|| {
                                    let msg = crate::ayn_btn::swap_screens();
                                    logbuf::log(&format!("chord: L3+R3 -> {}", msg));
                                });
                            }
                        }
                    }
                }
            }
        })
        .ok();

    // 2) Thor Keys IME Guard (every 15 s)
    std::thread::Builder::new()
        .name("ime-guard".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(15));
                if !exclusive.load(Ordering::Relaxed) || !sysfs::screen_interactive() {
                    continue;
                }
                let want = cfg
                    .lock()
                    .ok()
                    .and_then(|c| c.get("bottom_keys").cloned())
                    .map(|v| v == "1")
                    .unwrap_or(false);
                if want {
                    let cur = sysfs::get_setting("secure", "default_input_method");
                    if cur != "dev.thortuner.rs/.KeysIme" {
                        let _ = sysfs::sh("ime enable dev.thortuner.rs/.KeysIme >/dev/null 2>&1; ime set dev.thortuner.rs/.KeysIme >/dev/null 2>&1");
                        logbuf::log("ime-guard: reasserted Thor Keys RS");
                    }
                }
            }
        })
        .ok();
}

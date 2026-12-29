use crate::apps;
use crate::config;
use crate::dsp;
use crate::filters;
use crate::frosty;
use crate::gallery;
use crate::governor::{Overrides, Telemetry};
use crate::health;
use crate::history::{self, LearnedEntry};
use crate::logbuf;
use crate::sysfs::{self, json_escape};
use crate::themes;
use crate::tweaks;
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
#[cfg(any(target_os = "linux", target_os = "android"))]
use std::os::unix::io::AsRawFd;
#[cfg(any(target_os = "linux", target_os = "android"))]
use std::os::unix::net::{SocketAddr as UnixAddr, UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

type BgJob = Box<dyn FnOnce() + Send>;

fn theme_cfg_snapshot(state: &State) -> (String, bool, bool) {
    let g = state.cfg.lock().ok();
    let style = g
        .as_ref()
        .and_then(|m| m.get("theme_style"))
        .cloned()
        .unwrap_or_else(|| "amoled".into());
    let apply_sys = g
        .as_ref()
        .and_then(|m| m.get("theme_sys"))
        .map(|s| s != "0")
        .unwrap_or(true);
    let sync_led = g
        .as_ref()
        .and_then(|m| m.get("theme_sync_led"))
        .map(|s| s == "1")
        .unwrap_or(false);
    (style, apply_sys, sync_led)
}

fn sync_led_to_theme(state: &State, theme_name: &str) {
    if theme_name == "material" {
        return;
    }
    let hex = thor_core::theme::hex6(thor_core::theme::accent_color(theme_name));
    if let Ok(mut g) = state.cfg.lock() {
        g.insert("led_link".into(), "1".into());
        g.insert("led_c1".into(), hex.clone());
        g.insert("led_c2".into(), hex);
        let _ = config::save(&g);
    }
}

// Single serialized FIFO background worker for slow Android settings/cmd/Binder writes.
// IPC updates in-memory state immediately (<0.2 ms reply) while preserving strict write order.
fn run_bg(job: impl FnOnce() + Send + 'static) {
    static TX: OnceLock<Mutex<mpsc::Sender<BgJob>>> = OnceLock::new();
    let tx_mtx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<BgJob>();
        std::thread::Builder::new()
            .name("ipc-bg".into())
            .spawn(move || {
                while let Ok(f) = rx.recv() {
                    f();
                }
            })
            .ok();
        Mutex::new(tx)
    });
    if let Ok(g) = tx_mtx.lock() {
        let _ = g.send(Box::new(job));
    }
}

// Coalesced latest-wins background writer for Display 0 brightness slider drags.
fn schedule_bri_top(pct: i32) {
    static PENDING: AtomicI32 = AtomicI32::new(-1);
    static SIG: OnceLock<Arc<(Mutex<bool>, Condvar)>> = OnceLock::new();
    let pair = SIG.get_or_init(|| {
        let p = Arc::new((Mutex::new(false), Condvar::new()));
        let p_bg = Arc::clone(&p);
        std::thread::Builder::new()
            .name("bri-top".into())
            .spawn(move || loop {
                let (m, cv) = &*p_bg;
                let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
                while !*g && PENDING.load(Ordering::Acquire) < 0 {
                    g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                *g = false;
                drop(g);
                loop {
                    let v = PENDING.swap(-1, Ordering::AcqRel);
                    if v < 0 {
                        break;
                    }
                    sysfs::set_bri_top(v);
                }
            })
            .ok();
        p
    });
    PENDING.store(pct.clamp(0, 100), Ordering::Release);
    let mut g = pair.0.lock().unwrap_or_else(|e| e.into_inner());
    *g = true;
    pair.1.notify_one();
}

pub const LISTEN_ADDR: &str = "127.0.0.1:47319";
pub const UDS_NAME: &[u8] = b"thor_tuner_rs_v1";
const MAX_CLIENTS: usize = 16;
const BACKUP_PATH: &str = "/sdcard/Download/ThorTunerRS_backup.tar.gz";
const SOL_SOCKET: i32 = 1;
const SO_PEERCRED: i32 = 17;

#[repr(C)]
struct UCred {
    pid: i32,
    uid: u32,
    gid: u32,
}

extern "C" {
    fn getsockopt(sockfd: i32, level: i32, optname: i32, optval: *mut std::ffi::c_void, optlen: *mut u32) -> i32;
}

pub fn peercred_allowed(uid: u32, app_uid: Option<u32>) -> bool {
    uid == 0 || uid == 2000 || app_uid.is_some_and(|a| a > 0 && uid == a)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn uds_peer_uid(stream: &UnixStream) -> Option<u32> {
    let mut cred = UCred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut len = std::mem::size_of::<UCred>() as u32;
    let rc = unsafe {
        getsockopt(
            stream.as_raw_fd(),
            SOL_SOCKET,
            SO_PEERCRED,
            &mut cred as *mut UCred as *mut std::ffi::c_void,
            &mut len,
        )
    };
    if rc == 0 { Some(cred.uid) } else { None }
}

enum IpcStream {
    Tcp(TcpStream),
    #[cfg(any(target_os = "linux", target_os = "android"))]
    Unix(UnixStream),
}

impl IpcStream {
    fn try_clone(&self) -> io::Result<Self> {
        match self {
            IpcStream::Tcp(s) => Ok(IpcStream::Tcp(s.try_clone()?)),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => Ok(IpcStream::Unix(s.try_clone()?)),
        }
    }

    fn setup(&self) {
        match self {
            IpcStream::Tcp(s) => {
                let _ = s.set_nodelay(true);
                let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
                let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
            }
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => {
                let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
                let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
            }
        }
    }
}

impl Read for IpcStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            IpcStream::Tcp(s) => s.read(buf),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => s.read(buf),
        }
    }
}

impl Write for IpcStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            IpcStream::Tcp(s) => s.write(buf),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            IpcStream::Tcp(s) => s.flush(),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            IpcStream::Unix(s) => s.flush(),
        }
    }
}

static ACTIVE_CLIENTS: AtomicUsize = AtomicUsize::new(0);

struct ClientGuard;
impl Drop for ClientGuard {
    fn drop(&mut self) {
        ACTIVE_CLIENTS.fetch_sub(1, Ordering::Relaxed);
    }
}

pub struct State {
    pub token: String,
    pub cfg: Arc<Mutex<BTreeMap<String, String>>>,
    pub tel: Arc<Mutex<Telemetry>>,
    pub exclusive: Arc<AtomicBool>,
    pub learned: Arc<Mutex<BTreeMap<String, LearnedEntry>>>,
    pub ovr: Arc<Overrides>,
}

pub fn serve(listener: TcpListener, state: Arc<State>) {
    for stream in listener.incoming().flatten() {
        let cur = ACTIVE_CLIENTS.fetch_add(1, Ordering::Relaxed);
        if cur >= MAX_CLIENTS {
            ACTIVE_CLIENTS.fetch_sub(1, Ordering::Relaxed);
            drop(stream);
            continue;
        }
        let st = Arc::clone(&state);
        std::thread::spawn(move || {
            let _guard = ClientGuard;
            handle_client(IpcStream::Tcp(stream), st, false);
        });
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn spawn_uds(state: Arc<State>) {
    #[cfg(target_os = "linux")]
    use std::os::linux::net::SocketAddrExt;
    #[cfg(target_os = "android")]
    use std::os::android::net::SocketAddrExt;

    let Ok(addr) = UnixAddr::from_abstract_name(UDS_NAME) else {
        logbuf::log("uds: invalid abstract name");
        return;
    };
    let listener = match UnixListener::bind_addr(&addr) {
        Ok(l) => l,
        Err(e) => {
            logbuf::log(&format!("uds: bind failed ({}), TCP fallback active", e));
            return;
        }
    };
    logbuf::log("uds: listening on \\0thor_tuner_rs_v1 (SO_PEERCRED auth)");
    std::thread::Builder::new()
        .name("ipc-uds".into())
        .spawn(move || {
            let mut cached_app_uid = sysfs::pkg_uid("dev.thortuner.rs");
            for stream in listener.incoming().flatten() {
                let peer_uid = uds_peer_uid(&stream);
                let mut ok = peer_uid.is_some_and(|u| peercred_allowed(u, cached_app_uid));
                if !ok {
                    // Refresh app UID in case APK was uninstalled and reinstalled with a new UID
                    cached_app_uid = sysfs::pkg_uid("dev.thortuner.rs");
                    ok = peer_uid.is_some_and(|u| peercred_allowed(u, cached_app_uid));
                }
                if !ok {
                    logbuf::log(&format!("uds: rejected uid={:?}", peer_uid));
                    drop(stream);
                    continue;
                }
                let cur = ACTIVE_CLIENTS.fetch_add(1, Ordering::Relaxed);
                if cur >= MAX_CLIENTS {
                    ACTIVE_CLIENTS.fetch_sub(1, Ordering::Relaxed);
                    drop(stream);
                    continue;
                }
                let st = Arc::clone(&state);
                std::thread::spawn(move || {
                    let _guard = ClientGuard;
                    handle_client(IpcStream::Unix(stream), st, true);
                });
            }
        })
        .ok();
}

fn handle_client(stream: IpcStream, state: Arc<State>, peercred_ok: bool) {
    stream.setup();
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut authed = peercred_ok;
    let mut raw_buf = String::with_capacity(256);

    loop {
        raw_buf.clear();
        let cap: u64 = if authed { 8192 } else { 512 };
        let n = (&mut reader).take(cap).read_line(&mut raw_buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        if raw_buf.len() as u64 >= cap && !raw_buf.ends_with('\n') {
            // Bounded line-length guard against unbounded allocation DoS on loopback TCP
            break;
        }
        let line = raw_buf.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(4, ' ');
        let cmd = parts.next().unwrap_or("");
        if cmd == "AUTH" {
            if peercred_ok || parts.next().unwrap_or("") == state.token {
                authed = true;
                let tx = if peercred_ok { "uds" } else { "tcp" };
                let _ = writeln!(writer, "{{\"ok\":true,\"ver\":\"3.3.0-rs\",\"transport\":\"{}\"}}", tx);
                continue;
            }
            let _ = writeln!(writer, "{{\"ok\":false,\"err\":\"unauthorized\"}}");
            break;
        }
        if !authed {
            let _ = writeln!(writer, "{{\"ok\":false,\"err\":\"unauthorized\"}}");
            break;
        }

        let resp = match cmd {
            "PING" => "{\"ok\":true}".to_string(),
            "STATUS" => {
                let since_rev: Option<u64> = parts.next().and_then(|s| s.parse::<u64>().ok());
                build_status(&state, since_rev)
            }
            "BACKUP" => match config::backup_to(BACKUP_PATH) {
                Ok(msg) => {
                    logbuf::log(&msg);
                    format!("{{\"ok\":true,\"msg\":{},\"path\":{}}}", json_escape(&msg), json_escape(BACKUP_PATH))
                }
                Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
            },
            "RESTORE" => match config::restore_from(BACKUP_PATH) {
                Ok(msg) => {
                    let fresh = config::load();
                    if let Ok(mut g) = state.cfg.lock() {
                        *g = fresh.clone();
                    }
                    if let Ok(mut l) = state.learned.lock() {
                        *l = history::load_learned();
                    }
                    crate::game_prefs::reload();
                    themes::invalidate_cache();
                    state.ovr.dirty_slow.store(true, Ordering::Relaxed);
                    run_bg(move || tweaks::apply_boot_tweaks(&fresh));
                    logbuf::log(&msg);
                    format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                }
                Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
            },
            "HEALTH" => {
                let t = state.tel.lock().map(|g| g.clone()).unwrap_or_default();
                format!("{{\"ok\":true,\"items\":{}}}", health::report_json(&t))
            }
            "LOGS" => {
                let lines = logbuf::recent(120);
                let mut arr = String::from("[");
                for (i, l) in lines.iter().enumerate() {
                    if i > 0 {
                        arr.push(',');
                    }
                    arr.push_str(&json_escape(l));
                }
                arr.push(']');
                format!("{{\"ok\":true,\"lines\":{}}}", arr)
            }
            "SET" => {
                let k = parts.next().unwrap_or("");
                let v = parts.next().unwrap_or("");
                if !config::validate(k, v) {
                    format!("{{\"ok\":false,\"err\":{}}}", json_escape("bad value"))
                } else if k == "engine_mode" {
                    switch_engine_profile(&state, v)
                } else {
                    let save_res = {
                        let mut g = state.cfg.lock().unwrap_or_else(|e| e.into_inner());
                        if !g.contains_key(k) {
                            Err("unknown key".to_string())
                        } else {
                            g.insert(k.to_string(), v.to_string());
                            config::save(&g)
                        }
                    };
                    match save_res {
                        Ok(()) => {
                            if k == "speaker" {
                                let sp_on = v == "1";
                                let ex = state.exclusive.load(Ordering::Relaxed);
                                let ovr = Arc::clone(&state.ovr);
                                run_bg(move || {
                                    dsp::apply_speaker(sp_on, ex);
                                    ovr.dirty_slow.store(true, Ordering::Relaxed);
                                });
                            } else {
                                if k == "fan_profile" {
                                    state.ovr.fan_manual.store(-1, Ordering::Relaxed);
                                    if let Ok(mut t) = state.tel.lock() {
                                        t.fan_manual = -1;
                                    }
                                }
                                if k == "theme_style" || (k == "theme_sys" && v == "1") {
                                    let (style_v, sys_on, _) = theme_cfg_snapshot(&state);
                                    if sys_on {
                                        let cur_th = themes::current_theme();
                                        let _ = themes::apply_theme(&cur_th, &style_v, true);
                                    }
                                } else if k == "theme_sync_led" && v == "1" {
                                    sync_led_to_theme(&state, &themes::current_theme());
                                }
                                let ks = k.to_string();
                                let vs = v.to_string();
                                run_bg(move || tweaks::apply_key(&ks, &vs));
                            }
                            logbuf::log(&format!("set {}={}", k, v));
                            "{\"ok\":true}".to_string()
                        }
                        Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                    }
                }
            }
            "TAKEOVER" => {
                // Stop legacy watchdog loops first so nothing respawns ThorGov
                let w = sysfs::kill_matching(
                    &["tt.sh _gov", "tt.sh _dsploop", "tt.sh _sched", "tt.sh _ramloop"],
                    "-9",
                );
                // Gracefully terminate ThorGov first so shutdown hooks release clocks/overlays
                let mut g = sysfs::kill_matching(&["app_process / ThorGov"], "-15");
                std::thread::sleep(std::time::Duration::from_millis(450));
                if sysfs::process_running("app_process / ThorGov") {
                    g += sysfs::kill_matching(&["app_process / ThorGov"], "-9");
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
                let still_legacy = sysfs::process_running("app_process / ThorGov");
                state.exclusive.store(true, Ordering::Relaxed);
                if let Ok(mut t) = state.tel.lock() {
                    t.legacy_thorgov = still_legacy;
                    t.exclusive = !still_legacy;
                }
                logbuf::log(&format!(
                    "takeover: killed {} watchdogs, {} ThorGov (still_legacy={})",
                    w, g, still_legacy
                ));
                if still_legacy {
                    "{\"ok\":false,\"err\":\"ThorGov still running\"}".to_string()
                } else {
                    "{\"ok\":true,\"msg\":\"Rust engine active\"}".to_string()
                }
            }
            "ACTION" => {
                let act = parts.next().unwrap_or("");
                let cfg_snap = state.cfg.lock().map(|g| g.clone()).unwrap_or_default();
                let msg = tweaks::run_action(act, &cfg_snap);
                format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
            }
            "HISTORY" => {
                format!("{{\"ok\":true,\"sessions\":{}}}", history::load_sessions_json(60))
            }
            "SESSION_DETAIL" => {
                let id = parts.next().unwrap_or("");
                history::session_detail_json(id)
            }
            "HISTORY_CLEAR" => {
                history::clear_history();
                "{\"ok\":true,\"msg\":\"History cleared\"}".to_string()
            }
            "LEARNED" => {
                let g = state.learned.lock().map(|m| history::learned_json(&m)).unwrap_or_else(|_| "[]".into());
                format!("{{\"ok\":true,\"items\":{}}}", g)
            }
            "RELEARN" => {
                if let Ok(mut g) = state.learned.lock() {
                    g.clear();
                }
                let _ = std::fs::remove_file(history::RS_LEARN);
                logbuf::log("relearn: cleared learned clocks");
                "{\"ok\":true,\"msg\":\"Learned clocks reset\"}".to_string()
            }
            "SET_BOOT" => {
                let m = parts.next().unwrap_or("");
                match sysfs::set_boot_mode(m) {
                    Ok(msg) => {
                        if let Ok(mut b) = state.ovr.boot_hint.lock() {
                            *b = m.to_string();
                        }
                        if let Ok(mut t) = state.tel.lock() {
                            t.boot_mode = m.to_string();
                        }
                        logbuf::log(&msg);
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_HZ" => {
                let hz: i32 = parts.next().unwrap_or("120").parse().unwrap_or(120);
                let norm = if hz <= 60 { 60 } else { 120 };
                state.ovr.hz_hint.store(norm, Ordering::Relaxed);
                state.ovr.lock_hints(4000);
                if let Ok(mut t) = state.tel.lock() {
                    t.hz = norm;
                }
                run_bg(move || sysfs::set_hz(norm));
                logbuf::log(&format!("set refresh rate -> {} Hz", norm));
                format!("{{\"ok\":true,\"msg\":\"Refresh rate set to {} Hz\"}}", norm)
            }
            "SYS_GET" => format!("{{\"ok\":true,\"sys\":{}}}", themes::sys_get_json()),
            "SYS_SET" => {
                let k = parts.next().unwrap_or("");
                let v = parts.next().unwrap_or("");
                match themes::validate_sys(k, v) {
                    Ok(msg) => {
                        themes::record_pending_sys(k, v);
                        let ks = k.to_string();
                        let vs = v.to_string();
                        run_bg(move || {
                            let _ = themes::sys_set(&ks, &vs);
                        });
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "THEME_SET" => {
                let name = parts.next().unwrap_or("");
                let (style_v, apply_sys, sync_led) = theme_cfg_snapshot(&state);
                match themes::apply_theme(name, &style_v, apply_sys) {
                    Ok(msg) => {
                        let norm = themes::current_theme();
                        if let Ok(mut t) = state.tel.lock() {
                            t.theme = norm.clone();
                        }
                        if sync_led {
                            sync_led_to_theme(&state, &norm);
                        }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "DSP_PRESET" => {
                let p = parts.next().unwrap_or("std");
                match dsp::set_preset_cached(p) {
                    Ok(msg) => {
                        themes::invalidate_cache();
                        if let Ok(mut t) = state.tel.lock() {
                            t.dsp_preset = p.to_string();
                        }
                        let ps = p.to_string();
                        run_bg(move || dsp::persist_preset(&ps));
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "FROSTY_GET" => format!("{{\"ok\":true,\"fr\":{}}}", frosty::get_json()),
            "FROSTY_SET" => {
                let k = parts.next().unwrap_or("");
                let v = parts.next().unwrap_or("");
                match frosty::set_key(k, v) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "APPS_LIST" => format!("{{\"ok\":true,\"apps\":{}}}", apps::list_json()),
            "APPS_REMOVED" => format!("{{\"ok\":true,\"removed\":{}}}", apps::removed_json()),
            "APPS_REMOVE" => {
                let pkg = parts.next().unwrap_or("");
                match apps::remove_pkg(pkg) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "APPS_RESTORE" => {
                let pkg = parts.next().unwrap_or("");
                match apps::restore_pkg(pkg) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "APPS_FORGET" => {
                let pkg = parts.next().unwrap_or("");
                match apps::forget_pkg(pkg) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "APPS_BG" => {
                let pkg = parts.next().unwrap_or("");
                let allow = parts.next().unwrap_or("1") == "1";
                match apps::set_bg(pkg, allow) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "APPS_STOP" => {
                let pkg = parts.next().unwrap_or("");
                match apps::force_stop(pkg) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "DECK_APPS" => crate::deck::list_apps_json(),
            "DECK_OPEN" => {
                let comp = parts.next().unwrap_or("");
                match crate::deck::open_component(comp) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "DECK_URL" => {
                let url = parts.next().unwrap_or("");
                match crate::deck::open_url(url) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "DECK_GUIDE" => {
                let rest: Vec<&str> = parts.collect();
                let joined = rest.join(" ");
                let (game, extra) = if let Some((a, b)) = joined.split_once('|') {
                    (a.trim(), b.trim())
                } else {
                    (joined.trim(), "")
                };
                crate::deck::guide_json(game, extra)
            }
            "DECK_HIDE" => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&crate::deck::close_active(false))),
            "DECK_CLOSE" => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&crate::deck::close_active(true))),
            "DECK_PAD" => {
                let to_app = parts.next().unwrap_or("game") == "app";
                format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&crate::deck::set_pad_target(to_app)))
            }
            "SWAP_SCREENS" => {
                let msg = crate::ayn_btn::swap_screens();
                format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
            }
            "MOUSE_EV" => {
                let kind = parts.next().unwrap_or("");
                let a = parts.next().unwrap_or("0");
                let b = parts.next().unwrap_or("0");
                match kind {
                    "m" => crate::controls::mouse_move(a.parse().unwrap_or(0), b.parse().unwrap_or(0)),
                    "b" => crate::controls::mouse_button(a == "l", b == "1"),
                    "w" => crate::controls::mouse_wheel(a == "h", b.parse().unwrap_or(0)),
                    _ => {}
                }
                "{\"ok\":true}".to_string()
            }
            "DECK_BACK" => {
                crate::deck::go_back();
                "{\"ok\":true}".to_string()
            }
            "VIEWS_GET" => {
                let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                let k = parts.next().unwrap_or(&pkg);
                crate::views::get_json(k)
            }
            "VIEWS_SET" => {
                let spec = parts.next().unwrap_or("");
                let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                match crate::views::set_views(&pkg, spec) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "GALLERY_LIST" => format!("{{\"ok\":true,\"items\":{}}}", gallery::list_json()),
            "SCREENSHOT" => {
                let game_name = state
                    .tel
                    .lock()
                    .map(|t| t.game_name.clone())
                    .unwrap_or_default();
                match gallery::take_screenshot(&game_name) {
                    Ok(path) => format!("{{\"ok\":true,\"msg\":\"Screenshot saved\",\"path\":{}}}", json_escape(&path)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "GALLERY_DEL" => {
                let path = line.split_once(' ').map(|x| x.1).unwrap_or("");
                match gallery::delete_file(path) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "OVERLAY_BLANK" => {
                let tok = state.token.clone();
                run_bg(move || {
                    let _ = std::process::Command::new("/system/bin/am")
                        .args([
                            "start-foreground-service", "--user", "0",
                            "-n", "dev.thortuner.rs/.OverlayService",
                            "-a", "BLANK_BOT", "--es", "tok", &tok,
                        ])
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                });
                "{\"ok\":true,\"msg\":\"Bottom screen toggled\"}".to_string()
            }
            "OVERLAY_BLANK_TOP" => {
                let tok = state.token.clone();
                run_bg(move || {
                    let _ = std::process::Command::new("/system/bin/am")
                        .args([
                            "start-foreground-service", "--user", "0",
                            "-n", "dev.thortuner.rs/.OverlayService",
                            "-a", "BLANK_TOP", "--es", "tok", &tok,
                        ])
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                });
                "{\"ok\":true,\"msg\":\"Top screen toggled\"}".to_string()
            }
            "SET_BRI" => {
                let which = parts.next().unwrap_or("both");
                let pct: i32 = parts.next().unwrap_or("50").parse().unwrap_or(50).clamp(0, 100);
                match which {
                    "top" => {
                        state.ovr.bri_top_hint.store(pct, Ordering::Relaxed);
                        state.ovr.lock_hints(4000);
                        if let Ok(mut t) = state.tel.lock() {
                            t.bri_top = pct;
                        }
                        schedule_bri_top(pct);
                    }
                    "bot" => {
                        sysfs::set_bri_bot(pct);
                        if let Ok(mut t) = state.tel.lock() {
                            t.bri_bot = pct;
                        }
                    }
                    _ => {
                        sysfs::set_bri_bot(pct);
                        state.ovr.bri_top_hint.store(pct, Ordering::Relaxed);
                        state.ovr.lock_hints(4000);
                        if let Ok(mut t) = state.tel.lock() {
                            t.bri_top = pct;
                            t.bri_bot = pct;
                        }
                        schedule_bri_top(pct);
                    }
                }
                format!("{{\"ok\":true,\"msg\":\"Brightness {}%\"}}", pct)
            }
            "SET_FAN_MANUAL" => {
                let v = parts.next().unwrap_or("auto");
                if v == "auto" {
                    state.ovr.fan_manual.store(-1, Ordering::Relaxed);
                    if let Ok(mut t) = state.tel.lock() {
                        t.fan_manual = -1;
                    }
                    logbuf::log("fan: returned to Auto Rust PWM");
                    "{\"ok\":true,\"msg\":\"Fan: Auto\"}".to_string()
                } else if let Ok(p) = v.parse::<i32>() {
                    let p = p.clamp(0, 100);
                    state.ovr.fan_manual.store(p, Ordering::Relaxed);
                    if let Ok(mut t) = state.tel.lock() {
                        t.fan_manual = p;
                    }
                    logbuf::log(&format!("fan: manual {}%", p));
                    format!("{{\"ok\":true,\"msg\":\"Fan manual {}%\"}}", p)
                } else {
                    "{\"ok\":false,\"err\":\"bad fan value\"}".to_string()
                }
            }
            "SET_PERF" => {
                let m = parts.next().unwrap_or("auto");
                if matches!(m, "auto" | "cool" | "max" | "standard" | "performance" | "high") {
                    if let Ok(mut g) = state.ovr.perf_mode.lock() {
                        *g = m.to_string();
                    }
                    let (odin_code, sub) = match m {
                        "standard" => (0, "ayn"),
                        "performance" => (1, "ayn"),
                        "high" => (2, "ayn"),
                        "cool" => (0, "cool"),
                        "max" => (0, "max"),
                        _ => (0, "auto"),
                    };
                    if let Ok(mut c) = state.ovr.cpu_mode.lock() { *c = sub.to_string(); }
                    if let Ok(mut g) = state.ovr.gpu_mode.lock() { *g = sub.to_string(); }
                    if let Ok(mut t) = state.tel.lock() {
                        t.perf_mode = m.to_string();
                        t.cpu_mode = sub.to_string();
                        t.gpu_mode = sub.to_string();
                    }
                    run_bg(move || sysfs::set_odin_perf_mode(odin_code));
                    logbuf::log(&format!("perf profile -> {}", m));
                    format!("{{\"ok\":true,\"msg\":\"Performance: {}\"}}", m)
                } else {
                    "{\"ok\":false,\"err\":\"bad perf mode\"}".to_string()
                }
            }
            "SET_CPU_MODE" => {
                let m = parts.next().unwrap_or("auto");
                if matches!(m, "auto" | "cool" | "max" | "ayn") {
                    if let Ok(mut c) = state.ovr.cpu_mode.lock() { *c = m.to_string(); }
                    if let Ok(mut p) = state.ovr.perf_mode.lock() { *p = "auto".to_string(); }
                    if let Ok(mut t) = state.tel.lock() {
                        t.cpu_mode = m.to_string();
                        t.perf_mode = "auto".to_string();
                    }
                    logbuf::log(&format!("cpu mode -> {}", m));
                    format!("{{\"ok\":true,\"msg\":\"CPU: {}\"}}", m)
                } else {
                    "{\"ok\":false,\"err\":\"bad cpu mode\"}".to_string()
                }
            }
            "SET_GPU_MODE" => {
                let m = parts.next().unwrap_or("auto");
                if matches!(m, "auto" | "cool" | "max" | "ayn") {
                    if let Ok(mut g) = state.ovr.gpu_mode.lock() { *g = m.to_string(); }
                    if let Ok(mut p) = state.ovr.perf_mode.lock() { *p = "auto".to_string(); }
                    if let Ok(mut t) = state.tel.lock() {
                        t.gpu_mode = m.to_string();
                        t.perf_mode = "auto".to_string();
                    }
                    logbuf::log(&format!("gpu mode -> {}", m));
                    format!("{{\"ok\":true,\"msg\":\"GPU: {}\"}}", m)
                } else {
                    "{\"ok\":false,\"err\":\"bad gpu mode\"}".to_string()
                }
            }
            "SET_PAD" => {
                let m = parts.next().unwrap_or("auto");
                let code = match m {
                    "auto" => -1,
                    "xbox" => 0,
                    "nintendo" => 1,
                    "off" => 2,
                    _ => -99,
                };
                if code == -99 {
                    "{\"ok\":false,\"err\":\"bad pad mode\"}".to_string()
                } else {
                    state.ovr.pad_override.store(code, Ordering::Relaxed);
                    if code >= 0 {
                        crate::game::pad_write(code);
                    }
                    if let Ok(mut t) = state.tel.lock() {
                        t.pad_ovr = code;
                        if code >= 0 {
                            t.pad_mode = code;
                        }
                    }
                    logbuf::log(&format!("pad override -> {}", m));
                    format!("{{\"ok\":true,\"msg\":\"Buttons: {}\"}}", m)
                }
            }
            "PAUSE_GAME" => {
                let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                if pkg.is_empty() {
                    "{\"ok\":false,\"err\":\"No active game\"}".to_string()
                } else {
                    let was = state.ovr.game_paused.load(Ordering::Relaxed);
                    let sig = if was { "-CONT" } else { "-STOP" };
                    if crate::game::is_droiddeck_pkg(&pkg) {
                        let _ = sysfs::kill_matching(&[".exe", "wine", "gamescope"], sig);
                    } else {
                        let _ = sysfs::kill_matching(&[&pkg], sig);
                    }
                    state.ovr.game_paused.store(!was, Ordering::Relaxed);
                    logbuf::log(&format!("game {}: {}", if was { "resumed" } else { "paused" }, pkg));
                    format!("{{\"ok\":true,\"msg\":\"{}\"}}", if was { "Resumed" } else { "Paused" })
                }
            }
            "CLOSE_GAME" => {
                let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                if pkg.is_empty() {
                    "{\"ok\":false,\"err\":\"No active game\"}".to_string()
                } else {
                    if state.ovr.game_paused.swap(false, Ordering::Relaxed) {
                        let _ = sysfs::kill_matching(&[&pkg, "wine", "gamescope"], "-CONT");
                    }
                    let pkg_bg = pkg.clone();
                    run_bg(move || {
                        let _ = sysfs::sh(&format!("am force-stop '{}' >/dev/null 2>&1", pkg_bg));
                    });
                    logbuf::log(&format!("closed game: {}", pkg));
                    format!("{{\"ok\":true,\"msg\":\"Closed {}\"}}", pkg)
                }
            }
            "TOGGLE_RADIO" => {
                let k = parts.next().unwrap_or("");
                if k != "wifi" && k != "bt" {
                    "{\"ok\":false,\"err\":\"radio must be wifi or bt\"}".to_string()
                } else {
                    let next = if let Ok(mut t) = state.tel.lock() {
                        if k == "wifi" {
                            t.wifi_on = !t.wifi_on;
                            state.ovr.wifi_hint.store(if t.wifi_on { 1 } else { 0 }, Ordering::Relaxed);
                            t.wifi_on
                        } else {
                            t.bt_on = !t.bt_on;
                            state.ovr.bt_hint.store(if t.bt_on { 1 } else { 0 }, Ordering::Relaxed);
                            t.bt_on
                        }
                    } else {
                        false
                    };
                    state.ovr.lock_hints(5000);
                    let ks = k.to_string();
                    run_bg(move || sysfs::set_radio(&ks, next));
                    let msg = match (k, next) {
                        ("wifi", true) => "Wi-Fi on",
                        ("wifi", false) => "Wi-Fi off",
                        (_, true) => "Bluetooth on",
                        (_, false) => "Bluetooth off",
                    };
                    logbuf::log(&format!("radio: {}", msg));
                    format!("{{\"ok\":true,\"msg\":{}}}", json_escape(msg))
                }
            }
            "TOGGLE_DIRECT_PWR" => {
                let next = if let Ok(mut t) = state.tel.lock() {
                    t.direct_power = !t.direct_power;
                    t.direct_power
                } else {
                    false
                };
                state.ovr.direct_pwr_hint.store(if next { 1 } else { 0 }, Ordering::Relaxed);
                state.ovr.lock_hints(4000);
                themes::record_pending_sys("direct_pwr", if next { "1" } else { "0" });
                run_bg(move || {
                    sysfs::put_setting("system", "is_charging_separation", if next { "1" } else { "0" });
                    let _ = sysfs::write_raw("/sys/class/qcom-battery/usb_charge_now", if next { "0" } else { "1" });
                });
                let msg = if next { "Direct Power: On" } else { "Direct Power: Off" };
                logbuf::log(msg);
                format!("{{\"ok\":true,\"msg\":{}}}", json_escape(msg))
            }
            "TOGGLE_VIB" => {
                let next = if let Ok(mut t) = state.tel.lock() {
                    t.vib_on = !t.vib_on;
                    t.vib_on
                } else {
                    true
                };
                state.ovr.vib_hint.store(if next { 1 } else { 0 }, Ordering::Relaxed);
                state.ovr.lock_hints(4000);
                themes::record_pending_sys("haptic", if next { "1" } else { "0" });
                run_bg(move || {
                    let v = if next { "1" } else { "0" };
                    sysfs::put_setting("system", "haptic_feedback_enabled", v);
                    sysfs::put_setting("system", "vibrate_on", v);
                });
                let msg = if next { "Vibration: On" } else { "Vibration: Off" };
                logbuf::log(msg);
                format!("{{\"ok\":true,\"msg\":{}}}", json_escape(msg))
            }
            "TOGGLE_FOCUS_LOCK" => {
                let next_mode = if let Ok(mut t) = state.tel.lock() {
                    let n = (t.focus_lock_mode + 1) % 3;
                    t.focus_lock_mode = n;
                    t.focus_lock = n != 0;
                    n
                } else {
                    0
                };
                let val_s = next_mode.to_string();
                state.ovr.focus_lock_hint.store(next_mode, Ordering::Relaxed);
                state.ovr.lock_hints(4000);
                themes::record_pending_sys("focus_lock", &val_s);
                let val_bg = val_s.clone();
                run_bg(move || {
                    sysfs::put_setting("system", "screen_focus_lock", &val_bg);
                });
                let msg = match next_mode {
                    1 => "Focus lock: Top screen",
                    2 => "Focus lock: Bottom screen",
                    _ => "Focus lock: Auto",
                };
                logbuf::log(msg);
                format!("{{\"ok\":true,\"msg\":{}}}", json_escape(msg))
            }
            "SET_ENGINE_PRESET" => {
                let preset = parts.next().unwrap_or("");
                if preset != "thor" && preset != "ayn" {
                    "{\"ok\":false,\"err\":\"preset must be thor or ayn\"}".to_string()
                } else {
                    switch_engine_profile(&state, preset)
                }
            }
            "SET_FILTER" => {
                let name = parts.next().unwrap_or("off");
                match filters::set_filter(name) {
                    Ok(msg) => {
                        if let Ok(mut t) = state.tel.lock() {
                            t.filter = name.to_string();
                        }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_HDR" => {
                let mode = parts.next().unwrap_or("off");
                match filters::set_hdr(mode) {
                    Ok(msg) => {
                        let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                        if !pkg.is_empty() { crate::game_prefs::set(&pkg, "hdr", mode); }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_REPLAY" => {
                let on = parts.next().unwrap_or("off") == "on";
                let gname = state.tel.lock().map(|t| t.game_name.clone()).unwrap_or_default();
                match gallery::set_replay(on, gname) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SAVE_CLIP" => {
                let gname = state.tel.lock().map(|t| t.game_name.clone()).unwrap_or_default();
                match gallery::save_replay_clip(&gname) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_SHOT_MODE" => {
                let mode = parts.next().unwrap_or("both");
                match gallery::set_shot_mode(mode) {
                    Ok(msg) => format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_SAT" => {
                let pct: i32 = parts.next().unwrap_or("100").parse().unwrap_or(100);
                match filters::set_saturation(pct) {
                    Ok(msg) => {
                        if let Ok(mut t) = state.tel.lock() {
                            t.sat = pct.clamp(50, 160);
                        }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_CROSSHAIR" => {
                let mode = parts.next().unwrap_or("off");
                match filters::set_crosshair(mode) {
                    Ok(msg) => {
                        if let Ok(mut t) = state.tel.lock() {
                            t.crosshair = mode.to_string();
                        }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_TURBO" => {
                let csv = parts.next().unwrap_or("off");
                match crate::controls::set_turbo(csv) {
                    Ok(msg) => {
                        let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                        if !pkg.is_empty() { crate::game_prefs::set(&pkg, "turbo", csv); }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_GYRO" => {
                let mode = parts.next().unwrap_or("off");
                match crate::controls::set_gyro(mode) {
                    Ok(msg) => {
                        let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                        if !pkg.is_empty() { crate::game_prefs::set(&pkg, "gyro", mode); }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_GYRO_L2" => {
                let on = parts.next().unwrap_or("0") == "1";
                crate::controls::set_gyro_l2(on);
                let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                if !pkg.is_empty() { crate::game_prefs::set(&pkg, "gyrol2", if on { "1" } else { "0" }); }
                format!("{{\"ok\":true,\"msg\":\"Gyro L2 hold: {}\"}}", if on { "On" } else { "Off" })
            }
            "GYRO_STICK" => {
                let rx: i32 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                let ry: i32 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                crate::controls::set_gyro_stick(rx, ry);
                "{\"ok\":true}".to_string()
            }
            "SET_POWER_LIMIT" => {
                let w: i32 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                let w = if w <= 0 { 0 } else { w.clamp(3, 15) };
                state.ovr.power_limit_w.store(w, Ordering::Relaxed);
                if let Ok(mut t) = state.tel.lock() {
                    t.power_limit_w = w;
                }
                logbuf::log(&format!("power limit -> {}W", w));
                format!(
                    "{{\"ok\":true,\"msg\":{}}}",
                    json_escape(&if w == 0 { "Power limit: Off".into() } else { format!("Power limit: {}W", w) })
                )
            }
            "SET_FPS_CAP" => {
                let cap: i32 = parts.next().unwrap_or("0").parse().unwrap_or(0);
                let cap = match cap {
                    30 | 40 | 60 | 120 => cap,
                    _ => 0,
                };
                state.ovr.fps_cap.store(cap, Ordering::Relaxed);
                if let Ok(mut g) = state.cfg.lock() {
                    let is_ayn = g.get("engine_mode").map(|s| s == "ayn").unwrap_or(false);
                    if cap > 0 {
                        g.insert("gov_hz".to_string(), "0".to_string());
                        let _ = config::save(&g);
                    } else if !is_ayn {
                        g.insert("gov_hz".to_string(), "1".to_string());
                        let _ = config::save(&g);
                    }
                }
                let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                let new_hz = match cap {
                    30 | 60 => 60,
                    40 | 120 => 120,
                    _ => 0,
                };
                if new_hz > 0 {
                    state.ovr.hz_hint.store(new_hz, Ordering::Relaxed);
                    state.ovr.lock_hints(4000);
                }
                if let Ok(mut t) = state.tel.lock() {
                    t.fps_cap = cap;
                    if new_hz > 0 {
                        t.hz = new_hz;
                    }
                }
                run_bg(move || {
                    if new_hz > 0 {
                        sysfs::set_hz(new_hz);
                    }
                    if !pkg.is_empty() {
                        let game_fps = if cap == 30 || cap == 40 { cap.to_string() } else { "disable".to_string() };
                        let _ = sysfs::sh(&format!("cmd game set --fps {} '{}' >/dev/null 2>&1", game_fps, pkg));
                    }
                });
                logbuf::log(&format!("fps cap -> {}", cap));
                format!(
                    "{{\"ok\":true,\"msg\":{}}}",
                    json_escape(&if cap == 0 { "Frame rate: Auto".into() } else { format!("Frame rate: {} fps", cap) })
                )
            }
            "RECORD_CLIP" => {
                let game_name = state
                    .tel
                    .lock()
                    .map(|t| t.game_name.clone())
                    .unwrap_or_default();
                match gallery::toggle_record_clip(&game_name) {
                    Ok(msg) => {
                        if let Ok(mut t) = state.tel.lock() {
                            t.recording = gallery::is_recording();
                        }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "BATTERY" => format!("{{\"ok\":true,\"bat\":{}}}", filters::battery_json()),
            "BATTERY_REPORT" => crate::battery::report_json(),
            "SCHED_STATUS" => format!("{{\"ok\":true,\"sched\":{}}}", crate::sched::status_json()),
            "APPS_NET" => {
                let pkg = parts.next().unwrap_or("");
                let allow = parts.next().unwrap_or("1") == "1";
                if let Some(uid) = sysfs::pkg_uid(pkg) {
                    let act = if allow { "remove" } else { "add" };
                    let _ = sysfs::sh(&format!("cmd netpolicy {} restrict-background-blacklist {} >/dev/null 2>&1", act, uid));
                    logbuf::log(&format!("apps: net {} for {} (uid={})", act, pkg, uid));
                    format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&format!("{}: bg data {}", pkg, if allow { "allowed" } else { "restricted" })))
                } else {
                    "{\"ok\":false,\"err\":\"unknown package\"}".to_string()
                }
            }
            "EXPORT_REPORT" => {
                let out_path = "/sdcard/Download/ThorTunerRS_report.txt";
                let mut report = String::new();
                report.push_str("=== Thor Tuner RS Diagnostic Report (3.3.0-rs) ===\n");
                let t = state.tel.lock().map(|g| g.clone()).unwrap_or_default();
                report.push_str(&format!("\n--- Health ---\n{}\n", health::report_json(&t)));
                report.push_str(&format!("\n--- Battery ---\n{}\n", crate::battery::report_json()));
                report.push_str(&format!("\n--- Config ---\n{:?}\n", state.cfg.lock().map(|g| g.clone()).unwrap_or_default()));
                report.push_str(&format!("\n--- Recent Logs ---\n{}\n", logbuf::recent(120).join("\n")));
                let crash = std::fs::read_to_string(crate::CRASH_LOG).unwrap_or_default();
                if !crash.is_empty() {
                    report.push_str(&format!("\n--- Crash Log ---\n{}\n", crash));
                }
                let scrubbed = scrub_pii(&report);
                match std::fs::write(out_path, scrubbed) {
                    Ok(()) => format!("{{\"ok\":true,\"path\":{},\"msg\":\"Saved scrubbed Download/ThorTunerRS_report.txt\"}}", json_escape(out_path)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e.to_string())),
                }
            }
            "REPAIR" => {
                let part = parts.next().unwrap_or("all");
                let cfg_snap = state.cfg.lock().map(|g| g.clone()).unwrap_or_default();
                if part == "all" || part == "kernel" {
                    tweaks::apply_boot_tweaks(&cfg_snap);
                }
                if part == "all" || part == "storage" {
                    gallery::grant_storage_force();
                }
                if part == "all" || part == "dsp" {
                    let sp = cfg_snap.get("speaker").map(|v| v == "1").unwrap_or(false);
                    dsp::apply_speaker(sp, state.exclusive.load(Ordering::Relaxed));
                }
                if part == "all" || part == "clocks" {
                    sysfs::gov_unpin_all();
                }
                logbuf::log(&format!("repair: {} done", part));
                format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&format!("Repaired: {}", part)))
            }
            "CRASHES" => {
                let txt = std::fs::read_to_string(crate::CRASH_LOG).unwrap_or_default();
                let tail: Vec<&str> = txt.lines().rev().take(80).collect::<Vec<_>>().into_iter().rev().collect();
                format!("{{\"ok\":true,\"log\":{}}}", json_escape(&tail.join("\n")))
            }
            "CRASHES_CLEAR" => {
                let _ = std::fs::remove_file(crate::CRASH_LOG);
                "{\"ok\":true,\"msg\":\"Crash log cleared\"}".to_string()
            }
            "GAME_PREFS_GET" => {
                let (gk, pkg) = state.tel.lock().map(|t| (t.pkg.clone(), t.pkg.clone())).unwrap_or_default();
                let arg = parts.next().unwrap_or(&gk);
                format!("{{\"ok\":true,\"prefs\":{}}}", crate::game_prefs::profile_json(arg, &pkg))
            }
            "GAME_PREFS_RESET" => {
                let pkg = parts.next().unwrap_or("");
                let target = if pkg.is_empty() {
                    state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default()
                } else {
                    pkg.to_string()
                };
                let n = crate::game_prefs::reset_game(&target);
                format!("{{\"ok\":true,\"removed\":{},\"msg\":\"Game profile reset\"}}", n)
            }
            "SET_RES" => {
                let scale = parts.next().unwrap_or("1.0");
                let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                match crate::game_prefs::set_render_res(&pkg, scale) {
                    Ok(msg) => {
                        if let Ok(mut r) = state.ovr.render_res.lock() { *r = scale.to_string(); }
                        crate::game_prefs::set(&pkg, "res", scale);
                        if let Ok(mut t) = state.tel.lock() { t.render_res = scale.to_string(); }
                        format!("{{\"ok\":true,\"msg\":{}}}", json_escape(&msg))
                    }
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "SET_HEAT_DIM" => {
                let on = parts.next().unwrap_or("1") == "1";
                state.ovr.auto_heat_dim.store(on, Ordering::Relaxed);
                let pkg = state.tel.lock().map(|t| t.pkg.clone()).unwrap_or_default();
                if !pkg.is_empty() { crate::game_prefs::set(&pkg, "bria", if on { "1" } else { "0" }); }
                if let Ok(mut t) = state.tel.lock() { t.auto_heat_dim = on; }
                format!("{{\"ok\":true,\"msg\":\"Auto heat dim: {}\"}}", if on { "On" } else { "Off" })
            }
            "LIST_NAMES" => format!("{{\"ok\":true,\"names\":{}}}", crate::lists::all_names_json()),
            "LIST_GET" => {
                let name = parts.next().unwrap_or("");
                match crate::lists::get_text(name) {
                    Ok(txt) => format!("{{\"ok\":true,\"name\":{},\"text\":{}}}", json_escape(name), json_escape(&txt)),
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            "LIST_SET" => {
                let name = parts.next().unwrap_or("");
                let rest: Vec<&str> = parts.collect();
                let payload = rest.join(" ");
                match crate::lists::set_text(name, &payload) {
                    Ok(j) => j,
                    Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
                }
            }
            _ => "{\"ok\":false,\"err\":\"unknown cmd\"}".to_string(),
        };

        if writeln!(writer, "{}", resp).is_err() {
            break;
        }
    }
}

fn build_status(state: &State, since_rev: Option<u64>) -> String {
    let t = state.tel.lock().map(|g| g.clone()).unwrap_or_default();
    let rev = config::rev();
    let cfg_field = if since_rev == Some(rev) {
        String::new()
    } else {
        let c = state.cfg.lock().map(|g| g.clone()).unwrap_or_default();
        let mut s = String::from(",\"cfg\":{");
        for (i, (k, v)) in c.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("{}:{}", json_escape(k), json_escape(v)));
        }
        s.push('}');
        s
    };

    format!(
        "{{\"ok\":true,\"cfg_rev\":{},\"boot_ms\":{},\"exclusive\":{},\"legacy_thorgov\":{},\"cpu_t\":{},\"gpu_t\":{},\"board_t\":{},\"max_t\":{},\"cpu_mhz\":[{},{},{}],\"cpu_max\":[{},{},{}],\"cpu_cap\":[{},{},{}],\"cpu_cap_err\":[{},{},{}],\"cpu_util\":[{},{},{}],\"gpu_mhz\":{},\"gpu_max\":{},\"gpu_busy\":{},\"gpu_cap_err\":{},\"ddr_mhz\":{},\"fan_pct\":{},\"fan_rpm\":{},\"bat_pct\":{},\"bat_t\":{},\"bat_w\":{:.1},\"bat_chg\":{},\"ram_used\":{},\"ram_avail\":{},\"ram_total\":{},\"swap_used\":{},\"psi\":{:.2},\"screen\":{},\"led\":{},\"free_gb\":{:.1},\"qdisc\":{},\"io\":{},\"clamped\":{},\"loading\":{},\"loading_why\":{},\"stalled\":{},\"auto_heat_dim\":{},\"render_res\":{},\"has_game_profile\":{},\"pkg\":{},\"game\":{},\"fps\":{:.1},\"target_fps\":{},\"hz\":{},\"bound\":{},\"boot_mode\":{},\"dsp\":{},\"dsp_preset\":{},\"theme\":{},\"bri_top\":{},\"bri_bot\":{},\"fan_manual\":{},\"pad_mode\":{},\"pad_ovr\":{},\"perf_mode\":{},\"cpu_mode\":{},\"gpu_mode\":{},\"game_paused\":{},\"wifi_on\":{},\"bt_on\":{},\"ft_avg\":{:.1},\"ft_worst\":{:.1},\"power_limit_w\":{},\"fps_cap\":{},\"filter\":{},\"hdr\":{},\"sat\":{},\"crosshair\":{},\"turbo\":{},\"gyro\":{},\"gyro_l2\":{},\"recording\":{},\"replay\":{},\"shot_both\":{},\"direct_power\":{},\"vib_on\":{},\"focus_lock\":{},\"focus_lock_mode\":{},\"net_kbps\":{:.1}{}}}",
        rev,
        t.boot_ms,
        t.exclusive,
        t.legacy_thorgov,
        t.cpu_temp,
        t.gpu_temp,
        t.board_temp,
        t.max_temp,
        t.cpu_mhz[0], t.cpu_mhz[1], t.cpu_mhz[2],
        t.cpu_max_mhz[0], t.cpu_max_mhz[1], t.cpu_max_mhz[2],
        t.cpu_cap_mhz[0], t.cpu_cap_mhz[1], t.cpu_cap_mhz[2],
        t.cpu_cap_err[0], t.cpu_cap_err[1], t.cpu_cap_err[2],
        t.cpu_util[0], t.cpu_util[1], t.cpu_util[2],
        t.gpu_mhz,
        t.gpu_max_mhz,
        t.gpu_busy,
        t.gpu_cap_err,
        t.ddr_mhz,
        t.fan_pct,
        t.fan_rpm,
        t.bat_pct,
        t.bat_temp,
        t.bat_watts,
        t.bat_charging,
        t.ram_used_mb,
        t.ram_avail_mb,
        t.ram_total_mb,
        t.swap_used_mb,
        t.psi,
        t.screen_on,
        json_escape(&t.led_shown),
        t.data_free_gb,
        json_escape(&t.qdisc),
        json_escape(&t.io_sched),
        t.thermal_clamped,
        t.loading,
        json_escape(&t.loading_why),
        t.stalled,
        t.auto_heat_dim,
        json_escape(&t.render_res),
        t.has_game_profile,
        json_escape(&t.pkg),
        json_escape(&t.game_name),
        t.fps,
        t.target_fps,
        t.hz,
        json_escape(&t.bound),
        json_escape(&t.boot_mode),
        t.dsp_running,
        json_escape(&t.dsp_preset),
        json_escape(&t.theme),
        t.bri_top,
        t.bri_bot,
        t.fan_manual,
        t.pad_mode,
        t.pad_ovr,
        json_escape(&t.perf_mode),
        json_escape(&t.cpu_mode),
        json_escape(&t.gpu_mode),
        t.game_paused,
        t.wifi_on,
        t.bt_on,
        t.ft_avg,
        t.ft_worst,
        t.power_limit_w,
        t.fps_cap,
        json_escape(&t.filter),
        json_escape(&crate::filters::current_hdr()),
        t.sat,
        json_escape(&t.crosshair),
        json_escape(&crate::controls::turbo_csv()),
        json_escape(&crate::controls::gyro_mode()),
        crate::controls::gyro_l2(),
        t.recording,
        crate::gallery::replay_enabled(),
        crate::gallery::shot_both(),
        t.direct_power,
        t.vib_on,
        t.focus_lock,
        t.focus_lock_mode,
        t.net_kbps,
        cfg_field
    )
}

fn switch_engine_profile(state: &State, preset: &str) -> String {
    let is_thor = preset != "ayn";
    let target = if is_thor { "thor" } else { "ayn" };
    let (res, bkeys, spk, ayn_dash) = {
        let mut g = state.cfg.lock().unwrap_or_else(|e| e.into_inner());
        let r = config::switch_profile(&mut g, target);
        let bk = g.get("bottom_keys").cloned().unwrap_or_else(|| if is_thor { "1" } else { "0" }.into());
        let sp = g.get("speaker").cloned().unwrap_or_else(|| "1".into());
        let ad = g.get("ayn_dash").cloned().unwrap_or_else(|| "1".into());
        (r, bk, sp, ad)
    };
    match res {
        Ok(()) => {
            let pm = if is_thor { "auto" } else { "standard" };
            let sub = if is_thor { "auto" } else { "ayn" };
            if let Ok(mut p) = state.ovr.perf_mode.lock() { *p = pm.into(); }
            if let Ok(mut c) = state.ovr.cpu_mode.lock() { *c = sub.into(); }
            if let Ok(mut g) = state.ovr.gpu_mode.lock() { *g = sub.into(); }
            state.ovr.fan_manual.store(-1, Ordering::Relaxed);
            if let Ok(mut t) = state.tel.lock() {
                t.perf_mode = pm.into();
                t.cpu_mode = sub.into();
                t.gpu_mode = sub.into();
                t.fan_manual = -1;
            }
            let ex = state.exclusive.load(Ordering::Relaxed);
            let ovr = Arc::clone(&state.ovr);
            run_bg(move || {
                sysfs::set_odin_perf_mode(0);
                tweaks::apply_key("bottom_keys", &bkeys);
                tweaks::apply_key("ayn_dash", &ayn_dash);
                dsp::apply_speaker(spk == "1", ex);
                sysfs::put_setting("system", "ime_show_on_second", if is_thor { "0" } else { "1" });
                sysfs::put_setting("system", "is_show_floatingIcon", if is_thor { "0" } else { "1" });
                ovr.dirty_slow.store(true, Ordering::Relaxed);
            });
            let msg = if is_thor {
                "Profile: Thor Tuner (saved settings restored)"
            } else {
                "Profile: AYN Thor Stock (saved settings restored)"
            };
            logbuf::log(msg);
            format!("{{\"ok\":true,\"msg\":{}}}", json_escape(msg))
        }
        Err(e) => format!("{{\"ok\":false,\"err\":{}}}", json_escape(&e)),
    }
}

/// Masks emails, IPv4 addresses, MAC addresses, and 9+ digit serial/phone numbers in exported reports.
pub fn scrub_pii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for tok in input.split_inclusive(|c: char| c.is_whitespace() || matches!(c, '=' | ',' | ';' | '"' | '\'' | '(' | ')' | '[' | ']')) {
        let end = tok.find(|c: char| c.is_whitespace() || matches!(c, '=' | ',' | ';' | '"' | '\'' | '(' | ')' | '[' | ']')).unwrap_or(tok.len());
        let (word, sep) = tok.split_at(end);
        let masked = if word.contains('@') && word.contains('.') {
            "<email>"
        } else if is_mac(word) {
            "<mac>"
        } else if is_ipv4(word) {
            "<ip>"
        } else if word.len() >= 9 && word.bytes().all(|b| b.is_ascii_digit()) {
            "<num>"
        } else {
            word
        };
        out.push_str(masked);
        out.push_str(sep);
    }
    out
}

fn is_mac(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 17
        && (0..6).all(|i| b[i * 3].is_ascii_hexdigit() && b[i * 3 + 1].is_ascii_hexdigit())
        && (0..5).all(|i| b[i * 3 + 2] == b':' || b[i * 3 + 2] == b'-')
}

fn is_ipv4(s: &str) -> bool {
    let mut cnt = 0;
    for part in s.split('.') {
        if part.is_empty() || part.len() > 3 || part.parse::<u8>().is_err() {
            return false;
        }
        cnt += 1;
    }
    cnt == 4
}

#[cfg(test)]
mod scrub_tests {
    use super::*;

    #[test]
    fn masks_emails_macs_ips_and_serials() {
        let s = scrub_pii("user=alex@test.com mac=aa:bb:cc:dd:ee:ff ip=192.168.1.22 sn=1234567890 ok");
        assert!(s.contains("<email>"));
        assert!(s.contains("<mac>"));
        assert!(s.contains("<ip>"));
        assert!(s.contains("<num>"));
        assert!(!s.contains("alex@test.com"));
        assert!(!s.contains("192.168.1.22"));
    }

    #[test]
    fn peercred_allows_root_shell_and_app_only() {
        assert!(peercred_allowed(0, Some(10123)));
        assert!(peercred_allowed(2000, Some(10123)));
        assert!(peercred_allowed(10123, Some(10123)));
        assert!(!peercred_allowed(10999, Some(10123)));
        assert!(!peercred_allowed(10123, None));
    }
}

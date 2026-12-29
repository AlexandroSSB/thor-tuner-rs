mod apps;
mod ayn_btn;
mod battery;
mod config;
mod controls;
mod deck;
mod dsp;
mod filters;
mod fps;
mod frosty;
mod gallery;
mod game;
mod game_prefs;
mod governor;
mod health;
mod history;
mod ipc;
mod leds;
mod lists;
mod logbuf;
mod replay_ring;
mod sched;
mod sleep;
mod sysfs;
mod themes;
mod tweaks;
mod views;

use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const PID_PATH: &str = "/data/thor_tuner_rs/daemon.pid";
const TOKEN_PATH: &str = "/data/thor_tuner_rs/token";
pub const CRASH_LOG: &str = "/data/thor_tuner_rs/crash.log";

extern "C" {
    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    fn _exit(status: i32) -> !;
}

static TERM_REQ: AtomicBool = AtomicBool::new(false);

extern "C" fn on_term_signal(sig: i32) {
    let _ = sig;
    // 100% async-signal-safe: never lock mutexes, allocate heap, or fork inside a signal handler.
    TERM_REQ.store(true, Ordering::Relaxed);
}

fn spawn_signal_unpinner() {
    std::thread::Builder::new()
        .name("sig-watch".into())
        .spawn(|| loop {
            if TERM_REQ.load(Ordering::Relaxed) {
                sysfs::gov_unpin_all();
                unsafe { _exit(0) };
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        })
        .ok();
}

fn install_crash_and_signal_hooks() {
    std::panic::set_hook(Box::new(|info| {
        let _ = fs::create_dir_all(config::DATA_DIR);
        if fs::metadata(CRASH_LOG).map(|m| m.len() > 262_144).unwrap_or(false) {
            let _ = fs::rename(CRASH_LOG, format!("{}.1", CRASH_LOG));
        }
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(CRASH_LOG) {
            let _ = writeln!(f, "=== {} panic (3.1.1-rs) ===\n{}\n", ts, info);
        }
        sysfs::gov_unpin_all();
    }));
    unsafe {
        signal(15, on_term_signal); // SIGTERM
        signal(2, on_term_signal);  // SIGINT
    }
}

fn main() {
    let t0 = Instant::now();
    sysfs::write_raw("/proc/self/oom_score_adj", "-1000");
    let _ = fs::create_dir_all(config::DATA_DIR);
    install_crash_and_signal_hooks();
    spawn_signal_unpinner();

    // Parse --token <tok> (or read existing token file)
    let mut token = String::new();
    let mut force_exclusive = false;
    let args: Vec<String> = env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--token" if i + 1 < args.len() => {
                token = args[i + 1].clone();
                i += 2;
            }
            "--exclusive" => {
                force_exclusive = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    if token.is_empty() {
        token = fs::read_to_string(TOKEN_PATH)
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "thortuner-local".to_string());
    } else {
        let _ = fs::write(TOKEN_PATH, &token);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = fs::metadata(TOKEN_PATH) {
            let mut p = m.permissions();
            p.set_mode(0o600);
            let _ = fs::set_permissions(TOKEN_PATH, p);
        }
    }

    // Bind IPC socket FIRST so UI connects in <10 ms while hardware init runs in parallel
    let listener = match TcpListener::bind(ipc::LISTEN_ADDR) {
        Ok(l) => l,
        Err(e) => {
            logbuf::log(&format!("bind {} failed: {}", ipc::LISTEN_ADDR, e));
            std::process::exit(1);
        }
    };
    let _ = fs::write(PID_PATH, std::process::id().to_string());

    let cfg_map = config::load();
    let cfg = Arc::new(Mutex::new(cfg_map.clone()));
    let tel = Arc::new(Mutex::new(governor::Telemetry::default()));
    let led_shown = Arc::new(Mutex::new("system".to_string()));
    let learned = Arc::new(Mutex::new(history::load_learned()));
    let ovr = Arc::new(governor::Overrides::new());

    // Auto-enable exclusive hardware ownership if legacy ThorGov isn't running
    let legacy_running = sysfs::process_running("app_process / ThorGov");
    let exclusive = Arc::new(AtomicBool::new(force_exclusive || !legacy_running));

    let boot_ms = t0.elapsed().as_millis() as u64;
    logbuf::log(&format!(
        "thortuner-d started in {} ms (exclusive={}, legacy_thorgov={})",
        boot_ms,
        force_exclusive || !legacy_running,
        legacy_running
    ));

    // Start subsystems in parallel
    governor::spawn(
        Arc::clone(&cfg),
        Arc::clone(&tel),
        Arc::clone(&exclusive),
        Arc::clone(&led_shown),
        Arc::clone(&learned),
        Arc::clone(&ovr),
        boot_ms,
        token.clone(),
    );
    leds::spawn(
        Arc::clone(&cfg),
        Arc::clone(&tel),
        Arc::clone(&exclusive),
        Arc::clone(&led_shown),
    );
    sleep::spawn(Arc::clone(&cfg), Arc::clone(&exclusive));
    sched::spawn(Arc::clone(&cfg), Arc::clone(&exclusive));
    controls::spawn(Arc::clone(&cfg), Arc::clone(&exclusive));
    dsp::spawn(Arc::clone(&cfg), Arc::clone(&exclusive));
    ayn_btn::spawn(
        Arc::clone(&cfg),
        Arc::clone(&tel),
        Arc::clone(&exclusive),
        token.clone(),
    );

    // Apply boot tweaks & grant app permissions asynchronously so IPC never blocks
    let boot_cfg = cfg_map;
    std::thread::spawn(move || {
        gallery::grant_storage();
        tweaks::apply_boot_tweaks(&boot_cfg);
        themes::restore_on_boot();
    });

    // Suppress unused warning when Ordering is used by signal/atomic paths
    let _ = Ordering::Relaxed;
    let state = Arc::new(ipc::State {
        token,
        cfg,
        tel,
        exclusive,
        learned,
        ovr,
    });
    #[cfg(any(target_os = "linux", target_os = "android"))]
    ipc::spawn_uds(Arc::clone(&state));
    ipc::serve(listener, state);
}

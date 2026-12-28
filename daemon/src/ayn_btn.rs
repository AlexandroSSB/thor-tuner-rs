use crate::governor::Telemetry;
use crate::logbuf;
use crate::sysfs;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const KEY_AYN: u16 = 194;
const KEY_HOME: u16 = 102;

static INJECTED_AT_MS: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn find_input_device(target_name: &str) -> Option<String> {
    let entries = fs::read_dir("/sys/class/input").ok()?;
    for e in entries.flatten() {
        let fname = e.file_name().to_string_lossy().to_string();
        if !fname.starts_with("event") {
            continue;
        }
        let name_path = e.path().join("device/name");
        if let Ok(n) = fs::read_to_string(name_path) {
            if n.trim() == target_name {
                return Some(format!("/dev/input/{}", fname));
            }
        }
    }
    None
}

fn make_input_event(ev_type: u16, code: u16, value: i32) -> [u8; 24] {
    let mut b = [0u8; 24];
    b[16..18].copy_from_slice(&ev_type.to_le_bytes());
    b[18..20].copy_from_slice(&code.to_le_bytes());
    b[20..24].copy_from_slice(&value.to_le_bytes());
    b
}

fn odin_dash_visible() -> bool {
    let out = sysfs::sh(
        "dumpsys window windows 2>/dev/null | grep -E 'com\\.odin\\.(dualscreen\\.assistant|gameassistant|settings)' -A 6",
    );
    let mut saw_odin = false;
    for line in out.lines() {
        if line.contains("com.odin.dualscreen.assistant")
            || line.contains("com.odin.gameassistant")
            || line.contains("com.odin.settings")
        {
            saw_odin = true;
        } else if saw_odin && line.contains("isVisible=true") {
            return true;
        } else if line.trim() == "--" {
            saw_odin = false;
        }
    }
    false
}

fn dismiss_odin_dash(dev_path: &str) {
    // Wait briefly to see if Odin's own dashboard popped up on Display 4
    let mut up = false;
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(150));
        if odin_dash_visible() {
            up = true;
            break;
        }
    }
    if !up {
        return;
    }
    std::thread::sleep(Duration::from_millis(200));
    if !odin_dash_visible() {
        return;
    }
    INJECTED_AT_MS.store(now_ms(), Ordering::SeqCst);
    if let Ok(mut f) = OpenOptions::new().write(true).open(dev_path) {
        let _ = f.write_all(&make_input_event(1, KEY_AYN, 1));
        let _ = f.write_all(&make_input_event(0, 0, 0));
        std::thread::sleep(Duration::from_millis(120));
        let _ = f.write_all(&make_input_event(1, KEY_AYN, 0));
        let _ = f.write_all(&make_input_event(0, 0, 0));
        logbuf::log("ayn-btn: dismissed Odin dashboard");
    }
}

pub fn spawn(
    cfg: Arc<Mutex<BTreeMap<String, String>>>,
    tel: Arc<Mutex<Telemetry>>,
    exclusive: Arc<AtomicBool>,
    token: String,
) {
    std::thread::Builder::new()
        .name("ayn-btn".into())
        .spawn(move || {
            let mut logged_path = String::new();
            let mut buf = [0u8; 24];
            let mut down_ev_ms: u64 = 0;

            loop {
                let Some(path) = find_input_device("gpio-keys") else {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                };
                let Ok(mut file) = File::open(&path) else {
                    std::thread::sleep(Duration::from_secs(5));
                    continue;
                };
                if logged_path != path {
                    logged_path = path.clone();
                    logbuf::log(&format!("ayn-btn: watching {} (gpio-keys)", path));
                }

                loop {
                    if file.read_exact(&mut buf).is_err() {
                        std::thread::sleep(Duration::from_secs(2));
                        break;
                    }
                    let ev_type = u16::from_le_bytes([buf[16], buf[17]]);
                    let code = u16::from_le_bytes([buf[18], buf[19]]);
                    let value = i32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]);
                    if ev_type != 1 || (code != KEY_AYN && code != KEY_HOME) {
                        continue;
                    }
                    let inj = INJECTED_AT_MS.load(Ordering::SeqCst);
                    if now_ms().saturating_sub(inj) < 1500 {
                        continue;
                    }
                    let sec = u64::from_le_bytes([
                        buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
                    ]);
                    let usec = u64::from_le_bytes([
                        buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15],
                    ]);
                    let ev_ms = sec.saturating_mul(1000).saturating_add(usec / 1000);

                    if value == 1 {
                        down_ev_ms = ev_ms;
                    } else if value == 0 && down_ev_ms > 0 {
                        let held = ev_ms.saturating_sub(down_ev_ms);
                        down_ev_ms = 0;
                        let ex = exclusive.load(Ordering::Relaxed);
                        let on = cfg
                            .lock()
                            .ok()
                            .and_then(|m| m.get("ayn_dash").cloned())
                            .map(|v| v == "1")
                            .unwrap_or(true);
                        let screen_on = tel.lock().map(|t| t.screen_on).unwrap_or(true);
                        if !ex || !on || !screen_on {
                            continue;
                        }
                        if classify_hold(held) == "swap" {
                            std::thread::spawn(|| {
                                let msg = swap_screens();
                                logbuf::log(&format!("ayn-btn hold: {}", msg));
                            });
                            continue;
                        }
                        logbuf::log("ayn-btn: toggling Thor Manager RS on Display 4");
                        let dev_copy = path.clone();
                        let tok_copy = token.clone();
                        std::thread::spawn(move || {
                            let _ = std::process::Command::new("/system/bin/am")
                                .args([
                                    "start-foreground-service",
                                    "--user",
                                    "0",
                                    "-n",
                                    "dev.thortuner.rs/.OverlayService",
                                    "-a",
                                    "HUD",
                                    "--es",
                                    "tok",
                                    &tok_copy,
                                ])
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .status();
                            dismiss_odin_dash(&dev_copy);
                        });
                    }
                }
            }
        })
        .ok();
}

/// Swaps the focused top-level task between Display 0 (top) and Display 4 (bottom).
pub fn swap_screens() -> String {
    let script = r#"
D0=$(dumpsys activity activities 2>/dev/null | awk '/Display #0/{f=1;next} /Display #/{f=0} f && /topResumedActivity|mResumedActivity/{print; exit}' | sed -n 's/.* t\([0-9]*\).*/\1/p')
D4=$(dumpsys activity activities 2>/dev/null | awk '/Display #4/{f=1;next} /Display #/{f=0} f && /topResumedActivity|mResumedActivity/{print; exit}' | sed -n 's/.* t\([0-9]*\).*/\1/p')
if [ -n "$D0" ] && [ -n "$D4" ]; then
  am display move-stack "$D0" 4 >/dev/null 2>&1 || cmd activity task move-task "$D0" 4 >/dev/null 2>&1 || true
  am display move-stack "$D4" 0 >/dev/null 2>&1 || cmd activity task move-task "$D4" 0 >/dev/null 2>&1 || true
  echo "Swapped D0#$D0 <-> D4#$D4"
elif [ -n "$D0" ]; then
  am display move-stack "$D0" 4 >/dev/null 2>&1 || cmd activity task move-task "$D0" 4 >/dev/null 2>&1 || true
  echo "Moved D0#$D0 -> D4"
elif [ -n "$D4" ]; then
  am display move-stack "$D4" 0 >/dev/null 2>&1 || cmd activity task move-task "$D4" 0 >/dev/null 2>&1 || true
  echo "Moved D4#$D4 -> D0"
else
  echo "No swappable tasks"
fi
"#;
    let out = crate::sysfs::sh(script);
    let msg = out.trim().to_string();
    logbuf::log(&format!("swap: {}", msg));
    if msg.is_empty() { "No swappable tasks".into() } else { msg }
}

pub fn classify_hold(held_ms: u64) -> &'static str {
    if held_ms >= 700 { "swap" } else { "toggle_panel" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_ayn_press_and_hold() {
        assert_eq!(classify_hold(120), "toggle_panel");
        assert_eq!(classify_hold(700), "swap");
        assert_eq!(classify_hold(1200), "swap");
    }
}

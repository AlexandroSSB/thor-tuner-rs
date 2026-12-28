use crate::logbuf;
use crate::sysfs::{self, json_escape, sh};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const SS_ROOT: &str = "/sdcard/Pictures/Screenshots";
const MV_ROOT: &str = "/sdcard/Movies";
static RECORDING: AtomicBool = AtomicBool::new(false);
static SHOT_BOTH: AtomicBool = AtomicBool::new(true);
static STORAGE_GRANTED: AtomicBool = AtomicBool::new(false);
static CLIP_PID: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);

pub fn is_recording() -> bool {
    RECORDING.load(Ordering::Relaxed)
}

pub fn replay_enabled() -> bool {
    crate::replay_ring::enabled()
}

pub fn shot_both() -> bool {
    SHOT_BOTH.load(Ordering::Relaxed)
}

pub fn set_shot_mode(mode: &str) -> Result<String, String> {
    let both = mode != "top";
    SHOT_BOTH.store(both, Ordering::Relaxed);
    Ok(if both { "Screenshots: Both screens".into() } else { "Screenshots: Top screen".into() })
}

// v6.2.1 security fix: only allow safe filenames in gallery directory
fn gal_name_safe(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    (l.ends_with(".png") || l.ends_with(".mp4") || l.ends_with(".h264") || l.ends_with(".jpg") || l.ends_with(".jpeg"))
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b'_' | b'(' | b')' | b'-'))
}

pub fn set_replay(on: bool, _game_name: String) -> Result<String, String> {
    if on {
        grant_storage();
    }
    crate::replay_ring::set_enabled(on, false)
}

pub fn save_replay_clip(game_name: &str) -> Result<String, String> {
    grant_storage();
    crate::replay_ring::save_clip(game_name)
}

pub fn toggle_record_clip(game_name: &str) -> Result<String, String> {
    if RECORDING.load(Ordering::Relaxed) {
        if let Ok(mut g) = CLIP_PID.lock() {
            if let Some(pid) = g.take() {
                let _ = sh(&format!("kill -2 {} >/dev/null 2>&1", pid));
            }
        }
        RECORDING.store(false, Ordering::Relaxed);
        logbuf::log("gallery: clip recording stopped");
        return Ok("Clip saved".into());
    }
    grant_storage();
    let folder = sanitize_folder(game_name);
    let dir = format!("{}/{}", MV_ROOT, folder);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = format!("{}/ThorTunerRS_{}.mp4", dir, ts);
    let top_id = sysfs::top_display_id();
    RECORDING.store(true, Ordering::Relaxed);
    let p_clone = path.clone();
    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new("/system/bin/screenrecord");
        cmd.args([
            "--display-id",
            &top_id,
            "--size",
            "1280x720",
            "--bit-rate",
            "8000000",
            "--time-limit",
            "20",
            &p_clone,
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        if let Ok(mut ch) = cmd.spawn() {
            if let Ok(mut g) = CLIP_PID.lock() {
                *g = Some(ch.id());
            }
            let _ = ch.wait();
            if let Ok(mut g) = CLIP_PID.lock() {
                *g = None;
            }
        }
        RECORDING.store(false, Ordering::Relaxed);
        let _ = sh(&format!(
            "am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d 'file://{}' >/dev/null 2>&1",
            p_clone
        ));
        logbuf::log(&format!("gallery: clip saved {}", p_clone));
    });
    logbuf::log(&format!("gallery: recording clip (20s) -> {}", path));
    Ok("Recording 20s clip...".into())
}

pub fn grant_storage() {
    if STORAGE_GRANTED.swap(true, Ordering::SeqCst) {
        return;
    }
    grant_storage_force();
}

pub fn grant_storage_force() {
    STORAGE_GRANTED.store(true, Ordering::SeqCst);
    let _ = sh(
        "pm grant dev.thortuner.rs android.permission.READ_EXTERNAL_STORAGE >/dev/null 2>&1; \
         appops set dev.thortuner.rs SYSTEM_ALERT_WINDOW allow >/dev/null 2>&1; \
         appops set dev.thortuner.rs RUN_IN_BACKGROUND allow >/dev/null 2>&1; \
         appops set dev.thortuner.rs RUN_ANY_IN_BACKGROUND allow >/dev/null 2>&1; \
         appops set dev.thortuner.rs START_FOREGROUND allow >/dev/null 2>&1; \
         dumpsys deviceidle whitelist +dev.thortuner.rs >/dev/null 2>&1; \
         am set-standby-bucket dev.thortuner.rs active >/dev/null 2>&1; \
         am set-inactive dev.thortuner.rs false >/dev/null 2>&1",
    );
}

fn is_media(name: &str) -> Option<bool> {
    let l = name.to_ascii_lowercase();
    if l.ends_with(".png") || l.ends_with(".jpg") || l.ends_with(".jpeg") {
        Some(false)
    } else if l.ends_with(".mp4") || l.ends_with(".h264") {
        Some(true)
    } else {
        None
    }
}

fn collect_dir(dir: &Path, depth: usize, out: &mut Vec<(u64, u64, String, String, String, bool)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p: PathBuf = e.path();
        if p.is_dir() && depth > 0 {
            collect_dir(&p, depth - 1, out);
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let Some(is_vid) = is_media(&name) else {
            continue;
        };
        let Ok(meta) = fs::metadata(&p) else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let kb = meta.len().div_ceil(1024);
        let folder = p
            .parent()
            .and_then(|pr| pr.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Screenshots")
            .to_string();
        out.push((
            mtime,
            kb,
            p.to_string_lossy().to_string(),
            name,
            folder,
            is_vid,
        ));
    }
}

pub fn list_json() -> String {
    grant_storage();
    let mut items = Vec::new();
    collect_dir(Path::new(SS_ROOT), 1, &mut items);
    collect_dir(Path::new(MV_ROOT), 0, &mut items);
    items.sort_by_key(|a| std::cmp::Reverse(a.0));
    items.truncate(80);

    let mut arr = String::from("[");
    for (i, (mtime, kb, path, name, folder, is_vid)) in items.iter().enumerate() {
        if i > 0 {
            arr.push(',');
        }
        arr.push_str(&format!(
            "{{\"path\":{},\"name\":{},\"folder\":{},\"size_kb\":{},\"mtime\":{},\"video\":{}}}",
            json_escape(path),
            json_escape(name),
            json_escape(folder),
            kb,
            mtime,
            is_vid
        ));
    }
    arr.push(']');
    arr
}

fn sanitize_folder(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    let t = cleaned.trim().replace(' ', "_");
    if t.is_empty() {
        "ThorTunerRS".to_string()
    } else {
        t
    }
}

pub fn take_screenshot(game_name: &str) -> Result<String, String> {
    grant_storage();
    let folder = sanitize_folder(game_name);
    let dir = format!("{}/{}", SS_ROOT, folder);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = format!("{}/ThorTunerRS_{}.png", dir, ts);
    let top_id = sysfs::top_display_id();
    let out = std::process::Command::new("/system/bin/screencap")
        .args(["-p", "-d", &top_id, &path])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() || !Path::new(&path).exists() {
        return Err("screencap failed".into());
    }
    let mut paths = vec![path.clone()];
    if SHOT_BOTH.load(Ordering::Relaxed) {
        let bot_id = sysfs::bot_display_id();
        let bpath = format!("{}/ThorTunerRS_{}_bot.png", dir, ts);
        if let Ok(bo) = std::process::Command::new("/system/bin/screencap")
            .args(["-p", "-d", &bot_id, &bpath])
            .output()
        {
            if bo.status.success() && Path::new(&bpath).exists() {
                paths.push(bpath);
            }
        }
    }
    std::thread::spawn(move || {
        for p in paths {
            let _ = sh(&format!(
                "am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d 'file://{}' >/dev/null 2>&1",
                p
            ));
        }
    });
    logbuf::log(&format!("gallery: screenshot {}", path));
    Ok(path)
}

pub fn delete_file(path: &str) -> Result<String, String> {
    let p = path.trim();
    let ok_prefix = p.starts_with("/sdcard/Pictures/Screenshots/")
        || p.starts_with("/sdcard/Movies/");
    let fname = Path::new(p).file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !ok_prefix || p.contains("..") || !gal_name_safe(fname) {
        return Err("bad path".into());
    }
    fs::remove_file(p).map_err(|e| e.to_string())?;
    let _ = sh(&format!(
        "am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d 'file://{}' >/dev/null 2>&1",
        p
    ));
    logbuf::log(&format!("gallery: deleted {}", p));
    Ok("Deleted".into())
}

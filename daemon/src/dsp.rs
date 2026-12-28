use crate::logbuf;
use crate::sysfs::{self, get_setting, put_setting};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DSP_DEX: &str = "/data/thor_tuner_rs/thordsp.dex";
const DSP_TMP_DEX: &str = "/data/local/tmp/thordsp_rs.dex";
const DSP_LOG: &str = "/data/local/tmp/thordsp_rs.log";
const WF_XML: &str = "/data/data/app.wayfinder/shared_prefs/thor_audio.xml";
const WF_BAK: &str = "/data/thor_tuner_rs/wayfinder_audio.bak";
static CACHED_PRESET: Mutex<String> = Mutex::new(String::new());
static DSP_RUN_CACHE: std::sync::OnceLock<Mutex<Option<(Instant, bool)>>> = std::sync::OnceLock::new();

pub fn invalidate_run_cache() {
    if let Some(c) = DSP_RUN_CACHE.get() {
        if let Ok(mut g) = c.lock() {
            *g = None;
        }
    }
}

pub fn dsp_running() -> bool {
    let cache = DSP_RUN_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(g) = cache.lock() {
        if let Some((at, val)) = *g {
            if at.elapsed() < Duration::from_secs(2) {
                return val;
            }
        }
    }
    let val = sysfs::process_running("app_process / ThorDsp");
    if let Ok(mut g) = cache.lock() {
        *g = Some((Instant::now(), val));
    }
    val
}

pub fn get_preset() -> String {
    if let Ok(g) = CACHED_PRESET.lock() {
        if !g.is_empty() {
            return g.clone();
        }
    }
    let p = get_setting("system", "thor_dsp_preset");
    let norm = match p.trim() {
        "bass" | "voice" | "night" => p.trim().to_string(),
        _ => "std".to_string(),
    };
    if let Ok(mut g) = CACHED_PRESET.lock() {
        *g = norm.clone();
    }
    norm
}

pub fn set_preset_cached(p: &str) -> Result<String, String> {
    if !matches!(p, "std" | "bass" | "voice" | "night") {
        return Err("preset must be std, bass, voice, or night".to_string());
    }
    if let Ok(mut g) = CACHED_PRESET.lock() {
        *g = p.to_string();
    }
    logbuf::log(&format!("dsp: preset -> {}", p));
    Ok(format!("Speaker DSP preset: {}", p))
}

pub fn persist_preset(p: &str) {
    put_setting("system", "thor_dsp_preset", p);
}

#[allow(dead_code)]
pub fn set_preset(p: &str) -> Result<String, String> {
    let msg = set_preset_cached(p)?;
    persist_preset(p);
    Ok(msg)
}

pub fn wayfinder_off() {
    let Ok(xml) = fs::read_to_string(WF_XML) else {
        return;
    };
    let conflict = xml.contains("\"speaker_eq\" value=\"true\"")
        || xml.contains("\"speaker_tune\" value=\"true\"")
        || (xml.contains("\"volume_boost\" value=\"")
            && !xml.contains("\"volume_boost\" value=\"0\""));
    if !conflict {
        return;
    }
    if !Path::new(WF_BAK).exists() {
        let _ = fs::write(WF_BAK, &xml);
    }
    let mut out = xml
        .replace("\"speaker_eq\" value=\"true\"", "\"speaker_eq\" value=\"false\"")
        .replace("\"speaker_tune\" value=\"true\"", "\"speaker_tune\" value=\"false\"");
    if let Some(pos) = out.find("\"volume_boost\" value=\"") {
        let start = pos + "\"volume_boost\" value=\"".len();
        if let Some(end_rel) = out[start..].find('"') {
            out.replace_range(start..start + end_rel, "0");
        }
    }
    // Write in-place to preserve inode/owner/SELinux label
    if fs::write(WF_XML, out).is_ok() {
        let _ = sysfs::kill_matching(&["app.wayfinder"], "-9");
        logbuf::log("dsp: disabled conflicting Wayfinder speaker EQ");
    }
}

pub fn wayfinder_restore() {
    if let (Ok(bak), true) = (fs::read_to_string(WF_BAK), Path::new(WF_XML).exists()) {
        if fs::write(WF_XML, bak).is_ok() {
            let _ = sysfs::kill_matching(&["app.wayfinder"], "-9");
            logbuf::log("dsp: restored Wayfinder speaker XML");
        }
    }
}

pub fn apply_speaker(on: bool, exclusive: bool) {
    if !exclusive {
        return;
    }
    if on {
        if sysfs::pkg_uid("james.dsp").is_some()
            || sysfs::pkg_uid("me.timschneeberger.rootlessjamesdsp").is_some()
        {
            logbuf::log("dsp: yielded to installed JamesDSP");
            return;
        }
        wayfinder_off();
        if !dsp_running()
            && Path::new(DSP_DEX).exists()
            && fs::copy(DSP_DEX, DSP_TMP_DEX).is_ok()
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(DSP_TMP_DEX) {
                let mut perms = meta.permissions();
                perms.set_mode(0o644);
                let _ = fs::set_permissions(DSP_TMP_DEX, perms);
            }
            let log_file = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(DSP_LOG)
                .ok();
            let mut cmd = std::process::Command::new("/system/bin/app_process");
            cmd.args(["/", "ThorDsp"])
                .env("CLASSPATH", DSP_TMP_DEX)
                .stdin(std::process::Stdio::null());
            if let Some(f) = log_file {
                if let Ok(f2) = f.try_clone() {
                    cmd.stdout(f).stderr(f2);
                } else {
                    cmd.stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null());
                }
            } else {
                cmd.stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
            }
            if let Ok(mut child) = cmd.spawn() {
                invalidate_run_cache();
                // Reap child off the dsp watcher thread so no zombie or blocking wait happens
                std::thread::spawn(move || {
                    let _ = child.wait();
                    invalidate_run_cache();
                });
                logbuf::log("dsp: ThorDsp started");
            }
        }
    } else if dsp_running() {
        let _ = sysfs::kill_matching(&["app_process / ThorDsp"], "-15");
        invalidate_run_cache();
        wayfinder_restore();
        logbuf::log("dsp: stopped");
    }
}

pub fn spawn(cfg: Arc<Mutex<BTreeMap<String, String>>>, exclusive: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("dsp".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            loop {
                let ex = exclusive.load(Ordering::Relaxed);
                let sp = cfg
                    .lock()
                    .map(|g| g.get("speaker").map(|v| v == "1").unwrap_or(false))
                    .unwrap_or(false);
                if ex {
                    if sp && !dsp_running() && Path::new(DSP_DEX).exists() {
                        apply_speaker(true, true);
                    } else if !sp && dsp_running() {
                        apply_speaker(false, true);
                    }
                }
                std::thread::sleep(Duration::from_secs(10));
            }
        })
        .ok();
}

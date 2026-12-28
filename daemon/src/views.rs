use crate::config;
use crate::logbuf;
use crate::sysfs::{self, json_escape};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

const VIEWS_PROP: &str = "/data/thor_tuner_rs/views.prop";
const VIEWS_DEX: &str = "/data/thor_tuner_rs/thorviews.dex";
const VIEWS_TMP_DEX: &str = "/data/local/tmp/thorviews_rs.dex";

static VIEWS_PROC: Mutex<Option<Child>> = Mutex::new(None);

pub fn preset_rects(name: &str) -> Option<&'static str> {
    match name {
        "topleft" => Some("0,0,500,500"),
        "topright" => Some("500,0,1000,500"),
        "bottomleft" => Some("0,500,500,1000"),
        "bottomright" => Some("500,500,1000,1000"),
        "center" => Some("250,250,750,750"),
        "full" => Some("0,0,1000,1000"),
        _ => None,
    }
}

fn load() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Ok(txt) = fs::read_to_string(VIEWS_PROP) {
        for l in txt.lines() {
            if let Some((k, v)) = l.trim().split_once('=') {
                m.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    m
}

fn save(m: &BTreeMap<String, String>) {
    let _ = fs::create_dir_all(config::DATA_DIR);
    let mut body = String::new();
    for (k, v) in m {
        body.push_str(&format!("{}={}\n", k, v));
    }
    let tmp = format!("{}.tmp", VIEWS_PROP);
    if fs::write(&tmp, body).is_ok() {
        let _ = fs::rename(&tmp, VIEWS_PROP);
    }
}

pub fn stop_live() {
    if let Ok(mut g) = VIEWS_PROC.lock() {
        if let Some(mut ch) = g.take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
    }
    let _ = sysfs::kill_matching(&["app_process / ThorViews"], "-9");
}

fn start_live(key: &str, spec: &str) -> Result<(), String> {
    stop_live();
    if !Path::new(VIEWS_DEX).exists() {
        return Err("thorviews.dex missing".into());
    }
    fs::copy(VIEWS_DEX, VIEWS_TMP_DEX).map_err(|e| e.to_string())?;
    if let Ok(meta) = fs::metadata(VIEWS_TMP_DEX) {
        let mut perms = meta.permissions();
        perms.set_mode(0o644);
        let _ = fs::set_permissions(VIEWS_TMP_DEX, perms);
    }
    let mut ch = Command::new("/system/bin/app_process")
        .arg("/")
        .arg("ThorViews")
        .arg("4")
        .arg(spec)
        .env("CLASSPATH", VIEWS_TMP_DEX)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(out) = ch.stdout.take() {
        let spec_cur = spec.to_string();
        let key_cur = key.to_string();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                let t = l.trim();
                if t == "cycle" {
                    let next = match spec_cur.as_str() {
                        "0,0,500,500" => "topright",
                        "500,0,1000,500" => "center",
                        "250,250,750,750" => "full",
                        "0,0,1000,1000" => "",
                        _ => "topleft",
                    };
                    let _ = set_views(&key_cur, next);
                    break;
                } else if !t.is_empty() {
                    logbuf::log(&format!("views: {}", t));
                }
            }
        });
    }
    if let Some(err) = ch.stderr.take() {
        std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                let t = l.trim();
                if !t.is_empty() {
                    logbuf::log(&format!("views[err]: {}", t));
                }
            }
        });
    }
    if let Ok(mut g) = VIEWS_PROC.lock() {
        *g = Some(ch);
    }
    logbuf::log(&format!("views: live mirrorDisplay started ({})", spec));
    Ok(())
}

pub fn is_live() -> bool {
    if let Ok(mut g) = VIEWS_PROC.lock() {
        if let Some(ch) = g.as_mut() {
            return ch.try_wait().ok().flatten().is_none();
        }
    }
    false
}

pub fn get_json(key: &str) -> String {
    let m = load();
    let k = if key.is_empty() { "default" } else { key };
    let spec = m.get(&format!("{}.views", k)).map(|s| s.as_str()).unwrap_or("");
    let mode = m.get(&format!("{}.mode", k)).map(|s| s.as_str()).unwrap_or("manager");
    format!(
        "{{\"ok\":true,\"key\":{},\"mode\":{},\"live\":{},\"views\":{}}}",
        json_escape(k),
        json_escape(mode),
        is_live(),
        json_escape(spec)
    )
}

pub fn set_views(key: &str, spec: &str) -> Result<String, String> {
    let k = if key.is_empty() { "default" } else { key };
    let resolved = preset_rects(spec).unwrap_or(spec);
    if !resolved.is_empty()
        && !resolved
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b',' | b';'))
    {
        return Err("invalid views spec (use preset or x0,y0,x1,y1;...)".into());
    }
    let mut m = load();
    if resolved.is_empty() {
        stop_live();
        m.remove(&format!("{}.views", k));
        m.insert(format!("{}.mode", k), "manager".into());
    } else {
        m.insert(format!("{}.views", k), resolved.to_string());
        m.insert(format!("{}.mode", k), "views".into());
        start_live(k, resolved)?;
    }
    save(&m);
    logbuf::log(&format!("views: {} -> {}", k, if resolved.is_empty() { "off" } else { resolved }));
    Ok(format!("Views: {}", if resolved.is_empty() { "off" } else { spec }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_rects_maps_all_presets() {
        assert_eq!(preset_rects("topleft"), Some("0,0,500,500"));
        assert_eq!(preset_rects("topright"), Some("500,0,1000,500"));
        assert_eq!(preset_rects("bottomleft"), Some("0,500,500,1000"));
        assert_eq!(preset_rects("bottomright"), Some("500,500,1000,1000"));
        assert_eq!(preset_rects("center"), Some("250,250,750,750"));
        assert_eq!(preset_rects("full"), Some("0,0,1000,1000"));
        assert_eq!(preset_rects("bad"), None);
    }
}

use crate::config;
use crate::logbuf;
use crate::sysfs::json_escape;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const VALID_LISTS: &[&str] = &[
    "gov_hz",
    "gov_handsoff",
    "gov_exclude",
    "bottom_keep",
    "ram_apps",
    "whitelist",
    "dexopt_exclude",
    "doze_whitelist",
    "doze_patches",
];

fn list_path(name: &str) -> Option<String> {
    if VALID_LISTS.contains(&name) {
        Some(format!("{}/{}.txt", config::DATA_DIR, name))
    } else {
        None
    }
}

fn default_lines(name: &str) -> &'static str {
    match name {
        "gov_exclude" => "com.android.systemui\nrip.moth.cocoonshell\ncom.android.launcher3\ncom.quiverlauncher.app\n",
        "bottom_keep" => "app.morphe.android.youtube\npsplay.grill.com\n",
        "ram_apps" => "com.droiddeck.launcher\napp.gamenative\ndev.igawa6.edenduo\norg.dolphinemu.dolphinemu\n",
        "whitelist" => "rip.moth.cocoonshell\napp.gamenative\ncom.quiverlauncher.app\napp.wayfinder\n",
        _ => "",
    }
}

pub fn get_text(name: &str) -> Result<String, String> {
    let p = list_path(name).ok_or_else(|| format!("unknown list: {}", name))?;
    if Path::new(&p).exists() {
        return fs::read_to_string(&p).map_err(|e| e.to_string());
    }
    let legacy = format!("/data/adb/thor_tuner/{}.txt", name);
    if Path::new(&legacy).exists() {
        return fs::read_to_string(&legacy).map_err(|e| e.to_string());
    }
    Ok(default_lines(name).to_string())
}

pub fn get_set(name: &str) -> BTreeSet<String> {
    get_text(name)
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.to_string())
        .collect()
}

pub fn get_hz_override(pkg: &str) -> Option<i32> {
    for line in get_text("gov_hz").unwrap_or_default().lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((p, hz_s)) = t.split_once('=') {
            if p.trim() == pkg {
                if let Ok(hz) = hz_s.trim().parse::<i32>() {
                    if hz == 60 || hz == 120 {
                        return Some(hz);
                    }
                }
            }
        }
    }
    None
}

pub fn set_text(name: &str, raw_b64_or_lines: &str) -> Result<String, String> {
    let p = list_path(name).ok_or_else(|| format!("unknown list: {}", name))?;
    let _ = fs::create_dir_all(config::DATA_DIR);
    // Support literal "\n" escapes from single-line IPC protocol
    let text = raw_b64_or_lines.replace("\\n", "\n");
    let mut cleaned = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('#') {
            cleaned.push_str(t);
            cleaned.push('\n');
            continue;
        }
        // Only allow safe package names or pkg=60|120
        let pkg = t.split('=').next().unwrap_or("");
        if pkg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
        {
            cleaned.push_str(t);
            cleaned.push('\n');
        }
    }
    let tmp = format!("{}.tmp", p);
    fs::write(&tmp, &cleaned).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &p).map_err(|e| e.to_string())?;
    logbuf::log(&format!("list: saved {} ({} lines)", name, cleaned.lines().count()));
    Ok(format!("{{\"ok\":true,\"name\":{},\"text\":{}}}", json_escape(name), json_escape(&cleaned)))
}

pub fn all_names_json() -> String {
    let mut out = String::from("[");
    for (i, n) in VALID_LISTS.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&json_escape(n));
    }
    out.push(']');
    out
}

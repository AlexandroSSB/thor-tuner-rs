use crate::logbuf;
use crate::sysfs::{get_setting, json_escape, sh};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static APPS_CACHE: OnceLock<Mutex<Option<(Instant, String)>>> = OnceLock::new();

fn invalidate_apps_cache() {
    if let Some(m) = APPS_CACHE.get() {
        if let Ok(mut g) = m.lock() {
            *g = None;
        }
    }
}

const REMOVED_DIR: &str = "/data/thor_tuner_rs/removed";
const LEGACY_REMOVED_DIR: &str = "/data/adb/thor_tuner/removed";

fn valid_pkg(pkg: &str) -> bool {
    !pkg.is_empty()
        && pkg.len() <= 160
        && pkg.contains('.')
        && pkg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
}

fn protected_helpers() -> (String, String) {
    let home = sh("cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME 2>/dev/null | tail -n 1");
    let home_pkg = home.split('/').next().unwrap_or("").trim().to_string();
    let ime = get_setting("secure", "default_input_method");
    let ime_pkg = ime.split('/').next().unwrap_or("").trim().to_string();
    (home_pkg, ime_pkg)
}

fn is_protected(pkg: &str, home_pkg: &str, ime_pkg: &str) -> bool {
    if pkg == home_pkg && !home_pkg.is_empty() {
        return true;
    }
    if pkg == ime_pkg && !ime_pkg.is_empty() {
        return true;
    }
    matches!(
        pkg,
        "android"
            | "com.android.systemui"
            | "com.android.settings"
            | "com.android.shell"
            | "com.android.phone"
            | "com.android.bluetooth"
            | "com.android.server.telecom"
            | "com.android.externalstorage"
            | "com.android.se"
            | "com.android.nfc"
            | "com.android.location.fused"
            | "com.android.inputdevices"
            | "dev.thortuner.rs"
            | "dev.claude.thortuner"
            | "com.topjohnwu.magisk"
    ) || pkg.starts_with("com.android.providers.")
        || pkg.starts_with("com.android.networkstack")
        || pkg.contains("packageinstaller")
        || pkg.contains("permissioncontroller")
        || pkg.contains("webview")
}

pub fn list_json() -> String {
    let cache = APPS_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(g) = cache.lock() {
        if let Some((at, ref json)) = *g {
            if at.elapsed() < Duration::from_secs(10) {
                return json.clone();
            }
        }
    }
    let out = sh("echo __HOME; cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME 2>/dev/null | tail -n 1; echo __IME; settings get secure default_input_method 2>/dev/null; echo __SYS; pm list packages -s 2>/dev/null; echo __USR; pm list packages -3 2>/dev/null; echo __BG; appops query-op --user 0 RUN_ANY_IN_BACKGROUND ignore 2>/dev/null");
    let mut section = "";
    let mut home_pkg = String::new();
    let mut ime_pkg = String::new();
    let mut sys_pkgs = Vec::new();
    let mut usr_pkgs = Vec::new();
    let mut bg_ignored: BTreeSet<String> = BTreeSet::new();
    for line in out.lines() {
        let t = line.trim();
        match t {
            "__HOME" | "__IME" | "__SYS" | "__USR" | "__BG" => { section = t; continue; }
            "" => continue,
            _ => {}
        }
        match section {
            "__HOME" => { home_pkg = t.split('/').next().unwrap_or("").trim().to_string(); }
            "__IME" => { ime_pkg = t.split('/').next().unwrap_or("").trim().to_string(); }
            "__SYS" => { if let Some(p) = t.strip_prefix("package:") { sys_pkgs.push(p.trim().to_string()); } }
            "__USR" => { if let Some(p) = t.strip_prefix("package:") { usr_pkgs.push(p.trim().to_string()); } }
            "__BG" => { bg_ignored.insert(t.to_string()); }
            _ => {}
        }
    }

    let mut rows: Vec<(bool, String, bool, bool)> = Vec::new(); // (is_sys, pkg, prot, bg_allow)
    for pkg in usr_pkgs {
        if valid_pkg(&pkg) {
            rows.push((false, pkg.clone(), is_protected(&pkg, &home_pkg, &ime_pkg), !bg_ignored.contains(&pkg)));
        }
    }
    for pkg in sys_pkgs {
        if valid_pkg(&pkg) {
            rows.push((true, pkg.clone(), is_protected(&pkg, &home_pkg, &ime_pkg), !bg_ignored.contains(&pkg)));
        }
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut arr = String::from("[");
    for (i, (is_sys, pkg, prot, bg)) in rows.iter().enumerate() {
        if i > 0 {
            arr.push(',');
        }
        arr.push_str(&format!(
            "{{\"pkg\":{},\"sys\":{},\"prot\":{},\"bg\":{}}}",
            json_escape(pkg),
            is_sys,
            prot,
            bg
        ));
    }
    arr.push(']');
    if let Ok(mut cg) = cache.lock() {
        *cg = Some((Instant::now(), arr.clone()));
    }
    arr
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut sum = 0u64;
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            sum = sum.saturating_add(dir_size_bytes(&p));
        } else if let Ok(m) = e.metadata() {
            sum = sum.saturating_add(m.len());
        }
    }
    sum
}

pub fn removed_json() -> String {
    let mut seen = BTreeSet::new();
    let mut arr = String::from("[");
    let mut first = true;
    for root in [REMOVED_DIR, LEGACY_REMOVED_DIR] {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_dir() || !p.join("sys").exists() {
                continue;
            }
            let pkg = e.file_name().to_string_lossy().to_string();
            if !seen.insert(pkg.clone()) {
                continue;
            }
            let is_sys = fs::read_to_string(p.join("sys"))
                .map(|s| s.trim() == "1")
                .unwrap_or(false);
            let label = fs::read_to_string(p.join("label"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| pkg.clone());
            let kb = dir_size_bytes(&p).div_ceil(1024);
            if !first {
                arr.push(',');
            }
            first = false;
            arr.push_str(&format!(
                "{{\"pkg\":{},\"sys\":{},\"label\":{},\"kb\":{}}}",
                json_escape(&pkg),
                is_sys,
                json_escape(&label),
                kb
            ));
        }
    }
    arr.push(']');
    arr
}

pub fn remove_pkg(pkg: &str) -> Result<String, String> {
    if !valid_pkg(pkg) {
        return Err("bad package".into());
    }
    let (home_pkg, ime_pkg) = protected_helpers();
    if is_protected(pkg, &home_pkg, &ime_pkg) {
        return Err("Android or Thor Tuner needs this app".into());
    }
    let paths_out = sh(&format!("pm path {} 2>/dev/null", pkg));
    if paths_out.is_empty() {
        return Err("not installed".into());
    }
    let exact_line = format!("package:{}", pkg);
    let is_sys = sh(&format!("pm list packages -s {} 2>/dev/null", pkg))
        .lines()
        .any(|l| l.trim() == exact_line);
    let dst = format!("{}/{}", REMOVED_DIR, pkg);
    let _ = fs::remove_dir_all(&dst);
    fs::create_dir_all(&dst).map_err(|e| e.to_string())?;

    if !is_sys {
        for line in paths_out.lines() {
            if let Some(apk) = line.trim().strip_prefix("package:") {
                let name = Path::new(apk)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("base.apk");
                if fs::copy(apk, format!("{}/{}", dst, name)).is_err() {
                    let _ = fs::remove_dir_all(&dst);
                    return Err("backup failed (storage full?)".into());
                }
            }
        }
    }
    let _ = fs::write(format!("{}/sys", dst), if is_sys { "1" } else { "0" });
    let _ = fs::write(format!("{}/label", dst), pkg);
    let _ = sh(&format!("am force-stop {} >/dev/null 2>&1", pkg));
    let out = sh(&format!("pm uninstall -k --user 0 {} 2>&1", pkg));
    if out.contains("Success") {
        invalidate_apps_cache();
        logbuf::log(&format!("apps: removed {} (sys={})", pkg, is_sys));
        Ok(format!("Removed {} (backed up)", pkg))
    } else {
        let _ = fs::remove_dir_all(&dst);
        Err(if out.is_empty() {
            "uninstall failed".into()
        } else {
            out
        })
    }
}

pub fn restore_pkg(pkg: &str) -> Result<String, String> {
    if !valid_pkg(pkg) {
        return Err("bad package".into());
    }
    let d1 = format!("{}/{}", REMOVED_DIR, pkg);
    let d2 = format!("{}/{}", LEGACY_REMOVED_DIR, pkg);
    let dir = if Path::new(&format!("{}/sys", d1)).exists() {
        d1
    } else if Path::new(&format!("{}/sys", d2)).exists() {
        d2
    } else {
        return Err("no backup".into());
    };
    let is_sys = fs::read_to_string(format!("{}/sys", dir))
        .map(|s| s.trim() == "1")
        .unwrap_or(false);
    let out = if is_sys {
        sh(&format!("cmd package install-existing --user 0 {} 2>&1", pkg))
    } else {
        let tmp = "/data/local/tmp/tt_rs_restore";
        let _ = sh(&format!(
            "rm -rf {t} && mkdir -p {t} && cp '{d}'/*.apk {t}/ && chmod 644 {t}/*.apk",
            t = tmp,
            d = dir
        ));
        let r = sh(&format!("pm install -r {t}/*.apk 2>&1", t = tmp));
        let _ = fs::remove_dir_all(tmp);
        r
    };
    if !sh(&format!("pm path {} 2>/dev/null", pkg)).is_empty() {
        let _ = fs::remove_dir_all(&dir);
        invalidate_apps_cache();
        logbuf::log(&format!("apps: restored {}", pkg));
        Ok(format!("Restored {}", pkg))
    } else {
        Err(if out.is_empty() {
            "restore failed".into()
        } else {
            out
        })
    }
}

pub fn forget_pkg(pkg: &str) -> Result<String, String> {
    if !valid_pkg(pkg) {
        return Err("bad package".into());
    }
    let _ = fs::remove_dir_all(format!("{}/{}", REMOVED_DIR, pkg));
    let _ = fs::remove_dir_all(format!("{}/{}", LEGACY_REMOVED_DIR, pkg));
    logbuf::log(&format!("apps: forgot backup {}", pkg));
    Ok(format!("Deleted backup for {}", pkg))
}

pub fn set_bg(pkg: &str, allow: bool) -> Result<String, String> {
    if !valid_pkg(pkg) {
        return Err("bad package".into());
    }
    if allow {
        let _ = sh(&format!(
            "cmd appops set {} RUN_ANY_IN_BACKGROUND allow",
            pkg
        ));
    } else {
        let _ = sh(&format!(
            "cmd appops set {} RUN_ANY_IN_BACKGROUND ignore; am make-uid-idle {} >/dev/null 2>&1",
            pkg, pkg
        ));
    }
    invalidate_apps_cache();
    logbuf::log(&format!("apps: bg {} = {}", pkg, if allow { "allow" } else { "ignore" }));
    Ok(format!(
        "{}: background {}",
        pkg,
        if allow { "allowed" } else { "restricted" }
    ))
}

pub fn force_stop(pkg: &str) -> Result<String, String> {
    if !valid_pkg(pkg) {
        return Err("bad package".into());
    }
    let _ = sh(&format!("am force-stop {} >/dev/null 2>&1", pkg));
    logbuf::log(&format!("apps: stopped {}", pkg));
    Ok(format!("Stopped {}", pkg))
}

use crate::config;
use crate::logbuf;
use crate::sysfs::{self, json_escape, sh};
use std::collections::BTreeMap;
use std::fs;
use std::sync::Mutex;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

const DECK_PROP: &str = "/data/thor_tuner_rs/deck.prop";
const PANEL_DEX: &str = "/data/thor_tuner_rs/thorpanel.dex";
const PANEL_TMP_DEX: &str = "/data/local/tmp/thorpanel_rs.dex";

static ACTIVE_APP: Mutex<String> = Mutex::new(String::new());
static PAD_TO_APP: Mutex<bool> = Mutex::new(false);
static PANEL_PROC: Mutex<Option<Child>> = Mutex::new(None);
static PANEL_VD: Mutex<i32> = Mutex::new(-1);

extern "C" {
    fn setresgid(rgid: u32, egid: u32, sgid: u32) -> i32;
    fn setresuid(ruid: u32, euid: u32, suid: u32) -> i32;
}

fn is_dual_screen_top() -> bool {
    let pkg = crate::game::top_package().unwrap_or_default().to_ascii_lowercase();
    pkg.contains("azahar") || pkg.contains("citra") || pkg.contains("lime3ds") || pkg.contains("melonds") || pkg.contains("drastic") || pkg.contains("cemu")
}

pub fn stop_panel() {
    if let Ok(mut g) = PANEL_PROC.lock() {
        if let Some(mut ch) = g.take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
    }
    if let Ok(mut v) = PANEL_VD.lock() {
        *v = -1;
    }
    let _ = sysfs::kill_matching(&["app_process / ThorPanel"], "-9");
}

// Spawns ThorPanel directly as uid/gid 1000 (system) in pure Rust — ZERO `su` binary needed!
// Gives DS/3DS games a private trusted VirtualDisplay floating above their own Display 4 window.
pub fn ensure_panel(bot_id: &str) -> Option<String> {
    if let Ok(v) = PANEL_VD.lock() {
        if *v > 0 {
            if let Ok(mut g) = PANEL_PROC.lock() {
                if let Some(ch) = g.as_mut() {
                    if ch.try_wait().ok().flatten().is_none() {
                        if let Some(stdin) = ch.stdin.as_mut() {
                            let _ = stdin.write_all(b"s\n");
                            let _ = stdin.flush();
                        }
                        return Some(v.to_string());
                    }
                }
            }
        }
    }
    stop_panel();
    if !Path::new(PANEL_DEX).exists() {
        logbuf::log("panel: thorpanel.dex missing");
        return None;
    }
    if fs::copy(PANEL_DEX, PANEL_TMP_DEX).is_err() {
        return None;
    }
    if let Ok(meta) = fs::metadata(PANEL_TMP_DEX) {
        let mut perms = meta.permissions();
        perms.set_mode(0o644);
        let _ = fs::set_permissions(PANEL_TMP_DEX, perms);
    }
    let mut cmd = Command::new("/system/bin/app_process");
    cmd.args(["/", "ThorPanel", bot_id])
        .env("CLASSPATH", PANEL_TMP_DEX)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            if setresgid(1000, 1000, 1000) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if setresuid(1000, 1000, 1000) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            logbuf::log(&format!("panel: spawn uid=1000 failed: {}", e));
            return None;
        }
    };
    let mut vd_found = -1i32;
    if let Some(stdout) = child.stdout.take() {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        for _ in 0..8 {
            line.clear();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("display ") {
                if let Ok(id) = rest.trim().parse::<i32>() {
                    vd_found = id;
                    break;
                }
            }
            if t.starts_with("error") {
                logbuf::log(&format!("panel: {}", t));
                break;
            }
        }
    }
    if vd_found <= 0 {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    if let Ok(mut g) = PANEL_PROC.lock() { *g = Some(child); }
    if let Ok(mut v) = PANEL_VD.lock() { *v = vd_found; }
    logbuf::log(&format!("panel: uid=1000 VirtualDisplay {} ready above DS/3DS", vd_found));
    Some(vd_found.to_string())
}

fn read_prop() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Ok(txt) = fs::read_to_string(DECK_PROP) {
        for l in txt.lines() {
            if let Some((k, v)) = l.trim().split_once('=') {
                m.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    m
}

fn save_prop(m: &BTreeMap<String, String>) {
    let _ = fs::create_dir_all(config::DATA_DIR);
    let mut s = String::new();
    for (k, v) in m {
        s.push_str(&format!("{}={}\n", k, v));
    }
    let tmp = format!("{}.tmp", DECK_PROP);
    if fs::write(&tmp, s).is_ok() {
        let _ = fs::rename(&tmp, DECK_PROP);
    }
}

fn record_recent(pkg: &str) {
    let mut m = read_prop();
    let mut list: Vec<String> = m
        .get("recent")
        .map(|s| s.split(',').filter(|x| !x.is_empty()).map(|x| x.to_string()).collect())
        .unwrap_or_default();
    list.retain(|x| x != pkg);
    list.insert(0, pkg.to_string());
    list.truncate(5);
    m.insert("recent".into(), list.join(","));
    m.insert("now".into(), pkg.to_string());
    save_prop(&m);
}

fn bottom_display_id() -> String {
    let out = sh("dumpsys SurfaceFlinger --display-id 2>/dev/null");
    for line in out.lines() {
        if line.contains("(HWC display 4)") || (line.contains("Display ") && !line.contains("(HWC display 0)")) {
            if let Some(rest) = line.trim().strip_prefix("Display ") {
                let id = rest.split_whitespace().next().unwrap_or("");
                if id == "4" || id.len() > 5 {
                    // Android logical display id for secondary screen is usually 4
                    return "4".to_string();
                }
            }
        }
    }
    "4".to_string()
}

pub fn active_app() -> String {
    ACTIVE_APP.lock().map(|s| s.clone()).unwrap_or_default()
}

pub fn pad_to_app() -> bool {
    PAD_TO_APP.lock().map(|b| *b).unwrap_or(false)
}

pub fn list_apps_json() -> String {
    let out = sh("cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER 2>/dev/null");
    let prop = read_prop();
    let recent: Vec<&str> = prop
        .get("recent")
        .map(|s| s.split(',').filter(|x| !x.is_empty()).collect())
        .unwrap_or_default();

    let mut comps: Vec<(String, String)> = Vec::new(); // (pkg, comp)
    for line in out.lines() {
        let t = line.trim();
        if let Some((pkg, cls)) = t.split_once('/') {
            if pkg.contains('.')
                && !cls.is_empty()
                && pkg != "dev.thortuner.rs"
                && pkg != "dev.claude.thortuner"
                && pkg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
                && !comps.iter().any(|(p, _)| p == pkg)
            {
                comps.push((pkg.to_string(), t.to_string()));
            }
        }
    }
    comps.sort_by(|a, b| {
        let ra = recent.iter().position(|r| *r == a.0).unwrap_or(99);
        let rb = recent.iter().position(|r| *r == b.0).unwrap_or(99);
        ra.cmp(&rb).then_with(|| a.0.cmp(&b.0))
    });

    let mut arr = String::from("[");
    for (i, (pkg, comp)) in comps.iter().enumerate() {
        if i > 0 { arr.push(','); }
        let short = pkg.rsplit('.').next().unwrap_or(pkg);
        arr.push_str(&format!(
            "{{\"pkg\":{},\"comp\":{},\"name\":{}}}",
            json_escape(pkg),
            json_escape(comp),
            json_escape(short)
        ));
    }
    arr.push(']');
    format!("{{\"ok\":true,\"active\":{},\"pad_app\":{},\"apps\":{}}}", json_escape(&active_app()), pad_to_app(), arr)
}

pub fn open_component(comp: &str) -> Result<String, String> {
    let (pkg, cls) = comp.split_once('/').ok_or("component must be pkg/cls")?;
    if !pkg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
        || !cls.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$'))
    {
        return Err("invalid component".into());
    }
    let bot_d = bottom_display_id();
    let d = if is_dual_screen_top() {
        ensure_panel(&bot_d).unwrap_or(bot_d)
    } else {
        stop_panel();
        bot_d
    };
    let _ = sh(&format!(
        "am start --display {} --activity-no-animation -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -f 0x10200000 -n '{}' >/dev/null 2>&1",
        d, comp
    ));
    if let Ok(mut g) = ACTIVE_APP.lock() { *g = pkg.to_string(); }
    record_recent(pkg);
    logbuf::log(&format!("deck: opened {} on display {}", comp, d));
    Ok(format!("Opened {} on bottom screen", pkg))
}

fn is_youtube(url: &str) -> bool {
    let l = url.to_ascii_lowercase();
    l.contains("://youtube.com/")
        || l.contains("://www.youtube.com/")
        || l.contains("://m.youtube.com/")
        || l.contains("://youtu.be/")
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn open_url(url: &str) -> Result<String, String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("url must start with http/https".into());
    }
    if url.contains('\'') || url.contains('"') || url.contains('`') || url.contains('$') {
        return Err("unsafe url".into());
    }
    let d = bottom_display_id();
    let norm_url = url.replace("://m.youtube.", "://www.youtube.");
    // v6.2.0 smart link router: YouTube -> installed YT client (MATCH_ALL 131072 finds Morphe/ReVanced/NewPipe)
    if is_youtube(&norm_url) {
        let all = sh(&format!(
            "cmd package query-activities --brief --query-flags 131072 -a android.intent.action.VIEW -c android.intent.category.BROWSABLE -d '{}' 2>/dev/null",
            norm_url
        ));
        let yt_names = ["youtube", "newpipe", "pipepipe", "tubular", "libretube", "grayjay", "smarttube"];
        for line in all.lines() {
            let t = line.trim();
            if let Some((pkg, _)) = t.split_once('/') {
                let pl = pkg.to_ascii_lowercase();
                if yt_names.iter().any(|n| pl.contains(n))
                    && !pl.contains("music")
                    && !pl.contains("kids")
                    && !pl.contains("creator")
                    && !pl.contains("download")
                {
                    let _ = sh(&format!(
                        "am start --display {} --activity-no-animation -a android.intent.action.VIEW -c android.intent.category.BROWSABLE -d '{}' -n '{}' >/dev/null 2>&1",
                        d, norm_url, t
                    ));
                    if let Ok(mut g) = ACTIVE_APP.lock() { *g = pkg.to_string(); }
                    record_recent(pkg);
                    logbuf::log(&format!("deck: youtube -> {} on display {}", t, d));
                    return Ok(format!("Opened in {}", pkg));
                }
            }
        }
    }
    let _ = sh(&format!(
        "am start --display {} --activity-no-animation -a android.intent.action.VIEW -d '{}' --es com.android.browser.application_id dev.thortuner.rs >/dev/null 2>&1",
        d, norm_url
    ));
    logbuf::log(&format!("deck: url -> browser on display {}", d));
    Ok("Opened in browser".into())
}

pub fn close_active(kill: bool) -> String {
    let pkg = active_app();
    if pkg.is_empty() {
        return "No active bottom app".into();
    }
    if kill {
        let _ = sh(&format!("am force-stop '{}' >/dev/null 2>&1", pkg));
        stop_panel();
    } else {
        if let Ok(mut g) = PANEL_PROC.lock() {
            if let Some(ch) = g.as_mut() {
                if let Some(stdin) = ch.stdin.as_mut() {
                    let _ = stdin.write_all(b"h");
                    let _ = stdin.flush();
                }
            }
        }
    }
    if let Ok(mut g) = ACTIVE_APP.lock() { g.clear(); }
    if let Ok(mut p) = PAD_TO_APP.lock() { *p = false; }
    let mut m = read_prop();
    m.remove("now");
    save_prop(&m);
    format!("Bottom app {}", if kill { "closed" } else { "hidden" })
}

pub fn set_pad_target(to_app: bool) -> String {
    if let Ok(mut p) = PAD_TO_APP.lock() { *p = to_app; }
    let pkg = active_app();
    if to_app && !pkg.is_empty() {
        let _ = sh("input -d 4 keyevent KEYCODE_UNKNOWN >/dev/null 2>&1");
    } else if !to_app {
        let _ = sh("input -d 0 keyevent KEYCODE_UNKNOWN >/dev/null 2>&1");
    }
    logbuf::log(&format!("deck: gamepad -> {}", if to_app { "app" } else { "game" }));
    if to_app { "Pad: app".into() } else { "Pad: game".into() }
}

pub fn go_back() {
    let _ = sysfs::sh("input -d 4 keyevent 4 >/dev/null 2>&1");
}

pub fn guide_json(game: &str, extra: &str) -> String {
    let g = game.trim();
    let x = extra.trim();
    let q = if x.is_empty() { g.to_string() } else { format!("{} {}", g, x) };
    let enc_q = url_encode(&q);
    let enc_g = url_encode(g);

    let mut items: Vec<(String, String, String, bool)> = Vec::new(); // (title, url, src, video)
    if !q.is_empty() {
        items.push((
            if x.is_empty() { "Best walkthrough".into() } else { format!("Best guide: {}", x) },
            format!("https://duckduckgo.com/?q={}", url_encode(&format!("!ducky {} {}", q, if x.is_empty() { "walkthrough" } else { "guide" }))),
            "Top result".into(),
            false,
        ));
        items.push((
            "IGN guide".into(),
            format!("https://duckduckgo.com/?q={}", url_encode(&format!("!ducky {} guide site:ign.com/wikis", q))),
            "ign.com".into(),
            false,
        ));
        items.push((
            "GameFAQs".into(),
            if x.is_empty() {
                format!("https://gamefaqs.gamespot.com/search?game={}", enc_g)
            } else {
                format!("https://duckduckgo.com/?q={}", url_encode(&format!("!ducky {} site:gamefaqs.gamespot.com", q)))
            },
            "Walkthroughs & cheats".into(),
            false,
        ));
        items.push((
            "StrategyWiki".into(),
            format!("https://strategywiki.org/w/index.php?search={}", enc_g),
            "strategywiki.org".into(),
            false,
        ));
        items.push((
            "Wiki".into(),
            format!("https://duckduckgo.com/?q={}", url_encode(&format!("!ducky {} wiki", q))),
            "Items & maps".into(),
            false,
        ));
        let vids: &[(&str, &str)] = if x.is_empty() {
            &[
                ("Full walkthrough", "walkthrough"),
                ("Tips for beginners", "beginner tips"),
                ("Boss fights", "all bosses"),
                ("100% & collectibles", "100% collectibles guide"),
            ]
        } else {
            &[("Guide video", "guide"), ("No commentary", "no commentary")]
        };
        for &(title, suffix) in vids {
            items.push((
                title.into(),
                format!("https://m.youtube.com/results?search_query={}+{}", enc_q, url_encode(suffix)),
                "YouTube".into(),
                true,
            ));
        }
    }

    let mut arr = String::from("[");
    for (i, (t, u, s, v)) in items.iter().enumerate() {
        if i > 0 { arr.push(','); }
        arr.push_str(&format!(
            "{{\"title\":{},\"url\":{},\"src\":{},\"video\":{}}}",
            json_escape(t),
            json_escape(u),
            json_escape(s),
            v
        ));
    }
    arr.push(']');
    format!("{{\"ok\":true,\"game\":{},\"items\":{}}}", json_escape(g), arr)
}

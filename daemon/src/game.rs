use crate::logbuf;
use crate::sysfs::{self, get_setting, put_setting};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const DD_PKG: &str = "com.droiddeck.launcher";
const DD_STEAM_SUFFIX: &str = "/files/linuxfs/root/.local/share/Steam/steamapps/";
const STATE_PATH: &str = "/data/thor_tuner_rs/gov.state";

pub fn is_droiddeck_pkg(pkg: &str) -> bool {
    pkg == DD_PKG || pkg == "com.droiddeck.hydra" || pkg.starts_with("com.droiddeck.")
}

const NINTENDO_EMUS: &[&str] = &[
    "eden", "yuzu", "sudachi", "citron", "skyline", "strato", "melonds", "drastic", "azahar",
    "citra", "lime3ds", "dolphin", "cemu", "mupen64", "m64plus", "recompa", "bananative",
    "nxnative", "wiids", "mgba", "myboy", "pizzaboy", "snes9x", "nostalgia",
];

const NO_PARK_SUBSTRS: &[&str] = &[
    "droiddeck", "eden", "yuzu", "sudachi", "citron", "skyline", "strato", "gamenative",
    "gamehub", "winlator", "mobox",
];

const EXTRA_GAME_SUBSTRS: &[&str] = &[
    "gamenative", "gamehub", "winlator", "ppsspp", "duckstation", "aethersx2", "nethersx2",
    "retroarch", "flycast", "vita3k", "rpcsx", "cemu", "mobox",
];

const NON_GAME_PKGS: &[&str] = &[
    "com.android.launcher3",
    "com.android.systemui",
    "com.android.settings",
    "dev.thortuner.rs",
    "dev.claude.thortuner",
    "com.cocoon.launcher",
    "rip.moth.cocoonshell",
    "com.odin.launcher",
    "com.ayn.launcher",
    "com.android.vending",
    "com.google.android.gms",
    "com.android.permissioncontroller",
    "com.android.inputmethod.latin",
    "com.google.android.inputmethod.latin",
    "com.quiverlauncher.app",
];

fn home_package() -> String {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static CACHE: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    if let Ok(mut g) = CACHE.lock() {
        if let Some((at, ref pkg)) = *g {
            if at.elapsed() < Duration::from_secs(30) {
                return pkg.clone();
            }
        }
        let out = sysfs::sh(
            "cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME 2>/dev/null | tail -n 1",
        );
        let pkg = out.split('/').next().unwrap_or("").trim().to_string();
        *g = Some((Instant::now(), pkg.clone()));
        return pkg;
    }
    String::new()
}

const WINE_SYS: &[&str] = &[
    "steam",
    "services",
    "explorer",
    "winedevice",
    "plugplay",
    "svchost",
    "rpcss",
    "conhost",
    "start",
    "wineboot",
    "tabtip",
    "rundll32",
    "cmd",
    "winemenubuilder",
    "iexplore",
];

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveGame {
    pub pkg: String,
    pub key: String,
    pub name: String,
    pub is_droiddeck: bool,
    pub is_nintendo: bool,
    pub no_park: bool,
}

pub fn is_nintendo(pkg: &str) -> bool {
    let l = pkg.to_ascii_lowercase();
    NINTENDO_EMUS.iter().any(|n| l.contains(n))
}

fn is_no_park(pkg: &str) -> bool {
    let l = pkg.to_ascii_lowercase();
    NO_PARK_SUBSTRS.iter().any(|n| l.contains(n))
}

fn is_extra_game(pkg: &str) -> bool {
    let l = pkg.to_ascii_lowercase();
    EXTRA_GAME_SUBSTRS.iter().any(|n| l.contains(n))
}

fn short_pkg_name(pkg: &str) -> String {
    let seg = pkg.rsplit('.').next().unwrap_or(pkg);
    let mut chars = seg.chars();
    match chars.next() {
        Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
        None => pkg.to_string(),
    }
}

fn parse_pkg_from_lines(text: &str) -> Option<String> {
    for line in text.lines() {
        if line.contains("null")
            || line.contains("StatusBar")
            || line.contains("NotificationShade")
            || line.contains("PopupWindow")
            || line.contains("ThorManagerRS")
        {
            continue;
        }
        for tok in line.split(|c: char| c.is_whitespace() || c == '{' || c == '}' || c == ':' || c == ',') {
            if let Some((pkg, act)) = tok.split_once('/') {
                if !act.is_empty()
                    && pkg.contains('.')
                    && pkg
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
                {
                    return Some(pkg.to_string());
                }
            }
        }
    }
    None
}

pub fn top_package() -> Option<String> {
    let out = sysfs::sh("dumpsys -t 1 window displays 2>/dev/null | awk '/Display: mDisplayId=0/{f=1;next} /Display: mDisplayId=/{f=0} f && /mCurrentFocus|mFocusedApp/'");
    if let Some(p) = parse_pkg_from_lines(&out) {
        return Some(p);
    }
    // When Display 4 (bottom screen / Thor Manager RS) has input focus, Display 0's
    // mCurrentFocus can be null while the top-screen game is still resumed on Display #0.
    let d0_res = sysfs::sh("dumpsys -t 1 activity activities 2>/dev/null | awk '/^Display #0 /{f=1;next} /^Display #/{f=0} f && /ResumedActivity:/{print;exit}'");
    if let Some(p) = parse_pkg_from_lines(&d0_res) {
        return Some(p);
    }
    let fallback = sysfs::sh("dumpsys -t 1 window displays 2>/dev/null | grep -E 'mCurrentFocus|mFocusedApp'");
    parse_pkg_from_lines(&fallback)
}

fn extract_exe_stem(text: &str) -> Option<String> {
    let mut last_exe: Option<String> = None;
    for tok in text.split(['\0', '\'', '"', '\n', '\r']) {
        let t = tok.trim();
        if t.len() >= 5 && t.as_bytes()[t.len() - 4..].eq_ignore_ascii_case(b".exe") {
            let base = t.rsplit(['/', '\\']).next().unwrap_or(t);
            let stem = base[..base.len() - 4].trim();
            if !stem.is_empty() {
                last_exe = Some(stem.to_string());
            }
        } else {
            for sub in t.split_whitespace() {
                if sub.len() >= 5 && sub.as_bytes()[sub.len() - 4..].eq_ignore_ascii_case(b".exe") {
                    let base = sub.rsplit(['/', '\\']).next().unwrap_or(sub);
                    let stem = base[..base.len() - 4].trim();
                    if !stem.is_empty() {
                        last_exe = Some(stem.to_string());
                    }
                }
            }
        }
    }
    last_exe.filter(|stem| !WINE_SYS.iter().any(|w| w.eq_ignore_ascii_case(stem)))
}

#[cfg(test)]
fn parse_dd_cmdline(raw: &[u8]) -> Option<(String, String)> {
    parse_dd_cmdline_for(DD_PKG, raw)
}

fn parse_dd_cmdline_for(pkg: &str, raw: &[u8]) -> Option<(String, String)> {
    let text = String::from_utf8_lossy(raw);
    if !text.contains("SteamLaunch") {
        return None;
    }
    let idx = text.find("AppId=")?;
    let appid: String = text[idx + 6..]
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .map(|b| b as char)
        .collect();
    if appid.is_empty() {
        return None;
    }
    let game_id = extract_exe_stem(&text).unwrap_or_else(|| format!("app{}", appid));
    let title = read_steam_title(pkg, &appid).unwrap_or_else(|| game_id.clone());
    Some((game_id, title))
}

fn read_steam_title(pkg: &str, appid: &str) -> Option<String> {
    let candidates = [pkg, "com.droiddeck.hydra", DD_PKG];
    for p_pkg in candidates {
        let p = format!("/data/data/{}{}appmanifest_{}.acf", p_pkg, DD_STEAM_SUFFIX, appid);
        let Ok(txt) = fs::read_to_string(p) else {
            continue;
        };
        for line in txt.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("\"name\"") {
                let rest = rest.trim();
                if let Some(inner) = rest.strip_prefix('"') {
                    if let Some(end) = inner.find('"') {
                        let name = inner[..end].trim();
                        if !name.is_empty() {
                            return Some(name.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn droiddeck_game_for(pkg: &str) -> Option<(String, String)> {
    use std::os::unix::fs::MetadataExt;
    let target_uid = sysfs::pkg_uid(pkg);
    let entries = fs::read_dir("/proc").ok()?;
    let mut fallback_exe: Option<String> = None;
    for e in entries.flatten() {
        let name = e.file_name();
        let s = name.to_string_lossy();
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(raw) = fs::read(e.path().join("cmdline")) {
            if let Some(g) = parse_dd_cmdline_for(pkg, &raw) {
                return Some(g);
            }
            if fallback_exe.is_none() {
                if let Some(uid) = target_uid {
                    if e.metadata().map(|m| m.uid() == uid).unwrap_or(false) {
                        let txt = String::from_utf8_lossy(&raw);
                        if let Some(stem) = extract_exe_stem(&txt) {
                            fallback_exe = Some(stem);
                        }
                    }
                }
            }
        }
    }
    fallback_exe.map(|stem| (stem.clone(), stem))
}

pub fn detect_active_game<'a>(
    get_sf_layers: impl FnOnce() -> &'a str,
    known_keys: &BTreeSet<String>,
) -> Option<ActiveGame> {
    let pkg = top_package()?;
    if NON_GAME_PKGS.iter().any(|p| *p == pkg) || crate::lists::get_set("gov_exclude").contains(&pkg) {
        return None;
    }
    let is_dd = is_droiddeck_pkg(&pkg);
    if !is_dd {
        let lp = pkg.to_ascii_lowercase();
        if lp.contains("launcher") || lp.contains("cocoon") || lp.contains("homescreen") {
            return None;
        }
        let hp = home_package();
        if !hp.is_empty() && pkg == hp {
            return None;
        }
    }
    if is_dd {
        if let Some((id, title)) = droiddeck_game_for(&pkg) {
            return Some(ActiveGame {
                key: format!("{}#{}", pkg, id),
                name: title,
                pkg,
                is_droiddeck: true,
                is_nintendo: false,
                no_park: true,
            });
        }
        let sf_layers = get_sf_layers();
        if !sf_layers.is_empty() && sf_layers.contains("droiddeck_wayland_game#") {
            return Some(ActiveGame {
                name: short_pkg_name(&pkg),
                key: pkg.clone(),
                pkg,
                is_droiddeck: true,
                is_nintendo: false,
                no_park: true,
            });
        }
        return None;
    }

    let nin = is_nintendo(&pkg);
    let known = known_keys
        .iter()
        .any(|k| k == &pkg || k.starts_with(&format!("{}@", pkg)) || k.starts_with(&format!("{}#", pkg)));
    if nin || is_extra_game(&pkg) || known {
        return Some(ActiveGame {
            name: short_pkg_name(&pkg),
            key: pkg.clone(),
            is_droiddeck: false,
            is_nintendo: nin,
            no_park: is_no_park(&pkg),
            pkg,
        });
    }
    let sf_layers = get_sf_layers();
    if !sf_layers.is_empty() && sf_layers.contains(&format!("SurfaceView[{}", pkg)) {
        return Some(ActiveGame {
            name: short_pkg_name(&pkg),
            key: pkg.clone(),
            is_droiddeck: false,
            is_nintendo: false,
            no_park: is_no_park(&pkg),
            pkg,
        });
    }
    None
}

// ---- Odin ABXY Pad Layout ----

fn read_state() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Ok(txt) = fs::read_to_string(STATE_PATH) {
        for line in txt.lines() {
            if let Some((k, v)) = line.trim().split_once('=') {
                m.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    m
}

fn write_state(m: &BTreeMap<String, String>) {
    let mut out = String::new();
    for (k, v) in m {
        out.push_str(&format!("{}={}\n", k, v));
    }
    let tmp = format!("{}.tmp", STATE_PATH);
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, STATE_PATH);
    }
}

pub fn pad_mode() -> i32 {
    get_setting("system", "temp_abxy_layout_mode")
        .trim()
        .parse::<i32>()
        .unwrap_or(1)
}

pub fn pad_write(mode: i32) {
    put_setting("system", "temp_abxy_layout_mode", &mode.to_string());
    put_setting("system", "flip_button_layout", if mode == 0 { "1" } else { "0" });
    put_setting(
        "system",
        "no_create_gamepad_button_layout",
        if mode == 2 { "1" } else { "0" },
    );
}

pub struct PadLayout {
    applied_mode: Option<i32>,
    off_ticks: u32,
    saved_base: Option<i32>,
}

impl PadLayout {
    pub fn new() -> Self {
        Self {
            applied_mode: None,
            off_ticks: 0,
            saved_base: None,
        }
    }

    pub fn recover_on_boot() {
        if !Path::new(STATE_PATH).exists() {
            return;
        }
        let mut st = read_state();
        if let Some(base_s) = st.remove("pad") {
            let base = base_s.parse::<i32>().unwrap_or(1);
            pad_write(base);
            write_state(&st);
            logbuf::log(&format!("pad: recovered user layout {}", base));
        }
    }

    pub fn update(&mut self, game: Option<&ActiveGame>, enabled: bool) {
        let want = if enabled {
            game.map(|g| if g.is_nintendo { 1 } else { 0 })
        } else {
            None
        };

        if want == self.applied_mode {
            self.off_ticks = 0;
            return;
        }

        if want.is_none() && self.applied_mode.is_some() {
            self.off_ticks += 1;
            if self.off_ticks < 4 {
                return;
            }
        }
        self.off_ticks = 0;

        match want {
            None => {
                if !sysfs::sh("getprop sys.shutdown.requested").is_empty() {
                    return;
                }
                let mut st = read_state();
                let restore = self
                    .saved_base
                    .take()
                    .or_else(|| st.get("pad").and_then(|s| s.parse::<i32>().ok()));
                if let Some(base) = restore {
                    pad_write(base);
                    st.remove("pad");
                    write_state(&st);
                    logbuf::log(&format!("pad: restored user layout ({})", base));
                }
                self.applied_mode = None;
            }
            Some(m) => {
                if self.saved_base.is_none() {
                    let cur = pad_mode();
                    if cur == 2 {
                        // User explicitly turned buttons off; do not fight it.
                        return;
                    }
                    self.saved_base = Some(cur);
                    let mut st = read_state();
                    st.insert("pad".to_string(), cur.to_string());
                    write_state(&st);
                }
                if pad_mode() != m {
                    pad_write(m);
                    let lbl = if m == 1 { "Nintendo" } else { "Xbox/PS5" };
                    let gname = game.map(|g| g.name.as_str()).unwrap_or("game");
                    logbuf::log(&format!("pad: {} -> {} ABXY layout", gname, lbl));
                }
                self.applied_mode = Some(m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dd_cmdline_extracts_appid_and_exe() {
        let raw = b"proton\0waitforexitandrun\0SteamLaunch AppId=3527290 --\0/games/PEAK/PEAK.exe\0";
        let got = parse_dd_cmdline(raw);
        assert!(got.is_some());
        let (game_id, title) = got.unwrap();
        assert_eq!(game_id, "PEAK");
        assert_eq!(title, "PEAK");
        let fb = parse_dd_cmdline(b"SteamLaunch AppId=3527290 -- /usr/bin/wineboot.exe").unwrap();
        assert_eq!(fb.0, "app3527290");
    }

    #[test]
    fn parse_dd_cmdline_ignores_non_steam() {
        assert!(parse_dd_cmdline(b"/system/bin/sh -c echo hi").is_none());
    }

    #[test]
    fn parse_dd_cmdline_handles_multibyte_utf8_without_panicking() {
        // Short multibyte tokens (len >= 5 in UTF-8 bytes, fewer than 5 chars) must never panic on byte-slicing
        let raw = "SteamLaunch AppId=12345 --\0ñññ\0日本語テスト\0/juegos/Ñandú/JuegoÉpico.EXE\0";
        let got = parse_dd_cmdline(raw.as_bytes()).expect("should parse");
        assert_eq!(got.0, "JuegoÉpico");
    }
}

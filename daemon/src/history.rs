use crate::config;
use crate::logbuf;
use crate::sysfs::json_escape;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const RS_SESS_DIR: &str = "/data/thor_tuner_rs/sessions";
pub const RS_INDEX: &str = "/data/thor_tuner_rs/sessions/index.tsv";
pub const LEGACY_INDEX: &str = "/data/adb/thor_tuner/sessions/index.tsv";
pub const RS_LEARN: &str = "/data/thor_tuner_rs/gov_learn.prop";
pub const LEGACY_LEARN: &str = "/data/adb/thor_tuner/gov_learn.prop";

#[derive(Clone, Default, Debug)]
pub struct LearnedEntry {
    pub key: String,
    pub hz: i32,
    pub cpu_khz: [i64; 3],
    pub gpu_hz: i64,
    pub park: [usize; 3],
    pub bound: String,
    pub searching: bool,
    pub cap60: bool,
}

fn pretty_name(key: &str) -> String {
    if let Some((_, game)) = key.split_once('#') {
        return game.to_string();
    }
    let seg = key.rsplit('.').next().unwrap_or(key);
    let mut chars = seg.chars();
    match chars.next() {
        Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
        None => key.to_string(),
    }
}

fn unescape_prop_key(s: &str) -> String {
    s.replace("\\#", "#")
        .replace("\\:", ":")
        .replace("\\=", "=")
        .replace("\\\\", "\\")
}

pub fn load_learned() -> BTreeMap<String, LearnedEntry> {
    let mut out = BTreeMap::new();
    let src = if Path::new(RS_LEARN).exists() {
        RS_LEARN
    } else if Path::new(LEGACY_LEARN).exists() {
        LEGACY_LEARN
    } else {
        return out;
    };

    let Ok(txt) = fs::read_to_string(src) else {
        return out;
    };

    let mut had_escaped = false;
    let mut bounds: BTreeMap<String, String> = BTreeMap::new();
    for line in txt.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((raw_lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        let raw_lhs = raw_lhs.trim();
        let lhs = unescape_prop_key(raw_lhs);
        if lhs != raw_lhs {
            had_escaped = true;
        }
        let rhs = rhs.trim();
        if let Some(k) = lhs.strip_suffix(".bound") {
            bounds.insert(k.to_string(), parse_bound(rhs));
            continue;
        }
        // Format: <key>@<hz>=c0,c1,c2,gpu,p0,p1,p2,p3,0,searching,...
        if let Some((key, hz_s)) = lhs.rsplit_once('@') {
            let Ok(hz) = hz_s.parse::<i32>() else {
                continue;
            };
            let fields: Vec<&str> = rhs.split(',').collect();
            if fields.len() < 4 {
                continue;
            }
            let c0 = fields[0].parse::<i64>().unwrap_or(0);
            let c1 = fields[1].parse::<i64>().unwrap_or(0);
            let c2 = fields[2].parse::<i64>().unwrap_or(0);
            let gpu = fields[3].parse::<i64>().unwrap_or(0);
            let p0 = fields.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
            let p1 = fields.get(5).and_then(|s| s.parse().ok()).unwrap_or(0);
            let p2 = fields.get(6).and_then(|s| s.parse().ok()).unwrap_or(0);
            let searching = fields.get(9).map(|s| *s == "1").unwrap_or(false);
            let cap60 = fields.get(10).map(|s| *s == "1").unwrap_or(false);
            let map_key = format!("{}@{}", key, hz);
            out.insert(
                map_key,
                LearnedEntry {
                    key: key.to_string(),
                    hz,
                    cpu_khz: [c0, c1, c2],
                    gpu_hz: gpu,
                    park: [p0, p1, p2],
                    bound: String::new(),
                    searching,
                    cap60,
                },
            );
        }
    }

    for entry in out.values_mut() {
        if let Some(b) = bounds.get(&entry.key) {
            entry.bound = b.clone();
        } else if let Some(b) = bounds.get(&format!("{}@{}", entry.key, entry.hz)) {
            entry.bound = b.clone();
        }
    }
    if had_escaped && Path::new(RS_LEARN).exists() {
        save_learned(&out);
    }
    out
}

fn parse_bound(raw: &str) -> String {
    let t = raw.trim();
    if let Ok(n) = t.parse::<i32>() {
        if n > 30 {
            "GPU".to_string()
        } else if n < -30 {
            "CPU".to_string()
        } else {
            "Mixed".to_string()
        }
    } else {
        t.to_string()
    }
}

pub fn save_learned(map: &BTreeMap<String, LearnedEntry>) {
    let _ = fs::create_dir_all(config::DATA_DIR);
    let mut out = String::new();
    let mut written_bounds = BTreeMap::new();
    for (mk, e) in map {
        out.push_str(&format!(
            "{}={},{},{},{},{},{},{},0,0,{},{},0,0,0\n",
            mk,
            e.cpu_khz[0],
            e.cpu_khz[1],
            e.cpu_khz[2],
            e.gpu_hz,
            e.park[0],
            e.park[1],
            e.park[2],
            if e.searching { 1 } else { 0 },
            if e.cap60 { 1 } else { 0 }
        ));
        if !e.bound.is_empty() {
            written_bounds.insert(e.key.clone(), e.bound.clone());
        }
    }
    for (k, b) in written_bounds {
        out.push_str(&format!("{}.bound={}\n", k, b));
    }
    let tmp = format!("{}.tmp", RS_LEARN);
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, RS_LEARN);
    }
}

pub fn learned_json(map: &BTreeMap<String, LearnedEntry>) -> String {
    let mut arr = String::from("[");
    for (i, e) in map.values().enumerate() {
        if i > 0 {
            arr.push(',');
        }
        let gpu_mhz = if e.gpu_hz > 1_000_000 {
            e.gpu_hz / 1_000_000
        } else {
            e.gpu_hz / 1000
        };
        arr.push_str(&format!(
            "{{\"key\":{},\"name\":{},\"hz\":{},\"cpu_mhz\":[{},{},{}],\"gpu_mhz\":{},\"bound\":{},\"cap60\":{}}}",
            json_escape(&e.key),
            json_escape(&pretty_name(&e.key)),
            e.hz,
            e.cpu_khz[0] / 1000,
            e.cpu_khz[1] / 1000,
            e.cpu_khz[2] / 1000,
            gpu_mhz,
            json_escape(&e.bound),
            e.cap60,
        ));
    }
    arr.push(']');
    arr
}

pub struct SessionBuilder {
    id: u64,
    pkg: String,
    key: String,
    name: String,
    start: Instant,
    batt0: i32,
    hz: i32,
    ft_hist: [u32; 251],
    fps_sum: f64,
    temp_sum: f64,
    max_temp: i32,
    w_sum: f64,
    w_samples: u32,
    samples: u32,
    charging: bool,
    bound: String,
    csv: String,
    csv_tick: u32,
}

impl SessionBuilder {
    pub fn new(pkg: &str, key: &str, name: &str, batt0: i32, hz: i32) -> Self {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            id,
            pkg: pkg.to_string(),
            key: key.to_string(),
            name: name.to_string(),
            start: Instant::now(),
            batt0,
            hz,
            ft_hist: [0u32; 251],
            fps_sum: 0.0,
            temp_sum: 0.0,
            max_temp: 0,
            w_sum: 0.0,
            w_samples: 0,
            samples: 0,
            charging: false,
            bound: String::new(),
            csv: String::from("t,fps,worst,temp,w\n"),
            csv_tick: 0,
        }
    }

    pub fn record_tick(
        &mut self,
        fps: f32,
        frame_times_ms: &[f32],
        temp: i32,
        watts: f32,
        charging: bool,
        bound: &str,
    ) {
        for &ft in frame_times_ms {
            let bucket = (ft.round() as i32).clamp(0, 250) as usize;
            self.ft_hist[bucket] = self.ft_hist[bucket].saturating_add(1);
        }
        if fps > 1.0 {
            self.fps_sum += fps as f64;
            self.temp_sum += temp as f64;
            self.samples += 1;
            if temp > self.max_temp {
                self.max_temp = temp;
            }
            if watts > 0.05 {
                self.w_sum += watts as f64;
                self.w_samples += 1;
            }
        }
        if charging {
            self.charging = true;
        }
        if !bound.is_empty() {
            self.bound = bound.to_string();
        }
        self.csv_tick += 1;
        if self.csv_tick.is_multiple_of(4) && self.csv.len() < 120_000 {
            let worst = frame_times_ms.iter().copied().fold(0.0f32, f32::max);
            self.csv.push_str(&format!(
                "{},{:.1},{:.0},{},{:.1}\n",
                self.start.elapsed().as_secs(),
                fps,
                worst,
                temp,
                watts
            ));
        }
    }

    pub fn finish(self, batt1: i32) -> Option<String> {
        let dur_s = self.start.elapsed().as_secs();
        let frames: u64 = self.ft_hist.iter().map(|&v| v as u64).sum();
        if dur_s < 10 || frames < 30 || self.samples == 0 {
            return None;
        }
        let avg_fps = (self.fps_sum / self.samples as f64 * 10.0).round() / 10.0;
        let p99 = ft_pct(&self.ft_hist, 0.99);
        let p999 = ft_pct(&self.ft_hist, 0.999);
        let low1 = low_fps(p99, avg_fps);
        let low01 = low_fps(p999, avg_fps);
        let avg_t = (self.temp_sum / self.samples as f64).round() as i32;
        let avg_w = if self.w_samples > 0 {
            (self.w_sum / self.w_samples as f64 * 100.0).round() / 100.0
        } else {
            0.0
        };

        // Exact 17-column ThorGov index.tsv schema
        let row = format!(
            "{}\t{}\t{}\t{}\t{:.1}\t{:.1}\t{:.1}\t{}\t{}\t{:.2}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.id,
            self.pkg,
            self.name.replace('\t', " "),
            dur_s,
            avg_fps,
            low1,
            low01,
            avg_t,
            self.max_temp,
            avg_w,
            self.batt0,
            batt1,
            if self.charging { 1 } else { 0 },
            self.hz,
            frames,
            self.key.replace('\t', " "),
            self.name.replace('\t', " ")
        );

        let _ = fs::create_dir_all(RS_SESS_DIR);
        let mut lines: Vec<String> = fs::read_to_string(RS_INDEX)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with(&format!("{}\t", self.id)))
            .map(|s| s.to_string())
            .collect();
        lines.push(row);
        while lines.len() > 150 {
            lines.remove(0);
        }
        let tmp = format!("{}.tmp", RS_INDEX);
        let body = lines.join("\n") + "\n";
        if fs::write(&tmp, body).is_ok() {
            let _ = fs::rename(&tmp, RS_INDEX);
        }
        let csv_path = format!("{}/{}.csv", RS_SESS_DIR, self.id);
        let _ = fs::write(&csv_path, &self.csv);
        let summary = format!(
            "history: {} {}s avg={:.1} 1%={:.1} 0.1%={:.1} maxT={}C",
            self.name, dur_s, avg_fps, low1, low01, self.max_temp
        );
        logbuf::log(&summary);
        Some(summary)
    }
}

pub fn session_detail_json(id: &str) -> String {
    if !id.bytes().all(|b| b.is_ascii_digit()) || id.is_empty() {
        return "{\"ok\":false,\"err\":\"bad session id\"}".into();
    }
    let p = format!("{}/{}.csv", RS_SESS_DIR, id);
    let txt = fs::read_to_string(&p).unwrap_or_default();
    format!("{{\"ok\":true,\"id\":{},\"csv\":{}}}", json_escape(id), json_escape(&txt))
}

pub fn clear_history() {
    let _ = fs::remove_file(RS_INDEX);
    if let Ok(entries) = fs::read_dir(RS_SESS_DIR) {
        for e in entries.flatten() {
            if e.path().extension().and_then(|s| s.to_str()) == Some("csv") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

fn ft_pct(h: &[u32; 251], q: f64) -> u32 {
    let n: u64 = h.iter().map(|&v| v as u64).sum();
    if n == 0 {
        return 0;
    }
    let k = (n as f64 * q).ceil() as u64;
    let mut c = 0u64;
    for (i, &v) in h.iter().enumerate() {
        c += v as u64;
        if c >= k {
            return i.max(1) as u32;
        }
    }
    250
}

fn low_fps(ms: u32, avg: f64) -> f64 {
    if ms == 0 {
        0.0
    } else {
        (avg.min(1000.0 / (ms as f64 + 0.5)) * 10.0).round() / 10.0
    }
}

pub fn load_sessions_json(limit: usize) -> String {
    let mut by_id: BTreeMap<u64, String> = BTreeMap::new();
    for path in [LEGACY_INDEX, RS_INDEX] {
        if let Ok(txt) = fs::read_to_string(path) {
            for line in txt.lines() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                if let Some(id_s) = line.split('\t').next() {
                    if let Ok(id) = id_s.parse::<u64>() {
                        by_id.insert(id, line.to_string());
                    }
                }
            }
        }
    }

    let mut arr = String::from("[");
    let mut count = 0usize;
    for line in by_id.values().rev() {
        if count >= limit {
            break;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 15 {
            continue;
        }
        if count > 0 {
            arr.push(',');
        }
        let id: u64 = cols[0].parse().unwrap_or(0);
        let pkg = cols[1];
        let raw_name = cols[2];
        let dur: u64 = cols[3].parse().unwrap_or(0);
        let avg_fps: f64 = cols[4].parse().unwrap_or(0.0);
        let low1: f64 = cols[5].parse().unwrap_or(0.0);
        let low01: f64 = cols[6].parse().unwrap_or(0.0);
        let avg_t: i32 = cols[7].parse().unwrap_or(0);
        let max_t: i32 = cols[8].parse().unwrap_or(0);
        let avg_w: f64 = cols[9].parse().unwrap_or(0.0);
        let batt0: i32 = cols[10].parse().unwrap_or(0);
        let batt1: i32 = cols[11].parse().unwrap_or(0);
        let hz: i32 = cols[13].parse().unwrap_or(120);
        let frames: u64 = cols[14].parse().unwrap_or(0);
        let key = cols.get(15).copied().unwrap_or(pkg);
        let title = cols.get(16).copied().unwrap_or("").trim();
        let name = if !title.is_empty() {
            title
        } else if let Some((_, game)) = key.split_once('#') {
            if !game.trim().is_empty() { game.trim() } else { raw_name }
        } else {
            raw_name
        };
        arr.push_str(&format!(
            "{{\"id\":{},\"pkg\":{},\"name\":{},\"dur\":{},\"avg_fps\":{:.1},\"low1\":{:.1},\"low01\":{:.1},\"avg_t\":{},\"max_t\":{},\"avg_w\":{:.2},\"batt0\":{},\"batt1\":{},\"hz\":{},\"frames\":{},\"key\":{}}}",
            id,
            json_escape(pkg),
            json_escape(name),
            dur,
            avg_fps,
            low1,
            low01,
            avg_t,
            max_t,
            avg_w,
            batt0,
            batt1,
            hz,
            frames,
            json_escape(key),
        ));
        count += 1;
    }
    arr.push(']');
    arr
}

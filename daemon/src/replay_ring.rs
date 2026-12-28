// #24 In-memory RAM-slab H.264 Instant Replay ring buffer.
// Zero UFS flash writes while buffering; bounded RAM cap; keyframe-aligned Annex-B output.

use crate::leds;
use crate::logbuf;
use crate::sysfs::{self, sh};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RING_BYTES: usize = 48 * 1024 * 1024; // 48 MB RAM cap
const CHUNK_BYTES: usize = 64 * 1024;
const MV_ROOT: &str = "/sdcard/Movies";

static ENABLED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static AUTO_ARMED: AtomicBool = AtomicBool::new(false);
static RING: OnceLock<Mutex<RingBuffer>> = OnceLock::new();
static ACTIVE_CHILD: OnceLock<Mutex<Option<u32>>> = OnceLock::new();

fn ring() -> &'static Mutex<RingBuffer> {
    RING.get_or_init(|| Mutex::new(RingBuffer::new(MAX_RING_BYTES)))
}

fn child_pid() -> &'static Mutex<Option<u32>> {
    ACTIVE_CHILD.get_or_init(|| Mutex::new(None))
}

#[derive(Debug, Clone)]
pub struct Slab {
    pub bytes: Vec<u8>,
    pub is_key: bool,
}

#[derive(Debug)]
pub struct RingBuffer {
    slabs: VecDeque<Slab>,
    total_bytes: usize,
    max_bytes: usize,
    header_sps_pps: Vec<u8>,
}

impl RingBuffer {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            slabs: VecDeque::new(),
            total_bytes: 0,
            max_bytes,
            header_sps_pps: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.slabs.clear();
        self.total_bytes = 0;
        self.header_sps_pps.clear();
    }

    pub fn push(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let sps_pps = extract_sps_pps(&bytes);
        if !sps_pps.is_empty() {
            self.header_sps_pps = sps_pps;
        }
        let is_key = has_sps_or_idr(&bytes);
        self.total_bytes += bytes.len();
        self.slabs.push_back(Slab { bytes, is_key });

        while self.total_bytes > self.max_bytes && self.slabs.len() > 1 {
            if let Some(old) = self.slabs.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes.len());
            }
        }
    }

    // Returns a keyframe-aligned Annex-B byte stream starting with preserved SPS/PPS + oldest IDR slab.
    pub fn snapshot_aligned(&self) -> Vec<u8> {
        let start = self.slabs.iter().position(|s| s.is_key).unwrap_or(0);
        let first_off = self
            .slabs
            .get(start)
            .and_then(|s| first_key_nal_offset(&s.bytes))
            .unwrap_or(0);
        let total: usize = self.header_sps_pps.len()
            + self.slabs.iter().skip(start).map(|s| s.bytes.len()).sum::<usize>();
        let mut out = Vec::with_capacity(total);
        let first_has_sps = self
            .slabs
            .get(start)
            .map(|s| !extract_sps_pps(&s.bytes[first_off..]).is_empty())
            .unwrap_or(false);
        if !first_has_sps && !self.header_sps_pps.is_empty() {
            out.extend_from_slice(&self.header_sps_pps);
        }
        for (idx, s) in self.slabs.iter().enumerate().skip(start) {
            if idx == start {
                out.extend_from_slice(&s.bytes[first_off..]);
            } else {
                out.extend_from_slice(&s.bytes);
            }
        }
        out
    }

    #[cfg(test)]
    pub fn len_bytes(&self) -> usize {
        self.total_bytes
    }
}

fn find_start_code(data: &[u8], from: usize) -> Option<(usize, usize)> {
    let n = data.len();
    let mut i = from;
    while i + 4 <= n {
        if data[i] == 0 && data[i + 1] == 0 {
            if data[i + 2] == 1 {
                return Some((i, i + 3));
            }
            if i + 5 <= n && data[i + 2] == 0 && data[i + 3] == 1 {
                return Some((i, i + 4));
            }
        }
        i += 1;
    }
    None
}

fn extract_sps_pps(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cur = find_start_code(data, 0);
    while let Some((sc_pos, hdr_pos)) = cur {
        let next = find_start_code(data, hdr_pos + 1);
        let end = next.map(|(p, _)| p).unwrap_or(data.len());
        if hdr_pos < data.len() {
            let nal_type = data[hdr_pos] & 0x1F;
            if nal_type == 7 || nal_type == 8 {
                out.extend_from_slice(&data[sc_pos..end]);
            }
        }
        cur = next;
    }
    out
}

fn first_key_nal_offset(data: &[u8]) -> Option<usize> {
    let mut cur = find_start_code(data, 0);
    while let Some((sc_pos, hdr_pos)) = cur {
        if hdr_pos < data.len() {
            let nal_type = data[hdr_pos] & 0x1F;
            if nal_type == 7 || nal_type == 5 {
                return Some(sc_pos);
            }
        }
        cur = find_start_code(data, hdr_pos + 1);
    }
    None
}

// Scans Annex-B start codes (00 00 01 or 00 00 00 01) for H.264 NAL type 7 (SPS) or 5 (IDR).
pub fn has_sps_or_idr(data: &[u8]) -> bool {
    let n = data.len();
    let mut i = 0;
    while i + 4 <= n {
        if data[i] == 0 && data[i + 1] == 0 {
            let hdr_idx = if data[i + 2] == 1 {
                i + 3
            } else if i + 5 <= n && data[i + 2] == 0 && data[i + 3] == 1 {
                i + 4
            } else {
                i += 1;
                continue;
            };
            if hdr_idx < n {
                let nal_type = data[hdr_idx] & 0x1F;
                if nal_type == 7 || nal_type == 5 {
                    return true;
                }
            }
            i = hdr_idx + 1;
        } else {
            i += 1;
        }
    }
    false
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

fn stop_child() {
    if let Ok(mut g) = child_pid().lock() {
        if let Some(pid) = g.take() {
            let _ = sysfs::sh(&format!("kill -2 {} >/dev/null 2>&1", pid));
        }
    }
}

pub fn set_enabled(on: bool, from_auto: bool) -> Result<String, String> {
    if !from_auto {
        AUTO_ARMED.store(false, Ordering::Relaxed);
    }
    let was = ENABLED.swap(on, Ordering::SeqCst);
    if !on {
        stop_child();
        if let Ok(mut r) = ring().lock() {
            r.clear();
        }
        if was {
            logbuf::log("replay-ram: stopped and cleared RAM ring");
        }
        return Ok("Instant replay off".into());
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Ok("Instant replay active (RAM ring)".into());
    }
    std::thread::Builder::new()
        .name("replay-ram".into())
        .spawn(move || {
            let top_id = sysfs::top_display_id();
            while ENABLED.load(Ordering::Relaxed) {
                let mut cmd = Command::new("/system/bin/screenrecord");
                cmd.args([
                    "--display-id", &top_id,
                    "--size", "1280x720",
                    "--bit-rate", "6000000",
                    "--time-limit", "180",
                    "--output-format=h264",
                    "-",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());

                let Ok(mut child): Result<Child, _> = cmd.spawn() else {
                    logbuf::log("replay-ram: failed to spawn screenrecord");
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    continue;
                };
                if let Ok(mut g) = child_pid().lock() {
                    *g = Some(child.id());
                }
                if !ENABLED.load(Ordering::SeqCst) {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Ok(mut g) = child_pid().lock() {
                        *g = None;
                    }
                    break;
                }
                if let Some(mut stdout) = child.stdout.take() {
                    let mut buf = vec![0u8; CHUNK_BYTES];
                    while ENABLED.load(Ordering::Relaxed) {
                        match stdout.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                if let Ok(mut r) = ring().lock() {
                                    r.push(buf[..n].to_vec());
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
                if !ENABLED.load(Ordering::SeqCst) {
                    let _ = child.kill();
                }
                let _ = child.wait();
                if let Ok(mut g) = child_pid().lock() {
                    *g = None;
                }
            }
            RUNNING.store(false, Ordering::SeqCst);
            // If re-enabled right as this thread finished exiting, relaunch cleanly
            if ENABLED.load(Ordering::SeqCst) {
                let _ = set_enabled(true, true);
            }
        })
        .ok();
    logbuf::log("replay-ram: started 48MB H.264 RAM ring (zero flash writes)");
    Ok("Instant replay on (RAM ring)".into())
}

pub fn on_game_state(cfg: &BTreeMap<String, String>, in_game: bool) {
    let games_only = cfg.get("replay_games_only").map(|v| v == "1").unwrap_or(false);
    if !games_only {
        if AUTO_ARMED.swap(false, Ordering::Relaxed) {
            let _ = set_enabled(false, true);
        }
        return;
    }
    if in_game && !ENABLED.load(Ordering::Relaxed) {
        AUTO_ARMED.store(true, Ordering::Relaxed);
        let _ = set_enabled(true, true);
        logbuf::log("replay-ram: auto-armed for game");
    } else if !in_game && AUTO_ARMED.swap(false, Ordering::Relaxed) {
        let _ = set_enabled(false, true);
        logbuf::log("replay-ram: auto-disarmed on game exit");
    }
}

pub fn save_clip(game_name: &str) -> Result<String, String> {
    if !ENABLED.load(Ordering::Relaxed) {
        return Err("Turn on Instant replay first".into());
    }
    let bytes = ring()
        .lock()
        .map_err(|_| "ring lock failed".to_string())?
        .snapshot_aligned();
    if bytes.len() < 256 || !has_sps_or_idr(&bytes) {
        return Err("Replay buffer too short yet".into());
    }
    let folder = sanitize_folder(game_name);
    let dir = format!("{}/{}", MV_ROOT, folder);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dst = format!("{}/ThorTunerRS_replay_{}.h264", dir, ts);
    fs::write(&dst, &bytes).map_err(|e| e.to_string())?;
    let _ = sh(&format!(
        "am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d 'file://{}' >/dev/null 2>&1",
        dst
    ));
    leds::trigger_flash();
    let mb = bytes.len() as f32 / (1024.0 * 1024.0);
    logbuf::log(&format!("replay-ram: saved {:.1} MB clip -> {}", mb, dst));
    Ok(format!("Saved replay ({:.1} MB)", mb))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_sps_and_idr_nal_units() {
        assert!(has_sps_or_idr(&[0, 0, 0, 1, 0x67, 0x42, 0x00]));
        assert!(has_sps_or_idr(&[0, 0, 1, 0x65, 0x88]));
        assert!(!has_sps_or_idr(&[0, 0, 0, 1, 0x41, 0x9A]));
    }

    #[test]
    fn ring_evicts_and_aligns_to_keyframe() {
        let mut r = RingBuffer::new(16);
        r.push(vec![0, 0, 1, 0x41, 1, 2]); // non-key (6B)
        r.push(vec![0, 0, 0, 1, 0x67, 9]); // key (6B) -> total 12B
        r.push(vec![0, 0, 1, 0x41, 3, 4]); // non-key (6B) -> evicts first (12B)
        assert!(r.len_bytes() <= 16);
        let snap = r.snapshot_aligned();
        assert!(has_sps_or_idr(&snap));
        assert_eq!(snap.len(), 12);
    }

    #[test]
    fn preserves_sps_pps_after_initial_slab_evicted_and_trims_leading_pframe_tail() {
        let mut r = RingBuffer::new(20);
        // Slab 0: SPS (type 7) + PPS (type 8) + IDR (type 5) = 18 bytes
        r.push(vec![
            0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68, 0xCE, 0, 0, 0, 1, 0x65, 0x11,
        ]);
        // Slab 1: trailing P-frame bytes (3B) + fresh IDR (6B) = 9 bytes -> evicts Slab 0!
        r.push(vec![0xAA, 0xBB, 0xCC, 0, 0, 0, 1, 0x65, 0x22]);
        // Slab 2: P-frame (6B)
        r.push(vec![0, 0, 0, 1, 0x41, 0x33]);

        let snap = r.snapshot_aligned();
        // Must start with preserved SPS + PPS (12 bytes), then IDR at exact start code (6 bytes), then P-frame (6 bytes)
        assert_eq!(
            snap,
            vec![
                0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 1, 0x68, 0xCE,
                0, 0, 0, 1, 0x65, 0x22,
                0, 0, 0, 1, 0x41, 0x33,
            ]
        );
    }
}

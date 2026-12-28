use crate::game::ActiveGame;
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct FpsSample {
    pub fps: f32,
    pub worst_ms: f32,
    pub frame_times_ms: Vec<f32>,
    pub stale: bool,
}

pub struct FpsTracker {
    pkg: String,
    layer: Option<String>,
    last_present_ns: i64,
    last_fps: f32,
    layer_scan_at: Instant,
    probe_at: Instant,
    stale_ticks: u32,
    cached_layers: String,
}

#[repr(C)]
struct Timespec {
    tv_sec: i64,
    tv_nsec: i64,
}

extern "C" {
    fn clock_gettime(clk_id: i32, tp: *mut Timespec) -> i32;
}

fn clock_monotonic_ns() -> i64 {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    let rc = unsafe { clock_gettime(1, &mut ts) }; // CLOCK_MONOTONIC = 1
    if rc == 0 {
        ts.tv_sec.saturating_mul(1_000_000_000).saturating_add(ts.tv_nsec)
    } else {
        0
    }
}

fn layer_numeric_id(layer: &str) -> u64 {
    layer
        .rsplit('#')
        .next()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0)
}

fn push_sorted_by_id(out: &mut Vec<String>, mut tier: Vec<String>) {
    tier.sort_by_key(|a| std::cmp::Reverse(layer_numeric_id(a)));
    for l in tier {
        if !out.contains(&l) {
            out.push(l);
        }
    }
}

pub fn candidate_layers(game: &ActiveGame, layers: &str) -> Vec<String> {
    let mut out = Vec::new();
    let dd_hint = game.is_droiddeck
        || game.pkg.contains("droiddeck")
        || game.pkg.contains("hydra");

    // Tier 1: DroidDeck Wayland ASurfaceControl game layer (highest priority for Steam/Proton/Wine)
    if dd_hint {
        let t1: Vec<String> = layers
            .lines()
            .map(|l| l.trim())
            .filter(|l| {
                l.contains("droiddeck_wayland_game#")
                    && !l.contains("droiddeck_wayland_black")
                    && !l.contains("droiddeck_wayland_overlay")
            })
            .map(|s| s.to_string())
            .collect();
        push_sorted_by_id(&mut out, t1);
    }

    // Tier 2: SurfaceView[<pkg>] BLAST layers
    let sv_pat = format!("SurfaceView[{}", game.pkg);
    let t2: Vec<String> = layers
        .lines()
        .map(|l| l.trim())
        .filter(|l| l.contains(&sv_pat) && l.contains("(BLAST)") && !l.contains("Background"))
        .map(|s| s.to_string())
        .collect();
    push_sorted_by_id(&mut out, t2);

    // Tier 3: Other SurfaceView[<pkg>] layers
    let t3: Vec<String> = layers
        .lines()
        .map(|l| l.trim())
        .filter(|l| l.contains(&sv_pat) && !l.contains("Background"))
        .map(|s| s.to_string())
        .collect();
    push_sorted_by_id(&mut out, t3);

    // Tier 4: Package Activity / BLAST window layers (fallback for Canvas/OpenGL/Wayland wrapper views)
    let t4: Vec<String> = layers
        .lines()
        .map(|l| l.trim())
        .filter(|l| {
            l.contains(&game.pkg)
                && !l.contains("Background")
                && !l.contains("InputSink")
                && !l.contains("leash")
                && !l.contains("Splash")
                && !l.contains("ActivityRecord{")
                && !l.contains("WindowToken{")
                && (l.contains("(BLAST)") || l.contains('#'))
        })
        .map(|s| s.to_string())
        .collect();
    push_sorted_by_id(&mut out, t4);

    out
}

fn compute_window_fps(ts: &[i64]) -> f32 {
    let Some(&latest) = ts.last() else {
        return 0.0;
    };
    for win_ns in [1_000_000_000i64, 2_000_000_000i64] {
        let win_start = latest.saturating_sub(win_ns);
        let first_idx = ts.partition_point(|&t| t < win_start);
        let slice = &ts[first_idx..];
        if slice.len() >= 2 {
            let span = (slice[slice.len() - 1] - slice[0]) as f64;
            if span > 1_000_000.0 {
                return ((slice.len() - 1) as f64 * 1e9 / span).clamp(0.0, 240.0) as f32;
            }
        }
    }
    0.0
}

impl FpsTracker {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            pkg: String::new(),
            layer: None,
            last_present_ns: 0,
            last_fps: 0.0,
            layer_scan_at: now - Duration::from_secs(10),
            probe_at: now - Duration::from_secs(10),
            stale_ticks: 0,
            cached_layers: String::new(),
        }
    }

    pub fn list_layers(&mut self) -> &str {
        if self.layer_scan_at.elapsed() >= Duration::from_secs(4) {
            self.refresh_layers();
        }
        &self.cached_layers
    }

    fn refresh_layers(&mut self) {
        self.layer_scan_at = Instant::now();
        if let Some(s) = bounded_dumpsys(&["SurfaceFlinger", "--list"], Duration::from_millis(900)) {
            self.cached_layers = s;
        }
    }

    pub fn reset(&mut self) {
        self.pkg.clear();
        self.layer = None;
        self.last_present_ns = 0;
        self.last_fps = 0.0;
        self.stale_ticks = 0;
    }

    // Probes top candidate layers against CLOCK_MONOTONIC to immediately lock onto the
    // surface actively presenting frames (skipping idle UI / splash / old Wayland surfaces).
    fn probe_active_layer(&mut self, game: &ActiveGame, now_ns: i64) -> Option<(String, Vec<i64>)> {
        self.probe_at = Instant::now();
        self.refresh_layers();
        let cands = candidate_layers(game, &self.cached_layers);
        let mut fallback: Option<(String, Vec<i64>)> = None;
        for cand in cands.into_iter().take(3) {
            let Some(text) = bounded_sf_latency(&cand, Duration::from_millis(450)) else {
                continue;
            };
            let ts = parse_latency_timestamps(&text);
            if let Some(&latest) = ts.last() {
                let age_ns = if now_ns > 0 { now_ns.saturating_sub(latest) } else { 0 };
                if ts.len() >= 2 && age_ns <= 2_000_000_000 {
                    return Some((cand, ts));
                }
                if fallback.is_none() {
                    fallback = Some((cand, ts));
                }
            } else if fallback.is_none() {
                fallback = Some((cand, Vec::new()));
            }
        }
        fallback
    }

    pub fn sample(&mut self, game: &ActiveGame) -> FpsSample {
        if self.pkg != game.pkg {
            self.pkg = game.pkg.clone();
            self.layer = None;
            self.last_present_ns = 0;
            self.last_fps = 0.0;
            self.stale_ticks = 0;
            let past = Instant::now() - Duration::from_secs(10);
            self.layer_scan_at = past;
            self.probe_at = past;
        }

        let now_ns = clock_monotonic_ns();
        let can_probe = self.probe_at.elapsed() >= Duration::from_millis(2500);
        let need_probe = (self.layer.is_none() || self.stale_ticks >= 2) && can_probe;
        let ts = if need_probe {
            match self.probe_active_layer(game, now_ns) {
                Some((chosen, probed_ts)) => {
                    if self.layer.as_deref() != Some(&chosen) {
                        self.layer = Some(chosen);
                        self.last_present_ns = 0;
                    }
                    probed_ts
                }
                None => {
                    self.stale_ticks = self.stale_ticks.saturating_add(1);
                    return FpsSample { stale: true, ..Default::default() };
                }
            }
        } else {
            let Some(layer) = self.layer.clone() else {
                return FpsSample { stale: true, ..Default::default() };
            };
            let Some(text) = bounded_sf_latency(&layer, Duration::from_millis(900)) else {
                self.stale_ticks = self.stale_ticks.saturating_add(1);
                return FpsSample { stale: true, ..Default::default() };
            };
            parse_latency_timestamps(&text)
        };

        let Some(&latest) = ts.last() else {
            self.stale_ticks = self.stale_ticks.saturating_add(1);
            return FpsSample { stale: true, ..Default::default() };
        };

        let mut frame_times_ms = Vec::new();
        let mut worst_ms = 0.0f32;
        let prev_ns = self.last_present_ns;
        let mut last_new = prev_ns;
        let mut new_count = 0usize;

        for &t in &ts {
            if t > prev_ns {
                if last_new > 0 {
                    let dt_ms = ((t - last_new) as f64 / 1_000_000.0).clamp(1.0, 250.0) as f32;
                    frame_times_ms.push(dt_ms);
                    if dt_ms > worst_ms {
                        worst_ms = dt_ms;
                    }
                }
                last_new = t;
                new_count += 1;
            }
        }

        if latest > self.last_present_ns {
            self.last_present_ns = latest;
        }

        let age_ns = if now_ns > 0 { now_ns.saturating_sub(latest) } else { 0 };
        if new_count == 0 {
            // Brief micro-hitch or sub-2Hz tick cadence where last frame is still fresh (<1.3s):
            // keep reporting window FPS smoothly instead of flashing 0.0 / panel Hz.
            if age_ns <= 1_300_000_000 && self.last_fps > 0.5 {
                return FpsSample {
                    fps: self.last_fps,
                    worst_ms: 0.0,
                    frame_times_ms: Vec::new(),
                    stale: false,
                };
            }
            self.stale_ticks = self.stale_ticks.saturating_add(1);
            return FpsSample { stale: true, ..Default::default() };
        }

        // Reject completely ancient timestamps (e.g. first probe of a static UI surface)
        if now_ns > 0 && age_ns > 2_500_000_000 {
            self.stale_ticks = self.stale_ticks.saturating_add(1);
            return FpsSample { stale: true, ..Default::default() };
        }

        self.stale_ticks = 0;
        let fps = compute_window_fps(&ts);
        if fps > 0.5 {
            self.last_fps = fps;
        }

        FpsSample {
            fps,
            worst_ms,
            frame_times_ms,
            stale: false,
        }
    }
}

fn bounded_sf_latency(layer: &str, timeout: Duration) -> Option<String> {
    bounded_dumpsys(&["SurfaceFlinger", "--latency", layer], timeout)
}

fn bounded_dumpsys(args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = Command::new("/system/bin/dumpsys");
    cmd.args(["-t", "1"]).args(args);
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        let _ = tx.send(s);
    });
    match rx.recv_timeout(timeout) {
        Ok(s) => {
            let _ = child.wait();
            if s.contains("DUMP TIMEOUT") {
                None
            } else {
                Some(s)
            }
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

pub fn parse_latency_timestamps(text: &str) -> Vec<i64> {
    let mut ts = Vec::with_capacity(128);
    for (idx, line) in text.lines().enumerate() {
        if idx == 0 {
            continue;
        }
        let mut it = line.split_whitespace();
        let _desired = it.next();
        let Some(actual_s) = it.next() else {
            continue;
        };
        if let Ok(actual) = actual_s.parse::<i64>() {
            if actual > 0 && actual < i64::MAX / 2 {
                ts.push(actual);
            }
        }
    }
    ts.sort_unstable();
    ts.dedup();
    ts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_dedups_sf_latency() {
        let sample = "16666666\n0 2000 0\n0 1000 0\n0 2000 0\n0 0 0\n0 9223372036854775807 0\n";
        assert_eq!(parse_latency_timestamps(sample), vec![1000, 2000]);
    }

    #[test]
    fn prioritizes_newest_droiddeck_wayland_game_over_ui_surfaceview() {
        let g = ActiveGame {
            pkg: "com.droiddeck.hydra".into(),
            key: "com.droiddeck.hydra#PEAK".into(),
            name: "PEAK".into(),
            is_droiddeck: true,
            is_nintendo: false,
            no_park: true,
        };
        let list = "\
SurfaceView[com.droiddeck.hydra/com.droiddeck.launcher.FrontEndActivity](BLAST)#100
droiddeck_wayland_black#101
droiddeck_wayland_game#102
droiddeck_wayland_overlay#103
droiddeck_wayland_game#205
";
        let cands = candidate_layers(&g, list);
        assert_eq!(cands[0], "droiddeck_wayland_game#205");
        assert_eq!(cands[1], "droiddeck_wayland_game#102");
        assert_eq!(cands[2], "SurfaceView[com.droiddeck.hydra/com.droiddeck.launcher.FrontEndActivity](BLAST)#100");
        assert!(!cands.iter().any(|c| c.contains("black") || c.contains("overlay")));
    }

    #[test]
    fn computes_window_fps_for_normal_and_low_fps() {
        let ts30: Vec<i64> = (0..31).map(|i| 10_000_000_000 + i * 33_333_333).collect();
        let fps = compute_window_fps(&ts30);
        assert!((fps - 30.0).abs() < 0.5, "got {}", fps);
        let ts1: Vec<i64> = vec![10_000_000_000, 11_500_000_000];
        let fps_low = compute_window_fps(&ts1);
        assert!(fps_low > 0.5 && fps_low < 1.0, "got {}", fps_low);
    }
}

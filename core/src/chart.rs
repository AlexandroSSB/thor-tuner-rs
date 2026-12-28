// Dual-stick LED preview parsing & chart scaling math.

fn parse_hex_rgb(s: &str) -> u32 {
    u32::from_str_radix(s.trim().trim_start_matches('#'), 16)
        .map(|v| 0xFF00_0000 | (v & 0x00FF_FFFF))
        .unwrap_or(0xFF00_0000)
}

fn boost_rgb(c: u32) -> u32 {
    let r = ((c >> 16) & 0xFF) as f32;
    let g = ((c >> 8) & 0xFF) as f32;
    let b = (c & 0xFF) as f32;
    let mx = r.max(g).max(b);
    if mx <= 0.0 {
        return 0xFF12_1216;
    }
    let k = (255.0 / mx).min(4.0);
    let ri = (r * k).round().clamp(0.0, 255.0) as u32;
    let gi = (g * k).round().clamp(0.0, 255.0) as u32;
    let bi = (b * k).round().clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (ri << 16) | (gi << 8) | bi
}

pub fn parse_led_pair(s: &str) -> (u32, u32) {
    let Some((l, r)) = s.split_once(',') else {
        return (0xFF14_1418, 0xFF14_1418);
    };
    (boost_rgb(parse_hex_rgb(l)), boost_rgb(parse_hex_rgb(r)))
}

pub fn norm_y(val: f32, lo: f32, hi: f32) -> f32 {
    let span = (hi - lo).max(0.1);
    ((val - lo) / span).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn led_pair_and_chart_norm() {
        assert_eq!(parse_led_pair("off"), (0xFF14_1418, 0xFF14_1418));
        assert_eq!(parse_led_pair("000000,ff0000"), (0xFF12_1216, 0xFFFF_0000));
        assert!((norm_y(60.0, 30.0, 90.0) - 0.5).abs() < 1e-4);
        assert_eq!(norm_y(-10.0, 0.0, 100.0), 0.0);
        assert_eq!(norm_y(200.0, 0.0, 100.0), 1.0);
    }
}

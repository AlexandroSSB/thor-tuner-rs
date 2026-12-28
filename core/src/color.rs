// HSV <-> RGB math for ColorPickerView & LED swatches.

pub fn hsv_to_rgb(hue_deg: f32, sat: f32, val: f32) -> u32 {
    let h = ((hue_deg % 360.0) + 360.0) % 360.0;
    let s = sat.clamp(0.0, 1.0);
    let v = val.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let r = ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let g = ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let b = ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

pub fn rgb_to_hue(r: u8, g: u8, b: u8) -> f32 {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let d = max - min;
    if d < 1e-6 {
        return 0.0;
    }
    let h = if (max - rf).abs() < 1e-6 {
        60.0 * (((gf - bf) / d) % 6.0)
    } else if (max - gf).abs() < 1e-6 {
        60.0 * (((bf - rf) / d) + 2.0)
    } else {
        60.0 * (((rf - gf) / d) + 4.0)
    };
    if h < 0.0 { h + 360.0 } else { h }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_primaries() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), 0xFFFF_0000);
        assert_eq!(hsv_to_rgb(120.0, 1.0, 1.0), 0xFF00_FF00);
        assert_eq!(hsv_to_rgb(240.0, 1.0, 1.0), 0xFF00_00FF);
        assert!((rgb_to_hue(255, 0, 0) - 0.0).abs() < 0.5);
        assert!((rgb_to_hue(0, 255, 0) - 120.0).abs() < 0.5);
        assert!((rgb_to_hue(0, 0, 255) - 240.0).abs() < 0.5);
    }
}

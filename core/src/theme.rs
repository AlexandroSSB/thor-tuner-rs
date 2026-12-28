// Single source of truth for Thor Tuner RS accent colors, contrast & thermal heat ramp.

pub fn accent_color(name: &str) -> u32 {
    match name.trim().to_ascii_lowercase().as_str() {
        "oled" => 0xFFF2_F2F5,
        "blue" => 0xFF4C_90F0,
        "cyan" => 0xFF22_C7E6,
        "green" => 0xFF34_D399,
        "purple" => 0xFFA9_74FA,
        "pink" => 0xFFFF_6EB2,
        "red" => 0xFFFF_5A4F,
        "gold" => 0xFFFF_D43B,
        _ => 0xFFFF_8A33, // orange / default
    }
}

pub fn on_accent(argb: u32) -> u32 {
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    let luma = (r * 299 + g * 587 + b * 114) / 1000;
    if luma >= 145 {
        0xFF00_0000
    } else {
        0xFFFF_FFFF
    }
}

pub fn heat_color(t: i32, g: i32, o: i32, r: i32) -> u32 {
    const GREEN: u32 = 0xFF34_D399;
    const ORANGE: u32 = 0xFFFF_9F0A;
    const RED: u32 = 0xFFFF_5A4F;
    if t <= g {
        return GREEN;
    }
    if t >= r {
        return RED;
    }
    let (c0, c1, f) = if t < o {
        (GREEN, ORANGE, (t - g) as f32 / (o - g).max(1) as f32)
    } else {
        (ORANGE, RED, (t - o) as f32 / (r - o).max(1) as f32)
    };
    let lerp = |shift: u32| -> u32 {
        let a = ((c0 >> shift) & 0xFF) as f32;
        let b = ((c1 >> shift) & 0xFF) as f32;
        (a + f * (b - a)).clamp(0.0, 255.0) as u32
    };
    0xFF00_0000 | (lerp(16) << 16) | (lerp(8) << 8) | lerp(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_contrast() {
        assert_eq!(accent_color("oled"), 0xFFF2_F2F5);
        assert_eq!(accent_color("CYAN"), 0xFF22_C7E6);
        assert_eq!(accent_color("unknown"), 0xFFFF_8A33);
        assert_eq!(on_accent(0xFFF2_F2F5), 0xFF00_0000);
        assert_eq!(on_accent(0xFF10_1010), 0xFFFF_FFFF);
    }

    #[test]
    fn heat_ramp_bounds() {
        assert_eq!(heat_color(40, 55, 72, 82), 0xFF34_D399);
        assert_eq!(heat_color(90, 55, 72, 82), 0xFFFF_5A4F);
        let mid = heat_color(72, 55, 72, 82);
        assert_eq!(mid, 0xFFFF_9F0A);
    }
}

// Single source of truth for Thor Tuner RS accent colors, algorithmic Monet 65-tone generator,
// surface token palettes, contrast & thermal heat ramp (zero external crates).

pub fn parse_hex_color(s: &str) -> Option<u32> {
    let h = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
        u32::from_str_radix(h, 16).ok().map(|rgb| 0xFF00_0000 | rgb)
    } else {
        None
    }
}

pub fn is_valid_theme_name(name: &str) -> bool {
    let norm = name.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "material" | "oled" | "blue" | "cyan" | "green" | "purple" | "pink" | "red" | "orange" | "gold"
    ) || parse_hex_color(&norm).is_some()
}

pub fn accent_color(name: &str) -> u32 {
    let norm = name.trim().to_ascii_lowercase();
    if let Some(c) = parse_hex_color(&norm) {
        return c;
    }
    match norm.as_str() {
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

pub fn hex6(argb: u32) -> String {
    format!("{:06x}", argb & 0x00FF_FFFF)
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

fn rgb_to_hsl(argb: u32) -> (f32, f32, f32) {
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let l = (max + min) * 0.5;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let mut h = if (max - r).abs() < 1e-5 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_argb(h: f32, s: f32, l: f32) -> u32 {
    let h = h.rem_euclid(360.0) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s < 1e-5 {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u32;
        return 0xFF00_0000 | (v << 16) | (v << 8) | v;
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue2rgb = |mut t: f32| -> u32 {
        if t < 0.0 { t += 1.0; }
        if t > 1.0 { t -= 1.0; }
        let c = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (c * 255.0).round().clamp(0.0, 255.0) as u32
    };
    let r = hue2rgb(h + 1.0 / 3.0);
    let g = hue2rgb(h);
    let b = hue2rgb(h - 1.0 / 3.0);
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

fn blend_argb(base: u32, tint: u32, alpha: f32) -> u32 {
    let a = alpha.clamp(0.0, 1.0);
    let mix = |shift: u32| -> u32 {
        let b = ((base >> shift) & 0xFF) as f32;
        let t = ((tint >> shift) & 0xFF) as f32;
        (b + (t - b) * a).round().clamp(0.0, 255.0) as u32
    };
    0xFF00_0000 | (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

// Returns [BG, RAIL, CARD, CHIP, BORDER] for the selected surface mode ("oled", "tinted", "slate").
pub fn surface_colors(accent_argb: u32, surface_mode: &str) -> [u32; 5] {
    let (h, s, _) = rgb_to_hsl(accent_argb);
    let is_mono = s < 0.08;
    let tint = if is_mono { 0xFF90_90A0 } else { hsl_to_argb(h, s.clamp(0.35, 0.85), 0.52) };
    match surface_mode.trim().to_ascii_lowercase().as_str() {
        "tinted" => [
            0xFF00_0000,
            blend_argb(0xFF06_0608, tint, if is_mono { 0.0 } else { 0.035 }),
            blend_argb(0xFF12_1216, tint, if is_mono { 0.02 } else { 0.07 }),
            blend_argb(0xFF1C_1C23, tint, if is_mono { 0.03 } else { 0.11 }),
            blend_argb(0xFF28_2834, tint, if is_mono { 0.04 } else { 0.17 }),
        ],
        "slate" => [
            blend_argb(0xFF0B_0C10, tint, if is_mono { 0.0 } else { 0.04 }),
            blend_argb(0xFF10_1219, tint, if is_mono { 0.0 } else { 0.055 }),
            blend_argb(0xFF18_1B24, tint, if is_mono { 0.02 } else { 0.075 }),
            blend_argb(0xFF23_2734, tint, if is_mono { 0.03 } else { 0.105 }),
            blend_argb(0xFF33_3849, tint, if is_mono { 0.04 } else { 0.15 }),
        ],
        _ => [
            0xFF00_0000,
            0xFF06_0608,
            0xFF12_1216,
            0xFF1C_1C23,
            0xFF28_2834,
        ],
    }
}

// Algorithmic 65-color Material You tonal palette spec for ThorTheme FabricatedOverlay.
// Tones: 0, 10, 50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000.
// Styles: "amoled" (pitch-black deep neutrals + vivid accent), "tonal" (balanced),
//         "vibrant" (high-chroma accents), "mono" (pure monochrome OLED).
pub fn monet_spec(seed_argb: u32, style: &str) -> String {
    const TONE_L_ACCENT: [f32; 13] = [
        1.00, 0.99, 0.94, 0.84, 0.72, 0.62, 0.54, 0.48, 0.40, 0.30, 0.19, 0.10, 0.00,
    ];
    const TONE_L_NEUTRAL_AMOLED: [f32; 13] = [
        1.00, 1.00, 0.95, 0.90, 0.80, 0.70, 0.56, 0.44, 0.29, 0.12, 0.04, 0.00, 0.00,
    ];
    const TONE_L_NEUTRAL_TONAL: [f32; 13] = [
        1.00, 0.99, 0.95, 0.90, 0.80, 0.70, 0.56, 0.44, 0.31, 0.17, 0.10, 0.05, 0.00,
    ];

    let (h, s_raw, _) = rgb_to_hsl(seed_argb);
    let st = style.trim().to_ascii_lowercase();
    let is_mono = st == "mono" || s_raw < 0.08;

    let (n1_s, n2_s, a1_s, a2_s, a3_s, a3_dh, neutral_l) = if is_mono {
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, &TONE_L_NEUTRAL_AMOLED)
    } else {
        match st.as_str() {
            "tonal" => (
                0.08,
                0.14,
                s_raw.clamp(0.55, 0.85),
                (s_raw * 0.48).clamp(0.24, 0.45),
                (s_raw * 0.65).clamp(0.40, 0.70),
                60.0,
                &TONE_L_NEUTRAL_TONAL,
            ),
            "vibrant" => (
                0.10,
                0.18,
                s_raw.clamp(0.80, 1.00),
                (s_raw * 0.70).clamp(0.48, 0.78),
                s_raw.clamp(0.75, 0.95),
                35.0,
                &TONE_L_NEUTRAL_AMOLED,
            ),
            _ => (
                // "amoled"
                0.06,
                0.11,
                s_raw.clamp(0.70, 0.96),
                (s_raw * 0.55).clamp(0.32, 0.58),
                (s_raw * 0.72).clamp(0.48, 0.80),
                55.0,
                &TONE_L_NEUTRAL_AMOLED,
            ),
        }
    };

    let groups: [(&str, f32, f32, &[f32; 13]); 5] = [
        ("neutral1", h, n1_s, neutral_l),
        ("neutral2", h, n2_s, neutral_l),
        ("accent1", h, a1_s, &TONE_L_ACCENT),
        ("accent2", h, a2_s, &TONE_L_ACCENT),
        ("accent3", (h + a3_dh).rem_euclid(360.0), a3_s, &TONE_L_ACCENT),
    ];

    let mut spec = String::with_capacity(720);
    for (gi, (gname, gh, gs, lumas)) in groups.iter().enumerate() {
        if gi > 0 {
            spec.push(';');
        }
        spec.push_str(gname);
        spec.push(':');
        for (ti, &l) in lumas.iter().enumerate() {
            if ti > 0 {
                spec.push(',');
            }
            let argb = if is_mono && gname.starts_with("accent") && ti <= 4 {
                0xFFFF_FFFF
            } else {
                hsl_to_argb(*gh, *gs, l)
            };
            use std::fmt::Write;
            let _ = write!(&mut spec, "{:08x}", argb);
        }
    }
    spec
}

pub fn accent1_500_hex(seed_argb: u32, style: &str) -> String {
    let spec = monet_spec(seed_argb, style);
    for part in spec.split(';') {
        if let Some(csv) = part.strip_prefix("accent1:") {
            if let Some(tone) = csv.split(',').nth(7) {
                return tone.to_string();
            }
        }
    }
    format!("{:08x}", seed_argb)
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
        assert_eq!(accent_color("#12ab34"), 0xFF12_AB34);
        assert_eq!(accent_color("ff00aa"), 0xFFFF_00AA);
        assert_eq!(accent_color("unknown"), 0xFFFF_8A33);
        assert!(is_valid_theme_name("#3f6bff"));
        assert!(is_valid_theme_name("material"));
        assert!(!is_valid_theme_name("not_a_theme"));
        assert_eq!(on_accent(0xFFF2_F2F5), 0xFF00_0000);
        assert_eq!(on_accent(0xFF10_1010), 0xFFFF_FFFF);
    }

    #[test]
    fn monet_spec_emits_65_valid_hex_colors() {
        for style in ["amoled", "tonal", "vibrant", "mono"] {
            let spec = monet_spec(0xFFFF_8A33, style);
            let groups: Vec<&str> = spec.split(';').collect();
            assert_eq!(groups.len(), 5);
            for g in groups {
                let (_, csv) = g.split_once(':').unwrap();
                let tones: Vec<&str> = csv.split(',').collect();
                assert_eq!(tones.len(), 13);
                for t in tones {
                    assert_eq!(t.len(), 8);
                    assert!(u32::from_str_radix(t, 16).is_ok());
                }
            }
        }
        // AMOLED neutral1_900 & 1000 must stay pure black
        let spec = monet_spec(0xFF4C_90F0, "amoled");
        let n1 = spec.split(';').next().unwrap().strip_prefix("neutral1:").unwrap();
        let tones: Vec<&str> = n1.split(',').collect();
        assert_eq!(tones[11], "ff000000");
        assert_eq!(tones[12], "ff000000");
    }

    #[test]
    fn surface_modes_differ_and_keep_oled_black() {
        let oled = surface_colors(0xFF4C_90F0, "oled");
        let tinted = surface_colors(0xFF4C_90F0, "tinted");
        let slate = surface_colors(0xFF4C_90F0, "slate");
        assert_eq!(oled[0], 0xFF00_0000);
        assert_eq!(tinted[0], 0xFF00_0000);
        assert_ne!(oled[2], tinted[2]);
        assert_ne!(slate[0], 0xFF00_0000);
    }

    #[test]
    fn heat_ramp_bounds() {
        assert_eq!(heat_color(40, 55, 72, 82), 0xFF34_D399);
        assert_eq!(heat_color(90, 55, 72, 82), 0xFFFF_5A4F);
        let mid = heat_color(72, 55, 72, 82);
        assert_eq!(mid, 0xFFFF_9F0A);
    }
}

// Overlay screen-filter 12x12 tile shader math (CRT, scanlines, LCD, GB, VHS, dot matrix, film).

pub fn filter_alpha_vig(name: &str, x: i32, y: i32) -> (u8, u8) {
    let (a, v) = match name {
        "crt" => {
            let mut a = if y % 4 == 3 { 0.55f32 } else if y % 4 == 2 { 0.2 } else { 0.0 };
            if x % 3 == 2 {
                a = 1.0 - (1.0 - a) * 0.78;
            }
            (a, 0.35f32)
        }
        "scan" => (if y % 3 == 2 { 0.5 } else { 0.0 }, 0.0),
        "lcd" => (if x % 4 == 3 || y % 4 == 3 { 0.32 } else { 0.0 }, 0.0),
        "gb" => (if x % 4 == 3 || y % 4 == 3 { 0.25 } else { 0.0 }, 0.0),
        "film" => (0.0, 0.5),
        "aperture" => {
            let mut a = if x % 3 == 2 { 0.45f32 } else { 0.0 };
            if y % 4 == 3 {
                a = 1.0 - (1.0 - a) * 0.82;
            }
            (a, 0.2)
        }
        "shadow" => {
            let xs = x + ((y / 3) % 2) * 2;
            (if xs % 3 == 2 || y % 3 == 2 { 0.4 } else { 0.0 }, 0.25)
        }
        "softcrt" => (
            if y % 4 == 3 { 0.3 } else if y % 4 == 2 { 0.1 } else { 0.0 },
            0.25,
        ),
        "vhs" => (if y % 2 == 1 { 0.12 } else { 0.0 }, 0.3),
        "dot" => (
            if x % 4 == 3 || y % 4 == 3 {
                0.5
            } else if x % 4 == 0 && y % 4 == 0 {
                0.12
            } else {
                0.0
            },
            0.0,
        ),
        "pocket" | "gblight" => (if x % 4 == 3 || y % 4 == 3 { 0.22 } else { 0.0 }, 0.0),
        _ => (0.0, 0.0),
    };
    (
        (a * 255.0).round().clamp(0.0, 255.0) as u8,
        (v * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

pub fn build_tile_12x12(name: &str, out: &mut [i32]) -> (bool, u8) {
    let mut any = false;
    let mut vig = 0u8;
    for y in 0..12 {
        for x in 0..12 {
            let (a, v) = filter_alpha_vig(name, x, y);
            vig = v;
            let idx = (y * 12 + x) as usize;
            if idx < out.len() {
                out[idx] = (a as i32) << 24;
            }
            if a > 0 {
                any = true;
            }
        }
    }
    (any, vig)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crt_and_off_tiles() {
        let mut buf = [0i32; 144];
        let (any_off, vig_off) = build_tile_12x12("off", &mut buf);
        assert!(!any_off);
        assert_eq!(vig_off, 0);
        let (any_crt, vig_crt) = build_tile_12x12("crt", &mut buf);
        assert!(any_crt);
        assert!(vig_crt > 80);
    }
}

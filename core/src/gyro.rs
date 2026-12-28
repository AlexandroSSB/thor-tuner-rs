// Gyro Aim deadzone, scaling & clamping math (shared from GyroAim.java).

pub fn sens_for_mode(mode: &str) -> f32 {
    match mode {
        "low" => 0.35,
        "med" => 0.60,
        "high" => 0.90,
        _ => 0.0,
    }
}

pub fn compute_stick(yaw: f32, pitch: f32, sens: f32) -> (i32, i32) {
    if sens <= 0.0 {
        return (0, 0);
    }
    let y = if yaw.abs() < 0.06 { 0.0 } else { yaw };
    let p = if pitch.abs() < 0.06 { 0.0 } else { pitch };
    let rx = (y * sens * 16_000.0).round().clamp(-32_767.0, 32_767.0) as i32;
    let ry = (p * sens * 16_000.0).round().clamp(-32_767.0, 32_767.0) as i32;
    (rx, ry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_and_clamp() {
        assert_eq!(compute_stick(0.02, -0.05, 0.9), (0, 0));
        assert_eq!(compute_stick(10.0, -10.0, 0.9), (32_767, -32_767));
        assert_eq!(sens_for_mode("med"), 0.60);
        assert_eq!(sens_for_mode("off"), 0.0);
    }
}

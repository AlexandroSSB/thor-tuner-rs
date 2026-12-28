// Thor Keys RS bottom-screen keyboard helpers: Enter label & nearest-key hit-testing.

pub fn enter_label(action: i32) -> &'static str {
    match action {
        2 => "Go",
        3 => "Search",
        4 => "Send",
        5 => "Next",
        6 => "Done",
        7 => "Back",
        _ => "⏎",
    }
}

/// Given packed `[l0,t0,r0,b0, l1,t1,r1,b1, ...]`, find closest key within padding.
pub fn hit_test(boxes: &[f32], n: usize, x: f32, y: f32) -> i32 {
    let mut best = -1i32;
    let mut bd = f32::MAX;
    let limit = n.min(boxes.len() / 4);
    for i in 0..limit {
        let o = i * 4;
        let (l, t, r, b) = (boxes[o], boxes[o + 1], boxes[o + 2], boxes[o + 3]);
        if y < t - 12.0 || y > b + 12.0 {
            continue;
        }
        let d = if x < l {
            l - x
        } else if x > r {
            x - r
        } else {
            0.0
        };
        if d < bd {
            bd = d;
            best = i as i32;
        }
    }
    if bd < 40.0 { best } else { -1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_and_hit_test() {
        assert_eq!(enter_label(3), "Search");
        assert_eq!(enter_label(99), "⏎");
        let boxes = [0.0, 0.0, 50.0, 50.0, 60.0, 0.0, 120.0, 50.0];
        assert_eq!(hit_test(&boxes, 2, 25.0, 25.0), 0);
        assert_eq!(hit_test(&boxes, 2, 80.0, 25.0), 1);
        assert_eq!(hit_test(&boxes, 2, 250.0, 25.0), -1);
    }
}

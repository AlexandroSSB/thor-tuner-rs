// Pure Rust bottom-screen touchpad gesture recognizer (Voimathor-calibrated thresholds).
// Supports 1-finger move, tap click, tap-and-drag, 2-finger scroll/wheel, and 2-finger right-click.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TouchAction {
    Move(i32, i32),
    Button { left: bool, down: bool },
    Wheel { horizontal: bool, steps: i32 },
}

pub struct TouchpadState {
    down_at: u64,
    last_tap_at: Option<u64>,
    travelled: f32,
    most: usize,
    dragging: bool,
    rest_x: f32,
    rest_y: f32,
    scroll_x: f32,
    scroll_y: f32,
    fingers: Vec<(i32, f32, f32)>,
}

const TAP_MS: u64 = 220;
const DRAG_AFTER_TAP_MS: u64 = 220;
const TAP_SLOP: f32 = 14.0;
const WHEEL_STEP: f32 = 46.0;
const GAIN: f32 = 1.15;

impl Default for TouchpadState {
    fn default() -> Self {
        Self::new()
    }
}

impl TouchpadState {
    pub fn new() -> Self {
        Self {
            down_at: 0,
            last_tap_at: None,
            travelled: 0.0,
            most: 0,
            dragging: false,
            rest_x: 0.0,
            rest_y: 0.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            fingers: Vec::new(),
        }
    }

    pub fn down(&mut self, id: i32, x: f32, y: f32, time_ms: u64) -> Vec<TouchAction> {
        let mut acts = Vec::new();
        self.fingers.retain(|f| f.0 != id);
        if self.fingers.is_empty() {
            self.down_at = time_ms;
            self.travelled = 0.0;
            self.most = 0;
            self.rest_x = 0.0;
            self.rest_y = 0.0;
            self.scroll_x = 0.0;
            self.scroll_y = 0.0;
            if let Some(last) = self.last_tap_at {
                if time_ms.saturating_sub(last) <= DRAG_AFTER_TAP_MS {
                    self.dragging = true;
                    acts.push(TouchAction::Button { left: true, down: true });
                }
            }
        }
        self.fingers.push((id, x, y));
        self.most = self.most.max(self.fingers.len());
        acts
    }

    pub fn mov(&mut self, id: i32, x: f32, y: f32) -> Vec<TouchAction> {
        let mut acts = Vec::new();
        let Some(pos) = self.fingers.iter().position(|f| f.0 == id) else {
            return acts;
        };
        let dx = x - self.fingers[pos].1;
        let dy = y - self.fingers[pos].2;
        self.fingers[pos].1 = x;
        self.fingers[pos].2 = y;
        self.travelled += (dx * dx + dy * dy).sqrt();
        if self.travelled < TAP_SLOP {
            return acts;
        }
        if self.fingers.len() == 2 && !self.dragging {
            self.scroll_x += dx * 0.5;
            self.scroll_y += dy * 0.5;
            if self.scroll_y.abs() >= self.scroll_x.abs() {
                self.scroll_x = 0.0;
            } else {
                self.scroll_y = 0.0;
            }
            let v = (self.scroll_y / WHEEL_STEP) as i32;
            let h = (self.scroll_x / WHEEL_STEP) as i32;
            if v != 0 {
                self.scroll_y -= v as f32 * WHEEL_STEP;
                acts.push(TouchAction::Wheel { horizontal: false, steps: v });
            }
            if h != 0 {
                self.scroll_x -= h as f32 * WHEEL_STEP;
                acts.push(TouchAction::Wheel { horizontal: true, steps: -h });
            }
        } else if self.fingers.len() == 1 || (self.dragging && pos == 0) {
            self.rest_x += dx * GAIN;
            self.rest_y += dy * GAIN;
            let mx = self.rest_x as i32;
            let my = self.rest_y as i32;
            if mx != 0 || my != 0 {
                self.rest_x -= mx as f32;
                self.rest_y -= my as f32;
                acts.push(TouchAction::Move(mx, my));
            }
        }
        acts
    }

    pub fn up(&mut self, id: i32, time_ms: u64) -> Vec<TouchAction> {
        let mut acts = Vec::new();
        self.fingers.retain(|f| f.0 != id);
        if !self.fingers.is_empty() {
            return acts;
        }
        let tap = time_ms.saturating_sub(self.down_at) <= TAP_MS && self.travelled < TAP_SLOP;
        if self.dragging {
            self.dragging = false;
            self.last_tap_at = None;
            acts.push(TouchAction::Button { left: true, down: false });
        } else if tap && self.most == 1 {
            acts.push(TouchAction::Button { left: true, down: true });
            acts.push(TouchAction::Button { left: true, down: false });
            self.last_tap_at = Some(time_ms);
        } else if tap && self.most == 2 {
            acts.push(TouchAction::Button { left: false, down: true });
            acts.push(TouchAction::Button { left: false, down: false });
        }
        acts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_drag_and_two_finger_right_click() {
        let mut tp = TouchpadState::new();
        assert!(tp.down(0, 100.0, 100.0, 0).is_empty());
        let click = tp.up(0, 80);
        assert_eq!(click.len(), 2);
        assert_eq!(click[0], TouchAction::Button { left: true, down: true });
        // Double-tap -> drag
        let drag_start = tp.down(0, 100.0, 100.0, 150);
        assert_eq!(drag_start, vec![TouchAction::Button { left: true, down: true }]);
        assert_eq!(tp.up(0, 400), vec![TouchAction::Button { left: true, down: false }]);
        // Two-finger tap -> right click
        tp.down(0, 10.0, 10.0, 1000);
        tp.down(1, 50.0, 50.0, 1010);
        assert!(tp.up(1, 1080).is_empty());
        let rclick = tp.up(0, 1090);
        assert_eq!(rclick[0], TouchAction::Button { left: false, down: true });
    }

    #[test]
    fn duplicate_down_without_up_does_not_stick_finger() {
        let mut tp = TouchpadState::new();
        tp.down(0, 10.0, 10.0, 0);
        tp.down(0, 20.0, 20.0, 50);
        let acts = tp.up(0, 100);
        // Should remain a 1-finger tap, not a phantom 2-finger right-click
        assert_eq!(acts, vec![
            TouchAction::Button { left: true, down: true },
            TouchAction::Button { left: true, down: false },
        ]);
    }
}

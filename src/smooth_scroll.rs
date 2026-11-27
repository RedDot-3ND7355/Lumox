//! Smooth scrolling, done natively: each mouse-wheel notch becomes a short
//! eased animation of small wheel events, like the SmoothScroll extension
//! (100 px steps, 400 ms, acceleration when the wheel spins fast).
//! Touchpads already scroll smoothly, so their pixel deltas pass straight through.

use std::time::Instant;

struct Pulse {
    start: Instant,
    duration: f32,
    dx: f64,
    dy: f64,
    sent_x: f64,
    sent_y: f64,
}

#[derive(Default)]
pub struct SmoothScroll {
    pulses: Vec<Pulse>,
    last_wheel: Option<Instant>,
    accel: f64,
}

impl SmoothScroll {
    /// A wheel turned by `lines` (vertical) and `cols` (horizontal) notches.
    pub fn add(&mut self, cols: f64, lines: f64, step: f64, time_ms: u32, accelerate: bool) {
        let now = Instant::now();
        // Turning back the other way cancels what's still in flight.
        let new_dir = lines.signum();
        if self
            .pulses
            .iter()
            .any(|p| p.dy.signum() != new_dir && p.dy != 0.0)
        {
            self.pulses.clear();
        }
        // Acceleration: notches less than 50 ms apart scroll further, up to 3×.
        let quick = self
            .last_wheel
            .is_some_and(|t| now.duration_since(t).as_millis() < 50);
        self.accel = if accelerate && quick {
            (self.accel + 0.25).min(3.0)
        } else {
            1.0
        };
        self.last_wheel = Some(now);
        self.pulses.push(Pulse {
            start: now,
            duration: time_ms.max(50) as f32 / 1000.0,
            dx: cols * step * self.accel,
            dy: lines * step * self.accel,
            sent_x: 0.0,
            sent_y: 0.0,
        });
    }

    pub fn is_active(&self) -> bool {
        !self.pulses.is_empty()
    }

    /// How far to scroll this frame (sum of all pulses' progress since the last frame).
    pub fn tick(&mut self) -> Option<(f64, f64)> {
        if self.pulses.is_empty() {
            return None;
        }
        let now = Instant::now();
        let (mut x, mut y) = (0.0, 0.0);
        for p in &mut self.pulses {
            let t = (now.duration_since(p.start).as_secs_f32() / p.duration).min(1.0);
            // Ease out (fast start, gentle stop).
            let e = 1.0 - (1.0 - t as f64).powi(3);
            let (tx, ty) = (p.dx * e, p.dy * e);
            x += tx - p.sent_x;
            y += ty - p.sent_y;
            p.sent_x = tx;
            p.sent_y = ty;
        }
        self.pulses
            .retain(|p| now.duration_since(p.start).as_secs_f32() < p.duration);
        (x.abs() > 0.01 || y.abs() > 0.01).then_some((x, y))
    }
}

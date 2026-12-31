use std::time::Duration;

const TAP_MAX_DURATION: Duration = Duration::from_millis(300);
const TAP_MAX_TRAVEL_PX: f32 = 10.0;
const DOUBLE_TAP_MAX_INTERVAL: Duration = Duration::from_millis(400);
const DOUBLE_TAP_MAX_DISTANCE_PX: f32 = 16.0;

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

#[derive(Debug, Clone, Copy)]
struct PendingTap {
    started_at: Duration,
    start: (f32, f32),
    far: bool,
}

#[derive(Debug, Default)]
pub struct TapDetector {
    pending: Option<PendingTap>,
    last_tap: Option<(Duration, (f32, f32))>,
}

impl TapDetector {
    pub fn begin(&mut self, now: Duration, position: (f32, f32)) {
        self.pending = Some(PendingTap { started_at: now, start: position, far: false });
    }

    pub fn moved(&mut self, position: (f32, f32)) {
        if let Some(pending) = self.pending.as_mut()
            && distance(position, pending.start) > TAP_MAX_TRAVEL_PX
        {
            pending.far = true;
        }
    }

    pub fn cancelled(&mut self) {
        self.pending = None;
    }

    pub fn ended(&mut self, now: Duration, position: (f32, f32)) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        let duration = now.saturating_sub(pending.started_at);
        let is_tap = duration <= TAP_MAX_DURATION && !pending.far && distance(position, pending.start) <= TAP_MAX_TRAVEL_PX;
        if !is_tap {
            return false;
        }
        if let Some((last_at, last_pos)) = self.last_tap
            && now.saturating_sub(last_at) <= DOUBLE_TAP_MAX_INTERVAL
            && distance(position, last_pos) <= DOUBLE_TAP_MAX_DISTANCE_PX
        {
            self.last_tap = None;
            return true;
        }
        self.last_tap = Some((now, position));
        false
    }
}

#[derive(Debug)]
pub struct PinchTracker {
    cumulative: f32,
    active: bool,
}

impl Default for PinchTracker {
    fn default() -> Self {
        Self { cumulative: 1.0, active: false }
    }
}

impl PinchTracker {
    pub fn begin(&mut self) {
        self.cumulative = 1.0;
        self.active = true;
    }

    pub fn end(&mut self) {
        self.reset();
    }

    fn ensure_active(&mut self) {
        if !self.active {
            self.begin();
        }
    }

    fn reset(&mut self) {
        self.cumulative = 1.0;
        self.active = false;
    }

    pub fn absolute_difference(&mut self, delta: f32) -> Option<f32> {
        self.ensure_active();
        if !delta.is_finite() || self.cumulative <= 0.0 {
            self.reset();
            return None;
        }
        let next = self.cumulative + delta;
        if !next.is_finite() || next <= 0.0 {
            self.reset();
            return None;
        }
        let factor = next / self.cumulative;
        self.cumulative = next;
        Some(factor.clamp(0.01, 100.0))
    }

    pub fn relative(&mut self, delta: f32) -> Option<f32> {
        self.ensure_active();
        if !delta.is_finite() {
            self.reset();
            return None;
        }
        let factor = 1.0 + delta;
        if !factor.is_finite() || factor <= 0.0 {
            self.reset();
            return None;
        }
        let next = self.cumulative * factor;
        if !next.is_finite() || next <= 0.0 {
            self.reset();
            return None;
        }
        self.cumulative = next;
        Some(factor.clamp(0.01, 100.0))
    }
}

//! Zoom steps for the code (font size in px) and the Map (a scale factor).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

pub const CODE_MIN: f32 = 10.;
pub const CODE_MAX: f32 = 32.;
pub const CODE_DEFAULT: f32 = 14.;
pub const MAP_MIN: f32 = 0.4;
pub const MAP_MAX: f32 = 2.0;
const MAP_STEP: f32 = 1.1;

/// The code's font size after one zoom step: 1 px at a time, between 10 and 32.
pub fn code_zoom(size: f32, z: Zoom) -> f32 {
    match z {
        Zoom::In => (size + 1.).min(CODE_MAX),
        Zoom::Out => (size - 1.).max(CODE_MIN),
        Zoom::Reset => CODE_DEFAULT,
    }
}

/// The Map's scale after one zoom step: 10 % at a time, between 40 % and 200 %.
pub fn map_zoom(scale: f32, z: Zoom) -> f32 {
    match z {
        Zoom::In => (scale * MAP_STEP).min(MAP_MAX),
        Zoom::Out => (scale / MAP_STEP).max(MAP_MIN),
        Zoom::Reset => 1.0,
    }
}

/// Turns a stream of small zoom amounts (a trackpad pinch, a precision wheel) into whole steps.
/// `1.0` is one step; what is left over waits for the next event.
#[derive(Debug, Default, Clone, Copy)]
pub struct ZoomGesture {
    acc: f32,
}

impl ZoomGesture {
    /// Adds `amount` and returns the whole steps to apply now (positive = in, negative = out).
    pub fn feed(&mut self, amount: f32) -> i32 {
        if !amount.is_finite() {
            return 0;
        }
        // A change of direction starts over: no leftover from the other way.
        if self.acc != 0. && self.acc.signum() != amount.signum() {
            self.acc = 0.;
        }
        self.acc += amount;
        let n = self.acc.trunc();
        self.acc -= n;
        n as i32
    }
}

/// A pinch delta (0.1 = 10 % bigger) as steps: one step per 10 %.
pub fn pinch_steps(delta: f32) -> f32 {
    delta * 10.
}

/// A wheel delta in lines as steps: one notch of a normal mouse (3 lines) is one step.
pub fn wheel_line_steps(lines_y: f32) -> f32 {
    lines_y / 3.
}

/// A wheel delta in pixels as steps (precision touchpads): 50 px is one step.
pub fn wheel_pixel_steps(px_y: f32) -> f32 {
    px_y / 50.
}

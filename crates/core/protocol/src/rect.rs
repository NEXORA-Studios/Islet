use serde::{Deserialize, Serialize};

/// A logical-pixel rectangle of a desktop icon (x, y = top-left; w, h = size).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct IconRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl IconRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Convert a physical-pixel `[left, top, right, bottom]` rectangle to logical pixels.
    pub fn from_physical(left: f64, top: f64, right: f64, bottom: f64, scale_factor: f64) -> Self {
        let s = if scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        Self {
            x: (left / s) as f32,
            y: (top / s) as f32,
            w: ((right - left) / s) as f32,
            h: ((bottom - top) / s) as f32,
        }
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

use std::collections::BTreeMap;

use crate::rect::IconRect;

/// Inputs sent to a theme runtime. All coordinates are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum ThemeEvent {
    /// New desktop icon rectangles, or an empty list when icons are hidden.
    Icons { visible: bool, rects: Vec<IconRect> },
    /// Already-validated parameter changes.
    Params { changed: Vec<(String, f64)> },
    /// Reset all parameters to defaults, then apply `overrides`.
    Reset { overrides: BTreeMap<String, f64> },
    /// Replace the deterministic seed.
    Seed(u32),
    /// Freeze or resume animation and entity simulation.
    Pause(bool),
    /// Logical viewport size and DPI scale factor changed.
    Resize {
        logical_w: u32,
        logical_h: u32,
        scale: f64,
    },
}

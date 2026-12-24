use serde::{Deserialize, Serialize};

/// How icon rectangles are obtained for scene alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconSourceMode {
    /// Use the platform's best source: exact if permitted, otherwise the grid preset.
    #[default]
    Auto,
    /// Only use exact icon rectangles if the platform supports it and permission is granted.
    Exact,
    /// Use the platform's standard grid preset (no real icon access).
    Grid,
    /// Do not align the scene to icons at all (empty layout).
    None,
}

/// Starting corner for a synthetic icon grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridOrigin {
    #[default]
    TopLeft,
    TopRight,
}

/// Override for the synthetic grid preset used when exact icon rectangles are unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GridConfig {
    pub cell_w: f32,
    pub cell_h: f32,
    pub margin_x: f32,
    pub margin_y: f32,
    pub rect_w: f32,
    pub rect_h: f32,
    #[serde(default)]
    pub origin: GridOrigin,
}

impl GridConfig {
    /// Windows / Linux preset: top-left origin, 76x100 grid, margin (4, 6), 76x92 rect.
    pub const fn top_left_default() -> Self {
        Self {
            cell_w: 76.0,
            cell_h: 100.0,
            margin_x: 4.0,
            margin_y: 6.0,
            rect_w: 76.0,
            rect_h: 92.0,
            origin: GridOrigin::TopLeft,
        }
    }

    /// macOS preset: top-right origin, 100x100 grid, margin (20 right, 24 top), 76x92 rect.
    pub const fn top_right_default() -> Self {
        Self {
            cell_w: 100.0,
            cell_h: 100.0,
            margin_x: 20.0,
            margin_y: 24.0,
            rect_w: 76.0,
            rect_h: 92.0,
            origin: GridOrigin::TopRight,
        }
    }

    /// Clamp values to sane ranges and ensure the icon rectangle fits the cell.
    pub fn sanitize(&mut self) {
        let clean = |v: f32, lo: f32, hi: f32, fallback: f32| -> f32 {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                fallback
            }
        };
        self.cell_w = clean(self.cell_w, 32.0, 512.0, 76.0);
        self.cell_h = clean(self.cell_h, 32.0, 512.0, 100.0);
        self.margin_x = clean(self.margin_x, 0.0, 512.0, 4.0);
        self.margin_y = clean(self.margin_y, 0.0, 512.0, 6.0);
        self.rect_w = clean(self.rect_w, 16.0, self.cell_w, 76.0_f32.min(self.cell_w));
        self.rect_h = clean(self.rect_h, 16.0, self.cell_h, 92.0_f32.min(self.cell_h));
    }
}

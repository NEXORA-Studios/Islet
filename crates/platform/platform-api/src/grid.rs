use islet_protocol::{GridConfig, GridOrigin, IconRect};

use crate::{IconSnapshot, IconSource, IconSourceKind};

/// Deterministic synthetic icon grid used when exact desktop icon positions are
/// unavailable. Rectangles are computed in logical pixels; the grid never reads or
/// displays real icon content.
#[derive(Clone, Debug)]
pub struct GridIconSource {
    grid: GridConfig,
    viewport_w: f32,
    viewport_h: f32,
    visible: bool,
}

impl GridIconSource {
    pub fn new(grid: GridConfig, viewport_w: f32, viewport_h: f32, visible: bool) -> Self {
        Self {
            grid,
            viewport_w: viewport_w.max(1.0),
            viewport_h: viewport_h.max(1.0),
            visible,
        }
    }

    pub fn grid(&self) -> &GridConfig {
        &self.grid
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) {
        self.viewport_w = width.max(1.0);
        self.viewport_h = height.max(1.0);
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn columns(&self) -> usize {
        ((self.viewport_w - self.grid.margin_x).max(0.0) / self.grid.cell_w)
            .floor()
            .max(0.0) as usize
    }

    pub fn rows(&self) -> usize {
        ((self.viewport_h - self.grid.margin_y).max(0.0) / self.grid.cell_h)
            .floor()
            .max(0.0) as usize
    }

    /// Cell origin (top-left of the cell) for column/row.
    pub fn cell_origin(&self, col: usize, row: usize) -> (f32, f32) {
        let y = self.grid.margin_y + row as f32 * self.grid.cell_h;
        let x = match self.grid.origin {
            GridOrigin::TopLeft => self.grid.margin_x + col as f32 * self.grid.cell_w,
            GridOrigin::TopRight => {
                self.viewport_w
                    - self.grid.margin_x
                    - self.grid.rect_w
                    - col as f32 * self.grid.cell_w
            }
        };
        (x, y)
    }

    /// All grid rectangles, column-major (top-to-bottom, then next column).
    pub fn rects(&self) -> Vec<IconRect> {
        let mut out = Vec::new();
        if !self.visible {
            return out;
        }
        for col in 0..self.columns() {
            for row in 0..self.rows() {
                let (x, y) = self.cell_origin(col, row);
                out.push(IconRect::new(x, y, self.grid.rect_w, self.grid.rect_h));
            }
        }
        out
    }
}

impl IconSource for GridIconSource {
    fn snapshot(&self) -> IconSnapshot {
        IconSnapshot {
            visible: self.visible,
            rects: self.rects(),
            kind: IconSourceKind::Grid,
        }
    }

    fn kind(&self) -> IconSourceKind {
        IconSourceKind::Grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_left_grid_matches_preset_geometry() {
        // 1920x1080, 76x100 cell, margin (4,6), rect 76x92.
        let src = GridIconSource::new(GridConfig::top_left_default(), 1920.0, 1080.0, true);
        assert_eq!(src.columns(), 25); // floor((1920-4)/76) = 25
        assert_eq!(src.rows(), 10); // floor((1080-6)/100) = 10
        let rects = src.rects();
        assert_eq!(rects.len(), 250);
        assert_eq!(rects[0], IconRect::new(4.0, 6.0, 76.0, 92.0));
        assert_eq!(rects[1], IconRect::new(4.0, 106.0, 76.0, 92.0));
        assert_eq!(rects[10], IconRect::new(80.0, 6.0, 76.0, 92.0));
        // All rects fit inside the viewport.
        assert!(rects
            .iter()
            .all(|r| r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= 1920.0 && r.y + r.h <= 1080.0));
    }

    #[test]
    fn top_right_grid_starts_at_right_margin() {
        let src = GridIconSource::new(GridConfig::top_right_default(), 1920.0, 1080.0, true);
        assert_eq!(src.columns(), 19); // floor((1920-20)/100) = 19
        assert_eq!(src.rows(), 10); // floor((1080-24)/100) = 10
        let rects = src.rects();
        assert_eq!(rects.len(), 190);
        // First cell sits with its right edge at W - margin_x.
        let first = rects[0];
        assert!((first.x + first.w - (1920.0 - 20.0)).abs() < 1e-4);
        assert_eq!(first.y, 24.0);
        // Second column moves leftwards.
        assert!(rects[10].x < first.x);
        assert!(rects
            .iter()
            .all(|r| r.x >= 0.0 && r.x + r.w <= 1920.0 && r.y + r.h <= 1080.0));
    }

    #[test]
    fn hidden_or_tiny_viewport_yields_no_rects() {
        let hidden = GridIconSource::new(GridConfig::top_left_default(), 1920.0, 1080.0, false);
        assert!(hidden.rects().is_empty());
        assert!(!hidden.snapshot().visible);
        let tiny = GridIconSource::new(GridConfig::top_left_default(), 20.0, 20.0, true);
        assert_eq!(tiny.columns(), 0);
        assert_eq!(tiny.rows(), 0);
        assert!(tiny.rects().is_empty());
    }

    #[test]
    fn snapshot_is_deterministic() {
        let src = GridIconSource::new(GridConfig::top_left_default(), 800.0, 600.0, true);
        let a = src.snapshot();
        let b = src.snapshot();
        assert_eq!(a, b);
        assert_eq!(a.kind, IconSourceKind::Grid);
        assert!(a.visible);
    }
}

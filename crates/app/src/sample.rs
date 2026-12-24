//! Shared sample desktop layouts used by the demo window, settings preview and still exports.

use islet_platform_api::PlatformKind;
use islet_protocol::{GridConfig, IconRect};

/// A compact, deterministic sample desktop layout derived from a grid preset.
/// Keeps a few left columns and a few right-side icons so the scene reads like a real
/// desktop; a full every-cell grid would bury the whole scene under icons.
pub fn sample_icons_with_grid(grid: GridConfig, logical_w: f32, logical_h: f32) -> Vec<IconRect> {
    let cell_w = grid.cell_w.max(16.0);
    let cell_h = grid.cell_h.max(16.0);
    let margin_x = grid.margin_x;
    let margin_y = grid.margin_y;
    let origin_top_right = grid.origin == islet_protocol::GridOrigin::TopRight;
    let cols = (((logical_w - margin_x).max(0.0)) / cell_w)
        .floor()
        .max(0.0) as usize;
    let rows = (((logical_h - margin_y).max(0.0)) / cell_h)
        .floor()
        .max(0.0) as usize;
    let cell_origin = |col: usize, row: usize| -> (f32, f32) {
        let y = margin_y + row as f32 * cell_h;
        let x = if origin_top_right {
            logical_w - margin_x - grid.rect_w - col as f32 * cell_w
        } else {
            margin_x + col as f32 * cell_w
        };
        (x, y)
    };
    let mut icons = Vec::new();
    let left_cols = cols.min(3);
    for col in 0..left_cols {
        for row in 0..rows.min(8) {
            let (x, y) = cell_origin(col, row);
            icons.push(IconRect::new(x, y, grid.rect_w, grid.rect_h));
        }
    }
    if cols >= 6 {
        for row in [1usize, 3, 5] {
            if row < rows {
                let (x, y) = cell_origin(cols - 2, row);
                icons.push(IconRect::new(x, y, grid.rect_w, grid.rect_h));
            }
        }
    }
    icons
}

pub fn sample_icons(platform: PlatformKind, logical_w: f32, logical_h: f32) -> Vec<IconRect> {
    sample_icons_with_grid(platform.preset_grid(), logical_w, logical_h)
}

/// A curated default anchor layout used when the desktop currently has no visible icons
/// (for example all icons were moved to another display). Produces a pleasing diagonal
/// constellation of five icons, scaled to the screen; deterministic for a given size.
pub fn default_anchor_icons(logical_w: f32, logical_h: f32) -> Vec<IconRect> {
    let w = logical_w.max(480.0);
    let h = logical_h.max(320.0);
    let s = (w / 1440.0).min(h / 960.0).clamp(0.55, 1.8);
    let iw = 90.0 * s;
    let ih = 108.0 * s;
    let margin_x = (w * 0.04).max(20.0);
    let margin_top = (h * 0.04).max(20.0);
    let margin_bottom = (h * 0.09).max(36.0);
    // Two diagonal pairs: with the default fusion radius each pair merges into an island
    // while the two islands stay separate, giving a balanced archipelago composition.
    let anchors = [(0.20, 0.26), (0.26, 0.40), (0.72, 0.58), (0.66, 0.74)];
    anchors
        .iter()
        .map(|&(ax, ay)| {
            let cx = w * ax;
            let cy = h * ay;
            let x = (cx - iw * 0.5).clamp(margin_x, (w - margin_x - iw).max(margin_x));
            let y = (cy - ih * 0.5).clamp(margin_top, (h - margin_bottom - ih).max(margin_top));
            IconRect::new(x, y, iw, ih)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_anchor_layout_is_curated_and_in_bounds() {
        let icons = default_anchor_icons(1440.0, 960.0);
        assert_eq!(icons.len(), 4);
        for (i, a) in icons.iter().enumerate() {
            assert!(a.x >= 20.0 && a.y >= 20.0);
            assert!(a.x + a.w <= 1440.0 - 20.0);
            assert!(a.y + a.h <= 960.0 - 30.0);
            for b in icons.iter().skip(i + 1) {
                let dx = (a.x + a.w * 0.5 - (b.x + b.w * 0.5)).abs();
                let dy = (a.y + a.h * 0.5 - (b.y + b.h * 0.5)).abs();
                assert!(
                    dx > a.w * 0.9 || dy > a.h * 0.9,
                    "anchor icons should not overlap"
                );
            }
        }
        assert_eq!(icons, default_anchor_icons(1440.0, 960.0));
        let small = default_anchor_icons(800.0, 600.0);
        assert_eq!(small.len(), 4);
        assert!(small
            .iter()
            .all(|r| r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= 800.0 && r.y + r.h <= 600.0));
    }
}

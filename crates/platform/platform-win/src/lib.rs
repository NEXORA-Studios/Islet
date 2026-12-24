//! Windows desktop integration (Tier 1).
//!
//! The native implementation (WorkerW desktop layer, Shell icon rectangles, tray/hotkey,
//! autostart, session monitor) is the next milestone. This module currently provides the
//! platform descriptor, capability matrix, and grid/auto icon source selection so the
//! rest of the workspace can be exercised on any build host.

use islet_platform_api::{
    select_icon_source, Capabilities, GridIconSource, IconSource, PlatformKind,
};
use islet_protocol::{GridConfig, IconSourceMode};

pub mod autostart;

pub const KIND: PlatformKind = PlatformKind::Windows;

/// Windows capability matrix from the platform spec.
pub const fn capabilities() -> Capabilities {
    Capabilities::for_platform(KIND)
}

/// Desktop backend name reported to diagnostics.
pub const BACKEND: &str = "windows-workerw";

/// Resolve the effective icon source for Windows. Exact Shell enumeration is not wired
/// yet; until then `auto`/`exact` fall back to the Windows grid preset (76x100, top-left).
pub fn icon_source(
    mode: IconSourceMode,
    grid_override: Option<GridConfig>,
    logical_w: f32,
    logical_h: f32,
    visible: bool,
) -> Box<dyn IconSource> {
    let grid = grid_override.unwrap_or_else(|| KIND.preset_grid());
    select_icon_source(mode, None, grid, logical_w, logical_h, visible)
}

/// Convenience constructor for the default Windows grid source.
pub fn grid_source(logical_w: f32, logical_h: f32, visible: bool) -> GridIconSource {
    GridIconSource::new(KIND.preset_grid(), logical_w, logical_h, visible)
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_platform_api::IconSourceKind;

    #[test]
    fn capabilities_and_kind() {
        assert_eq!(KIND, PlatformKind::Windows);
        assert!(capabilities().wallpaper_layer);
        assert!(capabilities().exact_icon_rects);
        assert_eq!(BACKEND, "windows-workerw");
    }

    #[test]
    fn grid_fallback_uses_windows_preset() {
        let src = grid_source(1920.0, 1080.0, true);
        assert_eq!(src.kind(), IconSourceKind::Grid);
        let rects = src.rects();
        assert_eq!(
            rects[0],
            islet_protocol::IconRect::new(4.0, 6.0, 76.0, 92.0)
        );
        let auto = icon_source(IconSourceMode::Auto, None, 800.0, 600.0, true);
        assert_eq!(auto.kind(), IconSourceKind::Grid);
        let none = icon_source(IconSourceMode::None, None, 800.0, 600.0, true);
        assert_eq!(none.kind(), IconSourceKind::None);
        let custom = GridConfig {
            cell_w: 90.0,
            ..GridConfig::top_left_default()
        };
        let overridden = icon_source(IconSourceMode::Grid, Some(custom), 800.0, 600.0, true);
        assert_eq!(overridden.snapshot().rects[0].w, 76.0);
        assert!(overridden.snapshot().rects.len() < auto.snapshot().rects.len());
    }
}

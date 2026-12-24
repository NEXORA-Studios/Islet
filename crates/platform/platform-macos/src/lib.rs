//! macOS desktop integration (Tier 1).
//!
//! The native implementation (desktop-level NSWindow behind Finder icons, Accessibility
//! icon rectangles with grid fallback, menu bar / hotkey / LaunchAgent / session monitor)
//! is the next milestone. This module currently provides the platform descriptor,
//! capability matrix, and the macOS grid fallback preset.

use islet_platform_api::{
    select_icon_source, Capabilities, GridIconSource, IconSource, PlatformKind,
};
use islet_protocol::{GridConfig, IconSourceMode};

pub mod autostart;

pub const KIND: PlatformKind = PlatformKind::MacOS;

pub const fn capabilities() -> Capabilities {
    Capabilities::for_platform(KIND)
}

pub const BACKEND: &str = "macos-desktop-window";

/// Resolve the effective icon source for macOS. Exact Finder capture requires
/// Accessibility permission and is not wired yet; `auto`/`exact` currently fall back to
/// the macOS grid preset (100x100, top-right origin).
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

pub fn grid_source(logical_w: f32, logical_h: f32, visible: bool) -> GridIconSource {
    GridIconSource::new(KIND.preset_grid(), logical_w, logical_h, visible)
}

/// Whether the process currently has Accessibility permission. Not implemented yet.
pub fn accessibility_permission_granted() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_platform_api::IconSourceKind;

    #[test]
    fn capabilities_and_kind() {
        assert_eq!(KIND, PlatformKind::MacOS);
        assert!(capabilities().wallpaper_layer);
        assert!(capabilities().exact_icon_rects);
        assert!(!accessibility_permission_granted());
    }

    #[test]
    fn grid_fallback_uses_top_right_preset() {
        let src = grid_source(1920.0, 1080.0, true);
        assert_eq!(src.kind(), IconSourceKind::Grid);
        let rects = src.rects();
        let first = rects[0];
        assert_eq!(first.y, 24.0);
        assert!((first.x + first.w - (1920.0 - 20.0)).abs() < 1e-4);
        let auto = icon_source(IconSourceMode::Auto, None, 1920.0, 1080.0, true);
        assert_eq!(auto.kind(), IconSourceKind::Grid);
        assert_eq!(auto.snapshot().rects[0], first);
    }
}

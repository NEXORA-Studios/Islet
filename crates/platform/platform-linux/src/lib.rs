//! Linux desktop integration (KDE Plasma first).
//!
//! Two desktop backends are planned:
//! - Plasma wallpaper plugin bridge (primary for KDE Plasma 5/6 on X11 and Wayland)
//! - generic X11 desktop-type window (best effort for other X11 desktops)
//!
//! The native backends (shared-memory frame bridge, SNI tray, XDG autostart, logind
//! session monitor) are the next milestone. This module currently provides the platform
//! descriptor, capability matrix and grid fallback preset.

use islet_platform_api::{
    select_icon_source, Capabilities, GridIconSource, IconSource, PlatformKind,
};
use islet_protocol::{GridConfig, IconSourceMode};

pub mod autostart;
pub mod plasma;
pub mod plasma_positions;
#[cfg(target_os = "linux")]
pub mod tray;
#[cfg(target_os = "linux")]
pub mod x11;

pub use autostart::XdgAutostart;

pub const KIND: PlatformKind = PlatformKind::Linux;

pub const fn capabilities() -> Capabilities {
    Capabilities::for_platform(KIND)
}

pub const BACKEND_PLASMA: &str = "kde-plasma-wallpaper-plugin";
pub const BACKEND_X11: &str = "x11-desktop-window";
pub const XDG_AUTOSTART_FILE: &str = "islet.desktop";

/// Resolve the effective icon source for Linux. Exact capture (AT-SPI / Plasma layout) is
/// not wired yet; `auto`/`exact` currently fall back to the Linux grid preset
/// (76x100, top-left).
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

/// Preferred desktop backend for a session type (`x11`, `wayland`, or other).
pub fn preferred_backend(session_type: &str) -> &'static str {
    match session_type.trim().to_ascii_lowercase().as_str() {
        "wayland" => BACKEND_PLASMA,
        _ => BACKEND_PLASMA,
    }
}

/// Content of the XDG autostart `.desktop` entry (used by tests and the installer).
pub fn xdg_autostart_entry(exec_path: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Islet\nComment=A small landscape for your icons\nExec=\"{exec_path}\" --autostart\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_platform_api::IconSourceKind;

    #[test]
    fn capabilities_and_backends() {
        assert_eq!(KIND, PlatformKind::Linux);
        let caps = capabilities();
        assert!(caps.wallpaper_layer);
        assert!(caps.tray && caps.autostart);
        assert!(!caps.exact_icon_rects);
        assert_eq!(preferred_backend("wayland"), BACKEND_PLASMA);
        assert_eq!(preferred_backend("x11"), BACKEND_PLASMA);
    }

    #[test]
    fn grid_fallback_uses_linux_preset() {
        let src = grid_source(1920.0, 1080.0, true);
        assert_eq!(src.kind(), IconSourceKind::Grid);
        assert_eq!(
            src.rects()[0],
            islet_protocol::IconRect::new(4.0, 6.0, 76.0, 92.0)
        );
        let auto = icon_source(IconSourceMode::Auto, None, 800.0, 600.0, true);
        assert_eq!(auto.kind(), IconSourceKind::Grid);
    }

    #[test]
    fn xdg_autostart_entry_is_valid() {
        let entry = xdg_autostart_entry("/usr/bin/islet");
        assert!(entry.contains("Exec=\"/usr/bin/islet\" --autostart"));
        assert!(entry.contains("X-GNOME-Autostart-enabled=true"));
        assert_eq!(XDG_AUTOSTART_FILE, "islet.desktop");
    }
}

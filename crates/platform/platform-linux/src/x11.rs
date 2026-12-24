//! X11 desktop-layer support (best-effort for non-KDE X11 desktops).
//!
//! Sets EWMH window properties so a window is treated as desktop background:
//! `_NET_WM_WINDOW_TYPE_DESKTOP`, below, sticky, skip-taskbar and skip-pager. This is
//! applied to a window created by winit (before or right after mapping). KDE Plasma uses
//! the wallpaper-plugin bridge instead, since its containment draws both wallpaper and
//! icons in one window.

#![cfg(target_os = "linux")]

use islet_platform_api::{DesktopLayer, LayerStatus, PlatformError};

pub fn configure_x11_desktop_window(window_id: u32) -> Result<(), PlatformError> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    let (conn, _screen) = x11rb::connect(None)
        .map_err(|e| PlatformError::Other(format!("X11 connect failed: {e}")))?;
    let win = window_id;
    let intern = |name: &str| -> Result<u32, PlatformError> {
        conn.intern_atom(false, name.as_bytes())
            .map_err(|e| PlatformError::Other(e.to_string()))?
            .reply()
            .map(|r| r.atom)
            .map_err(|e| PlatformError::Other(e.to_string()))
    };
    let wm_type = intern("_NET_WM_WINDOW_TYPE")?;
    let wm_type_desktop = intern("_NET_WM_WINDOW_TYPE_DESKTOP")?;
    let wm_state = intern("_NET_WM_STATE")?;
    let state_below = intern("_NET_WM_STATE_BELOW")?;
    let state_sticky = intern("_NET_WM_STATE_STICKY")?;
    let state_skip_taskbar = intern("_NET_WM_STATE_SKIP_TASKBAR")?;
    let state_skip_pager = intern("_NET_WM_STATE_SKIP_PAGER")?;

    let atoms = [wm_type_desktop];
    conn.change_property32(PropMode::REPLACE, win, wm_type, AtomEnum::ATOM, &atoms)
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    let states = [
        state_below,
        state_sticky,
        state_skip_taskbar,
        state_skip_pager,
    ];
    conn.change_property32(PropMode::REPLACE, win, wm_state, AtomEnum::ATOM, &states)
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    conn.flush()
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    Ok(())
}

/// Minimal state holder for the generic X11 desktop-window layer.
#[derive(Debug, Default)]
pub struct X11DesktopLayer {
    attached: bool,
}

impl X11DesktopLayer {
    pub fn new() -> Self {
        Self::default()
    }
}

impl DesktopLayer for X11DesktopLayer {
    fn status(&self) -> LayerStatus {
        if self.attached {
            LayerStatus::Attached
        } else {
            LayerStatus::Detached
        }
    }

    fn attach(&mut self) -> Result<(), PlatformError> {
        if std::env::var_os("DISPLAY").is_none() {
            return Err(PlatformError::Unavailable("X11 DISPLAY not set"));
        }
        self.attached = true;
        Ok(())
    }

    fn detach(&mut self) {
        self.attached = false;
    }
}

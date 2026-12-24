//! Platform abstraction contracts shared by the host, settings UI and tests.
//!
//! Concrete platform crates (`islet-platform-win`, `-macos`, `-linux`) implement these
//! traits using native APIs. This crate also provides the cross-platform synthetic grid
//! icon source used whenever exact desktop icon rectangles are unavailable.

use islet_protocol::{GridConfig, IconRect, IconSourceMode, UpdateStatus};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod grid;

pub use grid::GridIconSource;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("platform capability unavailable: {0}")]
    Unavailable(&'static str),
    #[error("permission denied: {0}")]
    PermissionDenied(&'static str),
    #[error("platform error: {0}")]
    Other(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlatformKind {
    Windows,
    MacOS,
    Linux,
    Other,
}

impl PlatformKind {
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            PlatformKind::Windows
        } else if cfg!(target_os = "macos") {
            PlatformKind::MacOS
        } else if cfg!(target_os = "linux") {
            PlatformKind::Linux
        } else {
            PlatformKind::Other
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            PlatformKind::Windows => "windows",
            PlatformKind::MacOS => "macos",
            PlatformKind::Linux => "linux",
            PlatformKind::Other => "other",
        }
    }

    /// Default synthetic icon grid preset for fallback mode.
    pub const fn preset_grid(self) -> GridConfig {
        match self {
            PlatformKind::Windows | PlatformKind::Linux => GridConfig::top_left_default(),
            PlatformKind::MacOS => GridConfig::top_right_default(),
            PlatformKind::Other => GridConfig::top_left_default(),
        }
    }
}

/// Static capability matrix for a platform (see `docs/spec/08-platform-integration.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub wallpaper_layer: bool,
    pub exact_icon_rects: bool,
    pub icon_visibility: bool,
    pub tray: bool,
    pub global_hotkey: bool,
    pub autostart: bool,
    pub fullscreen_pause: bool,
    pub session_pause: bool,
    pub clipboard: bool,
    pub update: bool,
}

impl Capabilities {
    pub const fn none() -> Self {
        Self {
            wallpaper_layer: false,
            exact_icon_rects: false,
            icon_visibility: false,
            tray: false,
            global_hotkey: false,
            autostart: false,
            fullscreen_pause: false,
            session_pause: false,
            clipboard: false,
            update: false,
        }
    }

    /// Capability matrix from the platform spec (Tier 1 platforms).
    pub const fn for_platform(kind: PlatformKind) -> Self {
        match kind {
            PlatformKind::Windows => Self {
                wallpaper_layer: true,
                exact_icon_rects: true,
                icon_visibility: true,
                tray: true,
                global_hotkey: true,
                autostart: true,
                fullscreen_pause: true,
                session_pause: true,
                clipboard: true,
                update: true,
            },
            PlatformKind::MacOS => Self {
                wallpaper_layer: true,
                exact_icon_rects: true,
                icon_visibility: true,
                tray: true,
                global_hotkey: true,
                autostart: true,
                fullscreen_pause: true,
                session_pause: true,
                clipboard: true,
                update: true,
            },
            PlatformKind::Linux => Self {
                wallpaper_layer: true,
                // Exact icon rectangles are best-effort on Linux; the grid fallback is the
                // guaranteed path. The Linux crate reports the effective source at runtime.
                exact_icon_rects: false,
                icon_visibility: false,
                tray: true,
                global_hotkey: true,
                autostart: true,
                fullscreen_pause: true,
                session_pause: true,
                clipboard: true,
                update: true,
            },
            PlatformKind::Other => Self::none(),
        }
    }
}

/// How an icon source produced its rectangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconSourceKind {
    /// Exact system desktop icon rectangles.
    Exact,
    /// Synthetic standard grid preset.
    Grid,
    /// No icon alignment (empty layout).
    None,
}

/// Placeholder shown in the preview next to the icon count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewIconState {
    Exact(usize),
    Grid,
    Hidden,
    None,
}

/// Snapshot of the desktop icons. Rectangles are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct IconSnapshot {
    pub visible: bool,
    pub rects: Vec<IconRect>,
    pub kind: IconSourceKind,
}

impl IconSnapshot {
    pub fn empty(kind: IconSourceKind) -> Self {
        Self {
            visible: true,
            rects: Vec::new(),
            kind,
        }
    }

    pub fn preview_state(&self) -> PreviewIconState {
        match self.kind {
            IconSourceKind::None => PreviewIconState::None,
            IconSourceKind::Grid => {
                if self.visible {
                    PreviewIconState::Grid
                } else {
                    PreviewIconState::Hidden
                }
            }
            IconSourceKind::Exact => {
                if !self.visible {
                    PreviewIconState::Hidden
                } else {
                    PreviewIconState::Exact(self.rects.len())
                }
            }
        }
    }
}

/// Source of desktop icon rectangles and visibility.
pub trait IconSource: Send {
    fn snapshot(&self) -> IconSnapshot;
    fn kind(&self) -> IconSourceKind;
}

/// An icon source with no icon alignment at all.
pub struct NoIconSource;

impl IconSource for NoIconSource {
    fn snapshot(&self) -> IconSnapshot {
        IconSnapshot::empty(IconSourceKind::None)
    }

    fn kind(&self) -> IconSourceKind {
        IconSourceKind::None
    }
}

/// An icon source backed by a fixed rectangle list (tests/demo).
pub struct FixedIconSource {
    pub visible: bool,
    pub rects: Vec<IconRect>,
    pub kind: IconSourceKind,
}

impl IconSource for FixedIconSource {
    fn snapshot(&self) -> IconSnapshot {
        IconSnapshot {
            visible: self.visible,
            rects: self.rects.clone(),
            kind: self.kind,
        }
    }

    fn kind(&self) -> IconSourceKind {
        self.kind
    }
}

/// Factory helper implementing the `auto/exact/grid/none` fallback chain.
///
/// Platform crates pass their exact source (if implemented) or `None` when exact capture is
/// unavailable; `Auto` then falls back to the grid preset and `Exact` degrades to grid too
/// unless the caller explicitly passes an exact source.
pub fn select_icon_source(
    mode: IconSourceMode,
    exact: Option<Box<dyn IconSource>>,
    grid: GridConfig,
    viewport_logical_w: f32,
    viewport_logical_h: f32,
    visible: bool,
) -> Box<dyn IconSource> {
    match mode {
        IconSourceMode::None => Box::new(NoIconSource),
        IconSourceMode::Grid => Box::new(GridIconSource::new(
            grid,
            viewport_logical_w,
            viewport_logical_h,
            visible,
        )),
        IconSourceMode::Exact => exact.unwrap_or_else(|| {
            Box::new(GridIconSource::new(
                grid,
                viewport_logical_w,
                viewport_logical_h,
                visible,
            ))
        }),
        IconSourceMode::Auto => exact.unwrap_or_else(|| {
            Box::new(GridIconSource::new(
                grid,
                viewport_logical_w,
                viewport_logical_h,
                visible,
            ))
        }),
    }
}

/// Status of the desktop wallpaper layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayerStatus {
    Detached,
    Attached,
    Unavailable { reason: String },
    Stopped { reason: String },
}

/// Platform desktop integration (wallpaper layer / desktop window / Plasma bridge).
pub trait DesktopLayer: Send {
    fn status(&self) -> LayerStatus;
    fn attach(&mut self) -> Result<(), PlatformError>;
    fn detach(&mut self);
}

/// Session state used to pause/resume the animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Active,
    FullscreenCovered,
    Locked,
    Asleep,
}

impl SessionState {
    pub fn should_pause(self) -> bool {
        !matches!(self, SessionState::Active)
    }
}

pub trait SessionMonitor: Send {
    fn state(&self) -> SessionState;
}

/// Autostart integration.
pub trait AutostartService: Send {
    fn is_enabled(&self) -> Result<bool, PlatformError>;
    fn set(&self, enabled: bool) -> Result<(), PlatformError>;
    /// Optional security-software name when the last login was blocked.
    fn blocked_info(&self) -> Option<BlockedInfo> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedInfo {
    pub software: Option<String>,
}

/// Update provider contract. The bundled provider is an offline stub.
pub trait UpdateProvider: Send {
    fn check(&self) -> UpdateStatus;
    fn install(&self, version: &str) -> UpdateStatus;
}

/// Default no-network update provider used until a real service is configured.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalStubProvider;

impl UpdateProvider for LocalStubProvider {
    fn check(&self) -> UpdateStatus {
        UpdateStatus::Idle
    }

    fn install(&self, _version: &str) -> UpdateStatus {
        UpdateStatus::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_protocol::IconSourceMode;

    #[test]
    fn capability_matrix_matches_spec_for_tier1_platforms() {
        let win = Capabilities::for_platform(PlatformKind::Windows);
        assert!(win.wallpaper_layer && win.exact_icon_rects && win.icon_visibility);
        assert!(win.tray && win.global_hotkey && win.autostart && win.fullscreen_pause);
        let mac = Capabilities::for_platform(PlatformKind::MacOS);
        assert!(mac.wallpaper_layer && mac.exact_icon_rects && mac.tray && mac.autostart);
        let lin = Capabilities::for_platform(PlatformKind::Linux);
        assert!(lin.wallpaper_layer && lin.tray && lin.autostart && lin.clipboard);
        assert!(
            !lin.exact_icon_rects,
            "Linux exact capture is best-effort/fallback"
        );
        assert_eq!(
            Capabilities::for_platform(PlatformKind::Other),
            Capabilities::none()
        );
    }

    #[test]
    fn preset_grids_match_spec() {
        assert_eq!(
            PlatformKind::Windows.preset_grid(),
            GridConfig::top_left_default()
        );
        assert_eq!(
            PlatformKind::Linux.preset_grid(),
            GridConfig::top_left_default()
        );
        assert_eq!(
            PlatformKind::MacOS.preset_grid(),
            GridConfig::top_right_default()
        );
        let mac = PlatformKind::MacOS.preset_grid();
        assert_eq!(mac.origin, islet_protocol::GridOrigin::TopRight);
        assert_eq!(mac.cell_w, 100.0);
        assert_eq!(mac.margin_x, 20.0);
        assert_eq!(mac.margin_y, 24.0);
        let win = PlatformKind::Windows.preset_grid();
        assert_eq!(win.origin, islet_protocol::GridOrigin::TopLeft);
        assert_eq!(win.cell_w, 76.0);
        assert_eq!(win.cell_h, 100.0);
    }

    #[test]
    fn source_selection_falls_back_gracefully() {
        let grid = GridConfig::top_left_default();
        let src = select_icon_source(IconSourceMode::None, None, grid, 800.0, 600.0, true);
        assert_eq!(src.kind(), IconSourceKind::None);
        assert_eq!(src.snapshot().rects.len(), 0);
        let src = select_icon_source(IconSourceMode::Grid, None, grid, 800.0, 600.0, true);
        assert_eq!(src.kind(), IconSourceKind::Grid);
        assert!(!src.snapshot().rects.is_empty());
        let src = select_icon_source(IconSourceMode::Auto, None, grid, 800.0, 600.0, false);
        assert_eq!(src.kind(), IconSourceKind::Grid);
        assert!(src.snapshot().rects.is_empty());
        let exact = FixedIconSource {
            visible: true,
            rects: vec![IconRect::new(10.0, 20.0, 76.0, 92.0)],
            kind: IconSourceKind::Exact,
        };
        let src = select_icon_source(
            IconSourceMode::Auto,
            Some(Box::new(exact)),
            grid,
            800.0,
            600.0,
            true,
        );
        assert_eq!(src.kind(), IconSourceKind::Exact);
        assert_eq!(src.snapshot().rects.len(), 1);
        // Exact without a provider degrades to the grid instead of failing.
        let src = select_icon_source(IconSourceMode::Exact, None, grid, 800.0, 600.0, true);
        assert_eq!(src.kind(), IconSourceKind::Grid);
    }

    #[test]
    fn preview_state_mapping() {
        let exact = IconSnapshot {
            visible: true,
            rects: vec![IconRect::new(0.0, 0.0, 1.0, 1.0); 3],
            kind: IconSourceKind::Exact,
        };
        assert_eq!(exact.preview_state(), PreviewIconState::Exact(3));
        let hidden = IconSnapshot {
            visible: false,
            rects: Vec::new(),
            kind: IconSourceKind::Exact,
        };
        assert_eq!(hidden.preview_state(), PreviewIconState::Hidden);
        let grid = IconSnapshot::empty(IconSourceKind::Grid);
        assert_eq!(grid.preview_state(), PreviewIconState::Grid);
        let none = IconSnapshot::empty(IconSourceKind::None);
        assert_eq!(none.preview_state(), PreviewIconState::None);
    }

    #[test]
    fn local_stub_update_provider_is_idle() {
        use islet_protocol::UpdateStatus;
        assert_eq!(LocalStubProvider.check(), UpdateStatus::Idle);
        assert_eq!(LocalStubProvider.install("1.0.0"), UpdateStatus::Idle);
    }
}

//! Shared contracts between the Islet host, settings UI, themes and sharing code.
//!
//! This crate is deliberately free of platform, GPU and UI dependencies so every other
//! crate in the workspace can depend on it. It defines:
//!
//! - theme identity and parameter descriptors ([`theme`])
//! - validated per-theme parameter values ([`params`])
//! - runtime events ([`events`])
//! - update state machine types ([`update`])
//! - logical icon rectangles ([`rect`])

pub mod events;
pub mod icon;
pub mod params;
pub mod rect;
pub mod theme;
pub mod update;

pub use events::ThemeEvent;
pub use icon::{GridConfig, GridOrigin, IconSourceMode};
pub use params::{param_spec, ParamError, ThemeValues};
pub use rect::IconRect;
pub use theme::{
    ParamGroup, ParamKind, ParamSpec, ThemeEngine, ThemeId, ThemeMeta, ThemeSource, ValueFormat,
};
pub use update::{UpdateErrorCode, UpdateStatus};

/// Inclusive upper bound for persisted random seeds.
pub const SEED_MAX: u32 = 999_999;

/// Normalize any integer to the valid seed range.
pub fn normalize_seed(seed: u32) -> u32 {
    seed % (SEED_MAX + 1)
}

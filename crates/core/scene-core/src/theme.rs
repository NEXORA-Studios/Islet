use islet_protocol::{ThemeEvent, ThemeMeta};

/// Renderer-agnostic theme runtime interface.
///
/// The renderer crate drives `apply`/`step` and reads GPU resources produced by the
/// concrete theme implementations. Presentation (window surface, offscreen preview,
/// share snapshots) is intentionally not part of this trait.
pub trait ThemeRuntime {
    fn meta(&self) -> &'static ThemeMeta;

    /// Apply a validated input event (icons, parameters, seed, pause, resize).
    fn apply(&mut self, event: ThemeEvent);

    /// Advance entity simulation and animation timers.
    ///
    /// `active_secs` is the accumulated active (non-paused) time in seconds; paused themes
    /// must not change their state.
    fn step(&mut self, dt_secs: f64, active_secs: f64);
}

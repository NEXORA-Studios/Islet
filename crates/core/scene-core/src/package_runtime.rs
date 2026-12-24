//! Runtime state for package-defined themes using the generic shader interface.
//!
//! The runtime owns the icon distance field, morphing, pause state and validated parameter
//! values. Engine-specific themes (`sunrise`, `greenfield`) use their own runtimes; this type
//! is what user theme packages get by default.

use islet_protocol::{normalize_seed, IconRect, ThemeEvent, ThemeMeta, ThemeValues};

use crate::field::{compute_field, MorphField, FIELD_STEP, MORPH_MS, MORPH_OPENING_MS};
use crate::theme::ThemeRuntime;

/// Which parameter and fallback drives the icon distance field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackageFieldConfig {
    pub sigma_key: &'static str,
    pub sigma_default: f32,
    pub warp_key: Option<&'static str>,
    pub warp_default: f32,
}

impl Default for PackageFieldConfig {
    fn default() -> Self {
        Self {
            sigma_key: "sigma",
            sigma_default: 96.0,
            warp_key: Some("warp"),
            warp_default: 34.0,
        }
    }
}

/// Renderer-agnostic runtime for package-defined themes.
#[derive(Clone, Debug)]
pub struct PackageRuntime {
    meta: &'static ThemeMeta,
    values: ThemeValues,
    seed: u32,
    viewport: (f32, f32, f64),
    icons: Vec<IconRect>,
    icons_visible: bool,
    morph: MorphField,
    paused: bool,
    active_secs: f64,
    layout_committed: bool,
    field: PackageFieldConfig,
}

impl PackageRuntime {
    pub fn new(
        meta: &'static ThemeMeta,
        seed: u32,
        values: &ThemeValues,
        logical_w: f32,
        logical_h: f32,
        scale: f64,
        field: PackageFieldConfig,
    ) -> Self {
        let mut this = Self {
            meta,
            values: values.clone(),
            seed: normalize_seed(seed),
            viewport: (logical_w, logical_h, scale),
            icons: Vec::new(),
            icons_visible: true,
            morph: MorphField::settled(compute_field(
                &[],
                field.sigma_default,
                field.warp_default,
                logical_w,
                logical_h,
                normalize_seed(seed),
            )),
            paused: false,
            active_secs: 0.0,
            layout_committed: false,
            field,
        };
        this.recompute_field(None);
        this
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    pub fn viewport(&self) -> (f32, f32, f64) {
        self.viewport
    }

    pub fn icons(&self) -> &[IconRect] {
        &self.icons
    }

    pub fn icons_visible(&self) -> bool {
        self.icons_visible
    }

    pub fn values(&self) -> &ThemeValues {
        &self.values
    }

    pub fn morph(&self) -> &MorphField {
        &self.morph
    }

    pub fn sample_field(&self, x: f32, y: f32) -> f32 {
        self.morph.sample(x, y)
    }

    pub fn field_step() -> f32 {
        FIELD_STEP
    }

    pub fn active_secs(&self) -> f64 {
        self.active_secs
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn adaptive(&self) -> bool {
        !self.meta.adaptive || self.values.get("adaptive").unwrap_or(1.0) >= 0.5
    }

    fn sigma(&self) -> f32 {
        self.values
            .get(self.field.sigma_key)
            .unwrap_or(self.field.sigma_default as f64) as f32
    }

    fn warp(&self) -> f32 {
        match self.field.warp_key {
            Some(key) => self
                .values
                .get(key)
                .unwrap_or(self.field.warp_default as f64) as f32,
            None => self.field.warp_default,
        }
    }

    fn effective_icons(&self) -> Vec<IconRect> {
        if self.icons_visible && self.adaptive() {
            self.icons.clone()
        } else {
            Vec::new()
        }
    }

    fn recompute_field(&mut self, morph_ms: Option<f64>) {
        let field = compute_field(
            &self.effective_icons(),
            self.sigma(),
            self.warp(),
            self.viewport.0,
            self.viewport.1,
            self.seed,
        );
        match morph_ms {
            Some(ms) => self.morph.morph_to(field, self.active_secs, ms),
            None => self.morph.set_instant(field, self.active_secs),
        }
    }

    fn apply_param_changes(&mut self, changes: &[(String, f64)]) {
        let mut field_dirty = false;
        for (key, value) in changes {
            let old_sigma = self.values.get(self.field.sigma_key);
            let old_warp = self.field.warp_key.and_then(|k| self.values.get(k));
            let old_adaptive = self.adaptive();
            let Ok(valid) = self.values.set(key, *value) else {
                continue;
            };
            if key == self.field.sigma_key {
                field_dirty |= old_sigma != Some(valid);
            }
            if self.field.warp_key == Some(key.as_str()) {
                field_dirty |= old_warp != Some(valid);
            }
            if self.meta.adaptive && key == "adaptive" {
                field_dirty |= old_adaptive != (valid >= 0.5);
            }
        }
        if field_dirty {
            self.recompute_field(None);
        }
    }
}

impl ThemeRuntime for PackageRuntime {
    fn meta(&self) -> &'static ThemeMeta {
        self.meta
    }

    fn apply(&mut self, event: ThemeEvent) {
        match event {
            ThemeEvent::Icons { visible, rects } => {
                let previous = self.effective_icons();
                self.icons_visible = visible;
                self.icons = rects;
                let next = self.effective_icons();
                if !self.layout_committed {
                    self.recompute_field(Some(MORPH_OPENING_MS));
                    self.layout_committed = true;
                } else if previous != next {
                    self.recompute_field(Some(MORPH_MS));
                }
            }
            ThemeEvent::Params { changed } => self.apply_param_changes(&changed),
            ThemeEvent::Reset { overrides } => {
                let changed = self.values.reset(&overrides);
                if changed.iter().any(|(key, _)| {
                    key == self.field.sigma_key
                        || self.field.warp_key == Some(key.as_str())
                        || (self.meta.adaptive && key == "adaptive")
                }) {
                    self.recompute_field(None);
                }
            }
            ThemeEvent::Seed(seed) => {
                let seed = normalize_seed(seed);
                if seed != self.seed {
                    self.seed = seed;
                    self.recompute_field(None);
                }
            }
            ThemeEvent::Pause(value) => self.paused = value,
            ThemeEvent::Resize {
                logical_w,
                logical_h,
                scale,
            } => {
                self.viewport = (logical_w as f32, logical_h as f32, scale);
                self.recompute_field(None);
            }
        }
    }

    fn step(&mut self, _dt_secs: f64, active_secs: f64) {
        if self.paused {
            return;
        }
        if active_secs.is_finite() && active_secs >= self.active_secs {
            self.active_secs = active_secs;
        }
        self.morph.update(self.active_secs);
    }
}

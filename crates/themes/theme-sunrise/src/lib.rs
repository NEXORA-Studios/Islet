//! Theme `sunrise` (晨湾 / Sunrise): metadata and runtime state.
//!
//! The WGSL scene shader and entity simulation (kayaks, gulls) are layered on top
//! of this runtime in the render milestone; this crate already owns parameter metadata,
//! field/morph state and the validated event handling contract.

use islet_protocol::{
    normalize_seed, IconRect, ParamGroup, ParamKind, ParamSpec, ThemeEvent, ThemeId, ThemeMeta,
    ThemeSource, ThemeValues, ValueFormat,
};
use islet_scene_core::{
    compute_field, MorphField, ThemeRuntime, FIELD_STEP, MORPH_MS, MORPH_OPENING_MS,
};

static SHORELINE_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        key: "sigma",
        label_key: "themes.sunrise.params.sigma.label",
        hint_key: Some("themes.sunrise.params.sigma.hint"),
        kind: ParamKind::Slider {
            min: 40.0,
            max: 200.0,
            step: 1.0,
            default: 128.0,
            unit_key: Some("themes.sunrise.params.sigma.unit"),
            format: ValueFormat::Number,
        },
    },
    ParamSpec {
        key: "warp",
        label_key: "themes.sunrise.params.warp.label",
        hint_key: Some("themes.sunrise.params.warp.hint"),
        kind: ParamKind::Slider {
            min: 0.0,
            max: 80.0,
            step: 1.0,
            default: 34.0,
            unit_key: None,
            format: ValueFormat::Number,
        },
    },
];

static WATER_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        key: "shoal",
        label_key: "themes.sunrise.params.shoal.label",
        hint_key: Some("themes.sunrise.params.shoal.hint"),
        kind: ParamKind::Slider {
            min: 0.0,
            max: 300.0,
            step: 1.0,
            default: 110.0,
            unit_key: Some("themes.sunrise.params.shoal.unit"),
            format: ValueFormat::Number,
        },
    },
    ParamSpec {
        key: "shallow",
        label_key: "themes.sunrise.params.shallow.label",
        hint_key: Some("themes.sunrise.params.shallow.hint"),
        kind: ParamKind::Slider {
            min: 120.0,
            max: 700.0,
            step: 1.0,
            default: 260.0,
            unit_key: Some("themes.sunrise.params.shallow.unit"),
            format: ValueFormat::Number,
        },
    },
];

static DETAIL_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        key: "kayaks",
        label_key: "themes.sunrise.params.kayaks.label",
        hint_key: Some("themes.sunrise.params.kayaks.hint"),
        kind: ParamKind::Slider {
            min: 0.0,
            max: 4.0,
            step: 1.0,
            default: 2.0,
            unit_key: Some("themes.sunrise.params.kayaks.unit"),
            format: ValueFormat::Number,
        },
    },
    ParamSpec {
        key: "birds",
        label_key: "themes.sunrise.params.birds.label",
        hint_key: Some("themes.sunrise.params.birds.hint"),
        kind: ParamKind::Slider {
            min: 0.0,
            max: 8.0,
            step: 1.0,
            default: 3.0,
            unit_key: Some("themes.sunrise.params.birds.unit"),
            format: ValueFormat::Number,
        },
    },
];

static GROUPS: &[ParamGroup] = &[
    ParamGroup {
        name_key: "themes.sunrise.groups.shoreline",
        params: SHORELINE_PARAMS,
        soon_keys: &[],
    },
    ParamGroup {
        name_key: "themes.sunrise.groups.water",
        params: WATER_PARAMS,
        soon_keys: &[],
    },
    ParamGroup {
        name_key: "themes.sunrise.groups.details",
        params: DETAIL_PARAMS,
        soon_keys: &[],
    },
];

/// Static metadata for the sunrise theme.
pub static META: ThemeMeta = ThemeMeta {
    id: ThemeId::SUNRISE,
    source: ThemeSource::Builtin,
    name_key: "themes.sunrise.name",
    desc_key: "themes.sunrise.desc",
    adaptive: false,
    groups: GROUPS,
};

/// Internal constants fixed by the spec (not exposed as settings).
pub mod constants {
    pub const SPEED: f32 = 22.0;
    pub const RUNUP: f32 = 120.0;
    pub const WAVE: f32 = 1.6;
    pub const SPACING: f32 = 70.0;
    pub const WAVES: f32 = 1.0;
    pub const GRAIN: f32 = 1.0;
    pub const QUALITY: f32 = 2.0;
    pub const MAX_KAYAKS: usize = 4;
    pub const MAX_BIRDS: usize = 8;
}

/// Viewport in logical pixels and DPI scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub logical_w: f32,
    pub logical_h: f32,
    pub scale: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            logical_w: 1920.0,
            logical_h: 1080.0,
            scale: 1.0,
        }
    }
}

/// Runtime state for the sunrise theme.
#[derive(Clone, Debug)]
pub struct SunriseRuntime {
    values: ThemeValues,
    seed: u32,
    viewport: Viewport,
    icons: Vec<IconRect>,
    icons_visible: bool,
    morph: MorphField,
    paused: bool,
    active_secs: f64,
    layout_committed: bool,
}

impl SunriseRuntime {
    pub fn new(seed: u32) -> Self {
        Self::with_viewport(seed, Viewport::default(), &ThemeValues::new(&META), false)
    }

    pub fn with_viewport(
        seed: u32,
        viewport: Viewport,
        values: &ThemeValues,
        paused: bool,
    ) -> Self {
        let field = compute_field(
            &[],
            values.get("sigma").unwrap_or(128.0) as f32,
            values.get("warp").unwrap_or(34.0) as f32,
            viewport.logical_w,
            viewport.logical_h,
            seed,
        );
        Self {
            values: values.clone(),
            seed: normalize_seed(seed),
            viewport,
            icons: Vec::new(),
            icons_visible: true,
            morph: MorphField::settled(field),
            paused,
            active_secs: 0.0,
            layout_committed: false,
        }
    }

    pub fn meta() -> &'static ThemeMeta {
        &META
    }

    pub fn values(&self) -> &ThemeValues {
        &self.values
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    pub fn icons(&self) -> &[IconRect] {
        &self.icons
    }

    pub fn icons_visible(&self) -> bool {
        self.icons_visible
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn active_secs(&self) -> f64 {
        self.active_secs
    }

    pub fn morph(&self) -> &MorphField {
        &self.morph
    }

    /// Interpolated signed-distance field sample at logical coordinates.
    pub fn sample_field(&self, x: f32, y: f32) -> f32 {
        self.morph.sample(x, y)
    }

    /// Logical size of the field grid step (exposed for renderer uploads/tests).
    pub fn field_step() -> f32 {
        FIELD_STEP
    }

    /// Requested entity counts derived from validated parameters: (kayaks, birds).
    pub fn entity_counts(&self) -> (usize, usize) {
        let get = |k: &str| self.values.get(k).unwrap_or(0.0).round().max(0.0) as usize;
        (
            get("kayaks").min(constants::MAX_KAYAKS),
            get("birds").min(constants::MAX_BIRDS),
        )
    }

    fn field_for_current_state(&self) -> islet_scene_core::Field {
        let sigma = self.values.get("sigma").unwrap_or(128.0) as f32;
        let warp = self.values.get("warp").unwrap_or(34.0) as f32;
        compute_field(
            &self.icons,
            sigma,
            warp,
            self.viewport.logical_w,
            self.viewport.logical_h,
            self.seed,
        )
    }

    fn recompute_field(&mut self, morph_ms: Option<f64>) {
        let field = self.field_for_current_state();
        match morph_ms {
            Some(ms) => self.morph.morph_to(field, self.active_secs, ms),
            None => self.morph.set_instant(field, self.active_secs),
        }
    }

    fn apply_param_changes(&mut self, changes: &[(String, f64)]) {
        let mut field_dirty = false;
        for (key, value) in changes {
            let Ok(valid) = self.values.set(key, *value) else {
                continue;
            };
            if matches!(key.as_str(), "sigma" | "warp") && valid.is_finite() {
                field_dirty = true;
            }
        }
        if field_dirty {
            self.recompute_field(None);
        }
    }
}

impl Default for SunriseRuntime {
    fn default() -> Self {
        Self::new(0)
    }
}

impl ThemeRuntime for SunriseRuntime {
    fn meta(&self) -> &'static ThemeMeta {
        &META
    }

    fn apply(&mut self, event: ThemeEvent) {
        match event {
            ThemeEvent::Icons { visible, rects } => {
                let new_rects = if visible { rects } else { Vec::new() };
                let changed = new_rects != self.icons;
                self.icons_visible = visible;
                self.icons = new_rects;
                if !self.layout_committed {
                    // First layout: grow out of the empty field.
                    self.recompute_field(Some(MORPH_OPENING_MS));
                    self.layout_committed = true;
                } else if changed {
                    self.recompute_field(Some(MORPH_MS));
                }
            }
            ThemeEvent::Params { changed } => self.apply_param_changes(&changed),
            ThemeEvent::Reset { overrides } => {
                let changed = self.values.reset(&overrides);
                if changed
                    .iter()
                    .any(|(k, _)| matches!(k.as_str(), "sigma" | "warp"))
                {
                    self.recompute_field(None);
                }
            }
            ThemeEvent::Seed(seed) => {
                let seed = normalize_seed(seed);
                if seed != self.seed {
                    self.seed = seed;
                    // New seed settles immediately (scene must be stable within 1s).
                    self.recompute_field(None);
                }
            }
            ThemeEvent::Pause(value) => self.paused = value,
            ThemeEvent::Resize {
                logical_w,
                logical_h,
                scale,
            } => {
                self.viewport = Viewport {
                    logical_w: logical_w as f32,
                    logical_h: logical_h as f32,
                    scale,
                };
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

#[cfg(test)]
mod tests {
    use super::*;
    use islet_protocol::{param_spec, ThemeId};

    #[test]
    fn metadata_matches_spec() {
        assert_eq!(META.id, ThemeId::SUNRISE);
        assert!(!META.adaptive);
        let keys: Vec<&str> = META.params().map(|p| p.key).collect();
        assert_eq!(
            keys,
            ["sigma", "warp", "shoal", "shallow", "kayaks", "birds"]
        );
        assert_eq!(param_spec(&META, "sigma").unwrap().default_value(), 128.0);
        assert_eq!(param_spec(&META, "warp").unwrap().default_value(), 34.0);
        assert_eq!(param_spec(&META, "shoal").unwrap().default_value(), 110.0);
        assert_eq!(param_spec(&META, "shallow").unwrap().default_value(), 260.0);
        assert!(param_spec(&META, "palms").is_none());
        assert_eq!(param_spec(&META, "kayaks").unwrap().default_value(), 2.0);
        assert_eq!(param_spec(&META, "birds").unwrap().default_value(), 3.0);
        assert!(param_spec(&META, "adaptive").is_none());
    }

    #[test]
    fn first_icons_event_triggers_long_opening_morph() {
        let mut rt = SunriseRuntime::new(42);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(900.0, 500.0, 76.0, 92.0)],
        });
        assert_eq!(rt.morph().mix(), 0.0);
        rt.step(0.016, 1.3);
        assert!((rt.morph().mix() - 0.5).abs() < 1e-9);
        rt.step(0.016, 2.6);
        assert!((rt.morph().mix() - 1.0).abs() < 1e-9);
        // Center of the icon is inside the land.
        assert!(rt.sample_field(938.0, 546.0) < 0.0);
    }

    #[test]
    fn icon_change_uses_1800ms_morph_and_params_refresh_instantly() {
        let mut rt = SunriseRuntime::new(7);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(100.0, 100.0, 76.0, 92.0)],
        });
        rt.step(0.016, 3.0);
        assert_eq!(rt.morph().mix(), 1.0);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(500.0, 300.0, 76.0, 92.0)],
        });
        assert_eq!(rt.morph().mix(), 0.0);
        rt.step(0.016, 3.9);
        assert!((rt.morph().mix() - 0.5).abs() < 1e-9);
        rt.step(0.016, 4.8);
        assert!((rt.morph().mix() - 1.0).abs() < 1e-9);
        assert!(rt.sample_field(538.0, 346.0) < 0.0);
        assert!(rt.sample_field(138.0, 146.0) > 0.0);

        // Changing sigma updates the field immediately without a morph.
        rt.apply(ThemeEvent::Params {
            changed: vec![("sigma".into(), 120.0)],
        });
        assert_eq!(rt.morph().mix(), 1.0);
        assert_eq!(rt.values().get("sigma"), Some(120.0));
        let before = rt.sample_field(700.0, 346.0);
        rt.apply(ThemeEvent::Params {
            changed: vec![("shoal".into(), 200.0)],
        });
        assert_eq!(rt.sample_field(700.0, 346.0), before);
    }

    #[test]
    fn hidden_icons_empty_the_field_and_unknown_params_are_ignored() {
        let mut rt = SunriseRuntime::new(5);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(700.0, 400.0, 76.0, 92.0)],
        });
        rt.step(0.016, 3.0);
        assert!(rt.sample_field(738.0, 446.0) < 0.0);
        rt.apply(ThemeEvent::Icons {
            visible: false,
            rects: vec![IconRect::new(700.0, 400.0, 76.0, 92.0)],
        });
        assert!(!rt.icons_visible());
        assert!(rt.icons().is_empty());
        rt.step(0.016, 4.8);
        assert!(rt.sample_field(738.0, 446.0) > 0.0);
        rt.apply(ThemeEvent::Params {
            changed: vec![("nope".into(), 1.0), ("kayaks".into(), 99.0)],
        });
        assert_eq!(rt.values().get("kayaks"), Some(4.0));
        assert_eq!(rt.values().get("nope"), None);
    }

    #[test]
    fn pause_freezes_morph_and_entity_counts_clamp() {
        let mut rt = SunriseRuntime::new(9);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(300.0, 300.0, 76.0, 92.0)],
        });
        rt.step(0.016, 1.3);
        let mix = rt.morph().mix();
        rt.apply(ThemeEvent::Pause(true));
        rt.step(0.016, 5.0);
        assert_eq!(rt.morph().mix(), mix);
        assert_eq!(rt.active_secs(), 1.3);
        rt.apply(ThemeEvent::Pause(false));
        rt.step(0.016, 5.0);
        assert_eq!(rt.morph().mix(), 1.0);
        assert_eq!(rt.entity_counts(), (2, 3));
        rt.apply(ThemeEvent::Params {
            changed: vec![("kayaks".into(), 99.0), ("birds".into(), -3.0)],
        });
        assert_eq!(rt.entity_counts(), (4, 0));
    }

    #[test]
    fn resize_and_seed_update_field() {
        let mut rt = SunriseRuntime::new(1);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(1000.0, 600.0, 76.0, 92.0)],
        });
        rt.step(0.016, 3.0);
        rt.apply(ThemeEvent::Resize {
            logical_w: 2560,
            logical_h: 1440,
            scale: 1.5,
        });
        assert_eq!(rt.viewport().logical_w, 2560.0);
        assert!(rt.sample_field(1038.0, 646.0) < 0.0);
        let before = rt.morph().to_field().clone();
        rt.apply(ThemeEvent::Seed(999));
        assert_eq!(rt.seed(), 999);
        assert_eq!(rt.seed(), normalize_seed(999));
        let after = rt.morph().to_field();
        // The seed changes the domain-warped shoreline; far-field saturation is the same
        // everywhere, so compare the whole grid instead of a single far-away sample.
        let max_diff = before
            .data()
            .iter()
            .zip(after.data().iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_diff > 1.0, "seed did not change the field: {max_diff}");
    }
}

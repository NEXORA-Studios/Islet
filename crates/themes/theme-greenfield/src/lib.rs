//! Theme `greenfield` (青野 / Greenfield): metadata and runtime state.
//!
//! This crate currently covers the validated parameter model and icon field/morph behavior
//! including the adaptive switch. Cloud circle generation, sky clouds, actors (boy/cat)
//! and the WGSL scene composition are added in the render milestone.

use islet_protocol::{
    normalize_seed, IconRect, ParamGroup, ParamKind, ParamSpec, ThemeEvent, ThemeId, ThemeMeta,
    ThemeSource, ThemeValues, ValueFormat,
};
use islet_scene_core::{
    compute_field, MorphField, ThemeRuntime, FIELD_STEP, MORPH_MS, MORPH_OPENING_MS,
};

static AROUND_PARAMS: &[ParamSpec] = &[ParamSpec {
    key: "sigma",
    label_key: "themes.greenfield.params.sigma.label",
    hint_key: Some("themes.greenfield.params.sigma.hint"),
    kind: ParamKind::Slider {
        min: 40.0,
        max: 200.0,
        step: 1.0,
        default: 72.0,
        unit_key: Some("themes.greenfield.params.sigma.unit"),
        format: ValueFormat::Number,
    },
}];

static CLOUD_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        key: "cover",
        label_key: "themes.greenfield.params.cover.label",
        hint_key: Some("themes.greenfield.params.cover.hint"),
        kind: ParamKind::Slider {
            min: 0.0,
            max: 1.0,
            step: 0.01,
            default: 0.3,
            unit_key: None,
            format: ValueFormat::Percent,
        },
    },
    ParamSpec {
        key: "flow",
        label_key: "themes.greenfield.params.flow.label",
        hint_key: Some("themes.greenfield.params.flow.hint"),
        kind: ParamKind::Slider {
            min: 0.0,
            max: 3.0,
            step: 0.05,
            default: 1.0,
            unit_key: None,
            format: ValueFormat::Times,
        },
    },
];

static CHARACTER_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        key: "showBoy",
        label_key: "themes.greenfield.params.showBoy.label",
        hint_key: Some("themes.greenfield.params.showBoy.hint"),
        kind: ParamKind::Options {
            options: &["ui.option.hide", "ui.option.show"],
            default: 1,
        },
    },
    ParamSpec {
        key: "showCat",
        label_key: "themes.greenfield.params.showCat.label",
        hint_key: Some("themes.greenfield.params.showCat.hint"),
        kind: ParamKind::Options {
            options: &["ui.option.hide", "ui.option.show"],
            default: 1,
        },
    },
];

static GROUPS: &[ParamGroup] = &[
    ParamGroup {
        name_key: "themes.greenfield.groups.around",
        params: AROUND_PARAMS,
        soon_keys: &[],
    },
    ParamGroup {
        name_key: "themes.greenfield.groups.clouds",
        params: CLOUD_PARAMS,
        soon_keys: &[],
    },
    ParamGroup {
        name_key: "themes.greenfield.groups.characters",
        params: CHARACTER_PARAMS,
        soon_keys: &[],
    },
];

/// Static metadata for the greenfield theme.
pub static META: ThemeMeta = ThemeMeta {
    id: ThemeId::GREENFIELD,
    source: ThemeSource::Builtin,
    name_key: "themes.greenfield.name",
    desc_key: "themes.greenfield.desc",
    adaptive: true,
    groups: GROUPS,
};

/// Internal constants fixed by the spec (not exposed as settings).
pub mod constants {
    pub const EDGE: f32 = 10.0;
    pub const CLOUD_BODY_OFFSET: f32 = 0.6 * 95.0;
    pub const CELL_G: u32 = 48;
    pub const CIRCLES_PER_CELL: usize = 36;
    pub const SHADOW_OFFSET: (f32, f32) = (115.0, 156.0);
    pub const GRAIN: f32 = 1.0;
    pub const QUALITY: f32 = 2.0;
    pub const MAX_SKY_CLOUDS: usize = 10;
}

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

/// Runtime state for the greenfield theme.
#[derive(Clone, Debug)]
pub struct GreenfieldRuntime {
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

impl GreenfieldRuntime {
    pub fn new(seed: u32) -> Self {
        Self::with_viewport(seed, Viewport::default(), &ThemeValues::new(&META), false)
    }

    pub fn with_viewport(
        seed: u32,
        viewport: Viewport,
        values: &ThemeValues,
        paused: bool,
    ) -> Self {
        let field = Self::build_field(&icons_for_mode(&[], true, values), values, viewport, seed);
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

    pub fn adaptive(&self) -> bool {
        self.values.get("adaptive").unwrap_or(1.0) >= 0.5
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

    pub fn sample_field(&self, x: f32, y: f32) -> f32 {
        self.morph.sample(x, y)
    }

    pub fn field_step() -> f32 {
        FIELD_STEP
    }

    /// Requested entity counts: (sky cloud target, show boy, show cat).
    pub fn entity_state(&self) -> (usize, bool, bool) {
        let cover = self.values.get("cover").unwrap_or(0.3).clamp(0.0, 1.0);
        let clouds = (cover * 10.0).round() as usize;
        let show_boy = self.values.get("showBoy").unwrap_or(1.0) >= 0.5;
        let show_cat = self.values.get("showCat").unwrap_or(1.0) >= 0.5;
        (clouds.min(constants::MAX_SKY_CLOUDS), show_boy, show_cat)
    }

    fn build_field(
        icons: &[IconRect],
        values: &ThemeValues,
        viewport: Viewport,
        seed: u32,
    ) -> islet_scene_core::Field {
        let sigma = values.get("sigma").unwrap_or(72.0) as f32;
        let warp = 40.0; // greenfield keeps its fixed domain warp (not exposed in settings)
        compute_field(
            icons,
            sigma,
            warp,
            viewport.logical_w,
            viewport.logical_h,
            seed,
        )
    }

    fn effective_icons(&self) -> Vec<IconRect> {
        icons_for_mode(&self.icons, self.icons_visible, &self.values)
    }

    fn recompute_field(&mut self, morph_ms: Option<f64>) {
        let field = Self::build_field(
            &self.effective_icons(),
            &self.values,
            self.viewport,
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
            let old_sigma = self.values.get("sigma");
            let old_adaptive = self.adaptive();
            let Ok(valid) = self.values.set(key, *value) else {
                continue;
            };
            match key.as_str() {
                "sigma" => field_dirty |= old_sigma != Some(valid),
                "adaptive" => field_dirty |= old_adaptive != (valid >= 0.5),
                _ => {}
            }
        }
        if field_dirty {
            self.recompute_field(None);
        }
    }
}

/// Effective icon list for field computation: icons only participate when visible and
/// the adaptive switch is enabled.
fn icons_for_mode(icons: &[IconRect], visible: bool, values: &ThemeValues) -> Vec<IconRect> {
    let adaptive = values.get("adaptive").unwrap_or(1.0) >= 0.5;
    if adaptive && visible {
        icons.to_vec()
    } else {
        Vec::new()
    }
}

impl Default for GreenfieldRuntime {
    fn default() -> Self {
        Self::new(0)
    }
}

impl ThemeRuntime for GreenfieldRuntime {
    fn meta(&self) -> &'static ThemeMeta {
        &META
    }

    fn apply(&mut self, event: ThemeEvent) {
        match event {
            ThemeEvent::Icons { visible, rects } => {
                let previous_effective = self.effective_icons();
                self.icons_visible = visible;
                self.icons = rects;
                let next_effective = self.effective_icons();
                let changed = previous_effective != next_effective;
                if !self.layout_committed {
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
                    .any(|(k, _)| matches!(k.as_str(), "sigma" | "adaptive"))
                {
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
    use islet_protocol::param_spec;

    #[test]
    fn metadata_matches_spec() {
        assert_eq!(META.id, ThemeId::GREENFIELD);
        assert!(META.adaptive);
        let keys: Vec<&str> = META.params().map(|p| p.key).collect();
        assert_eq!(keys, ["sigma", "cover", "flow", "showBoy", "showCat"]);
        assert_eq!(param_spec(&META, "sigma").unwrap().default_value(), 72.0);
        assert_eq!(param_spec(&META, "cover").unwrap().default_value(), 0.3);
        assert_eq!(param_spec(&META, "flow").unwrap().default_value(), 1.0);
        assert_eq!(param_spec(&META, "showBoy").unwrap().default_value(), 1.0);
        assert_eq!(param_spec(&META, "showCat").unwrap().default_value(), 1.0);
        assert_eq!(param_spec(&META, "adaptive").unwrap().default_value(), 1.0);
        assert!(param_spec(&META, "warp").is_none());
    }

    #[test]
    fn adaptive_off_ignores_icons() {
        let mut rt = GreenfieldRuntime::new(11);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(400.0, 300.0, 76.0, 92.0)],
        });
        rt.step(0.016, 3.0);
        assert!(rt.sample_field(438.0, 346.0) < 0.0);
        rt.apply(ThemeEvent::Params {
            changed: vec![("adaptive".into(), 0.0)],
        });
        assert!(!rt.adaptive());
        assert_eq!(rt.morph().mix(), 1.0);
        assert!(rt.sample_field(438.0, 346.0) > 0.0);
        assert_eq!(rt.morph().to_field().data(), rt.morph().from_field().data());
        // Re-enabling adaptive restores the icon-derived field.
        rt.apply(ThemeEvent::Params {
            changed: vec![("adaptive".into(), 1.0)],
        });
        assert!(rt.adaptive());
        assert!(rt.sample_field(438.0, 346.0) < 0.0);
    }

    #[test]
    fn entity_state_maps_cover_and_toggles() {
        let mut rt = GreenfieldRuntime::new(3);
        assert_eq!(rt.entity_state(), (3, true, true));
        rt.apply(ThemeEvent::Params {
            changed: vec![
                ("cover".into(), 0.0),
                ("showBoy".into(), 0.0),
                ("showCat".into(), 0.0),
            ],
        });
        assert_eq!(rt.entity_state(), (0, false, false));
        rt.apply(ThemeEvent::Params {
            changed: vec![("cover".into(), 1.0)],
        });
        assert_eq!(rt.entity_state(), (10, false, false));
        rt.apply(ThemeEvent::Params {
            changed: vec![("cover".into(), 0.55)],
        });
        assert_eq!(rt.entity_state().0, 6);
    }

    #[test]
    fn hidden_icons_remove_cloud_field() {
        let mut rt = GreenfieldRuntime::new(13);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(500.0, 500.0, 76.0, 92.0)],
        });
        rt.step(0.016, 3.0);
        assert!(rt.sample_field(538.0, 546.0) < 0.0);
        rt.apply(ThemeEvent::Icons {
            visible: false,
            rects: vec![IconRect::new(500.0, 500.0, 76.0, 92.0)],
        });
        rt.step(0.016, 4.8);
        assert!(rt.sample_field(538.0, 546.0) > 0.0);
        // Visibility is remembered even when adaptive is toggled back on later.
        rt.apply(ThemeEvent::Params {
            changed: vec![("adaptive".into(), 0.0)],
        });
        rt.apply(ThemeEvent::Params {
            changed: vec![("adaptive".into(), 1.0)],
        });
        assert!(rt.sample_field(538.0, 546.0) > 0.0);
        assert!(!rt.icons_visible());
    }

    #[test]
    fn pause_and_reset_behave_like_sunrise() {
        let mut rt = GreenfieldRuntime::new(17);
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(700.0, 400.0, 76.0, 92.0)],
        });
        rt.step(0.016, 1.3);
        let mix = rt.morph().mix();
        rt.apply(ThemeEvent::Pause(true));
        rt.step(0.016, 9.0);
        assert_eq!(rt.morph().mix(), mix);
        rt.apply(ThemeEvent::Pause(false));
        rt.step(0.016, 9.0);
        assert_eq!(rt.morph().mix(), 1.0);
        rt.apply(ThemeEvent::Params {
            changed: vec![("sigma".into(), 150.0), ("flow".into(), 2.5)],
        });
        assert_eq!(rt.values().get("sigma"), Some(150.0));
        assert_eq!(rt.values().get("flow"), Some(2.5));
        rt.apply(ThemeEvent::Reset {
            overrides: std::collections::BTreeMap::new(),
        });
        assert_eq!(rt.values().get("sigma"), Some(72.0));
        assert_eq!(rt.values().get("flow"), Some(1.0));
        assert!(rt.sample_field(738.0, 446.0) < 0.0);
    }
}

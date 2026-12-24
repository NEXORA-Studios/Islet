use std::collections::BTreeMap;

use thiserror::Error;

use crate::theme::{ParamKind, ParamSpec, ThemeMeta};

/// The implicit "fit to icons" switch available on adaptive themes (greenfield).
pub const ADAPTIVE_SPEC: ParamSpec = ParamSpec {
    key: "adaptive",
    label_key: "ui.adaptive",
    hint_key: Some("ui.adaptive_hint"),
    kind: ParamKind::Options {
        options: &["ui.option.off", "ui.option.on"],
        default: 1,
    },
};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ParamError {
    #[error("unknown parameter: {0}")]
    UnknownParam(String),
}

/// Look up a parameter descriptor by key, including the implicit `adaptive` switch.
pub fn param_spec(meta: &'static ThemeMeta, key: &str) -> Option<&'static ParamSpec> {
    if key == "adaptive" && meta.adaptive {
        return Some(&ADAPTIVE_SPEC);
    }
    meta.params().find(|p| p.key == key)
}

/// Default values for every parameter of a theme (including `adaptive` when applicable).
pub fn defaults_for(meta: &'static ThemeMeta) -> BTreeMap<String, f64> {
    let mut map = BTreeMap::new();
    for spec in meta.params() {
        map.insert(spec.key.to_string(), spec.default_value());
    }
    if meta.adaptive {
        map.insert("adaptive".to_string(), ADAPTIVE_SPEC.default_value());
    }
    map
}

/// Validated parameter values bound to a theme's metadata.
#[derive(Clone, Debug)]
pub struct ThemeValues {
    meta: &'static ThemeMeta,
    values: BTreeMap<String, f64>,
}

impl ThemeValues {
    pub fn new(meta: &'static ThemeMeta) -> Self {
        Self {
            meta,
            values: defaults_for(meta),
        }
    }

    /// Build from persisted values: unknown keys are ignored, invalid values are sanitized,
    /// missing keys receive their defaults.
    pub fn from_persisted(meta: &'static ThemeMeta, persisted: &BTreeMap<String, f64>) -> Self {
        let mut this = Self::new(meta);
        for (key, value) in persisted {
            if let Some(spec) = param_spec(meta, key) {
                this.values.insert(key.clone(), spec.validate(*value));
            }
        }
        this
    }

    pub fn meta(&self) -> &'static ThemeMeta {
        self.meta
    }

    pub fn get(&self, key: &str) -> Option<f64> {
        self.values.get(key).copied()
    }

    pub fn values(&self) -> &BTreeMap<String, f64> {
        &self.values
    }

    /// Validate and store one value; unknown keys are rejected.
    pub fn set(&mut self, key: &str, value: f64) -> Result<f64, ParamError> {
        let spec =
            param_spec(self.meta, key).ok_or_else(|| ParamError::UnknownParam(key.to_string()))?;
        let valid = spec.validate(value);
        self.values.insert(key.to_string(), valid);
        Ok(valid)
    }

    /// Reset every parameter to its default, then apply known overrides.
    /// Returns the list of keys whose value actually changed as `(key, new_value)`.
    pub fn reset(&mut self, overrides: &BTreeMap<String, f64>) -> Vec<(String, f64)> {
        let mut next = defaults_for(self.meta);
        for (key, value) in overrides {
            if let Some(spec) = param_spec(self.meta, key) {
                next.insert(key.clone(), spec.validate(*value));
            }
        }
        let mut changed = Vec::new();
        for (key, new_value) in &next {
            if self.values.get(key).copied() != Some(*new_value) {
                changed.push((key.clone(), *new_value));
            }
        }
        self.values = next;
        changed
    }

    pub fn spec(&self, key: &str) -> Option<&'static ParamSpec> {
        param_spec(self.meta, key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ParamGroup, ThemeId, ThemeSource, ValueFormat};

    static TEST_PARAMS: &[ParamSpec] = &[
        ParamSpec {
            key: "sigma",
            label_key: "l.sigma",
            hint_key: None,
            kind: ParamKind::Slider {
                min: 40.0,
                max: 200.0,
                step: 1.0,
                default: 85.0,
                unit_key: Some("u.px"),
                format: ValueFormat::Number,
            },
        },
        ParamSpec {
            key: "cover",
            label_key: "l.cover",
            hint_key: None,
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
            label_key: "l.flow",
            hint_key: None,
            kind: ParamKind::Slider {
                min: 0.0,
                max: 3.0,
                step: 0.05,
                default: 1.0,
                unit_key: None,
                format: ValueFormat::Times,
            },
        },
        ParamSpec {
            key: "showBoy",
            label_key: "l.boy",
            hint_key: None,
            kind: ParamKind::Options {
                options: &["opt.hide", "opt.show"],
                default: 1,
            },
        },
    ];
    static TEST_GROUPS: &[ParamGroup] = &[ParamGroup {
        name_key: "g",
        params: TEST_PARAMS,
        soon_keys: &[],
    }];
    static META: ThemeMeta = ThemeMeta {
        id: ThemeId::GREENFIELD,
        source: ThemeSource::Builtin,
        name_key: "name",
        desc_key: "desc",
        adaptive: true,
        groups: TEST_GROUPS,
    };

    fn lookup(key: &str) -> String {
        match key {
            "u.px" => "px".to_string(),
            "opt.hide" => "Hide".to_string(),
            "opt.show" => "Show".to_string(),
            _ => key.to_string(),
        }
    }

    #[test]
    fn defaults_include_adaptive_for_adaptive_theme() {
        let values = ThemeValues::new(&META);
        assert_eq!(values.get("sigma"), Some(85.0));
        assert_eq!(values.get("cover"), Some(0.3));
        assert_eq!(values.get("flow"), Some(1.0));
        assert_eq!(values.get("showBoy"), Some(1.0));
        assert_eq!(values.get("adaptive"), Some(1.0));
    }

    #[test]
    fn set_clamps_snaps_and_ignores_unknown() {
        let mut values = ThemeValues::new(&META);
        assert_eq!(values.set("sigma", 1000.0).unwrap(), 200.0);
        assert_eq!(values.set("sigma", 85.6).unwrap(), 86.0);
        assert_eq!(values.set("cover", -1.0).unwrap(), 0.0);
        assert_eq!(values.set("cover", 0.333).unwrap(), 0.33);
        assert_eq!(values.set("flow", 1.02).unwrap(), 1.0);
        assert_eq!(values.set("showBoy", 9.0).unwrap(), 1.0);
        assert_eq!(values.set("showBoy", -3.0).unwrap(), 0.0);
        assert_eq!(values.set("sigma", f64::NAN).unwrap(), 85.0);
        assert_eq!(
            values.set("nope", 1.0),
            Err(ParamError::UnknownParam("nope".into()))
        );
    }

    #[test]
    fn persisted_unknown_keys_are_dropped_and_invalid_cleaned() {
        let mut persisted = BTreeMap::new();
        persisted.insert("sigma".to_string(), 9999.0);
        persisted.insert("cover".to_string(), f64::INFINITY);
        persisted.insert("legacy".to_string(), 3.0);
        let values = ThemeValues::from_persisted(&META, &persisted);
        assert_eq!(values.get("sigma"), Some(200.0));
        assert_eq!(values.get("cover"), Some(0.3));
        assert_eq!(values.get("legacy"), None);
        assert_eq!(values.get("adaptive"), Some(1.0));
    }

    #[test]
    fn reset_applies_overrides_and_reports_changes() {
        let mut values = ThemeValues::new(&META);
        values.set("sigma", 120.0).unwrap();
        values.set("flow", 2.0).unwrap();
        let mut overrides = BTreeMap::new();
        overrides.insert("showBoy".to_string(), 0.0);
        let changed = values.reset(&overrides);
        assert_eq!(values.get("sigma"), Some(85.0));
        assert_eq!(values.get("flow"), Some(1.0));
        assert_eq!(values.get("showBoy"), Some(0.0));
        assert!(changed.contains(&("sigma".to_string(), 85.0)));
        assert!(changed.contains(&("showBoy".to_string(), 0.0)));
        assert!(!changed.iter().any(|(k, _)| k == "adaptive"));
    }

    #[test]
    fn formatting_rules() {
        let lookup = lookup;
        let sigma = &TEST_PARAMS[0];
        let cover = &TEST_PARAMS[1];
        let flow = &TEST_PARAMS[2];
        let boy = &TEST_PARAMS[3];
        assert_eq!(sigma.format_value(85.0, &lookup), "85 px");
        assert_eq!(cover.format_value(0.3, &lookup), "30%");
        assert_eq!(flow.format_value(1.0, &lookup), "×1.00");
        assert_eq!(flow.format_value(2.5, &lookup), "×2.50");
        assert_eq!(boy.format_value(0.0, &lookup), "Hide");
        assert_eq!(boy.format_value(1.0, &lookup), "Show");
    }

    #[test]
    fn non_adaptive_theme_has_no_adaptive_value() {
        static META2: ThemeMeta = ThemeMeta {
            id: ThemeId::SUNRISE,
            source: ThemeSource::Builtin,
            name_key: "name",
            desc_key: "desc",
            adaptive: false,
            groups: &[],
        };
        let mut values = ThemeValues::new(&META2);
        assert_eq!(values.get("adaptive"), None);
        assert!(values.set("adaptive", 1.0).is_err());
    }
}

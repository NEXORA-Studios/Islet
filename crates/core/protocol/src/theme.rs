use serde::{Deserialize, Serialize};

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

fn intern_theme_id(value: &str) -> &'static str {
    static INTERNED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let interner = INTERNED.get_or_init(|| Mutex::new(HashSet::new()));
    let mut interner = interner.lock().expect("theme id interner poisoned");
    if let Some(existing) = interner.get(value) {
        return existing;
    }
    let leaked: &'static str = Box::leak(value.to_string().into_boxed_str());
    interner.insert(leaked);
    leaked
}

/// A theme identifier.
///
/// Built-in themes use the constants [`ThemeId::SUNRISE`] and [`ThemeId::GREENFIELD`].
/// User theme packages use any validated package id; ids are interned so `ThemeId` stays
/// small and `Copy` while persisting as a plain JSON string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThemeId(&'static str);

impl ThemeId {
    pub const SUNRISE: Self = Self("sunrise");
    pub const GREENFIELD: Self = Self("greenfield");

    /// Construct an id from a `'static` string (available to const contexts).
    pub const fn from_static(id: &'static str) -> Self {
        Self(id)
    }

    /// Intern an arbitrary package id.
    pub fn new(id: &str) -> Self {
        Self(intern_theme_id(id))
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }

    /// Validate an id suitable for a theme package directory and config key.
    pub fn is_valid_package_id(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 64
            && value.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            })
            && value
                .bytes()
                .next()
                .map(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                .unwrap_or(false)
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::is_valid_package_id(value).then(|| Self::new(value))
    }
}

impl Default for ThemeId {
    fn default() -> Self {
        Self::SUNRISE
    }
}

impl std::fmt::Display for ThemeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::str::FromStr for ThemeId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| format!("invalid theme id: {s}"))
    }
}

impl Serialize for ThemeId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for ThemeId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid theme id: {value}")))
    }
}

/// The rendering/runtime engine a theme package is built on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeEngine {
    Sunrise,
    Greenfield,
    #[default]
    Generic,
}

impl ThemeEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sunrise => "sunrise",
            Self::Greenfield => "greenfield",
            Self::Generic => "generic",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sunrise" => Some(Self::Sunrise),
            "greenfield" => Some(Self::Greenfield),
            "generic" => Some(Self::Generic),
            _ => None,
        }
    }
}

/// How a slider value is rendered by the settings UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueFormat {
    /// Plain number (integer when `step` is integral, two decimals otherwise).
    Number,
    /// 0..=1 rendered as a whole percentage.
    Percent,
    /// Multiplier rendered as `×1.00`.
    Times,
}

/// Descriptor for one theme parameter.
#[derive(Clone, Copy, Debug)]
pub enum ParamKind {
    Slider {
        min: f64,
        max: f64,
        step: f64,
        default: f64,
        /// Dotted i18n path for the unit suffix, e.g. `themes.sunrise.params.sigma.unit`.
        unit_key: Option<&'static str>,
        format: ValueFormat,
    },
    /// Segmented options; `options` holds dotted i18n paths, one per option.
    Options {
        options: &'static [&'static str],
        default: u8,
    },
}

/// A single configurable parameter of a theme.
#[derive(Clone, Copy, Debug)]
pub struct ParamSpec {
    pub key: &'static str,
    /// Dotted i18n path for the label.
    pub label_key: &'static str,
    /// Dotted i18n path for the hint text.
    pub hint_key: Option<&'static str>,
    pub kind: ParamKind,
}

impl ParamSpec {
    pub fn default_value(&self) -> f64 {
        match &self.kind {
            ParamKind::Slider { default, .. } => *default,
            ParamKind::Options { default, .. } => f64::from(*default),
        }
    }

    /// Clamp, snap to step and reject NaN/Infinity (falling back to the default).
    pub fn validate(&self, value: f64) -> f64 {
        match &self.kind {
            ParamKind::Slider {
                min,
                max,
                step,
                default,
                ..
            } => {
                if !value.is_finite() {
                    return *default;
                }
                let clamped = value.clamp(*min, *max);
                if *step <= 0.0 {
                    return clamped;
                }
                let steps = ((clamped - min) / step).round();
                let snapped = (min + steps * step).clamp(*min, *max);
                // Avoid -0.0 and tiny floating noise in persisted config.
                let cleaned = (snapped * 1e9).round() / 1e9;
                if cleaned.is_finite() {
                    cleaned
                } else {
                    *default
                }
            }
            ParamKind::Options { options, default } => {
                if !value.is_finite() || options.is_empty() {
                    return f64::from(*default);
                }
                let idx = value.round();
                idx.clamp(0.0, (options.len() - 1) as f64)
            }
        }
    }

    /// Format a validated value. Option labels and units are resolved through `lookup`.
    pub fn format_value(&self, value: f64, lookup: &dyn Fn(&str) -> String) -> String {
        let value = self.validate(value);
        match &self.kind {
            ParamKind::Options { options, .. } => {
                let idx = value.round() as usize;
                options.get(idx).map(|key| lookup(key)).unwrap_or_default()
            }
            ParamKind::Slider {
                step,
                unit_key,
                format,
                ..
            } => {
                let mut text = match format {
                    ValueFormat::Percent => {
                        format!("{}%", (value * 100.0).round() as i64)
                    }
                    ValueFormat::Times => format!("×{value:.2}"),
                    ValueFormat::Number => {
                        if (step.fract()).abs() < 1e-9 {
                            format!("{value:.0}")
                        } else {
                            format!("{value:.2}")
                        }
                    }
                };
                if let Some(unit) = unit_key {
                    let unit = lookup(unit);
                    if !unit.is_empty() {
                        text.push(' ');
                        text.push_str(&unit);
                    }
                }
                text
            }
        }
    }
}

/// A titled group of parameters in the settings panel.
#[derive(Clone, Copy, Debug)]
pub struct ParamGroup {
    /// Dotted i18n path for the group title.
    pub name_key: &'static str,
    pub params: &'static [ParamSpec],
    /// Dotted i18n paths for upcoming parameters shown as chips.
    pub soon_keys: &'static [&'static str],
}

/// Where a theme package comes from; used for the badge shown in settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeSource {
    Builtin,
    Community,
    #[default]
    Custom,
}

impl ThemeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Community => "community",
            Self::Custom => "custom",
        }
    }
}

/// Static metadata for a theme (all user-facing text lives behind i18n keys).
#[derive(Clone, Copy, Debug)]
pub struct ThemeMeta {
    pub id: ThemeId,
    pub source: ThemeSource,
    pub name_key: &'static str,
    pub desc_key: &'static str,
    /// Whether the theme exposes an "adaptive / fit to icons" switch.
    pub adaptive: bool,
    pub groups: &'static [ParamGroup],
}

impl ThemeMeta {
    /// Iterate over every configurable parameter in group order.
    pub fn params(&self) -> impl Iterator<Item = &'static ParamSpec> {
        self.groups.iter().flat_map(|g| g.params.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_ids_validate_intern_and_serialize() {
        assert!(ThemeId::is_valid_package_id("my-theme_2.0"));
        assert!(!ThemeId::is_valid_package_id(""));
        assert!(!ThemeId::is_valid_package_id("Upper"));
        assert!(!ThemeId::is_valid_package_id("../bad"));
        let id = ThemeId::parse("custom-sky").unwrap();
        assert_eq!(id.as_str(), "custom-sky");
        assert_eq!(ThemeId::parse("custom-sky"), Some(id));
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"custom-sky\"");
        let back: ThemeId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
        assert!(serde_json::from_str::<ThemeId>("\"BAD ID\"").is_err());
        assert_eq!(ThemeEngine::parse("generic"), Some(ThemeEngine::Generic));
        assert_eq!(ThemeEngine::parse("unknown"), None);
    }
}

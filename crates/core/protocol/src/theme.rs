use serde::{Deserialize, Serialize};

/// The two themes implemented in the first release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeId {
    Sunrise,
    Greenfield,
}

impl ThemeId {
    pub const ALL: [ThemeId; 2] = [ThemeId::Sunrise, ThemeId::Greenfield];

    pub const fn as_str(self) -> &'static str {
        match self {
            ThemeId::Sunrise => "sunrise",
            ThemeId::Greenfield => "greenfield",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sunrise" => Some(ThemeId::Sunrise),
            "greenfield" => Some(ThemeId::Greenfield),
            _ => None,
        }
    }
}

impl std::fmt::Display for ThemeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ThemeId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ThemeId::parse(s).ok_or_else(|| format!("unknown theme id: {s}"))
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

/// Static metadata for a theme (all user-facing text lives behind i18n keys).
#[derive(Clone, Copy, Debug)]
pub struct ThemeMeta {
    pub id: ThemeId,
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

//! Built-in bilingual language packs (zh-CN / en), fallback chain, template substitution and
//! theme metadata localization helpers.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use islet_protocol::{ParamGroup, ParamSpec, ThemeMeta};
use serde_json::Value;

pub const SUPPORTED_LANGUAGES: [&str; 2] = ["zh-CN", "en"];
pub const DEFAULT_LANGUAGE: &str = "en";

static ZH_DOC: OnceLock<Value> = OnceLock::new();
static EN_DOC: OnceLock<Value> = OnceLock::new();
static RUNTIME_TRANSLATIONS: OnceLock<Mutex<HashMap<(&'static str, &'static str), &'static str>>> =
    OnceLock::new();

/// Register a translation supplied at runtime by a theme package.
///
/// Keys and values must be `'static` (theme package loaders intern/leak their manifest
/// strings once). The built-in language packs are consulted first, then these overrides.
pub fn register_runtime_translation(language: &'static str, key: &'static str, text: &'static str) {
    let map = RUNTIME_TRANSLATIONS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut map) = map.lock() {
        map.insert((language, key), text);
    }
}

fn runtime_translation(language: &str, key: &str) -> Option<&'static str> {
    let map = RUNTIME_TRANSLATIONS.get_or_init(|| Mutex::new(HashMap::new()));
    map.lock()
        .ok()
        .and_then(|map| map.get(&(language, key)).copied())
}

fn parse_doc(raw: &str) -> Value {
    serde_json::from_str(raw).expect("embedded language pack is valid JSON")
}

fn doc(lang: &str) -> Option<&'static Value> {
    match lang {
        "zh-CN" => Some(ZH_DOC.get_or_init(|| parse_doc(include_str!("../locales/zh-CN.json")))),
        "en" => Some(EN_DOC.get_or_init(|| parse_doc(include_str!("../locales/en.json")))),
        _ => None,
    }
}

fn path_str(doc: &'static Value, key: &str) -> Option<&'static str> {
    let mut current = doc;
    for part in key.split('.') {
        current = current.get(part)?;
    }
    current.as_str()
}

/// Normalize a specific language code (not `auto`) to a supported canonical code.
pub fn canonical_language(code: &str) -> Option<&'static str> {
    let low = code.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    if low == "zh" || low == "zh-cn" || low == "zh-hans" || low.starts_with("zh-cn-") {
        return Some("zh-CN");
    }
    if low == "en" || low.starts_with("en-") || low.starts_with("en_") {
        return Some("en");
    }
    None
}

/// Resolve the language setting (`auto` or a code) against a prioritized system language list.
pub fn resolve_language(setting: &str, system_languages: &[String]) -> String {
    if setting != "auto" {
        if let Some(code) = canonical_language(setting) {
            return code.to_string();
        }
    }
    for lang in system_languages {
        let low = lang.trim().to_ascii_lowercase();
        if low.starts_with("zh") {
            return "zh-CN".to_string();
        }
        if low.starts_with("en") {
            return "en".to_string();
        }
    }
    DEFAULT_LANGUAGE.to_string()
}

/// Parse POSIX locale environment variables (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`).
pub fn parse_language_env(env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        let Some(raw) = env(var) else { continue };
        if raw.trim().is_empty() {
            continue;
        }
        let entries: Vec<&str> = if var == "LANGUAGE" {
            raw.split(':').collect()
        } else {
            vec![raw.as_str()]
        };
        let mut out = Vec::new();
        for entry in entries {
            let entry = entry.trim();
            if entry.is_empty() {
                continue;
            }
            // Strip encoding / modifier: zh_CN.UTF-8@euro -> zh_CN
            let base = entry
                .split('@')
                .next()
                .unwrap_or(entry)
                .split('.')
                .next()
                .unwrap_or(entry);
            let normalized = base.replace('_', "-");
            if normalized.eq_ignore_ascii_case("c") || normalized.eq_ignore_ascii_case("posix") {
                continue;
            }
            out.push(normalized);
        }
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

/// System language list from the process environment.
pub fn system_languages() -> Vec<String> {
    parse_language_env(&|name| std::env::var(name).ok())
}

/// Substitute `{name}` placeholders; unknown placeholders become empty strings.
pub fn interpolate(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '{' {
            out.push(ch);
            continue;
        }
        let mut name = String::new();
        let mut closed = false;
        for next in chars.by_ref() {
            if next == '}' {
                closed = true;
                break;
            }
            name.push(next);
        }
        if !closed {
            out.push('{');
            out.push_str(&name);
            continue;
        }
        if let Some((_, value)) = vars.iter().find(|(k, _)| *k == name) {
            out.push_str(value);
        }
    }
    out
}

/// Localized string resolver for one active language.
#[derive(Clone, Debug)]
pub struct Translator {
    lang: String,
}

impl Translator {
    /// Create a translator for an effective language code; unknown codes fall back to English.
    pub fn new(language: &str) -> Self {
        let lang = canonical_language(language)
            .unwrap_or(DEFAULT_LANGUAGE)
            .to_string();
        Self { lang }
    }

    pub fn language(&self) -> &str {
        &self.lang
    }

    pub fn product_name(&self) -> String {
        self.t("meta.product", &[])
    }

    pub fn tagline(&self) -> String {
        self.t("meta.tagline", &[])
    }

    fn lookup(&self, key: &str) -> Option<&'static str> {
        // Active language, then English, then the built-in Simplified Chinese fallback.
        for lang in [self.lang.as_str(), "en", "zh-CN"] {
            if let Some(value) = doc(lang).and_then(|d| path_str(d, key)) {
                return Some(value);
            }
            if let Some(value) = runtime_translation(lang, key) {
                return Some(value);
            }
        }
        None
    }

    /// Raw lookup; returns `None` when the key is missing from every fallback language.
    pub fn try_t(&self, key: &str) -> Option<String> {
        self.lookup(key).map(str::to_string)
    }

    /// Translate a key with `{name}` substitutions. Missing keys render as the key itself.
    pub fn t(&self, key: &str, vars: &[(&str, &str)]) -> String {
        let template = self.lookup(key).unwrap_or(key);
        interpolate(template, vars)
    }

    /// Translate and substitute `{n}` / `{p}` / `{path}` / `{version}` style variables.
    pub fn tn(&self, key: &str, vars: &[(&str, &str)]) -> String {
        self.t(key, vars)
    }

    /// Format a parameter value using localized units and option labels.
    pub fn format_param(&self, spec: &ParamSpec, value: f64) -> String {
        spec.format_value(value, &|key| self.t(key, &[]))
    }

    pub fn theme_name(&self, meta: &ThemeMeta) -> String {
        self.t(meta.name_key, &[])
    }

    pub fn theme_desc(&self, meta: &ThemeMeta) -> String {
        self.t(meta.desc_key, &[])
    }

    pub fn group_name(&self, group: &ParamGroup) -> String {
        self.t(group.name_key, &[])
    }

    pub fn param_label(&self, spec: &ParamSpec) -> String {
        self.t(spec.label_key, &[])
    }

    pub fn param_hint(&self, spec: &ParamSpec) -> Option<String> {
        let key = spec.hint_key?;
        self.try_t(key).filter(|s| !s.is_empty())
    }

    /// Resulting effective language code for a persisted setting and system list.
    pub fn for_setting(setting: &str, system_languages: &[String]) -> Self {
        Self::new(&resolve_language(setting, system_languages))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_protocol::{ParamKind, ParamSpec, ValueFormat};
    use std::collections::{BTreeMap, BTreeSet};

    fn collect_leaves(value: &Value, prefix: &str, out: &mut BTreeMap<String, String>) {
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    let key = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    collect_leaves(v, &key, out);
                }
            }
            Value::String(s) => {
                out.insert(prefix.to_string(), s.clone());
            }
            other => panic!("unexpected non-string leaf at {prefix}: {other}"),
        }
    }

    fn all_leaves(lang: &str) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        collect_leaves(doc(lang).unwrap(), "", &mut out);
        out
    }

    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            rest = &rest[start + 1..];
            if let Some(end) = rest.find('}') {
                out.insert(rest[..end].to_string());
                rest = &rest[end + 1..];
            }
        }
        out
    }

    #[test]
    fn runtime_translations_fall_back_and_override() {
        register_runtime_translation("zh-CN", "test.runtime.hello", "你好");
        register_runtime_translation("en", "test.runtime.hello", "Hello");
        assert_eq!(
            Translator::new("zh-CN").t("test.runtime.hello", &[]),
            "你好"
        );
        assert_eq!(Translator::new("en").t("test.runtime.hello", &[]), "Hello");
        register_runtime_translation("en", "test.runtime.english_only", "English only");
        assert_eq!(
            Translator::new("zh-CN").t("test.runtime.english_only", &[]),
            "English only"
        );
    }

    #[test]
    fn language_packs_have_identical_keys_and_placeholders() {
        let zh = all_leaves("zh-CN");
        let en = all_leaves("en");
        let zh_keys: BTreeSet<&String> = zh.keys().collect();
        let en_keys: BTreeSet<&String> = en.keys().collect();
        let only_zh: Vec<&&String> = zh_keys.difference(&en_keys).collect();
        let only_en: Vec<&&String> = en_keys.difference(&zh_keys).collect();
        assert!(only_zh.is_empty(), "keys missing in en: {only_zh:?}");
        assert!(only_en.is_empty(), "keys missing in zh-CN: {only_en:?}");
        for (key, zh_text) in &zh {
            let en_text = &en[key];
            assert_eq!(
                placeholders(zh_text),
                placeholders(en_text),
                "placeholder mismatch for {key}: zh={zh_text:?} en={en_text:?}"
            );
        }
    }

    #[test]
    fn translations_fall_back_and_keep_missing_keys() {
        let zh = Translator::new("zh-CN");
        let en = Translator::new("en");
        assert_eq!(zh.t("meta.product", &[]), "栖屿");
        assert_eq!(en.t("meta.product", &[]), "Islet");
        assert_eq!(zh.product_name(), "栖屿");
        assert_eq!(en.product_name(), "Islet");
        assert_eq!(en.t("does.not.exist", &[]), "does.not.exist");
        assert_eq!(en.try_t("does.not.exist"), None);
        // Unknown language code falls back to English.
        let unknown = Translator::new("fr-FR");
        assert_eq!(unknown.language(), "en");
        assert_eq!(unknown.t("meta.product", &[]), "Islet");
    }

    #[test]
    fn template_substitution_handles_vars_and_missing_values() {
        let tr = Translator::new("zh-CN");
        assert_eq!(tr.t("ui.share.recording", &[("p", "45")]), "录制中 45%");
        assert_eq!(tr.t("ui.share.recording", &[]), "录制中 %");
        assert_eq!(
            tr.t("ui.preview.icons", &[("n", "12")]),
            "实时预览 · 使用你桌面上的 12 个图标"
        );
        assert_eq!(interpolate("a{b}c", &[("b", "X")]), "aXc");
        assert_eq!(interpolate("open {unclosed", &[]), "open {unclosed");
    }

    #[test]
    fn param_formatting_uses_localized_units_and_options() {
        register_runtime_translation("zh-CN", "test.unit.px", "px");
        register_runtime_translation("en", "test.unit.px", "px");
        register_runtime_translation("zh-CN", "test.unit.boats", "艘");
        register_runtime_translation("en", "test.unit.boats", "");
        register_runtime_translation("zh-CN", "test.opt.hide", "隐藏");
        register_runtime_translation("en", "test.opt.hide", "Hide");
        register_runtime_translation("zh-CN", "test.opt.show", "显示");
        register_runtime_translation("en", "test.opt.show", "Show");

        let zh = Translator::new("zh-CN");
        let en = Translator::new("en");
        let slider = |key: &'static str,
                      unit_key: Option<&'static str>,
                      format: ValueFormat,
                      min: f64,
                      max: f64,
                      step: f64| {
            ParamSpec {
                key,
                label_key: "test.label",
                hint_key: None,
                kind: ParamKind::Slider {
                    min,
                    max,
                    step,
                    default: min,
                    unit_key,
                    format,
                },
            }
        };
        let sigma = slider(
            "sigma",
            Some("test.unit.px"),
            ValueFormat::Number,
            40.0,
            200.0,
            1.0,
        );
        let kayaks = slider(
            "kayaks",
            Some("test.unit.boats"),
            ValueFormat::Number,
            0.0,
            4.0,
            1.0,
        );
        let cover = slider("cover", None, ValueFormat::Percent, 0.0, 1.0, 0.01);
        let flow = slider("flow", None, ValueFormat::Times, 0.0, 3.0, 0.05);
        assert_eq!(zh.format_param(&sigma, 85.0), "85 px");
        assert_eq!(zh.format_param(&kayaks, 2.0), "2 艘");
        assert_eq!(en.format_param(&sigma, 85.0), "85 px");
        assert_eq!(en.format_param(&kayaks, 2.0), "2");
        assert_eq!(zh.format_param(&cover, 0.3), "30%");
        assert_eq!(en.format_param(&cover, 1.0), "100%");
        assert_eq!(zh.format_param(&flow, 1.0), "×1.00");
        assert_eq!(en.format_param(&flow, 2.5), "×2.50");

        let show_boy = ParamSpec {
            key: "showBoy",
            label_key: "test.label",
            hint_key: None,
            kind: ParamKind::Options {
                options: &["test.opt.hide", "test.opt.show"],
                default: 1,
            },
        };
        assert_eq!(zh.format_param(&show_boy, 1.0), "显示");
        assert_eq!(en.format_param(&show_boy, 1.0), "Show");
        assert_eq!(en.format_param(&show_boy, 0.0), "Hide");
    }

    #[test]
    fn language_resolution_and_env_parsing() {
        let sys_zh = vec!["zh-Hans-CN".to_string(), "en-US".to_string()];
        let sys_en = vec!["en-GB".to_string(), "zh-CN".to_string()];
        let sys_fr = vec!["fr-FR".to_string()];
        assert_eq!(resolve_language("auto", &sys_zh), "zh-CN");
        assert_eq!(resolve_language("auto", &sys_en), "en");
        assert_eq!(resolve_language("auto", &sys_fr), "en");
        assert_eq!(resolve_language("en", &sys_zh), "en");
        assert_eq!(resolve_language("zh-CN", &sys_en), "zh-CN");
        // Invalid settings behave like `auto` and fall through to the system list.
        assert_eq!(resolve_language("weird", &sys_zh), "zh-CN");

        fn env_from(
            pairs: &'static [(&'static str, &'static str)],
        ) -> impl Fn(&str) -> Option<String> {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.to_string())
            }
        }
        assert_eq!(
            parse_language_env(&env_from(&[("LANG", "zh_CN.UTF-8")])),
            vec!["zh-CN"]
        );
        assert_eq!(
            parse_language_env(&env_from(&[
                ("LANGUAGE", "fr_FR:en_US:zh_CN"),
                ("LANG", "zh_CN.UTF-8")
            ])),
            vec!["fr-FR", "en-US", "zh-CN"]
        );
        assert_eq!(
            parse_language_env(&env_from(&[("LC_ALL", "C"), ("LANG", "en_US.UTF-8")])),
            vec!["en-US"]
        );
        assert!(parse_language_env(&env_from(&[("LANG", "C.UTF-8")])).is_empty());
    }

    #[test]
    fn translated_strings_are_not_accidentally_equal_between_languages() {
        let zh = all_leaves("zh-CN");
        let en = all_leaves("en");
        let mut identical = 0;
        for (key, zh_text) in &zh {
            if key.starts_with("meta.code") {
                continue;
            }
            if zh_text == &en[key] && !zh_text.is_empty() {
                identical += 1;
            }
        }
        // Only a handful of short shared tokens (e.g. "px") should match.
        assert!(identical <= 10, "too many identical strings: {identical}");
    }
}

//! Theme package loading and validation.
//!
//! Built-in themes are embedded package directories under `assets/themes/<id>/`. User
//! packages are discovered in the user's data directory. Both use the same `theme.json`
//! schema; built-in packages may reference the compiled language packs through `*_key`
//! fields, while third-party packages can embed localized text directly.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use islet_i18n::register_runtime_translation;
pub use islet_protocol::ThemeEngine;
use islet_protocol::{
    ParamGroup, ParamKind, ParamSpec, ThemeId, ThemeMeta, ThemeSource, ValueFormat,
};
use islet_scene_core::PackageFieldConfig;
use serde::Deserialize;
use thiserror::Error;

const MAX_MANIFEST_BYTES: usize = 1 << 20;
const MAX_SHADER_BYTES: usize = 1 << 20;
const MAX_PREVIEW_BYTES: usize = 8 << 20;
/// The generic shader ABI exposes 15 parameters (time occupies one extra slot).
pub const MAX_GENERIC_PARAMS: usize = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageSource {
    Builtin,
    User,
}

/// A validated theme package.
#[derive(Clone, Debug)]
pub struct ThemePackage {
    pub meta: &'static ThemeMeta,
    pub engine: ThemeEngine,
    pub shader: String,
    pub preview: Option<Vec<u8>>,
    pub default_seed: u32,
    pub field: PackageFieldConfig,
    pub source: PackageSource,
    pub path: Option<PathBuf>,
}

impl ThemePackage {
    pub fn id(&self) -> ThemeId {
        self.meta.id
    }

    pub fn param_keys(&self) -> impl Iterator<Item = &'static str> {
        self.meta.params().map(|p| p.key)
    }
}

/// All loaded theme packages. Duplicate ids are rejected, never overridden.
#[derive(Default)]
pub struct ThemeRegistry {
    packages: Vec<Arc<ThemePackage>>,
    errors: Vec<String>,
}

impl ThemeRegistry {
    /// Load embedded built-in packages plus packages from `user_dir` (if present).
    pub fn load(user_dir: Option<&Path>) -> Self {
        let mut registry = Self::builtins();
        if let Some(dir) = user_dir {
            registry.load_user_dir(dir);
        }
        registry
    }

    /// Load only the embedded built-in packages. Useful for tests and headless tools.
    pub fn builtins() -> Self {
        let mut registry = Self::default();
        for builtin in builtin::ALL {
            match parse_package(
                builtin.manifest,
                builtin.shader.to_string(),
                Some(builtin.preview.to_vec()),
                None,
                PackageSource::Builtin,
            ) {
                Ok(package) => registry.packages.push(Arc::new(package)),
                Err(err) => registry
                    .errors
                    .push(format!("builtin theme '{}': {err}", builtin.id)),
            }
        }
        registry
    }

    /// Load package directories from a user data directory. Invalid or duplicate packages
    /// are skipped and reported in [`ThemeRegistry::errors`].
    pub fn load_user_dir(&mut self, dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        paths.sort();

        for path in paths {
            let manifest_path = path.join("theme.json");
            if !manifest_path.is_file() {
                continue;
            }
            match load_user_package(&path) {
                Ok(package) => {
                    if self
                        .packages
                        .iter()
                        .any(|existing| existing.id() == package.id())
                    {
                        self.errors.push(format!(
                            "duplicate theme id '{}' in {} (ignored)",
                            package.id(),
                            path.display()
                        ));
                    } else {
                        self.packages.push(Arc::new(package));
                    }
                }
                Err(err) => self
                    .errors
                    .push(format!("theme package {}: {err}", path.display())),
            }
        }
    }

    pub fn packages(&self) -> &[Arc<ThemePackage>] {
        &self.packages
    }

    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    pub fn get(&self, id: ThemeId) -> Option<&Arc<ThemePackage>> {
        self.packages.iter().find(|package| package.id() == id)
    }

    pub fn get_owned(&self, id: ThemeId) -> Option<Arc<ThemePackage>> {
        self.get(id).cloned()
    }

    pub fn metas(&self) -> Vec<&'static ThemeMeta> {
        self.packages.iter().map(|package| package.meta).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.packages.is_empty()
    }
}

fn load_user_package(dir: &Path) -> Result<ThemePackage, ThemePackError> {
    let manifest_path = dir.join("theme.json");
    let metadata = fs::metadata(&manifest_path)?;
    if metadata.len() as usize > MAX_MANIFEST_BYTES {
        return Err(ThemePackError::Invalid("theme.json is too large".into()));
    }
    let manifest = fs::read_to_string(&manifest_path)?;
    let raw: RawManifest = serde_json::from_str(&manifest)
        .map_err(|err| ThemePackError::Invalid(format!("invalid theme.json: {err}")))?;
    if raw.schema != 1 {
        return Err(ThemePackError::Invalid(format!(
            "unsupported package schema {}",
            raw.schema
        )));
    }
    if raw.engine.as_deref().unwrap_or("generic") != "generic" {
        return Err(ThemePackError::Invalid(
            "third-party theme packages must use \"engine\": \"generic\"".into(),
        ));
    }

    let shader_path = resolve_child(dir, raw.shader.as_deref().unwrap_or("shader.wgsl"))?;
    let shader_meta = fs::metadata(&shader_path)?;
    if shader_meta.len() as usize > MAX_SHADER_BYTES {
        return Err(ThemePackError::Invalid("shader is too large".into()));
    }
    let shader = fs::read_to_string(&shader_path)?;

    let preview_rel = raw.preview.as_deref().unwrap_or("preview.png");
    let preview = if preview_rel.is_empty() {
        None
    } else {
        match resolve_child(dir, preview_rel) {
            Ok(path) if path.is_file() => {
                let meta = fs::metadata(&path)?;
                if meta.len() as usize > MAX_PREVIEW_BYTES {
                    None
                } else {
                    fs::read(path).ok()
                }
            }
            _ => None,
        }
    };

    parse_package(
        &manifest,
        shader,
        preview,
        Some(dir.to_path_buf()),
        PackageSource::User,
    )
}

fn resolve_child(root: &Path, child: &str) -> Result<PathBuf, ThemePackError> {
    if child.trim().is_empty() || Path::new(child).is_absolute() {
        return Err(ThemePackError::Invalid(format!(
            "invalid package file path '{child}'"
        )));
    }
    let candidate = root.join(child);
    let root = fs::canonicalize(root)?;
    let candidate = fs::canonicalize(candidate)?;
    if !candidate.starts_with(&root) {
        return Err(ThemePackError::Invalid(format!(
            "package file escapes its directory: {child}"
        )));
    }
    Ok(candidate)
}

fn parse_package(
    manifest_text: &str,
    shader: String,
    preview: Option<Vec<u8>>,
    path: Option<PathBuf>,
    source: PackageSource,
) -> Result<ThemePackage, ThemePackError> {
    let raw: RawManifest = serde_json::from_str(manifest_text)
        .map_err(|err| ThemePackError::Invalid(format!("invalid theme.json: {err}")))?;
    if raw.schema != 1 {
        return Err(ThemePackError::Invalid(format!(
            "unsupported package schema {}",
            raw.schema
        )));
    }
    if !ThemeId::is_valid_package_id(&raw.id) {
        return Err(ThemePackError::Invalid(format!(
            "invalid theme id '{}'",
            raw.id
        )));
    }
    let id = ThemeId::new(&raw.id);
    let engine = match raw.engine.as_deref() {
        Some(value) => ThemeEngine::parse(value)
            .ok_or_else(|| ThemePackError::Invalid(format!("unknown engine '{value}'")))?,
        None => ThemeEngine::Generic,
    };
    if source == PackageSource::User && engine != ThemeEngine::Generic {
        return Err(ThemePackError::Invalid(
            "third-party theme packages must use \"engine\": \"generic\"".into(),
        ));
    }

    let field = raw
        .field
        .map(|field| PackageFieldConfig {
            sigma_key: leak(field.sigma_key.unwrap_or_else(|| "sigma".to_string())),
            sigma_default: field.sigma_default.unwrap_or(96.0) as f32,
            warp_key: field.warp_key.map(leak),
            warp_default: field.warp_default.unwrap_or(34.0) as f32,
        })
        .unwrap_or_default();

    let mut interner = TextInterner {
        theme_id: leak(raw.id.clone()),
        counter: 0,
    };
    let name_key = interner.resolve(raw.name_key.as_deref(), raw.name, "name")?;
    let description_key = interner.resolve(
        raw.description_key.as_deref(),
        raw.description,
        "description",
    )?;

    let mut seen_params = HashSet::new();
    let mut groups = Vec::with_capacity(raw.groups.len());
    let mut total_params = 0usize;
    for group in raw.groups {
        let name = interner.resolve(group.name_key.as_deref(), group.name, "group")?;
        let mut params = Vec::with_capacity(group.params.len());
        let mut soon_keys = Vec::with_capacity(group.soon_keys.len() + group.soon.len());
        for key in group.soon_keys {
            soon_keys.push(leak(key));
        }
        for text in group.soon {
            let key = interner.resolve(None, Some(text), "soon")?;
            soon_keys.push(key);
        }
        for param in group.params {
            if param.key.trim().is_empty() {
                return Err(ThemePackError::Invalid("parameter key is empty".into()));
            }
            if !seen_params.insert(param.key.clone()) {
                return Err(ThemePackError::Invalid(format!(
                    "duplicate parameter key '{}'",
                    param.key
                )));
            }
            total_params += 1;
            let label = interner.resolve(
                param.label_key.as_deref(),
                param.label.clone(),
                &format!("param.{}.label", param.key),
            )?;
            let hint = match (param.hint_key.as_deref(), param.hint.clone()) {
                (Some(key), _) => Some(leak(key.to_string())),
                (None, Some(text)) => Some(interner.resolve(
                    None,
                    Some(text),
                    &format!("param.{}.hint", param.key),
                )?),
                (None, None) => None,
            };
            let kind = parse_kind(&param, &mut interner)?;
            params.push(ParamSpec {
                key: leak(param.key.clone()),
                label_key: label,
                hint_key: hint,
                kind,
            });
        }
        groups.push(ParamGroup {
            name_key: name,
            params: leak_slice(params),
            soon_keys: leak_slice(soon_keys),
        });
    }
    validate_shader(&shader)?;
    if total_params > MAX_GENERIC_PARAMS && engine == ThemeEngine::Generic {
        return Err(ThemePackError::Invalid(format!(
            "generic themes support at most {MAX_GENERIC_PARAMS} parameters"
        )));
    }
    if groups.is_empty() {
        return Err(ThemePackError::Invalid(
            "theme must define at least one parameter group".into(),
        ));
    }

    let meta = Box::leak(Box::new(ThemeMeta {
        id,
        source: match source {
            PackageSource::Builtin => ThemeSource::Builtin,
            PackageSource::User => ThemeSource::Custom,
        },
        name_key,
        desc_key: description_key,
        adaptive: raw.adaptive,
        groups: leak_slice(groups),
    }));

    Ok(ThemePackage {
        meta,
        engine,
        shader,
        preview,
        default_seed: raw.default_seed.unwrap_or_else(|| seed_for_id(id.as_str())),
        field,
        source,
        path,
    })
}

fn parse_kind(param: &RawParam, interner: &mut TextInterner) -> Result<ParamKind, ThemePackError> {
    match param.kind.as_str() {
        "slider" => {
            let min = param
                .min
                .ok_or_else(|| ThemePackError::Invalid("slider min is required".into()))?;
            let max = param
                .max
                .ok_or_else(|| ThemePackError::Invalid("slider max is required".into()))?;
            let step = param
                .step
                .ok_or_else(|| ThemePackError::Invalid("slider step is required".into()))?;
            let default = param
                .default
                .ok_or_else(|| ThemePackError::Invalid("slider default is required".into()))?;
            if !min.is_finite()
                || !max.is_finite()
                || !step.is_finite()
                || !default.is_finite()
                || min >= max
                || step <= 0.0
            {
                return Err(ThemePackError::Invalid(format!(
                    "invalid slider range for '{}'",
                    param.key
                )));
            }
            let default = default.clamp(min, max);
            let format = match param.format.as_deref().unwrap_or("number") {
                "number" => ValueFormat::Number,
                "percent" => ValueFormat::Percent,
                "times" => ValueFormat::Times,
                other => return Err(ThemePackError::Invalid(format!("unknown format '{other}'"))),
            };
            let unit_key = match (param.unit_key.as_deref(), param.unit.clone()) {
                (Some(key), _) => Some(leak(key.to_string())),
                (None, Some(text)) => Some(interner.resolve(
                    None,
                    Some(text),
                    &format!("param.{}.unit", param.key),
                )?),
                (None, None) => None,
            };
            Ok(ParamKind::Slider {
                min,
                max,
                step,
                default,
                unit_key,
                format,
            })
        }
        "options" => {
            let keys = if let Some(keys) = &param.options_keys {
                keys.iter().map(|key| leak(key.clone())).collect::<Vec<_>>()
            } else if let Some(options) = &param.options {
                let mut keys = Vec::with_capacity(options.len());
                for (index, text) in options.iter().cloned().enumerate() {
                    keys.push(interner.resolve(
                        None,
                        Some(text),
                        &format!("param.{}.option.{index}", param.key),
                    )?);
                }
                keys
            } else {
                return Err(ThemePackError::Invalid(format!(
                    "options for '{}' are missing",
                    param.key
                )));
            };
            if keys.len() < 2 || keys.len() > 32 {
                return Err(ThemePackError::Invalid(format!(
                    "options for '{}' need between 2 and 32 choices",
                    param.key
                )));
            }
            let default = param.default.unwrap_or(0.0);
            if !default.is_finite() {
                return Err(ThemePackError::Invalid(format!(
                    "invalid default for '{}'",
                    param.key
                )));
            }
            let default = (default.round() as i64).clamp(0, keys.len() as i64 - 1) as u8;
            Ok(ParamKind::Options {
                options: leak_slice(keys),
                default,
            })
        }
        other => Err(ThemePackError::Invalid(format!(
            "unknown parameter type '{other}'"
        ))),
    }
}

fn validate_shader(shader: &str) -> Result<(), ThemePackError> {
    let module = naga::front::wgsl::parse_str(shader)
        .map_err(|err| ThemePackError::Invalid(format!("invalid WGSL shader: {err}")))?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator
        .validate(&module)
        .map_err(|err| ThemePackError::Invalid(format!("WGSL validation failed: {err}")))?;
    for entry in ["vs_main", "fs_main"] {
        if !module.entry_points.iter().any(|point| point.name == entry) {
            return Err(ThemePackError::Invalid(format!(
                "shader must define entry point {entry}"
            )));
        }
    }
    Ok(())
}

/// Lightweight fingerprint of a user theme directory tree.
///
/// The settings window polls this to detect added, removed or edited packages without
/// reparsing every directory on every tick. Returns `0` when the directory does not exist.
pub fn directory_fingerprint(dir: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut entries: Vec<(String, u64, u128)> = Vec::new();
    collect_stamps(dir, dir, 0, &mut entries);
    entries.sort();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    entries.hash(&mut hasher);
    hasher.finish()
}

fn collect_stamps(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, u64, u128)>) {
    if depth > 3 || out.len() > 512 {
        return;
    }
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    for entry in read_dir.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            collect_stamps(root, &path, depth + 1, out);
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            out.push((rel, meta.len(), modified));
        }
    }
}

fn seed_for_id(id: &str) -> u32 {
    let mut hash = 2_166_136_261u32;
    for byte in id.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    hash % 1_000_000
}

fn leak(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}

fn leak_slice<T>(values: Vec<T>) -> &'static [T] {
    Box::leak(values.into_boxed_slice())
}

struct TextInterner {
    theme_id: &'static str,
    counter: usize,
}

impl TextInterner {
    fn resolve(
        &mut self,
        key: Option<&str>,
        text: Option<RawText>,
        field: &str,
    ) -> Result<&'static str, ThemePackError> {
        if let Some(key) = key {
            return Ok(leak(key.to_string()));
        }
        let text = text.ok_or_else(|| {
            ThemePackError::Invalid(format!("missing localized text for {field}"))
        })?;
        let key = leak(format!(
            "theme.{}.{}.{}",
            self.theme_id, self.counter, field
        ));
        self.counter += 1;
        match text {
            RawText::Literal(text) => {
                let text = leak(text);
                register_runtime_translation("zh-CN", key, text);
                register_runtime_translation("en", key, text);
            }
            RawText::Localized(map) => {
                for (language, text) in map {
                    register_runtime_translation(leak(language), key, leak(text));
                }
            }
        }
        Ok(key)
    }
}

#[derive(Debug, Error)]
pub enum ThemePackError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid theme package: {0}")]
    Invalid(String),
}

#[derive(Debug, Deserialize)]
struct RawManifest {
    schema: u32,
    id: String,
    #[serde(default)]
    engine: Option<String>,
    #[serde(default)]
    name: Option<RawText>,
    #[serde(default)]
    name_key: Option<String>,
    #[serde(default, alias = "desc")]
    description: Option<RawText>,
    #[serde(default, alias = "desc_key")]
    description_key: Option<String>,
    #[serde(default)]
    adaptive: bool,
    #[serde(default)]
    default_seed: Option<u32>,
    #[serde(default)]
    shader: Option<String>,
    #[serde(default)]
    preview: Option<String>,
    #[serde(default)]
    field: Option<RawField>,
    #[serde(default)]
    groups: Vec<RawGroup>,
}

#[derive(Debug, Deserialize)]
struct RawField {
    #[serde(default)]
    sigma_key: Option<String>,
    #[serde(default)]
    sigma_default: Option<f64>,
    #[serde(default)]
    warp_key: Option<String>,
    #[serde(default)]
    warp_default: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct RawGroup {
    #[serde(default)]
    name: Option<RawText>,
    #[serde(default)]
    name_key: Option<String>,
    #[serde(default)]
    params: Vec<RawParam>,
    #[serde(default)]
    soon: Vec<RawText>,
    #[serde(default)]
    soon_keys: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawParam {
    key: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    label: Option<RawText>,
    #[serde(default)]
    label_key: Option<String>,
    #[serde(default)]
    hint: Option<RawText>,
    #[serde(default)]
    hint_key: Option<String>,
    #[serde(default)]
    unit: Option<RawText>,
    #[serde(default)]
    unit_key: Option<String>,
    #[serde(default)]
    min: Option<f64>,
    #[serde(default)]
    max: Option<f64>,
    #[serde(default)]
    step: Option<f64>,
    #[serde(default)]
    default: Option<f64>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    options: Option<Vec<RawText>>,
    #[serde(default)]
    options_keys: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum RawText {
    Localized(BTreeMap<String, String>),
    Literal(String),
}

mod builtin {
    pub struct BuiltinPackage {
        pub id: &'static str,
        pub manifest: &'static str,
        pub shader: &'static str,
        pub preview: &'static [u8],
    }

    pub const ALL: &[BuiltinPackage] = &[
        BuiltinPackage {
            id: "sunrise",
            manifest: include_str!("../../../../assets/themes/sunrise/theme.json"),
            shader: include_str!("../../../../assets/themes/sunrise/shader.wgsl"),
            preview: include_bytes!("../../../../assets/themes/sunrise/preview.png"),
        },
        BuiltinPackage {
            id: "greenfield",
            manifest: include_str!("../../../../assets/themes/greenfield/theme.json"),
            shader: include_str!("../../../../assets/themes/greenfield/shader.wgsl"),
            preview: include_bytes!("../../../../assets/themes/greenfield/preview.png"),
        },
        BuiltinPackage {
            id: "rainforest",
            manifest: include_str!("../../../../assets/themes/rainforest/theme.json"),
            shader: include_str!("../../../../assets/themes/rainforest/shader.wgsl"),
            preview: include_bytes!("../../../../assets/themes/rainforest/preview.png"),
        },
        BuiltinPackage {
            id: "maple",
            manifest: include_str!("../../../../assets/themes/maple/theme.json"),
            shader: include_str!("../../../../assets/themes/maple/shader.wgsl"),
            preview: include_bytes!("../../../../assets/themes/maple/preview.png"),
        },
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_i18n::Translator;
    use islet_protocol::param_spec;

    const TEST_SHADER: &str = include_str!("../../../../assets/theme-template/shader.wgsl");

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "islet-theme-pack-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn builtins_load_from_embedded_packages() {
        let registry = ThemeRegistry::builtins();
        assert!(registry.errors().is_empty(), "{:?}", registry.errors());
        let ids: Vec<&str> = registry
            .packages()
            .iter()
            .map(|package| package.id().as_str())
            .collect();
        assert_eq!(ids, ["sunrise", "greenfield", "rainforest", "maple"]);

        let sunrise = registry.get(ThemeId::SUNRISE).unwrap();
        assert_eq!(sunrise.engine, ThemeEngine::Sunrise);
        assert_eq!(sunrise.default_seed, 42);
        let keys: Vec<&str> = sunrise.meta.params().map(|p| p.key).collect();
        assert_eq!(
            keys,
            ["sigma", "warp", "shoal", "shallow", "kayaks", "birds"]
        );
        assert_eq!(
            param_spec(sunrise.meta, "sigma").unwrap().default_value(),
            128.0
        );
        assert!(!sunrise.shader.is_empty());
        assert!(sunrise
            .preview
            .as_ref()
            .is_some_and(|p| p.starts_with(b"\x89PNG")));

        let greenfield = registry.get(ThemeId::GREENFIELD).unwrap();
        assert_eq!(greenfield.engine, ThemeEngine::Greenfield);
        assert!(greenfield.meta.adaptive);
        assert_eq!(greenfield.default_seed, 7);
        let keys: Vec<&str> = greenfield.meta.params().map(|p| p.key).collect();
        assert_eq!(keys, ["sigma", "cover", "flow", "showBoy", "showCat"]);
    }

    #[test]
    fn builtin_manifests_embed_inline_translations() {
        for package in builtin::ALL {
            assert!(
                package.manifest.contains("\"zh-CN\"") && package.manifest.contains("\"en\""),
                "builtin theme '{}' is missing inline localized text",
                package.id
            );
            for key in [
                "name_key",
                "description_key",
                "label_key",
                "hint_key",
                "unit_key",
                "options_keys",
            ] {
                assert!(
                    !package.manifest.contains(key),
                    "builtin theme '{}' still references external key {}",
                    package.id,
                    key
                );
            }
        }
        let registry = ThemeRegistry::builtins();
        let zh = Translator::new("zh-CN");
        let en = Translator::new("en");
        for package in registry.packages() {
            for tr in [&zh, &en] {
                let name = tr.theme_name(package.meta);
                assert_ne!(
                    name,
                    package.meta.name_key,
                    "missing name for {}",
                    package.id()
                );
                let desc = tr.theme_desc(package.meta);
                assert_ne!(
                    desc,
                    package.meta.desc_key,
                    "missing desc for {}",
                    package.id()
                );
                for group in package.meta.groups {
                    let group_name = tr.group_name(group);
                    assert_ne!(
                        group_name,
                        group.name_key,
                        "missing group text for {}",
                        package.id()
                    );
                    for spec in group.params {
                        let label = tr.param_label(spec);
                        assert_ne!(label, spec.label_key, "missing label for {}", spec.key);
                        assert!(
                            tr.param_hint(spec).is_some(),
                            "missing hint for {}.{}",
                            package.id(),
                            spec.key
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn directory_fingerprint_changes_with_files() {
        let dir = temp_dir("fingerprint");
        let initial = directory_fingerprint(&dir);
        let theme_dir = dir.join("one");
        fs::create_dir_all(&theme_dir).unwrap();
        fs::write(theme_dir.join("theme.json"), b"{}").unwrap();
        let after_add = directory_fingerprint(&dir);
        assert_ne!(initial, after_add);
        fs::write(theme_dir.join("theme.json"), b"{\"schema\":1}").unwrap();
        let after_edit = directory_fingerprint(&dir);
        assert_ne!(after_add, after_edit);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_package_loads_inline_text_and_preview() {
        let dir = temp_dir("custom");
        let theme_dir = dir.join("my-sky");
        fs::create_dir_all(&theme_dir).unwrap();
        fs::write(
            theme_dir.join("theme.json"),
            r#"{
              "schema": 1,
              "id": "my-sky",
              "name": {"zh-CN": "我的天空", "en": "My Sky"},
              "description": {"zh-CN": "测试主题", "en": "Test theme"},
              "shader": "shader.wgsl",
              "default_seed": 123,
              "groups": [
                {
                  "name": {"zh-CN": "基础", "en": "Basic"},
                  "params": [
                    {
                      "key": "sigma",
                      "type": "slider",
                      "label": {"zh-CN": "范围", "en": "Range"},
                      "hint": {"zh-CN": "提示", "en": "Hint"},
                      "unit": {"zh-CN": "像素", "en": "px"},
                      "min": 10, "max": 300, "step": 1, "default": 80,
                      "format": "number"
                    },
                    {
                      "key": "glow",
                      "type": "options",
                      "label": {"zh-CN": "发光", "en": "Glow"},
                      "options": [{"zh-CN": "关", "en": "Off"}, {"zh-CN": "开", "en": "On"}],
                      "default": 1
                    }
                  ]
                }
              ]
            }"#,
        )
        .unwrap();
        fs::write(theme_dir.join("shader.wgsl"), TEST_SHADER).unwrap();
        fs::write(theme_dir.join("preview.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();

        let registry = ThemeRegistry::load(Some(&dir));
        assert!(registry.errors().is_empty(), "{:?}", registry.errors());
        assert_eq!(registry.packages().len(), 5);
        let id = ThemeId::parse("my-sky").unwrap();
        let package = registry.get(id).unwrap();
        assert_eq!(package.engine, ThemeEngine::Generic);
        assert_eq!(package.default_seed, 123);
        assert!(package.preview.is_some());

        let zh = Translator::new("zh-CN");
        let en = Translator::new("en");
        assert_eq!(zh.theme_name(package.meta), "我的天空");
        assert_eq!(en.theme_name(package.meta), "My Sky");
        assert_eq!(zh.t(package.meta.groups[0].name_key, &[]), "基础");
        let sigma = param_spec(package.meta, "sigma").unwrap();
        assert_eq!(zh.param_label(sigma), "范围");
        assert_eq!(en.param_hint(sigma).as_deref(), Some("Hint"));
        assert_eq!(sigma.format_value(80.0, &|key| zh.t(key, &[])), "80 像素");
        let glow = param_spec(package.meta, "glow").unwrap();
        assert_eq!(glow.default_value(), 1.0);
        assert_eq!(glow.format_value(0.0, &|key| en.t(key, &[])), "Off");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let dir = temp_dir("dup");
        let theme_dir = dir.join("sunrise");
        fs::create_dir_all(&theme_dir).unwrap();
        fs::write(
            theme_dir.join("theme.json"),
            r#"{
              "schema": 1, "id": "sunrise",
              "name": {"en": "Fake Sunrise"},
              "description": {"en": "Should not override"},
              "groups": [{"name": {"en": "G"}, "params": []}]
            }"#,
        )
        .unwrap();
        fs::write(theme_dir.join("shader.wgsl"), TEST_SHADER).unwrap();

        let registry = ThemeRegistry::load(Some(&dir));
        assert_eq!(registry.packages().len(), 4);
        assert!(registry.get(ThemeId::SUNRISE).unwrap().engine == ThemeEngine::Sunrise);
        assert!(registry
            .errors()
            .iter()
            .any(|err| err.contains("duplicate theme id")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn packages_cannot_escape_directory_or_use_builtin_engines() {
        let dir = temp_dir("bad");
        let theme_dir = dir.join("evil");
        fs::create_dir_all(&theme_dir).unwrap();
        fs::write(
            theme_dir.join("theme.json"),
            r#"{
              "schema": 1, "id": "evil", "engine": "sunrise",
              "name": {"en": "Evil"}, "description": {"en": "Bad"},
              "shader": "../outside.wgsl",
              "groups": [{"name": {"en": "G"}, "params": []}]
            }"#,
        )
        .unwrap();
        let registry = ThemeRegistry::load(Some(&dir));
        assert_eq!(registry.packages().len(), 4);
        assert!(registry.errors().iter().any(|err| err.contains("generic")));
        let _ = fs::remove_dir_all(&dir);
    }
}

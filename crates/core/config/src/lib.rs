//! Cross-platform configuration model, sanitization and atomic persistence.

pub mod paths;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use islet_protocol::{normalize_seed, GridConfig, IconSourceMode, ThemeId, ThemeMeta, ThemeValues};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use paths::{Paths, APP_DIR};

pub const CONFIG_VERSION: u32 = 1;
pub const SUPPORTED_LANGUAGES: [&str; 2] = ["zh-CN", "en"];

/// Persisted parameter map and seed for one theme.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThemeState {
    pub seed: u32,
    #[serde(default)]
    pub params: BTreeMap<String, f64>,
}

/// Settings window size in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowConfig {
    pub settings_w: u32,
    pub settings_h: u32,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            settings_w: 1180,
            settings_h: 780,
        }
    }
}

fn default_theme() -> ThemeId {
    ThemeId::SUNRISE
}

fn default_language() -> String {
    "auto".to_string()
}

/// Light/dark appearance setting for the settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Complete persisted application configuration (schema v1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    #[serde(default = "default_theme")]
    pub theme: ThemeId,
    pub themes: BTreeMap<String, ThemeState>,
    pub language: String,
    #[serde(default)]
    pub appearance: Appearance,
    pub autostart: bool,
    pub autostart_warn_dismissed_version: u32,
    pub first_run_done: bool,
    pub icon_source: IconSourceMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_grid: Option<GridConfig>,
    pub window: WindowConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            theme: ThemeId::SUNRISE,
            themes: BTreeMap::new(),
            language: default_language(),
            appearance: Appearance::System,
            autostart: false,
            autostart_warn_dismissed_version: 0,
            first_run_done: false,
            icon_source: IconSourceMode::Auto,
            icon_grid: None,
            window: WindowConfig::default(),
        }
    }
}

/// Outcome of loading config from disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// Valid config file loaded.
    Loaded,
    /// File was missing; defaults were created in memory.
    NewDefault,
    /// File was unreadable/invalid; it was backed up and defaults were used.
    Recovered { backup: PathBuf },
}

#[derive(Clone, Debug)]
pub struct LoadResult {
    pub config: Config,
    pub outcome: LoadOutcome,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("unsupported config version {0}")]
    UnsupportedVersion(u32),
}

/// Normalize a language setting to `auto` or one of the supported language codes.
pub fn normalize_language(value: &str) -> String {
    if value == "auto" {
        return "auto".to_string();
    }
    let trimmed = value.trim();
    for lang in SUPPORTED_LANGUAGES {
        if trimmed.eq_ignore_ascii_case(lang) {
            return lang.to_string();
        }
    }
    "auto".to_string()
}

impl Config {
    /// Defaults for the given theme set (seeds are 0 until randomized on first run).
    pub fn default_for(metas: &[&'static ThemeMeta]) -> Self {
        let mut config = Config::default();
        config.sanitize(metas);
        config
    }

    /// Validate all fields, drop unknown themes/params, clamp values and fill defaults.
    pub fn sanitize(&mut self, metas: &[&'static ThemeMeta]) {
        self.version = CONFIG_VERSION;

        let old = std::mem::take(&mut self.themes);
        let mut themes = BTreeMap::new();
        for meta in metas {
            let key = meta.id.as_str().to_string();
            let persisted = old.get(&key);
            let (seed, params) = match persisted {
                Some(state) => {
                    let values = ThemeValues::from_persisted(meta, &state.params);
                    (normalize_seed(state.seed), values.values().clone())
                }
                None => {
                    let values = ThemeValues::new(meta);
                    (0, values.values().clone())
                }
            };
            themes.insert(key, ThemeState { seed, params });
        }
        self.themes = themes;

        if !metas.iter().any(|m| m.id == self.theme) {
            self.theme = metas.first().map(|m| m.id).unwrap_or(ThemeId::SUNRISE);
        }
        self.language = normalize_language(&self.language);
        self.window.settings_w = self.window.settings_w.clamp(960, 10_000);
        self.window.settings_h = self.window.settings_h.clamp(640, 10_000);
        if let Some(grid) = &mut self.icon_grid {
            grid.sanitize();
        }
    }

    pub fn theme_state(&self, id: ThemeId) -> Option<&ThemeState> {
        self.themes.get(id.as_str())
    }

    pub fn theme_state_mut(&mut self, id: ThemeId) -> Option<&mut ThemeState> {
        self.themes.get_mut(id.as_str())
    }

    /// Validated parameter view for a theme, merged with that theme's persisted state.
    pub fn theme_values(&self, meta: &'static ThemeMeta) -> ThemeValues {
        match self.theme_state(meta.id) {
            Some(state) => ThemeValues::from_persisted(meta, &state.params),
            None => ThemeValues::new(meta),
        }
    }

    /// Write validated values for a theme back into the config's persistence map.
    pub fn set_theme_values(&mut self, meta: &'static ThemeMeta, values: &ThemeValues) {
        let entry = self.themes.entry(meta.id.as_str().to_string()).or_default();
        entry.params = values.values().clone();
    }

    pub fn seed_of(&self, id: ThemeId) -> Option<u32> {
        self.theme_state(id).map(|s| s.seed)
    }

    pub fn set_seed(&mut self, id: ThemeId, seed: u32) {
        let entry = self.themes.entry(id.as_str().to_string()).or_default();
        entry.seed = normalize_seed(seed);
    }

    /// Serialize to pretty JSON bytes.
    pub fn to_json_bytes(&self) -> Result<Vec<u8>, ConfigError> {
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Save atomically to `<config_dir>/config.json`.
    pub fn save(&self, paths: &Paths) -> Result<(), ConfigError> {
        save_to_file(&paths.config_file(), self)
    }
}

fn timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Save a config atomically (write temp file, sync, rename).
pub fn save_to_file(path: &Path, config: &Config) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = config.to_json_bytes()?;
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.flush()?;
    }
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&tmp);
            Err(ConfigError::Io(err))
        }
    }
}

/// Load config from `paths.config_file()`, recovering from corrupt files.
pub fn load_config(paths: &Paths, metas: &[&'static ThemeMeta]) -> LoadResult {
    let file = paths.config_file();
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return LoadResult {
                config: Config::default_for(metas),
                outcome: LoadOutcome::NewDefault,
            };
        }
        Err(_) => {
            return LoadResult {
                config: Config::default_for(metas),
                outcome: LoadOutcome::Recovered {
                    backup: backup_corrupt(&file).unwrap_or_default(),
                },
            };
        }
    };

    let parsed = serde_json::from_slice::<Config>(&bytes).and_then(|mut config| {
        if config.version > CONFIG_VERSION {
            return Err(serde_json::Error::io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unsupported config version {}", config.version),
            )));
        }
        config.sanitize(metas);
        Ok(config)
    });

    match parsed {
        Ok(config) => LoadResult {
            config,
            outcome: LoadOutcome::Loaded,
        },
        Err(_) => {
            let backup = backup_corrupt(&file).unwrap_or_default();
            LoadResult {
                config: Config::default_for(metas),
                outcome: LoadOutcome::Recovered { backup },
            }
        }
    }
}

/// Move a corrupt config aside, falling back to copy if rename fails.
fn backup_corrupt(file: &Path) -> Option<PathBuf> {
    if !file.exists() {
        return None;
    }
    let dir = file.parent()?;
    let stem = file.file_name()?.to_string_lossy();
    let mut backup = dir.join(format!("{stem}.corrupt-{}", timestamp_secs()));
    let mut counter = 1;
    while backup.exists() {
        backup = dir.join(format!("{stem}.corrupt-{}-{counter}", timestamp_secs()));
        counter += 1;
    }
    if fs::rename(file, &backup).is_ok() {
        return Some(backup);
    }
    if fs::copy(file, &backup).is_ok() {
        let _ = fs::remove_file(file);
        return Some(backup);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn metas() -> [&'static ThemeMeta; 2] {
        [&islet_theme_sunrise::META, &islet_theme_greenfield::META]
    }

    fn temp_root() -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("islet-config-test-{}-{}", std::process::id(), n));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_config_has_both_themes_and_defaults() {
        let config = Config::default_for(&metas());
        assert_eq!(config.version, CONFIG_VERSION);
        assert_eq!(config.theme, ThemeId::SUNRISE);
        assert_eq!(config.language, "auto");
        assert_eq!(config.icon_source, IconSourceMode::Auto);
        assert_eq!(
            config.window,
            WindowConfig {
                settings_w: 1180,
                settings_h: 780
            }
        );
        let sunrise = config.theme_state(ThemeId::SUNRISE).unwrap();
        assert_eq!(sunrise.seed, 0);
        assert_eq!(sunrise.params.get("sigma"), Some(&128.0));
        assert_eq!(sunrise.params.get("birds"), Some(&3.0));
        let greenfield = config.theme_state(ThemeId::GREENFIELD).unwrap();
        assert_eq!(greenfield.params.get("sigma"), Some(&72.0));
        assert_eq!(greenfield.params.get("cover"), Some(&0.3));
        assert_eq!(greenfield.params.get("adaptive"), Some(&1.0));
        assert!(!greenfield.params.contains_key("warp"));
    }

    #[test]
    fn save_and_load_roundtrip() {
        let root = temp_root();
        let paths = Paths::under_root(&root);
        let mut config = Config::default_for(&metas());
        config.theme = ThemeId::GREENFIELD;
        config.language = "en".into();
        config.autostart = true;
        config.set_seed(ThemeId::GREENFIELD, 424242);
        let greenfield_meta = &islet_theme_greenfield::META;
        let mut values = config.theme_values(greenfield_meta);
        values.set("sigma", 133.0).unwrap();
        values.set("cover", 0.62).unwrap();
        values.set("showCat", 0.0).unwrap();
        config.set_theme_values(greenfield_meta, &values);
        config.save(&paths).unwrap();

        // Temp file is gone, config file exists.
        assert!(paths.config_file().exists());
        assert!(!paths.config_file().with_extension("json.tmp").exists());

        let loaded = load_config(&paths, &metas());
        assert_eq!(loaded.outcome, LoadOutcome::Loaded);
        assert_eq!(loaded.config.theme, ThemeId::GREENFIELD);
        assert_eq!(loaded.config.seed_of(ThemeId::GREENFIELD), Some(424242));
        assert_eq!(
            loaded
                .config
                .theme_state(ThemeId::GREENFIELD)
                .unwrap()
                .params
                .get("sigma"),
            Some(&133.0)
        );
        assert_eq!(
            loaded
                .config
                .theme_state(ThemeId::GREENFIELD)
                .unwrap()
                .params
                .get("cover"),
            Some(&0.62)
        );
        assert_eq!(
            loaded
                .config
                .theme_state(ThemeId::GREENFIELD)
                .unwrap()
                .params
                .get("showCat"),
            Some(&0.0)
        );
        assert!(loaded.config.autostart);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_file_gives_new_default() {
        let root = temp_root();
        let paths = Paths::under_root(&root);
        let loaded = load_config(&paths, &metas());
        assert_eq!(loaded.outcome, LoadOutcome::NewDefault);
        assert_eq!(loaded.config.theme, ThemeId::SUNRISE);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_recovered() {
        let root = temp_root();
        let paths = Paths::under_root(&root);
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(paths.config_file(), b"{ this is not json").unwrap();
        let loaded = load_config(&paths, &metas());
        match loaded.outcome {
            LoadOutcome::Recovered { backup } => {
                assert!(backup.exists());
                assert!(backup
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .contains("config.json.corrupt-"));
                assert_eq!(fs::read(&backup).unwrap(), b"{ this is not json");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert!(!paths.config_file().exists());
        assert_eq!(loaded.config.theme, ThemeId::SUNRISE);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sanitize_drops_unknown_and_clamps_values() {
        let json = r#"{
            "version": 1,
            "theme": "greenfield",
            "themes": {
                "sunrise": { "seed": 5000000, "params": { "sigma": 9999, "unknown": 1 } },
                "greenfield": { "seed": 123456, "params": { "cover": -2, "flow": 99, "bogus": 7 } },
                "ghost": { "seed": 1, "params": {} }
            },
            "language": "fr-FR",
            "autostart": true,
            "icon_source": "grid",
            "icon_grid": { "cell_w": 1, "cell_h": 1000, "margin_x": -5, "margin_y": 6, "rect_w": 999, "rect_h": 8 },
            "window": { "settings_w": 100, "settings_h": 99999 }
        }"#;
        let mut config: Config = serde_json::from_str(json).unwrap();
        config.sanitize(&metas());
        assert_eq!(config.version, CONFIG_VERSION);
        assert_eq!(config.language, "auto");
        assert_eq!(config.icon_source, IconSourceMode::Grid);
        assert!(!config.themes.contains_key("ghost"));
        let sunrise = config.theme_state(ThemeId::SUNRISE).unwrap();
        assert_eq!(sunrise.seed, 5_000_000 % 1_000_000);
        assert_eq!(sunrise.params.get("sigma"), Some(&200.0));
        assert_eq!(sunrise.params.get("warp"), Some(&34.0));
        assert!(!sunrise.params.contains_key("unknown"));
        let greenfield = config.theme_state(ThemeId::GREENFIELD).unwrap();
        assert_eq!(greenfield.seed, 123456);
        assert_eq!(greenfield.params.get("cover"), Some(&0.0));
        assert_eq!(greenfield.params.get("flow"), Some(&3.0));
        assert_eq!(greenfield.params.get("adaptive"), Some(&1.0));
        assert!(!greenfield.params.contains_key("bogus"));
        let grid = config.icon_grid.unwrap();
        assert!(grid.cell_w >= 32.0);
        assert!(grid.cell_h <= 512.0);
        assert!(grid.margin_x >= 0.0);
        assert!(grid.rect_w <= grid.cell_w);
        assert!(grid.rect_h >= 16.0 && grid.rect_h <= grid.cell_h);
        assert_eq!(config.window.settings_w, 960);
        assert_eq!(config.window.settings_h, 10_000);
    }

    #[test]
    fn unsupported_version_is_treated_as_corrupt() {
        let root = temp_root();
        let paths = Paths::under_root(&root);
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(
            paths.config_file(),
            br#"{"version": 99, "theme": "sunrise"}"#,
        )
        .unwrap();
        let loaded = load_config(&paths, &metas());
        assert!(matches!(loaded.outcome, LoadOutcome::Recovered { .. }));
        assert_eq!(loaded.config.version, CONFIG_VERSION);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn language_normalization() {
        assert_eq!(normalize_language("auto"), "auto");
        assert_eq!(normalize_language("en"), "en");
        assert_eq!(normalize_language("ZH-cn "), "zh-CN");
        assert_eq!(normalize_language("fr"), "auto");
        assert_eq!(normalize_language(""), "auto");
    }

    #[test]
    fn theme_values_roundtrip_through_config() {
        let mut config = Config::default_for(&metas());
        let meta = &islet_theme_sunrise::META;
        let mut values = config.theme_values(meta);
        values.set("sigma", 144.0).unwrap();
        values.set("kayaks", 3.0).unwrap();
        config.set_theme_values(meta, &values);
        let again = config.theme_values(meta);
        assert_eq!(again.get("sigma"), Some(144.0));
        assert_eq!(again.get("kayaks"), Some(3.0));
        assert_eq!(again.get("warp"), Some(34.0));
    }
}

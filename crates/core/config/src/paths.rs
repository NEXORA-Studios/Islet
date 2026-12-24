//! Cross-platform config/log/cache/output paths for Islet.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Application directory name used for config, logs, cache and install locations.
pub const APP_DIR: &str = "Islet";

/// Resolved directories. Tests construct isolated trees with [`Paths::under_root`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub log_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub pictures_dir: PathBuf,
    pub themes_dir: PathBuf,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn join_if_absolute_or_home(
    var: Option<OsString>,
    suffix: &str,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(base) = var {
        if !base.is_empty() {
            return Some(PathBuf::from(base).join(suffix));
        }
    }
    home.map(|h| h.join(suffix))
}

impl Paths {
    /// Paths for the current OS, based on standard environment variables.
    pub fn current() -> Self {
        Self::for_platform(std::env::consts::OS, &|name| env_path(name))
    }

    /// Deterministic path resolution for a given OS name and environment getter (testable).
    pub fn for_platform(os: &str, env: &dyn Fn(&str) -> Option<PathBuf>) -> Self {
        let home = env("HOME").or_else(|| env("USERPROFILE"));
        let home_dir = home.unwrap_or_else(|| PathBuf::from("."));
        match os {
            "windows" => {
                let roaming =
                    env("APPDATA").unwrap_or_else(|| home_dir.join("AppData").join("Roaming"));
                let local =
                    env("LOCALAPPDATA").unwrap_or_else(|| home_dir.join("AppData").join("Local"));
                let pictures = env("USERPROFILE")
                    .map(|p| p.join("Pictures"))
                    .unwrap_or_else(|| home_dir.join("Pictures"));
                Self {
                    config_dir: roaming.join(APP_DIR),
                    log_dir: local.join(APP_DIR).join("logs"),
                    cache_dir: local.join(APP_DIR).join("cache"),
                    pictures_dir: pictures.join(APP_DIR),
                    themes_dir: local.join(APP_DIR).join("themes"),
                }
            }
            "macos" => Self {
                config_dir: home_dir
                    .join("Library")
                    .join("Application Support")
                    .join(APP_DIR),
                log_dir: home_dir.join("Library").join("Logs").join(APP_DIR),
                cache_dir: home_dir.join("Library").join("Caches").join(APP_DIR),
                pictures_dir: home_dir.join("Pictures").join(APP_DIR),
                themes_dir: home_dir
                    .join("Library")
                    .join("Application Support")
                    .join(APP_DIR)
                    .join("themes"),
            },
            _ => {
                let config = env_path_or("XDG_CONFIG_HOME", env, || home_dir.join(".config"));
                let state = env_path_or("XDG_STATE_HOME", env, || {
                    home_dir.join(".local").join("state")
                });
                let cache = env_path_or("XDG_CACHE_HOME", env, || home_dir.join(".cache"));
                let data = env_path_or("XDG_DATA_HOME", env, || {
                    home_dir.join(".local").join("share")
                });
                let pictures = env_path_or("XDG_PICTURES_DIR", env, || home_dir.join("Pictures"));
                // On Linux the app owns a subdirectory inside each XDG root except for
                // state/pictures where we keep everything under the app name.
                Self {
                    config_dir: config.join(APP_DIR.to_lowercase()),
                    log_dir: state.join(APP_DIR.to_lowercase()).join("logs"),
                    cache_dir: cache.join(APP_DIR.to_lowercase()),
                    pictures_dir: pictures.join(APP_DIR),
                    themes_dir: data.join(APP_DIR.to_lowercase()).join("themes"),
                }
            }
        }
    }

    /// Isolated directory tree under `root` (used by tests and portable mode).
    pub fn under_root(root: &Path) -> Self {
        Self {
            config_dir: root.join("config"),
            log_dir: root.join("logs"),
            cache_dir: root.join("cache"),
            pictures_dir: root.join("pictures"),
            themes_dir: root.join("themes"),
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }
}

fn env_path_or(
    var: &str,
    env: &dyn Fn(&str) -> Option<PathBuf>,
    fallback: impl FnOnce() -> PathBuf,
) -> PathBuf {
    env(var).unwrap_or_else(fallback)
}

// Keep the helper referenced on non-Linux targets too (avoids dead_code warnings).
#[allow(dead_code)]
fn _unused(var: Option<OsString>, suffix: &str, home: Option<&Path>) -> Option<PathBuf> {
    join_if_absolute_or_home(var, suffix, home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_paths_follow_spec() {
        fn env_for(os: &'static str) -> impl Fn(&str) -> Option<PathBuf> {
            move |key: &str| -> Option<PathBuf> {
                let home = if os == "windows" {
                    "C:\\Users\\avi"
                } else {
                    "/home/avi"
                };
                match key {
                    "HOME" => Some(PathBuf::from(home)),
                    "USERPROFILE" => Some(PathBuf::from(home)),
                    "APPDATA" => Some(PathBuf::from("C:\\Users\\avi\\AppData\\Roaming")),
                    "LOCALAPPDATA" => Some(PathBuf::from("C:\\Users\\avi\\AppData\\Local")),
                    _ => None,
                }
            }
        }
        let win = Paths::for_platform("windows", &env_for("windows"));
        assert!(win.config_dir.ends_with("Islet"));
        assert_eq!(
            win.config_dir,
            PathBuf::from("C:\\Users\\avi\\AppData\\Roaming").join("Islet")
        );
        assert_eq!(
            win.log_dir,
            PathBuf::from("C:\\Users\\avi\\AppData\\Local")
                .join("Islet")
                .join("logs")
        );
        assert_eq!(
            win.pictures_dir,
            PathBuf::from("C:\\Users\\avi")
                .join("Pictures")
                .join("Islet")
        );

        let mac = Paths::for_platform("macos", &env_for("macos"));
        assert_eq!(
            mac.config_dir,
            PathBuf::from("/home/avi/Library/Application Support/Islet")
        );
        assert_eq!(mac.log_dir, PathBuf::from("/home/avi/Library/Logs/Islet"));
        assert_eq!(
            mac.cache_dir,
            PathBuf::from("/home/avi/Library/Caches/Islet")
        );
        assert_eq!(mac.pictures_dir, PathBuf::from("/home/avi/Pictures/Islet"));

        let lin = Paths::for_platform("linux", &env_for("linux"));
        assert_eq!(lin.config_dir, PathBuf::from("/home/avi/.config/islet"));
        assert_eq!(
            lin.log_dir,
            PathBuf::from("/home/avi/.local/state/islet/logs")
        );
        assert_eq!(lin.cache_dir, PathBuf::from("/home/avi/.cache/islet"));
        assert_eq!(lin.pictures_dir, PathBuf::from("/home/avi/Pictures/Islet"));
    }

    #[test]
    fn xdg_env_overrides_are_used() {
        let env = |key: &str| -> Option<PathBuf> {
            match key {
                "HOME" => Some(PathBuf::from("/home/avi")),
                "XDG_CONFIG_HOME" => Some(PathBuf::from("/tmp/cfg")),
                "XDG_STATE_HOME" => Some(PathBuf::from("/tmp/state")),
                "XDG_CACHE_HOME" => Some(PathBuf::from("/tmp/cache")),
                "XDG_DATA_HOME" => Some(PathBuf::from("/tmp/data")),
                "XDG_PICTURES_DIR" => Some(PathBuf::from("/tmp/pics")),
                _ => None,
            }
        };
        let paths = Paths::for_platform("linux", &env);
        assert_eq!(paths.config_dir, PathBuf::from("/tmp/cfg/islet"));
        assert_eq!(paths.log_dir, PathBuf::from("/tmp/state/islet/logs"));
        assert_eq!(paths.cache_dir, PathBuf::from("/tmp/cache/islet"));
        assert_eq!(paths.pictures_dir, PathBuf::from("/tmp/pics/Islet"));
        assert_eq!(paths.themes_dir, PathBuf::from("/tmp/data/islet/themes"));
    }

    #[test]
    fn under_root_layout() {
        let p = Paths::under_root(Path::new("/tmp/x"));
        assert_eq!(p.config_file(), PathBuf::from("/tmp/x/config/config.json"));
        assert_eq!(p.log_dir, PathBuf::from("/tmp/x/logs"));
    }
}

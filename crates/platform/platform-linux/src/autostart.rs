//! XDG autostart integration (`~/.config/autostart/islet.desktop`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use islet_platform_api::{AutostartService, BlockedInfo, PlatformError};

use crate::xdg_autostart_entry;

/// XDG autostart service rooted at a config home (`$XDG_CONFIG_HOME` or `~/.config`).
#[derive(Clone, Debug)]
pub struct XdgAutostart {
    config_home: PathBuf,
    exec_path: String,
}

impl XdgAutostart {
    /// Create for the current user's environment.
    pub fn current(exec_path: impl Into<String>) -> Self {
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from(".config"));
        Self {
            config_home,
            exec_path: exec_path.into(),
        }
    }

    /// Explicit root path (used by tests and portable installs).
    pub fn with_config_home(config_home: PathBuf, exec_path: impl Into<String>) -> Self {
        Self {
            config_home,
            exec_path: exec_path.into(),
        }
    }

    pub fn desktop_file_path(&self) -> PathBuf {
        self.config_home
            .join("autostart")
            .join(crate::XDG_AUTOSTART_FILE)
    }

    fn desktop_file_content(&self) -> String {
        xdg_autostart_entry(&self.exec_path)
    }

    /// True when the entry exists, is not hidden and has not been disabled.
    pub fn entry_enabled_at(path: &Path) -> io::Result<bool> {
        let Ok(content) = fs::read_to_string(path) else {
            return Ok(false);
        };
        if content.lines().any(|line| {
            let line = line.trim();
            line == "Hidden=true" || line == "X-GNOME-Autostart-enabled=false"
        }) {
            return Ok(false);
        }
        Ok(content
            .lines()
            .any(|line| line.trim_start().starts_with("Exec=")))
    }

    /// Write or remove the desktop entry.
    pub fn set_at(&self, path: &Path, enabled: bool) -> io::Result<()> {
        if enabled {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, self.desktop_file_content())
        } else {
            match fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(err),
            }
        }
    }
}

impl AutostartService for XdgAutostart {
    fn is_enabled(&self) -> Result<bool, PlatformError> {
        Self::entry_enabled_at(&self.desktop_file_path())
            .map_err(|e| PlatformError::Other(e.to_string()))
    }

    fn set(&self, enabled: bool) -> Result<(), PlatformError> {
        self.set_at(&self.desktop_file_path(), enabled)
            .map_err(|e| PlatformError::Other(e.to_string()))
    }

    fn blocked_info(&self) -> Option<BlockedInfo> {
        let path = self.desktop_file_path();
        let content = fs::read_to_string(path).ok()?;
        if content.lines().any(|line| {
            let line = line.trim();
            line == "Hidden=true" || line == "X-GNOME-Autostart-enabled=false"
        }) {
            Some(BlockedInfo { software: None })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_dir() -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "islet-autostart-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn enable_disable_roundtrip() {
        let root = temp_dir();
        let svc = XdgAutostart::with_config_home(root.clone(), "/usr/bin/islet");
        assert!(!svc.is_enabled().unwrap());
        svc.set(true).unwrap();
        let path = svc.desktop_file_path();
        assert!(path.exists());
        assert!(svc.is_enabled().unwrap());
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("Exec=\"/usr/bin/islet\" --autostart"));
        assert!(content.contains("X-GNOME-Autostart-enabled=true"));
        assert!(svc.blocked_info().is_none());
        svc.set(false).unwrap();
        assert!(!path.exists());
        assert!(!svc.is_enabled().unwrap());
        // Disabling twice is idempotent.
        svc.set(false).unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn disabled_entry_is_reported_as_blocked() {
        let root = temp_dir();
        let svc = XdgAutostart::with_config_home(root.clone(), "/usr/bin/islet");
        svc.set(true).unwrap();
        let path = svc.desktop_file_path();
        let content = fs::read_to_string(&path)
            .unwrap()
            .replace("X-GNOME-Autostart-enabled=true", "Hidden=true");
        fs::write(&path, content).unwrap();
        assert!(!svc.is_enabled().unwrap());
        assert!(svc.blocked_info().is_some());
        let _ = fs::remove_dir_all(&root);
    }
}

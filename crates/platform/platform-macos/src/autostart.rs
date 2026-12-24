//! macOS LaunchAgent autostart integration.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use islet_platform_api::{AutostartService, BlockedInfo, PlatformError};

/// LaunchAgent plist management under `~/Library/LaunchAgents`.
#[derive(Clone, Debug)]
pub struct LaunchAgent {
    dir: PathBuf,
    label: String,
    exec_path: String,
}

impl LaunchAgent {
    pub const DEFAULT_LABEL: &'static str = "org.islet.app";

    /// Create for the current user's `~/Library/LaunchAgents`.
    pub fn current(exec_path: impl Into<String>) -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self::with_dir(
            home.join("Library").join("LaunchAgents"),
            Self::DEFAULT_LABEL,
            exec_path,
        )
    }

    pub fn with_dir(dir: PathBuf, label: impl Into<String>, exec_path: impl Into<String>) -> Self {
        Self {
            dir,
            label: label.into(),
            exec_path: exec_path.into(),
        }
    }

    pub fn plist_path(&self) -> PathBuf {
        self.dir.join(format!("{}.plist", self.label))
    }

    pub fn plist_content(&self) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{label}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exec}</string>
        <string>--autostart</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#,
            label = xml_escape(&self.label),
            exec = xml_escape(&self.exec_path),
        )
    }

    pub fn set_at(&self, path: &Path, enabled: bool) -> io::Result<()> {
        if enabled {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, self.plist_content())
        } else {
            match fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(err),
            }
        }
    }
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

impl AutostartService for LaunchAgent {
    fn is_enabled(&self) -> Result<bool, PlatformError> {
        Ok(self.plist_path().is_file())
    }

    fn set(&self, enabled: bool) -> Result<(), PlatformError> {
        self.set_at(&self.plist_path(), enabled)
            .map_err(|e| PlatformError::Other(e.to_string()))
    }

    fn blocked_info(&self) -> Option<BlockedInfo> {
        // A present plist is assumed enabled; macOS may still disable it in Login Items,
        // which we cannot reliably detect without the SMAppService API.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_dir() -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "islet-launchagent-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn plist_created_and_removed() {
        let dir = temp_dir();
        let agent = LaunchAgent::with_dir(
            dir.clone(),
            "org.islet.test",
            "/Applications/Islet.app/Contents/MacOS/islet",
        );
        assert!(!agent.is_enabled().unwrap());
        agent.set(true).unwrap();
        let path = agent.plist_path();
        assert!(path.is_file());
        assert!(agent.is_enabled().unwrap());
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("<string>org.islet.test</string>"));
        assert!(content.contains("<string>/Applications/Islet.app/Contents/MacOS/islet</string>"));
        assert!(content.contains("<string>--autostart</string>"));
        assert!(content.contains("<key>RunAtLoad</key>"));
        agent.set(false).unwrap();
        assert!(!path.exists());
        assert!(!agent.is_enabled().unwrap());
        agent.set(false).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn xml_special_characters_are_escaped() {
        let dir = temp_dir();
        let agent =
            LaunchAgent::with_dir(dir.clone(), "org.islet.test", "/Users/a&b/Islet \"Test\"");
        agent.set(true).unwrap();
        let content = fs::read_to_string(agent.plist_path()).unwrap();
        assert!(content.contains("/Users/a&amp;b/Islet &quot;Test&quot;"));
        let _ = fs::remove_dir_all(&dir);
    }
}

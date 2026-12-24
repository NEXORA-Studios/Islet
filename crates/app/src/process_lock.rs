//! Advisory single-instance locks for wallpaper/host processes.

use std::fs;
use std::path::{Path, PathBuf};

/// Runtime directory for locks and frame files.
pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("islet")
}

fn process_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        // Without a portable signal-0 equivalent we conservatively treat an existing
        // lock as stale when the PID is not our own.
        pid != 0 && pid != std::process::id()
    }
}

/// File-based lock holding the owner PID. Removed on drop.
pub struct InstanceLock {
    path: PathBuf,
}

impl InstanceLock {
    pub fn acquire(name: &str) -> Result<Self, String> {
        let dir = runtime_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("create runtime dir: {e}"))?;
        let path = dir.join(format!("{name}.lock"));
        if let Ok(existing) = fs::read_to_string(&path) {
            if let Ok(pid) = existing.trim().parse::<u32>() {
                if process_alive(pid) {
                    return Err(format!(
                        "another Islet process ({name}) is already running (pid {pid})"
                    ));
                }
            }
        }
        fs::write(&path, std::process::id().to_string())
            .map_err(|e| format!("write {name} lock: {e}"))?;
        Ok(Self { path })
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

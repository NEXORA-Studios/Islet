//! Windows `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` autostart integration.

use islet_platform_api::{AutostartService, BlockedInfo, PlatformError};

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const VALUE_NAME: &str = "Islet";

/// Format the command line written to the Run key.
pub fn run_command(exec_path: &str) -> String {
    format!("\"{exec_path}\" --autostart")
}

#[derive(Clone, Debug)]
pub struct RunKeyAutostart {
    value_name: String,
    exec_path: String,
}

impl RunKeyAutostart {
    pub fn new(value_name: impl Into<String>, exec_path: impl Into<String>) -> Self {
        Self {
            value_name: value_name.into(),
            exec_path: exec_path.into(),
        }
    }

    pub fn current(exec_path: impl Into<String>) -> Self {
        Self::new(VALUE_NAME, exec_path)
    }

    pub fn command(&self) -> String {
        run_command(&self.exec_path)
    }

    pub fn value_name(&self) -> &str {
        &self.value_name
    }

    #[cfg(target_os = "windows")]
    fn is_enabled_windows(&self) -> Result<bool, PlatformError> {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        match hkcu.open_subkey(RUN_KEY) {
            Ok(key) => match key.get_value::<String, _>(&self.value_name) {
                Ok(value) => Ok(value == self.command()),
                Err(_) => Ok(false),
            },
            Err(_) => Ok(false),
        }
    }

    #[cfg(target_os = "windows")]
    fn set_windows(&self, enabled: bool) -> Result<(), PlatformError> {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if enabled {
            let (key, _) = hkcu
                .create_subkey(RUN_KEY)
                .map_err(|e| PlatformError::Other(e.to_string()))?;
            key.set_value(&self.value_name, &self.command())
                .map_err(|e| PlatformError::Other(e.to_string()))?;
        } else if let Ok(key) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
            match key.delete_value(&self.value_name) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(PlatformError::Other(err.to_string())),
            }
        }
        Ok(())
    }
}

impl AutostartService for RunKeyAutostart {
    fn is_enabled(&self) -> Result<bool, PlatformError> {
        #[cfg(target_os = "windows")]
        {
            self.is_enabled_windows()
        }
        #[cfg(not(target_os = "windows"))]
        {
            Ok(false)
        }
    }

    fn set(&self, enabled: bool) -> Result<(), PlatformError> {
        #[cfg(target_os = "windows")]
        {
            self.set_windows(enabled)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = enabled;
            Err(PlatformError::Unavailable(
                "Windows registry autostart is only available on Windows",
            ))
        }
    }

    fn blocked_info(&self) -> Option<BlockedInfo> {
        // StartupApproved checks are delegated to the host; the plain Run key value is
        // present or absent.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_command_quotes_executable() {
        assert_eq!(
            run_command(r"C:\Program Files\Islet\islet.exe"),
            r#""C:\Program Files\Islet\islet.exe" --autostart"#
        );
        let svc = RunKeyAutostart::new("Islet", r"C:\Islet\islet.exe");
        assert_eq!(svc.command(), r#""C:\Islet\islet.exe" --autostart"#);
        assert_eq!(VALUE_NAME, "Islet");
        assert!(RUN_KEY.contains("CurrentVersion\\Run"));
    }
}

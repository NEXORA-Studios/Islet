//! Platform autostart service selection.

use islet_platform_api::{AutostartService, PlatformKind};

pub fn current_service() -> Option<Box<dyn AutostartService>> {
    let exec = std::env::current_exe().ok()?.to_string_lossy().to_string();
    match PlatformKind::current() {
        PlatformKind::Windows => Some(Box::new(
            islet_platform_win::autostart::RunKeyAutostart::current(exec),
        )),
        PlatformKind::MacOS => Some(Box::new(
            islet_platform_macos::autostart::LaunchAgent::current(exec),
        )),
        PlatformKind::Linux => Some(Box::new(islet_platform_linux::XdgAutostart::current(exec))),
        PlatformKind::Other => None,
    }
}

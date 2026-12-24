//! Host supervisor (`islet --host`).
//!
//! The host is the single long-lived owner of the user session:
//! - acquires a host-wide single-instance lock;
//! - launches and watches the wallpaper renderer child (`islet --wallpaper`), restarting
//!   it on unexpected exits with a bounded retry budget;
//! - optionally opens the settings window (`islet --settings`) as a managed child;
//! - restores everything cleanly on Ctrl+C / termination.
//!
//! Settings and wallpaper stay loosely coupled through `config.json`: the settings UI
//! persists changes and the wallpaper host polls/apply them live.

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use islet_config::{load_config, Paths};
use islet_i18n::{system_languages, Translator};

use crate::arg_value;
use crate::process_lock::InstanceLock;

pub fn run(args: &[String]) -> Result<(), String> {
    let _lock = InstanceLock::acquire("host")?;
    let exe = std::env::current_exe().map_err(|e| format!("current executable: {e}"))?;

    // Build the argument list forwarded to the wallpaper renderer.
    let mut wallpaper_args: Vec<String> = vec!["--wallpaper".to_string()];
    for flag in ["--theme", "--width", "--height"] {
        if let Some(value) = arg_value(args, flag) {
            wallpaper_args.push(flag.to_string());
            wallpaper_args.push(value);
        }
    }
    if args.iter().any(|a| a == "--grid") {
        wallpaper_args.push("--grid".to_string());
    }

    let stop = Arc::new(AtomicBool::new(false));
    let stop_handler = stop.clone();
    let _ = ctrlc::set_handler(move || {
        stop_handler.store(true, Ordering::SeqCst);
    });

    let spawn_wallpaper = || -> Result<Child, String> {
        Command::new(&exe)
            .args(&wallpaper_args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("spawn wallpaper process: {e}"))
    };

    let mut wallpaper = spawn_wallpaper()?;
    let mut wallpaper_started = Instant::now();
    eprintln!(
        "Islet host: wallpaper process started (pid {})",
        wallpaper.id()
    );

    let mut settings: Option<Child> = None;
    if !args.iter().any(|a| a == "--no-settings") {
        match spawn_settings(&exe) {
            Ok(child) => {
                eprintln!("Islet host: settings window started (pid {})", child.id());
                settings = Some(child);
            }
            Err(err) => eprintln!("Islet host: failed to open settings window: {err}"),
        }
    }

    // Native tray icon. The Linux implementation uses StatusNotifierItem; the
    // logo SVG is rasterized in `crate::tray`.
    #[cfg(target_os = "linux")]
    let tray = {
        let paths = Paths::current();
        let metas = [&islet_theme_sunrise::META, &islet_theme_greenfield::META];
        let config = load_config(&paths, &metas).config;
        let tr = Translator::for_setting(&config.language, &system_languages());
        match crate::tray::start(
            &tr.product_name(),
            &tr.t("host.tray.settings", &[]),
            &tr.t("host.tray.quit", &[]),
        ) {
            Ok(handle) => {
                eprintln!("Islet host: tray icon ready");
                Some(handle)
            }
            Err(err) => {
                eprintln!("Islet host: tray icon unavailable: {err}");
                None
            }
        }
    };

    let mut failures = 0u32;
    let mut result = Ok(());
    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        #[cfg(target_os = "linux")]
        if let Some(tray) = tray.as_ref() {
            while let Ok(action) = tray.events.try_recv() {
                match action {
                    crate::tray::TrayAction::OpenSettings => {
                        if settings.is_none() {
                            match spawn_settings(&exe) {
                                Ok(child) => {
                                    eprintln!(
                                        "Islet host: settings window started from tray (pid {})",
                                        child.id()
                                    );
                                    settings = Some(child);
                                }
                                Err(err) => {
                                    eprintln!(
                                        "Islet host: failed to open settings from tray: {err}"
                                    )
                                }
                            }
                        }
                    }
                    crate::tray::TrayAction::Quit => {
                        stop.store(true, Ordering::SeqCst);
                    }
                }
            }
        }
        // Reap the settings child (closing the settings window does not stop the host).
        if let Some(child) = settings.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                eprintln!("Islet host: settings window closed ({status})");
                settings = None;
            }
        }
        // Watch the wallpaper renderer.
        match wallpaper.try_wait() {
            Ok(Some(status)) => {
                let uptime = wallpaper_started.elapsed();
                failures = if uptime < Duration::from_secs(5) {
                    failures + 1
                } else {
                    0
                };
                eprintln!(
                    "Islet host: wallpaper process exited ({status}) after {:.1?}",
                    uptime
                );
                if failures >= 3 {
                    result = Err(format!(
                        "wallpaper process failed repeatedly (last status: {status})"
                    ));
                    break;
                }
                std::thread::sleep(Duration::from_millis(800));
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                wallpaper = spawn_wallpaper()?;
                wallpaper_started = Instant::now();
                eprintln!(
                    "Islet host: restarted wallpaper process (pid {})",
                    wallpaper.id()
                );
            }
            Ok(None) => {}
            Err(err) => {
                result = Err(format!("watch wallpaper process: {err}"));
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    // Clean shutdown: stop managed children.
    if let Ok(None) = wallpaper.try_wait() {
        let _ = wallpaper.kill();
    }
    let _ = wallpaper.wait();
    // The killed child cannot run its Drop; remove its stale lock file.
    let _ = std::fs::remove_file(crate::process_lock::runtime_dir().join("wallpaper.lock"));
    if let Some(mut child) = settings {
        let _ = child.kill();
        let _ = child.wait();
    }
    eprintln!("Islet host: stopped");
    result
}

fn spawn_settings(exe: &std::path::Path) -> Result<Child, String> {
    Command::new(exe)
        .arg("--settings")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("spawn settings window: {e}"))
}

//! Islet (栖屿) executable entry point.
//!
//! M1 status: the workspace core (protocol, config, i18n, scene field, theme runtimes,
//! platform abstraction, view-model, share model, asset verification) is wired here for
//! diagnostics and self-checks. The native wallpaper host, wgpu renderer and egui settings
//! window are the next milestone; `--demo` / `--settings` report that clearly for now.

use std::process::ExitCode;

use islet_config::{load_config, Config, LoadOutcome, Paths};
use islet_i18n::{resolve_language, system_languages, Translator};
use islet_platform_api::{Capabilities, IconSource, PlatformKind};
use islet_protocol::ThemeEvent;
use islet_scene_core::{make_noise_image, ThemeRuntime};

mod autostart;
mod demo;
mod host;
mod host_controller;
mod preview_worker;
mod process_lock;
mod runtime;
mod sample;
mod settings;
mod still;
mod theme_registry;
mod tray;
use islet_theme_greenfield::GreenfieldRuntime;
use islet_theme_sunrise::SunriseRuntime;

const USAGE: &str = "\
Islet (栖屿) — a small landscape for your desktop icons

USAGE:
    islet [OPTIONS]

OPTIONS:
    --version          Print version information
    --help, -h         Show this help
    --capabilities     Print platform capabilities, paths and effective language
    --self-check       Run deterministic core self-checks and print a summary
    --host             Start the Linux KDE Plasma session host (wallpaper + settings + tray)
    --no-settings      With --host: do not open the settings window automatically
    --wallpaper        Run the headless wallpaper frame publisher
    --demo [--theme T] Open the standalone demo window
    --settings         Open the settings window
    --print-icons      Print the detected desktop icon layout and default anchors
    --autostart        Start the session host without opening settings (login autostart)
";

fn version_line() -> String {
    format!("Islet {} (栖屿)", env!("CARGO_PKG_VERSION"))
}

fn active_platform() -> (PlatformKind, Capabilities, &'static str) {
    match PlatformKind::current() {
        PlatformKind::Windows => (
            PlatformKind::Windows,
            islet_platform_win::capabilities(),
            islet_platform_win::BACKEND,
        ),
        PlatformKind::MacOS => (
            PlatformKind::MacOS,
            islet_platform_macos::capabilities(),
            islet_platform_macos::BACKEND,
        ),
        PlatformKind::Linux => (
            PlatformKind::Linux,
            islet_platform_linux::capabilities(),
            islet_platform_linux::BACKEND_PLASMA,
        ),
        PlatformKind::Other => (
            PlatformKind::Other,
            Capabilities::none(),
            "unsupported-platform",
        ),
    }
}

fn print_capabilities() {
    let paths = Paths::current();
    let metas = crate::theme_registry::metas();
    let loaded = load_config(&paths, &metas);
    let sys = system_languages();
    let effective = resolve_language(&loaded.config.language, &sys);
    let tr = Translator::new(&effective);
    let (kind, caps, backend) = active_platform();
    println!("platform: {}", kind.as_str());
    println!("backend: {backend}");
    println!("wallpaper_layer: {}", caps.wallpaper_layer);
    println!("exact_icon_rects: {}", caps.exact_icon_rects);
    println!("icon_visibility: {}", caps.icon_visibility);
    println!("tray: {}", caps.tray);
    println!("global_hotkey: {}", caps.global_hotkey);
    println!("autostart: {}", caps.autostart);
    println!("fullscreen_pause: {}", caps.fullscreen_pause);
    println!("session_pause: {}", caps.session_pause);
    println!("clipboard: {}", caps.clipboard);
    println!("update: {}", caps.update);
    println!("language_setting: {}", loaded.config.language);
    println!("language_effective: {effective}");
    println!("product: {}", tr.product_name());
    println!("config_file: {}", paths.config_file().display());
    println!("log_dir: {}", paths.log_dir.display());
    println!(
        "config_state: {}",
        match loaded.outcome {
            LoadOutcome::Loaded => "loaded",
            LoadOutcome::NewDefault => "new-default",
            LoadOutcome::Recovered { .. } => "recovered",
        }
    );
}

fn self_check() -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    let metas = crate::theme_registry::metas();

    // 1. Config defaults and validation.
    let config = Config::default_for(&metas);
    if config.theme != islet_protocol::ThemeId::SUNRISE {
        return Err("default theme is not sunrise".into());
    }
    if config
        .seed_of(islet_protocol::ThemeId::GREENFIELD)
        .is_none()
    {
        return Err("greenfield theme state missing".into());
    }
    lines.push("config: defaults ok".into());

    // 2. Bilingual copy and metadata keys.
    let zh = Translator::new("zh-CN");
    let en = Translator::new("en");
    if zh.product_name() != "栖屿" || en.product_name() != "Islet" {
        return Err("product names mismatch".into());
    }
    let sunrise_meta = crate::theme_registry::meta(islet_protocol::ThemeId::SUNRISE)
        .ok_or("sunrise theme package missing")?;
    if zh.theme_name(sunrise_meta) != "晨湾" || en.theme_name(sunrise_meta) != "Sunrise" {
        return Err("theme names mismatch".into());
    }
    lines.push(format!(
        "i18n: zh={} en={}",
        zh.product_name(),
        en.product_name()
    ));

    // 3. Noise texture determinism.
    let noise = make_noise_image(42);
    if noise.data.len() != 256 * 256 * 4 || noise.data != make_noise_image(42).data {
        return Err("noise image invalid or not deterministic".into());
    }
    lines.push("noise: 256x256x4 deterministic".into());

    // 4. Icon source + sunrise runtime field/morph.
    let grid = islet_platform_api::GridIconSource::new(
        PlatformKind::Windows.preset_grid(),
        1280.0,
        720.0,
        true,
    );
    let icons = grid.snapshot().rects;
    if icons.is_empty() {
        return Err("grid source returned no icons".into());
    }
    let mut sunrise = SunriseRuntime::new(42);
    sunrise.apply(ThemeEvent::Resize {
        logical_w: 1280,
        logical_h: 720,
        scale: 1.0,
    });
    sunrise.apply(ThemeEvent::Icons {
        visible: true,
        rects: icons.clone(),
    });
    sunrise.step(0.016, 1.3);
    let mid_mix = sunrise.morph().mix();
    if (mid_mix - 0.5).abs() > 1e-6 {
        return Err(format!("sunrise opening morph midpoint was {mid_mix}"));
    }
    sunrise.step(0.016, 2.6);
    let (cx, cy) = icons[0].center();
    let inside = sunrise.sample_field(cx, cy);
    if inside >= 0.0 {
        return Err(format!("sunrise icon center should be land, got {inside}"));
    }
    lines.push(format!(
        "sunrise: {} icons, morph_mid={:.2}, center_s={:.1}",
        icons.len(),
        mid_mix,
        inside
    ));

    // 5. Greenfield runtime adaptive switch.
    let mut greenfield = GreenfieldRuntime::new(7);
    greenfield.apply(ThemeEvent::Resize {
        logical_w: 1280,
        logical_h: 720,
        scale: 1.0,
    });
    greenfield.apply(ThemeEvent::Icons {
        visible: true,
        rects: icons.clone(),
    });
    greenfield.step(0.016, 3.0);
    let adaptive_on = greenfield.sample_field(cx, cy);
    if adaptive_on >= 0.0 {
        return Err("greenfield icon cloud should contain icon center".into());
    }
    greenfield.apply(ThemeEvent::Params {
        changed: vec![("adaptive".into(), 0.0)],
    });
    let adaptive_off = greenfield.sample_field(cx, cy);
    if adaptive_off <= 0.0 {
        return Err("greenfield adaptive off should clear the cloud field".into());
    }
    lines.push(format!(
        "greenfield: adaptive_on_s={adaptive_on:.1}, adaptive_off_s={adaptive_off:.1}"
    ));

    // 6. Share privacy model.
    let overlay_a = islet_share::sample_overlay(42.0, 52.0);
    let overlay_b = islet_share::sample_overlay(42.0, 52.0);
    if overlay_a != overlay_b {
        return Err("sample overlay is not deterministic".into());
    }
    let (vw, vh) = islet_share::video_dimensions(1920, 1080, 1.0, islet_share::VIDEO_TARGET_PIXELS);
    if vw % 2 != 0 || vh % 2 != 0 {
        return Err("video dimensions are not even".into());
    }
    lines.push(format!(
        "share: sample glyph {}, clip {}x{}",
        overlay_a.kind.as_str(),
        vw,
        vh
    ));

    // 7. Settings view-model.
    let cards = islet_settings_ui::theme_cards(&metas, config.theme, &zh);
    if cards.len() < 2 {
        return Err("expected the two built-in theme cards".into());
    }
    let groups =
        islet_settings_ui::param_groups(sunrise_meta, &config.theme_values(sunrise_meta), &zh);
    if groups.len() != 3 {
        return Err("expected three sunrise parameter groups".into());
    }
    lines.push(format!(
        "settings: {} cards, {} sunrise groups",
        cards.len(),
        groups.len()
    ));

    // 8. Render resolution rules.
    let (rw, rh) = islet_render::target_size(1920, 1080, islet_render::wallpaper_render_scale(1.5));
    if (rw, rh) != (2880, 1620) {
        return Err(format!("unexpected render target {rw}x{rh}"));
    }
    lines.push(format!("render: target {rw}x{rh} at scale 1.5"));

    // 9. Assets manifest presence (artwork is not committed yet; report only).
    match islet_assets::verify_bundled_assets() {
        Ok(report) if report.is_ok() => lines.push("assets: all required assets verified".into()),
        Ok(report) => lines.push(format!(
            "assets: pending ({} required missing, {} unrecorded)",
            report.missing_required.len(),
            report.unrecorded_files.len()
        )),
        Err(err) => lines.push(format!("assets: not verified ({err})")),
    }

    Ok(lines)
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{}", version_line());
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--capabilities") {
        print_capabilities();
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--self-check") {
        match self_check() {
            Ok(lines) => {
                println!("Islet self-check: OK");
                for line in lines {
                    println!("  {line}");
                }
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("Islet self-check: FAILED: {err}");
                return ExitCode::from(1);
            }
        }
    }
    if args.iter().any(|a| a == "--print-icons") {
        return match host::print_icons() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("print-icons failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if args.iter().any(|a| a == "--host") {
        return match host_controller::run(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Host failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if args.iter().any(|a| a == "--wallpaper") {
        return match host::run(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Wallpaper mode failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if args.iter().any(|a| a == "--render-still") {
        return still::run(&args);
    }
    if args.iter().any(|a| a == "--demo") {
        let theme = arg_value(&args, "--theme").unwrap_or_else(|| "sunrise".to_string());
        return match demo::run(&theme) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Demo window failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if args.iter().any(|a| a == "--settings") {
        return match settings::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Settings window failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if args.iter().any(|a| a == "--autostart") {
        // Login autostart: start the host (wallpaper + tray) without popping the settings window.
        let host_args = vec!["--host".to_string(), "--no-settings".to_string()];
        return match host_controller::run(&host_args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Autostart host failed: {err}");
                ExitCode::from(1)
            }
        };
    }
    if !args.is_empty() {
        eprintln!("Unknown arguments: {}\n\n{USAGE}", args.join(" "));
        return ExitCode::from(2);
    }
    println!("{}", version_line());
    println!("Run `islet --host` to start the wallpaper + settings session.");
    println!("Try `islet --help`, `islet --self-check`, or `islet --capabilities`.");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_contains_name_and_version() {
        let line = version_line();
        assert!(line.contains("Islet"));
        assert!(line.contains(env!("CARGO_PKG_VERSION")));
        assert!(line.contains("栖屿"));
    }

    #[test]
    fn self_check_passes() {
        let lines = self_check().expect("self-check should pass");
        assert!(lines.iter().any(|l| l.starts_with("sunrise:")));
        assert!(lines.iter().any(|l| l.starts_with("greenfield:")));
        assert!(lines.iter().any(|l| l.starts_with("i18n:")));
        assert!(lines.iter().any(|l| l.starts_with("share:")));
    }

    #[test]
    fn active_platform_matches_target() {
        let (kind, caps, backend) = active_platform();
        assert_eq!(kind, PlatformKind::current());
        assert_eq!(caps, Capabilities::for_platform(kind));
        assert!(!backend.is_empty());
    }
}

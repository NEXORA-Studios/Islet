//! `islet --render-still <theme-id> <out.png>`: headless render of one theme to a PNG file.

use std::path::PathBuf;
use std::process::ExitCode;

use islet_config::{Config, CONFIG_VERSION};
use islet_protocol::{IconSourceMode, ThemeEvent, ThemeId};
use islet_render::{Gpu, OffscreenTarget, SceneRenderer};

use crate::arg_value;
use crate::runtime::SceneRuntime;
use crate::sample::default_anchor_icons;

fn usage() -> ExitCode {
    eprintln!(
        "Usage: islet --render-still <theme-id> <out.png> [--width N] [--height N] [--seed N]"
    );
    ExitCode::from(2)
}

pub fn run(args: &[String]) -> ExitCode {
    let Some(pos) = args.iter().position(|a| a == "--render-still") else {
        return usage();
    };
    let Some(theme) = args.get(pos + 1).cloned() else {
        return usage();
    };
    let Some(out) = args.get(pos + 2).map(PathBuf::from) else {
        return usage();
    };
    let width: u32 = arg_value(args, "--width")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1280);
    let height: u32 = arg_value(args, "--height")
        .and_then(|v| v.parse().ok())
        .unwrap_or(720);
    let seed: u32 = arg_value(args, "--seed")
        .and_then(|v| v.parse().ok())
        .unwrap_or(42);

    if let Err(err) = render_still(&theme, &out, width, height, seed) {
        eprintln!("render-still failed: {err}");
        return ExitCode::from(1);
    }
    println!("saved {}", out.display());
    ExitCode::SUCCESS
}

fn render_still(
    theme: &str,
    out: &std::path::Path,
    width: u32,
    height: u32,
    seed: u32,
) -> Result<(), String> {
    let id = ThemeId::parse(theme).ok_or_else(|| format!("invalid theme id: {theme}"))?;
    let package = crate::theme_registry::package(id)
        .ok_or_else(|| format!("theme package '{theme}' is not installed"))?;
    let metas = crate::theme_registry::metas();
    let mut config = Config::default_for(&metas);
    config.version = CONFIG_VERSION;
    config.icon_source = IconSourceMode::Grid;
    let gpu = Gpu::headless().map_err(|e| e.to_string())?;
    let mut renderer = SceneRenderer::new(&gpu).map_err(|e| e.to_string())?;
    let target = OffscreenTarget::new(&gpu, width, height, wgpu::TextureFormat::Rgba8Unorm);
    let logical_w = width as f32;
    let logical_h = height as f32;
    let icons = default_anchor_icons(logical_w, logical_h);
    let time_secs = 2.0f64;
    let values = config.theme_values(package.meta);
    let mut runtime = SceneRuntime::new(
        package.as_ref(),
        &values,
        seed,
        logical_w,
        logical_h,
        1.0,
        3.0,
    );
    runtime.apply(ThemeEvent::Icons {
        visible: true,
        rects: icons,
    });
    for i in 0..((time_secs * 30.0) as usize) {
        runtime.step(1.0 / 30.0, i as f64 / 30.0);
    }
    runtime
        .render(&mut renderer, &gpu, &target, package.as_ref(), time_secs)
        .map_err(|e| e.to_string())?;
    let pixels = target.read_rgba(&gpu).map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    image::save_buffer(out, &pixels, width, height, image::ColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(())
}

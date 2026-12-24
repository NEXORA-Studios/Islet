//! `islet --render-still <theme> <out.png>`: headless render of one theme to a PNG file.

use std::path::PathBuf;
use std::process::ExitCode;

use islet_config::{Config, CONFIG_VERSION};
use islet_protocol::{IconSourceMode, ThemeEvent};
use islet_render::{Gpu, OffscreenTarget, SceneRenderer, SunriseSim};
use islet_scene_core::ThemeRuntime;
use islet_theme_greenfield::{GreenfieldRuntime, Viewport as GreenfieldViewport};
use islet_theme_sunrise::{SunriseRuntime, Viewport as SunriseViewport};

use crate::arg_value;
use crate::sample::default_anchor_icons;

fn usage() -> ExitCode {
    eprintln!(
        "Usage: islet --render-still <sunrise|greenfield> <out.png> [--width N] [--height N] [--seed N]"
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
    let metas = [&islet_theme_sunrise::META, &islet_theme_greenfield::META];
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
    match theme {
        "sunrise" => {
            let values = config.theme_values(&islet_theme_sunrise::META);
            let mut rt = SunriseRuntime::with_viewport(
                seed,
                SunriseViewport {
                    logical_w,
                    logical_h,
                    scale: 1.0,
                },
                &values,
                false,
            );
            rt.apply(ThemeEvent::Icons {
                visible: true,
                rects: icons,
            });
            rt.step(0.016, 3.0);
            let mut sim = SunriseSim::new(seed);
            let steps = (time_secs * 30.0) as usize;
            for i in 0..steps {
                sim.step(&rt, 1.0 / 30.0, i as f64 / 30.0);
            }
            let extras = sim.extras(time_secs);
            renderer
                .render_sunrise(
                    &gpu,
                    &target.view,
                    target.format,
                    target.width,
                    target.height,
                    &rt,
                    &extras,
                    time_secs as f32,
                )
                .map_err(|e| e.to_string())?;
        }
        "greenfield" => {
            let values = config.theme_values(&islet_theme_greenfield::META);
            let mut rt = GreenfieldRuntime::with_viewport(
                seed,
                GreenfieldViewport {
                    logical_w,
                    logical_h,
                    scale: 1.0,
                },
                &values,
                false,
            );
            rt.apply(ThemeEvent::Icons {
                visible: true,
                rects: icons,
            });
            rt.step(0.016, 3.0);
            rt.step(0.016, time_secs);
            renderer
                .render_greenfield(
                    &gpu,
                    &target.view,
                    target.format,
                    target.width,
                    target.height,
                    &rt,
                    time_secs as f32,
                )
                .map_err(|e| e.to_string())?;
        }
        other => return Err(format!("unknown theme: {other}")),
    }
    let pixels = target.read_rgba(&gpu).map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    image::save_buffer(out, &pixels, width, height, image::ColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    let _ = theme;
    Ok(())
}

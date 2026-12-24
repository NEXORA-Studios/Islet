//! Dedicated background thread for the settings live preview.
//!
//! Offscreen wgpu rendering and (blocking) RGBA readback run here so the GPUI UI thread
//! never waits on the GPU or on field recomputation. Parameter changes are coalesced once
//! per preview frame; frames are dropped when the UI is busy.

use std::collections::BTreeMap;
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::runtime::SceneRuntime;
use islet_protocol::{IconRect, ThemeEvent, ThemeId, ThemeValues};
use islet_render::{Gpu, OffscreenTarget, SceneRenderer, PREVIEW_RENDER_SCALE};
use islet_theme_pack::ThemePackage;

pub enum PreviewOutput {
    Frame {
        pixels: Vec<u8>,
        width: u32,
        height: u32,
    },
    Error(String),
}

pub enum PreviewCommand {
    Params(Vec<(String, f64)>),
    Seed(u32),
    Theme {
        theme: ThemeId,
        values: ThemeValues,
        seed: u32,
    },
    Icons(Vec<IconRect>),
}

pub struct PreviewWorker {
    cmd_tx: Sender<PreviewCommand>,
    out_rx: Receiver<PreviewOutput>,
}

impl PreviewWorker {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        theme: ThemeId,
        values: ThemeValues,
        seed: u32,
        icons: Vec<IconRect>,
        logical_w: f32,
        logical_h: f32,
        scale: f64,
    ) -> Self {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<PreviewCommand>();
        let (out_tx, out_rx) = sync_channel::<PreviewOutput>(1);
        let _ = thread::Builder::new()
            .name("islet-preview".into())
            .spawn(move || {
                worker_main(
                    cmd_rx, out_tx, theme, values, seed, icons, logical_w, logical_h, scale,
                );
            });
        Self { cmd_tx, out_rx }
    }

    pub fn send(&self, cmd: PreviewCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// Drain all completed outputs, returning the newest frame if any arrived.
    pub fn try_recv_latest(&self) -> Result<Option<PreviewOutput>, String> {
        let mut latest: Option<PreviewOutput> = None;
        loop {
            match self.out_rx.try_recv() {
                Ok(out) => match out {
                    PreviewOutput::Error(err) => return Err(err),
                    PreviewOutput::Frame { .. } => {
                        // Keep the newest frame and drop any older queued one.
                        latest = Some(out);
                    }
                },
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        Ok(latest)
    }
}

#[allow(clippy::too_many_arguments)]
fn build_preview_scene(
    package: &ThemePackage,
    values: &ThemeValues,
    seed: u32,
    logical_w: f32,
    logical_h: f32,
    scale: f64,
    active: f64,
    icons: &[IconRect],
) -> SceneRuntime {
    let mut scene = SceneRuntime::new(package, values, seed, logical_w, logical_h, scale, active);
    scene.apply(ThemeEvent::Icons {
        visible: true,
        rects: icons.to_vec(),
    });
    scene
}

#[allow(clippy::too_many_arguments)]
fn worker_main(
    cmd_rx: Receiver<PreviewCommand>,
    out_tx: SyncSender<PreviewOutput>,
    theme: ThemeId,
    mut values: ThemeValues,
    mut seed: u32,
    mut icons: Vec<IconRect>,
    logical_w: f32,
    logical_h: f32,
    scale: f64,
) {
    let gpu = match Gpu::headless() {
        Ok(g) => g,
        Err(err) => {
            let _ = out_tx.try_send(PreviewOutput::Error(err.to_string()));
            return;
        }
    };
    let mut renderer = match SceneRenderer::new(&gpu) {
        Ok(r) => r,
        Err(err) => {
            let _ = out_tx.try_send(PreviewOutput::Error(err.to_string()));
            return;
        }
    };
    let width = (logical_w as f64 * PREVIEW_RENDER_SCALE).round().max(1.0) as u32;
    let height = (logical_h as f64 * PREVIEW_RENDER_SCALE).round().max(1.0) as u32;
    let target = OffscreenTarget::new(&gpu, width, height, wgpu::TextureFormat::Rgba8Unorm);

    let mut active = 2.6f64;
    let mut package: Arc<ThemePackage> = match crate::theme_registry::package(theme) {
        Some(package) => package,
        None => {
            let _ = out_tx.try_send(PreviewOutput::Error(format!(
                "theme package '{}' is not installed",
                theme
            )));
            return;
        }
    };
    let mut scene = build_preview_scene(
        package.as_ref(),
        &values,
        seed,
        logical_w,
        logical_h,
        scale,
        active,
        &icons,
    );
    scene.step(0.016, active);
    let mut pending_params: BTreeMap<String, f64> = BTreeMap::new();
    let mut last_render = Instant::now() - Duration::from_millis(100);
    let interval = Duration::from_millis(50); // 20 fps preview; UI stays independent.

    loop {
        // Drain all pending commands without blocking.
        loop {
            match cmd_rx.try_recv() {
                Ok(PreviewCommand::Params(changed)) => {
                    for (k, v) in changed {
                        pending_params.insert(k, v);
                    }
                }
                Ok(PreviewCommand::Seed(new_seed)) => {
                    seed = new_seed;
                    scene.apply(ThemeEvent::Seed(seed));
                }
                Ok(PreviewCommand::Theme {
                    theme: new_theme,
                    values: new_values,
                    seed: new_seed,
                }) => {
                    let Some(new_package) = crate::theme_registry::package(new_theme) else {
                        let _ = out_tx.try_send(PreviewOutput::Error(format!(
                            "theme package '{}' is not installed",
                            new_theme
                        )));
                        return;
                    };
                    package = new_package;
                    values = new_values;
                    seed = new_seed;
                    pending_params.clear();
                    scene = build_preview_scene(
                        package.as_ref(),
                        &values,
                        seed,
                        logical_w,
                        logical_h,
                        scale,
                        active,
                        &icons,
                    );
                }
                Ok(PreviewCommand::Icons(new_icons)) => {
                    icons = new_icons;
                    scene.apply(ThemeEvent::Icons {
                        visible: true,
                        rects: icons.clone(),
                    });
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }

        let now = Instant::now();
        if now.duration_since(last_render) >= interval {
            let dt = now
                .duration_since(last_render)
                .as_secs_f64()
                .clamp(1.0 / 120.0, 0.1);
            last_render = now;
            if !pending_params.is_empty() {
                let changed: Vec<(String, f64)> =
                    std::mem::take(&mut pending_params).into_iter().collect();
                scene.apply(ThemeEvent::Params { changed });
            }
            active += dt;
            scene.step(dt, active);
            match scene.render(&mut renderer, &gpu, &target, package.as_ref(), active) {
                Ok(()) => match target.read_rgba(&gpu) {
                    Ok(pixels) => {
                        let _ = out_tx.try_send(PreviewOutput::Frame {
                            pixels,
                            width: target.width,
                            height: target.height,
                        });
                    }
                    Err(err) => {
                        let _ = out_tx.try_send(PreviewOutput::Error(err.to_string()));
                    }
                },
                Err(err) => {
                    let _ = out_tx.try_send(PreviewOutput::Error(err.to_string()));
                }
            }
        }

        let wait = interval
            .checked_sub(last_render.elapsed())
            .unwrap_or(Duration::from_millis(1));
        match cmd_rx.recv_timeout(wait.max(Duration::from_millis(1))) {
            Ok(cmd) => {
                // Put the command back by applying it directly in the next drain; to keep
                // this simple, re-queue via local handling.
                match cmd {
                    PreviewCommand::Params(changed) => {
                        for (k, v) in changed {
                            pending_params.insert(k, v);
                        }
                    }
                    PreviewCommand::Seed(new_seed) => {
                        seed = new_seed;
                        scene.apply(ThemeEvent::Seed(seed));
                    }
                    PreviewCommand::Theme {
                        theme: new_theme,
                        values: new_values,
                        seed: new_seed,
                    } => {
                        let Some(new_package) = crate::theme_registry::package(new_theme) else {
                            let _ = out_tx.try_send(PreviewOutput::Error(format!(
                                "theme package '{}' is not installed",
                                new_theme
                            )));
                            return;
                        };
                        package = new_package;
                        values = new_values;
                        seed = new_seed;
                        pending_params.clear();
                        scene = build_preview_scene(
                            package.as_ref(),
                            &values,
                            seed,
                            logical_w,
                            logical_h,
                            scale,
                            active,
                            &icons,
                        );
                    }
                    PreviewCommand::Icons(new_icons) => {
                        icons = new_icons;
                        scene.apply(ThemeEvent::Icons {
                            visible: true,
                            rects: icons.clone(),
                        });
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_protocol::ThemeId;

    #[test]
    fn preview_scene_keeps_icons_after_creation() {
        let package = crate::theme_registry::package(ThemeId::GREENFIELD).unwrap();
        let values = ThemeValues::new(package.meta);
        let icon = IconRect::new(300.0, 240.0, 84.0, 100.0);
        let mut scene = build_preview_scene(
            package.as_ref(),
            &values,
            7,
            1440.0,
            960.0,
            1.0,
            2.6,
            &[icon],
        );
        scene.step(0.5, 3.1);
        let with_icons = scene.sample_field(342.0, 290.0);
        let plain = SceneRuntime::new(package.as_ref(), &values, 7, 1440.0, 960.0, 1.0, 2.6);
        let without = plain.sample_field(342.0, 290.0);
        assert!(with_icons < without);
    }
}

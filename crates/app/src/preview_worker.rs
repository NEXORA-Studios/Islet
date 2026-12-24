//! Dedicated background thread for the settings live preview.
//!
//! Offscreen wgpu rendering and (blocking) RGBA readback run here so the GPUI UI thread
//! never waits on the GPU or on field recomputation. Parameter changes are coalesced once
//! per preview frame; frames are dropped when the UI is busy.

use std::collections::BTreeMap;
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use islet_protocol::{IconRect, ThemeEvent, ThemeId, ThemeValues};
use islet_render::{Gpu, OffscreenTarget, SceneRenderer, SunriseSim, PREVIEW_RENDER_SCALE};
use islet_scene_core::ThemeRuntime;
use islet_theme_greenfield::{GreenfieldRuntime, Viewport as GreenfieldViewport};
use islet_theme_sunrise::{SunriseRuntime, Viewport as SunriseViewport};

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

enum PreviewScene {
    Sunrise {
        runtime: SunriseRuntime,
        sim: SunriseSim,
    },
    Greenfield {
        runtime: GreenfieldRuntime,
    },
}

impl PreviewScene {
    #[allow(clippy::too_many_arguments)]
    fn build(
        theme: ThemeId,
        values: &ThemeValues,
        seed: u32,
        icons: Vec<IconRect>,
        logical_w: f32,
        logical_h: f32,
        scale: f64,
        active_secs: f64,
    ) -> Self {
        match theme {
            ThemeId::Sunrise => {
                let mut runtime = SunriseRuntime::with_viewport(
                    seed,
                    SunriseViewport {
                        logical_w,
                        logical_h,
                        scale,
                    },
                    values,
                    false,
                );
                runtime.apply(ThemeEvent::Icons {
                    visible: true,
                    rects: icons,
                });
                runtime.step(0.016, active_secs.max(2.6));
                let mut sim = SunriseSim::new(seed);
                sim.step(&runtime, 1.0 / 30.0, active_secs.max(2.6));
                PreviewScene::Sunrise { runtime, sim }
            }
            ThemeId::Greenfield => {
                let mut runtime = GreenfieldRuntime::with_viewport(
                    seed,
                    GreenfieldViewport {
                        logical_w,
                        logical_h,
                        scale,
                    },
                    values,
                    false,
                );
                runtime.apply(ThemeEvent::Icons {
                    visible: true,
                    rects: icons,
                });
                runtime.step(0.016, active_secs.max(2.6));
                PreviewScene::Greenfield { runtime }
            }
        }
    }

    fn apply_event(&mut self, event: ThemeEvent) {
        match self {
            PreviewScene::Sunrise { runtime, .. } => runtime.apply(event),
            PreviewScene::Greenfield { runtime } => runtime.apply(event),
        }
    }

    fn step(&mut self, dt: f64, active: f64) {
        match self {
            PreviewScene::Sunrise { runtime, sim } => {
                runtime.step(dt, active);
                sim.step(runtime, dt, active);
            }
            PreviewScene::Greenfield { runtime } => runtime.step(dt, active),
        }
    }

    fn render(
        &self,
        renderer: &mut SceneRenderer,
        gpu: &Gpu,
        target: &OffscreenTarget,
        active: f64,
    ) -> Result<(), String> {
        match self {
            PreviewScene::Sunrise { runtime, sim } => {
                let extras = sim.extras(active);
                renderer
                    .render_sunrise(
                        gpu,
                        &target.view,
                        target.format,
                        target.width,
                        target.height,
                        runtime,
                        &extras,
                        active as f32,
                    )
                    .map_err(|e| e.to_string())
            }
            PreviewScene::Greenfield { runtime } => renderer
                .render_greenfield(
                    gpu,
                    &target.view,
                    target.format,
                    target.width,
                    target.height,
                    runtime,
                    active as f32,
                )
                .map_err(|e| e.to_string()),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn worker_main(
    cmd_rx: Receiver<PreviewCommand>,
    out_tx: SyncSender<PreviewOutput>,
    mut theme: ThemeId,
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
    let mut scene = PreviewScene::build(
        theme,
        &values,
        seed,
        icons.clone(),
        logical_w,
        logical_h,
        scale,
        active,
    );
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
                    scene.apply_event(ThemeEvent::Seed(seed));
                }
                Ok(PreviewCommand::Theme {
                    theme: new_theme,
                    values: new_values,
                    seed: new_seed,
                }) => {
                    theme = new_theme;
                    values = new_values;
                    seed = new_seed;
                    pending_params.clear();
                    scene = PreviewScene::build(
                        theme,
                        &values,
                        seed,
                        icons.clone(),
                        logical_w,
                        logical_h,
                        scale,
                        active,
                    );
                }
                Ok(PreviewCommand::Icons(new_icons)) => {
                    icons = new_icons;
                    scene.apply_event(ThemeEvent::Icons {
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
                scene.apply_event(ThemeEvent::Params { changed });
            }
            active += dt;
            scene.step(dt, active);
            match scene.render(&mut renderer, &gpu, &target, active) {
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
                    let _ = out_tx.try_send(PreviewOutput::Error(err));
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
                        scene.apply_event(ThemeEvent::Seed(seed));
                    }
                    PreviewCommand::Theme {
                        theme: new_theme,
                        values: new_values,
                        seed: new_seed,
                    } => {
                        theme = new_theme;
                        values = new_values;
                        seed = new_seed;
                        pending_params.clear();
                        scene = PreviewScene::build(
                            theme,
                            &values,
                            seed,
                            icons.clone(),
                            logical_w,
                            logical_h,
                            scale,
                            active,
                        );
                    }
                    PreviewCommand::Icons(new_icons) => {
                        icons = new_icons;
                        scene.apply_event(ThemeEvent::Icons {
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

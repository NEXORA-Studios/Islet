//! Interactive demo window (`islet --demo [--theme sunrise|greenfield]`).
//!
//! Renders the selected theme into a normal desktop window using wgpu + winit and uses the
//! same theme runtimes, field computation and entity simulation as the wallpaper host.

use std::sync::Arc;
use std::time::{Duration, Instant};

use islet_config::{load_config, Config, Paths};
use islet_i18n::{system_languages, Translator};
use islet_platform_api::PlatformKind;
use islet_protocol::{IconRect, ThemeEvent, ThemeId};
use islet_render::{Gpu, SceneRenderer, SunriseSim};
use islet_scene_core::ThemeRuntime;
use islet_theme_greenfield::{GreenfieldRuntime, Viewport as GreenfieldViewport};
use islet_theme_sunrise::{SunriseRuntime, Viewport as SunriseViewport};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::sample::sample_icons;

pub fn run(theme: &str) -> Result<(), String> {
    let theme_id = ThemeId::parse(theme).ok_or_else(|| format!("unknown theme: {theme}"))?;
    let event_loop = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
        Box::new(event_loop.owned_display_handle()),
    ));
    let states = RuntimeStates::load();
    let mut app = DemoApp {
        instance: Some(instance),
        window: None,
        surface: None,
        surface_config: None,
        gpu: None,
        renderer: None,
        theme: theme_id,
        states,
        paused: false,
        anim_secs: 2.6,
        last_frame: None,
        last_draw: None,
        icons: Vec::new(),
        drag: None,
        cursor: PhysicalPosition::new(0.0, 0.0),
        logical_size: (1280.0, 720.0),
        scale: 1.0,
        title: String::new(),
        exit_error: None,
        sunrise: None,
        greenfield: None,
        runtime_theme: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("event loop run: {e}"))?;
    if let Some(err) = app.exit_error {
        return Err(err);
    }
    Ok(())
}

/// Per-theme parameter values and seeds shared by the demo runtime.
struct RuntimeStates {
    config: Config,
    translator: Translator,
}

impl RuntimeStates {
    fn load() -> Self {
        let paths = Paths::current();
        let metas = [&islet_theme_sunrise::META, &islet_theme_greenfield::META];
        let loaded = load_config(&paths, &metas);
        let mut config = loaded.config;
        if config.seed_of(ThemeId::Sunrise).unwrap_or(0) == 0 {
            config.set_seed(ThemeId::Sunrise, 42);
        }
        if config.seed_of(ThemeId::Greenfield).unwrap_or(0) == 0 {
            config.set_seed(ThemeId::Greenfield, 7);
        }
        let sys = system_languages();
        let translator = Translator::for_setting(&config.language, &sys);
        Self { config, translator }
    }
}

struct DragState {
    icon: usize,
    offset: (f32, f32),
}

struct DemoApp {
    instance: Option<wgpu::Instance>,
    window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    gpu: Option<Gpu>,
    renderer: Option<SceneRenderer>,
    theme: ThemeId,
    states: RuntimeStates,
    paused: bool,
    anim_secs: f64,
    last_frame: Option<Instant>,
    last_draw: Option<Instant>,
    icons: Vec<IconRect>,
    drag: Option<DragState>,
    cursor: PhysicalPosition<f64>,
    logical_size: (f32, f32),
    scale: f32,
    title: String,
    exit_error: Option<String>,
    sunrise: Option<(SunriseRuntime, SunriseSim)>,
    greenfield: Option<GreenfieldRuntime>,
    runtime_theme: Option<ThemeId>,
}

impl DemoApp {
    fn logical_cursor(&self) -> (f32, f32) {
        (
            self.cursor.x as f32 / self.scale,
            self.cursor.y as f32 / self.scale,
        )
    }

    fn update_title(&mut self) {
        let theme_name = match self.theme {
            ThemeId::Sunrise => self
                .states
                .translator
                .theme_name(&islet_theme_sunrise::META),
            ThemeId::Greenfield => self
                .states
                .translator
                .theme_name(&islet_theme_greenfield::META),
        };
        let title = format!(
            "Islet · {} — [1] Sunrise  [2] Greenfield  [Space] {}  [R] shuffle  drag icons",
            theme_name,
            if self.paused { "resume" } else { "pause" }
        );
        if title != self.title {
            self.title = title.clone();
            if let Some(w) = &self.window {
                w.set_title(&title);
            }
        }
    }

    fn invalidate_runtime(&mut self) {
        self.runtime_theme = None;
        self.sunrise = None;
        self.greenfield = None;
    }

    fn ensure_runtime(&mut self) {
        if self.runtime_theme == Some(self.theme)
            && match self.theme {
                ThemeId::Sunrise => self.sunrise.is_some(),
                ThemeId::Greenfield => self.greenfield.is_some(),
            }
        {
            return;
        }
        self.sunrise = None;
        self.greenfield = None;
        match self.theme {
            ThemeId::Sunrise => {
                let values = self.states.config.theme_values(&islet_theme_sunrise::META);
                let seed = self.states.config.seed_of(ThemeId::Sunrise).unwrap_or(42);
                let mut rt = SunriseRuntime::with_viewport(
                    seed,
                    SunriseViewport {
                        logical_w: self.logical_size.0,
                        logical_h: self.logical_size.1,
                        scale: self.scale as f64,
                    },
                    &values,
                    self.paused,
                );
                rt.apply(ThemeEvent::Icons {
                    visible: true,
                    rects: self.icons.clone(),
                });
                // Settle the opening morph immediately for the demo.
                rt.step(0.016, self.anim_secs);
                let mut sim = SunriseSim::new(seed);
                sim.step(&rt, 1.0 / 30.0, self.anim_secs);
                self.sunrise = Some((rt, sim));
            }
            ThemeId::Greenfield => {
                let values = self
                    .states
                    .config
                    .theme_values(&islet_theme_greenfield::META);
                let seed = self.states.config.seed_of(ThemeId::Greenfield).unwrap_or(7);
                let mut rt = GreenfieldRuntime::with_viewport(
                    seed,
                    GreenfieldViewport {
                        logical_w: self.logical_size.0,
                        logical_h: self.logical_size.1,
                        scale: self.scale as f64,
                    },
                    &values,
                    self.paused,
                );
                rt.apply(ThemeEvent::Icons {
                    visible: true,
                    rects: self.icons.clone(),
                });
                rt.step(0.016, self.anim_secs);
                self.greenfield = Some(rt);
            }
        }
        self.runtime_theme = Some(self.theme);
    }

    fn sync_icons_to_runtime(&mut self) {
        let icons = self.icons.clone();
        if let Some((rt, _)) = self.sunrise.as_mut() {
            rt.apply(ThemeEvent::Icons {
                visible: true,
                rects: icons.clone(),
            });
        }
        if let Some(rt) = self.greenfield.as_mut() {
            rt.apply(ThemeEvent::Icons {
                visible: true,
                rects: icons,
            });
        }
    }

    fn step_active(&mut self, dt: f64) {
        if self.paused {
            return;
        }
        let active = self.anim_secs;
        if let Some((rt, sim)) = self.sunrise.as_mut() {
            rt.step(dt, active);
            sim.step(rt, dt, active);
        }
        if let Some(rt) = self.greenfield.as_mut() {
            rt.step(dt, active);
        }
    }

    fn draw(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let now = Instant::now();
        let dt = self
            .last_frame
            .map(|t| (now - t).as_secs_f64().min(0.1))
            .unwrap_or(1.0 / 30.0);
        self.last_frame = Some(now);
        self.last_draw = Some(now);
        if !self.paused {
            self.anim_secs += dt;
        }
        self.ensure_runtime();
        self.step_active(dt);

        let Some(gpu) = self.gpu.as_ref() else {
            return;
        };
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let Some(surface) = self.surface.as_ref() else {
            return;
        };
        let Some(config) = self.surface_config.as_ref() else {
            return;
        };

        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&gpu.device, config);
                return;
            }
            _ => return,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let result = match self.theme {
            ThemeId::Sunrise => {
                if let Some((rt, sim)) = self.sunrise.as_ref() {
                    let extras = sim.extras(self.anim_secs);
                    renderer.render_sunrise(
                        gpu,
                        &view,
                        config.format,
                        config.width,
                        config.height,
                        rt,
                        &extras,
                        self.anim_secs as f32,
                    )
                } else {
                    Ok(())
                }
            }
            ThemeId::Greenfield => {
                if let Some(rt) = self.greenfield.as_ref() {
                    renderer.render_greenfield(
                        gpu,
                        &view,
                        config.format,
                        config.width,
                        config.height,
                        rt,
                        self.anim_secs as f32,
                    )
                } else {
                    Ok(())
                }
            }
        };
        drop(view);
        match result {
            Ok(()) => gpu.queue.present(frame),
            Err(err) => eprintln!("frame error: {err}"),
        }
        self.update_title();
        window.request_redraw();
    }
}

impl ApplicationHandler for DemoApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Islet")
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(LogicalSize::new(480.0, 320.0));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(err) => {
                self.exit_error = Some(format!("create window: {err}"));
                event_loop.exit();
                return;
            }
        };
        let instance = self.instance.take().expect("instance present");
        let surface = match instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(err) => {
                self.exit_error = Some(format!("create surface: {err}"));
                event_loop.exit();
                return;
            }
        };
        let gpu = match Gpu::for_surface(instance, &surface) {
            Ok(g) => g,
            Err(err) => {
                self.exit_error = Some(format!("GPU init: {err}"));
                event_loop.exit();
                return;
            }
        };
        let size = window.inner_size();
        let scale = window.scale_factor() as f32;
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .expect("surface config");
        let caps = surface.get_capabilities(&gpu.adapter);
        if let Some(fmt) = caps.formats.iter().copied().find(|f| {
            !f.is_srgb()
                && matches!(
                    f,
                    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
                )
        }) {
            config.format = fmt;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&gpu.device, &config);
        let renderer = match SceneRenderer::new(&gpu) {
            Ok(r) => r,
            Err(err) => {
                self.exit_error = Some(format!("renderer init: {err}"));
                event_loop.exit();
                return;
            }
        };
        self.logical_size = (
            size.width as f32 / scale.max(1e-3),
            size.height as f32 / scale.max(1e-3),
        );
        self.scale = scale;
        self.icons = sample_icons(
            PlatformKind::current(),
            self.logical_size.0,
            self.logical_size.1,
        );
        self.surface = Some(surface);
        self.surface_config = Some(config);
        self.gpu = Some(gpu);
        self.renderer = Some(renderer);
        self.window = Some(window);
        self.update_title();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let (Some(_window), Some(surface), Some(gpu), Some(config)) = (
                    self.window.as_ref(),
                    self.surface.as_ref(),
                    self.gpu.as_ref(),
                    self.surface_config.as_mut(),
                ) {
                    if new_size.width == 0 || new_size.height == 0 {
                        return;
                    }
                    config.width = new_size.width;
                    config.height = new_size.height;
                    surface.configure(&gpu.device, config);
                }
                if let Some(window) = &self.window {
                    self.scale = window.scale_factor() as f32;
                    let size = window.inner_size();
                    self.logical_size = (
                        size.width as f32 / self.scale.max(1e-3),
                        size.height as f32 / self.scale.max(1e-3),
                    );
                }
                self.icons = sample_icons(
                    PlatformKind::current(),
                    self.logical_size.0,
                    self.logical_size.1,
                );
                self.invalidate_runtime();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                if let Some(drag) = &self.drag {
                    let (lx, ly) = self.logical_cursor();
                    let idx = drag.icon;
                    let (off_x, off_y) = drag.offset;
                    if let Some(rect) = self.icons.get_mut(idx) {
                        rect.x = (lx - off_x).clamp(0.0, (self.logical_size.0 - rect.w).max(0.0));
                        rect.y = (ly - off_y).clamp(0.0, (self.logical_size.1 - rect.h).max(0.0));
                    }
                    self.sync_icons_to_runtime();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    let (lx, ly) = self.logical_cursor();
                    let hit = self.icons.iter().enumerate().rev().find(|(_, r)| {
                        lx >= r.x && lx <= r.x + r.w && ly >= r.y && ly <= r.y + r.h
                    });
                    if let Some((idx, r)) = hit {
                        self.drag = Some(DragState {
                            icon: idx,
                            offset: (lx - r.x, ly - r.y),
                        });
                    }
                }
                ElementState::Released => {
                    let was_drag = self.drag.take().is_some();
                    if !was_drag {
                        let (lx, ly) = self.logical_cursor();
                        if let Some((rt, sim)) = self.sunrise.as_mut() {
                            if rt.sample_field(lx, ly) > 4.0 {
                                sim.add_ripple(lx, ly, 1.0, self.anim_secs);
                            }
                        }
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                }
            },
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed || event.repeat {
                    return;
                }
                match event.logical_key {
                    Key::Character(ref c) if c == "1" => {
                        self.theme = ThemeId::Sunrise;
                        self.invalidate_runtime();
                        self.update_title();
                    }
                    Key::Character(ref c) if c == "2" => {
                        self.theme = ThemeId::Greenfield;
                        self.invalidate_runtime();
                        self.update_title();
                    }
                    Key::Character(ref c) if c.eq_ignore_ascii_case("r") => {
                        let new_seed =
                            ((self.anim_secs * 1000.0) as u64 * 131 + 42) as u32 % 1_000_000;
                        self.states.config.set_seed(self.theme, new_seed);
                        self.invalidate_runtime();
                        self.update_title();
                    }
                    Key::Named(NamedKey::Space) => {
                        self.paused = !self.paused;
                        self.last_frame = None;
                        if let Some((rt, _)) = self.sunrise.as_mut() {
                            rt.apply(ThemeEvent::Pause(self.paused));
                        }
                        if let Some(rt) = self.greenfield.as_mut() {
                            rt.apply(ThemeEvent::Pause(self.paused));
                        }
                        self.update_title();
                    }
                    Key::Named(NamedKey::Escape) => event_loop.exit(),
                    _ => {}
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.draw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = &self.window else {
            return;
        };
        if self.paused {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        let now = Instant::now();
        let due = self
            .last_draw
            .map(|t| t + Duration::from_millis(31))
            .unwrap_or(now);
        if now >= due {
            window.request_redraw();
            event_loop.set_control_flow(ControlFlow::Wait);
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(due));
        }
    }
}

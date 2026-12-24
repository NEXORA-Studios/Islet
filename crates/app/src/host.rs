//! Native wallpaper host loop (`islet --wallpaper`).
//!
//! Backends:
//! - KDE Plasma Wayland/X11: headless offscreen rendering + shared-memory frame publisher
//!   consumed by the `packaging/kde-plasma-wallpaper-plugin` QML bridge.
//! - Generic X11 desktops: a borderless fullscreen window configured as a desktop-type
//!   window via EWMH (`_NET_WM_WINDOW_TYPE_DESKTOP`, below, sticky).
//!
//! This mode has no UI, no WebView and never reads desktop icon names or bitmaps.

use std::time::{Duration, Instant};

use islet_config::{load_config, Config, Paths};
use islet_platform_api::PlatformKind;
use islet_protocol::{IconRect, ThemeEvent, ThemeId};
use islet_render::{Gpu, OffscreenTarget, SceneRenderer, SunriseSim};
use islet_scene_core::ThemeRuntime;
use islet_theme_greenfield::{GreenfieldRuntime, Viewport as GreenfieldViewport};
use islet_theme_sunrise::{SunriseRuntime, Viewport as SunriseViewport};

use crate::arg_value;
use crate::process_lock::InstanceLock;
use crate::sample::default_anchor_icons;

const PREVIEW_ACTIVE_START: f64 = 2.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperBackend {
    PlasmaBridge,
    X11DesktopWindow,
}

pub fn detect_backend() -> Result<WallpaperBackend, String> {
    if let Ok(forced) = std::env::var("ISLET_WALLPAPER_BACKEND") {
        match forced.to_ascii_lowercase().as_str() {
            "plasma" | "plasma-bridge" => return Ok(WallpaperBackend::PlasmaBridge),
            "x11" | "x11-window" => return Ok(WallpaperBackend::X11DesktopWindow),
            other => return Err(format!("unknown ISLET_WALLPAPER_BACKEND: {other}")),
        }
    }
    match PlatformKind::current() {
        PlatformKind::Linux => {
            let session = std::env::var("XDG_SESSION_TYPE")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let desktop = std::env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_default()
                .to_ascii_lowercase();
            if desktop.contains("kde") || session == "wayland" {
                Ok(WallpaperBackend::PlasmaBridge)
            } else if session == "x11" || std::env::var_os("DISPLAY").is_some() {
                Ok(WallpaperBackend::X11DesktopWindow)
            } else {
                Err(
                    "this desktop session has no supported wallpaper backend (KDE Plasma or X11)"
                        .into(),
                )
            }
        }
        PlatformKind::Windows => Err(
            "Windows WorkerW desktop layer is not wired in this build yet; use --demo or plasma backend on Linux"
                .into(),
        ),
        PlatformKind::MacOS => Err(
            "macOS desktop-level window is not wired in this build yet; use --demo"
                .into(),
        ),
        PlatformKind::Other => Err("unsupported platform for wallpaper mode".into()),
    }
}

enum HostScene {
    Sunrise {
        runtime: SunriseRuntime,
        sim: SunriseSim,
    },
    Greenfield {
        runtime: GreenfieldRuntime,
    },
}

impl HostScene {
    fn build(
        config: &Config,
        icons: Vec<IconRect>,
        logical_w: f32,
        logical_h: f32,
        scale: f64,
        active_secs: f64,
    ) -> Result<Self, String> {
        let meta = match config.theme {
            ThemeId::Sunrise => &islet_theme_sunrise::META,
            ThemeId::Greenfield => &islet_theme_greenfield::META,
        };
        let values = config.theme_values(meta);
        let seed = config.seed_of(meta.id).unwrap_or(42);
        match meta.id {
            ThemeId::Sunrise => {
                let mut runtime = SunriseRuntime::with_viewport(
                    seed,
                    SunriseViewport {
                        logical_w,
                        logical_h,
                        scale,
                    },
                    &values,
                    false,
                );
                runtime.apply(ThemeEvent::Icons {
                    visible: true,
                    rects: icons,
                });
                runtime.step(0.016, active_secs);
                let mut sim = SunriseSim::new(seed);
                sim.step(&runtime, 1.0 / 30.0, active_secs);
                Ok(HostScene::Sunrise { runtime, sim })
            }
            ThemeId::Greenfield => {
                let mut runtime = GreenfieldRuntime::with_viewport(
                    seed,
                    GreenfieldViewport {
                        logical_w,
                        logical_h,
                        scale,
                    },
                    &values,
                    false,
                );
                runtime.apply(ThemeEvent::Icons {
                    visible: true,
                    rects: icons,
                });
                runtime.step(0.016, active_secs);
                Ok(HostScene::Greenfield { runtime })
            }
        }
    }

    fn apply_icons(&mut self, icons: Vec<IconRect>) {
        self.apply_event(ThemeEvent::Icons {
            visible: true,
            rects: icons,
        });
    }

    fn apply_event(&mut self, event: ThemeEvent) {
        match self {
            HostScene::Sunrise { runtime, .. } => runtime.apply(event),
            HostScene::Greenfield { runtime } => runtime.apply(event),
        }
    }

    fn step(&mut self, dt: f64, active_secs: f64) {
        match self {
            HostScene::Sunrise { runtime, sim } => {
                runtime.step(dt, active_secs);
                sim.step(runtime, dt, active_secs);
            }
            HostScene::Greenfield { runtime } => runtime.step(dt, active_secs),
        }
    }

    fn render(
        &self,
        renderer: &mut SceneRenderer,
        gpu: &Gpu,
        target: &OffscreenTarget,
        active_secs: f64,
    ) -> Result<(), String> {
        match self {
            HostScene::Sunrise { runtime, sim } => {
                let extras = sim.extras(active_secs);
                renderer
                    .render_sunrise(
                        gpu,
                        &target.view,
                        target.format,
                        target.width,
                        target.height,
                        runtime,
                        &extras,
                        active_secs as f32,
                    )
                    .map_err(|e| e.to_string())
            }
            HostScene::Greenfield { runtime } => renderer
                .render_greenfield(
                    gpu,
                    &target.view,
                    target.format,
                    target.width,
                    target.height,
                    runtime,
                    active_secs as f32,
                )
                .map_err(|e| e.to_string()),
        }
    }
}

fn load_host_config() -> (Paths, Config) {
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
    (paths, config)
}

fn sample_icons_for(config: &Config, logical_w: f32, logical_h: f32) -> Vec<IconRect> {
    let grid = config
        .icon_grid
        .unwrap_or_else(|| PlatformKind::current().preset_grid());
    let source = islet_platform_api::select_icon_source(
        config.icon_source,
        None,
        grid,
        logical_w,
        logical_h,
        true,
    );
    let snapshot = source.snapshot();
    match snapshot.kind {
        islet_platform_api::IconSourceKind::Grid => {
            // The full every-cell grid is meant as a placement template; for the scene
            // fallback use the same sparse sample layout as demo/preview.
            crate::sample::sample_icons_with_grid(grid, logical_w, logical_h)
        }
        _ => snapshot.rects,
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let _lock = InstanceLock::acquire("wallpaper")?;
    let backend = detect_backend()?;
    let explicit_size =
        arg_value(args, "--width").is_some() || arg_value(args, "--height").is_some();
    let width: u32 = arg_value(args, "--width")
        .and_then(|v| v.parse().ok())
        .or_else(|| {
            std::env::var("ISLET_WIDTH")
                .ok()
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(1920);
    let height: u32 = arg_value(args, "--height")
        .and_then(|v| v.parse().ok())
        .or_else(|| {
            std::env::var("ISLET_HEIGHT")
                .ok()
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(1080);
    let frames: Option<u64> = arg_value(args, "--frames").and_then(|v| v.parse().ok());
    let (paths, mut config) = load_host_config();
    if let Some(theme) = arg_value(args, "--theme") {
        if let Some(id) = ThemeId::parse(&theme) {
            config.theme = id;
        }
    }
    match backend {
        WallpaperBackend::PlasmaBridge => {
            // Prefer real desktop icon positions from KDE Plasma. If detection fails (or the
            // user explicitly passes --width/--height for a synthetic test), fall back to
            // the sparse sample grid layout.
            let force_grid = args.iter().any(|a| a == "--grid")
                || std::env::var("ISLET_ICON_SOURCE")
                    .map(|v| v.eq_ignore_ascii_case("grid"))
                    .unwrap_or(false);
            let detected = if force_grid || explicit_size {
                None
            } else {
                islet_platform_linux::plasma_positions::detect_layout()
            };
            let spec = if let Some(layout) = detected {
                eprintln!(
                    "Plasma desktop detected: containment={} screen={} logical={}x{} scale={} frame={}x{} icons={}",
                    layout.containment_id,
                    layout.screen,
                    layout.logical_w,
                    layout.logical_h,
                    layout.scale,
                    layout.frame_w,
                    layout.frame_h,
                    layout.icons.len()
                );
                let logical_w = layout.logical_w as f32;
                let logical_h = layout.logical_h as f32;
                let icons = if layout.icons.is_empty() {
                    default_anchor_icons(logical_w, logical_h)
                } else {
                    layout.icons
                };
                BridgeSpec {
                    logical_w,
                    logical_h,
                    frame_w: layout.frame_w,
                    frame_h: layout.frame_h,
                    scale: layout.scale,
                    icons,
                    poll_layout: true,
                }
            } else {
                let logical_w = width as f32;
                let logical_h = height as f32;
                let icons = default_anchor_icons(logical_w, logical_h);
                BridgeSpec {
                    logical_w,
                    logical_h,
                    frame_w: width,
                    frame_h: height,
                    scale: 1.0,
                    icons,
                    poll_layout: false,
                }
            };
            run_plasma_bridge(&paths, config, spec, frames)
        }
        WallpaperBackend::X11DesktopWindow => run_x11_window(&config, width, height, frames),
    }
}

/// Print the detected Plasma desktop layout (diagnostics: `islet --print-icons`).
pub fn print_icons() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        if let Some(layout) = islet_platform_linux::plasma_positions::detect_layout() {
            println!(
                "containment={} screen={} logical={}x{} scale={} frame={}x{} icons={}",
                layout.containment_id,
                layout.screen,
                layout.logical_w,
                layout.logical_h,
                layout.scale,
                layout.frame_w,
                layout.frame_h,
                layout.icons.len()
            );
            if layout.icons.is_empty() {
                println!("no desktop icons on this screen; default anchors:");
                for (i, ic) in
                    default_anchor_icons(layout.logical_w as f32, layout.logical_h as f32)
                        .iter()
                        .enumerate()
                {
                    println!(
                        "anchor[{i}] x={:.1} y={:.1} w={:.1} h={:.1}",
                        ic.x, ic.y, ic.w, ic.h
                    );
                }
                return Ok(());
            }
            for (i, ic) in layout.icons.iter().enumerate() {
                println!(
                    "icon[{i}] x={:.1} y={:.1} w={:.1} h={:.1}",
                    ic.x, ic.y, ic.w, ic.h
                );
            }
            return Ok(());
        }
        eprintln!(
            "No Plasma containment using org.islet.wallpaper was found; showing sample grid."
        );
    }
    let (_paths, config) = load_host_config();
    let icons = sample_icons_for(&config, 1920.0, 1080.0);
    println!("fallback sample grid: icons={}", icons.len());
    for (i, ic) in icons.iter().enumerate() {
        println!(
            "icon[{i}] x={:.1} y={:.1} w={:.1} h={:.1}",
            ic.x, ic.y, ic.w, ic.h
        );
    }
    Ok(())
}

struct BridgeSpec {
    logical_w: f32,
    logical_h: f32,
    frame_w: u32,
    frame_h: u32,
    scale: f64,
    icons: Vec<IconRect>,
    poll_layout: bool,
}

/// Headless Plasma bridge: render offscreen and publish shared-memory frames.
fn run_plasma_bridge(
    paths: &Paths,
    initial_config: Config,
    spec: BridgeSpec,
    frames_limit: Option<u64>,
) -> Result<(), String> {
    let mut config = initial_config;
    let mut scene = HostScene::build(
        &config,
        spec.icons.clone(),
        spec.logical_w,
        spec.logical_h,
        spec.scale,
        PREVIEW_ACTIVE_START,
    )?;
    let gpu = Gpu::headless().map_err(|e| e.to_string())?;
    let mut renderer = SceneRenderer::new(&gpu).map_err(|e| e.to_string())?;
    let target = OffscreenTarget::new(
        &gpu,
        spec.frame_w,
        spec.frame_h,
        wgpu::TextureFormat::Rgba8Unorm,
    );
    let frame_path = islet_platform_linux::plasma::default_frame_path();
    let mut publisher = islet_platform_linux::plasma::FramePublisher::create(
        &frame_path,
        spec.frame_w,
        spec.frame_h,
    )
    .map_err(|e| format!("create frame file {}: {e}", frame_path.display()))?;
    eprintln!(
        "Islet wallpaper bridge: logical {}x{} @{} -> frame {}x{} -> {}",
        spec.logical_w,
        spec.logical_h,
        spec.scale,
        spec.frame_w,
        spec.frame_h,
        frame_path.display()
    );

    let mut current_icons = spec.icons.clone();
    let screens = if spec.poll_layout {
        islet_platform_linux::plasma_positions::query_screens()
    } else {
        Vec::new()
    };
    let mut last_layout_poll = Instant::now();
    let config_path = paths.config_file();
    let mut last_config_bytes = std::fs::read(&config_path).ok();
    let metas = [&islet_theme_sunrise::META, &islet_theme_greenfield::META];
    let mut last_config_poll = Instant::now();
    let mut active = PREVIEW_ACTIVE_START;
    let mut last = Instant::now();
    let mut frame_no: u64 = 0;
    let frame_time = Duration::from_millis(33);
    loop {
        let frame_start = Instant::now();
        let dt = if frame_no == 0 {
            1.0 / 30.0
        } else {
            last.elapsed().as_secs_f64().min(0.1)
        };
        last = frame_start;
        // Poll Plasma's position config for moved/added/removed icons (~2 Hz).
        if spec.poll_layout && last_layout_poll.elapsed() >= Duration::from_millis(500) {
            last_layout_poll = Instant::now();
            if let Some(layout) =
                islet_platform_linux::plasma_positions::detect_layout_with_screens(&screens)
            {
                if layout.logical_w as f32 == spec.logical_w
                    && layout.logical_h as f32 == spec.logical_h
                {
                    let next_icons = if layout.icons.is_empty() {
                        default_anchor_icons(spec.logical_w, spec.logical_h)
                    } else {
                        layout.icons
                    };
                    if next_icons != current_icons {
                        eprintln!(
                            "desktop icon layout changed: {} -> {} anchors",
                            current_icons.len(),
                            next_icons.len()
                        );
                        current_icons = next_icons;
                        scene.apply_icons(current_icons.clone());
                    }
                }
            }
        }
        // Poll config.json for live changes from the settings window (~2 Hz).
        if last_config_poll.elapsed() >= Duration::from_millis(500) {
            last_config_poll = Instant::now();
            if let Ok(bytes) = std::fs::read(&config_path) {
                if last_config_bytes.as_deref() != Some(bytes.as_slice()) {
                    last_config_bytes = Some(bytes);
                    let loaded = islet_config::load_config(paths, &metas);
                    let new_config = loaded.config;
                    if new_config != config {
                        match apply_live_config(
                            &mut scene,
                            &mut config,
                            new_config,
                            &spec,
                            &current_icons,
                            active,
                        ) {
                            Ok(true) => eprintln!(
                                "live settings applied: theme={} sunrise_sigma={:?}",
                                config.theme,
                                config
                                    .theme_state(ThemeId::Sunrise)
                                    .and_then(|s| s.params.get("sigma").copied())
                            ),
                            Ok(false) => {}
                            Err(err) => eprintln!("live settings apply failed: {err}"),
                        }
                    }
                }
            }
        }
        active += dt;
        scene.step(dt, active);
        scene.render(&mut renderer, &gpu, &target, active)?;
        let pixels = target.read_rgba(&gpu).map_err(|e| e.to_string())?;
        publisher
            .publish(&pixels)
            .map_err(|e| format!("publish frame: {e}"))?;
        frame_no += 1;
        if let Some(limit) = frames_limit {
            if frame_no >= limit {
                break;
            }
        }
        let spent = frame_start.elapsed();
        if spent < frame_time {
            std::thread::sleep(frame_time - spent);
        }
    }
    Ok(())
}

fn apply_live_config(
    scene: &mut HostScene,
    current: &mut Config,
    new_config: Config,
    spec: &BridgeSpec,
    icons: &[IconRect],
    active_secs: f64,
) -> Result<bool, String> {
    if new_config.theme != current.theme {
        *scene = HostScene::build(
            &new_config,
            icons.to_vec(),
            spec.logical_w,
            spec.logical_h,
            spec.scale,
            active_secs,
        )?;
        *current = new_config;
        return Ok(true);
    }
    let meta = match new_config.theme {
        ThemeId::Sunrise => &islet_theme_sunrise::META,
        ThemeId::Greenfield => &islet_theme_greenfield::META,
    };
    let old_values = current.theme_values(meta);
    let new_values = new_config.theme_values(meta);
    let mut changed = Vec::new();
    for (key, value) in new_values.values() {
        if old_values
            .get(key)
            .map(|old| (old - value).abs() > 1e-9)
            .unwrap_or(true)
        {
            changed.push((key.clone(), *value));
        }
    }
    let old_seed = current.seed_of(meta.id);
    let new_seed = new_config.seed_of(meta.id);
    *current = new_config;
    let mut applied = false;
    if let (Some(old), Some(new)) = (old_seed, new_seed) {
        if old != new {
            scene.apply_event(ThemeEvent::Seed(new));
            applied = true;
        }
    }
    if !changed.is_empty() {
        scene.apply_event(ThemeEvent::Params { changed });
        applied = true;
    }
    Ok(applied)
}

/// Generic X11 desktop-window backend (fullscreen borderless window with EWMH desktop hints).
#[cfg(target_os = "linux")]
fn run_x11_window(
    config: &Config,
    width: u32,
    height: u32,
    frames_limit: Option<u64>,
) -> Result<(), String> {
    use std::sync::Arc;
    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::window::{Window, WindowId};

    struct X11WallpaperApp {
        instance: Option<wgpu::Instance>,
        window: Option<Arc<Window>>,
        surface: Option<wgpu::Surface<'static>>,
        surface_config: Option<wgpu::SurfaceConfiguration>,
        gpu: Option<Gpu>,
        renderer: Option<SceneRenderer>,
        scene: Option<HostScene>,
        host_config: Config,
        active: f64,
        last: Instant,
        frame_no: u64,
        frames_limit: Option<u64>,
        error: Option<String>,
        init_w: f64,
        init_h: f64,
    }

    impl X11WallpaperApp {
        fn draw(&mut self) {
            let Some(window) = self.window.clone() else {
                return;
            };
            let Some(gpu) = self.gpu.as_ref() else { return };
            let Some(renderer) = self.renderer.as_mut() else {
                return;
            };
            let Some(surface) = self.surface.as_ref() else {
                return;
            };
            let Some(cfg) = self.surface_config.as_ref() else {
                return;
            };
            let Some(scene) = self.scene.as_mut() else {
                return;
            };
            let now = Instant::now();
            let dt = if self.frame_no == 0 {
                1.0 / 30.0
            } else {
                (now - self.last).as_secs_f64().min(0.1)
            };
            self.last = now;
            self.active += dt;
            scene.step(dt, self.active);
            let frame = match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(f)
                | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    surface.configure(&gpu.device, cfg);
                    return;
                }
                _ => return,
            };
            let view = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let result = match scene {
                HostScene::Sunrise { runtime, sim } => {
                    let extras = sim.extras(self.active);
                    renderer.render_sunrise(
                        gpu,
                        &view,
                        cfg.format,
                        cfg.width,
                        cfg.height,
                        runtime,
                        &extras,
                        self.active as f32,
                    )
                }
                HostScene::Greenfield { runtime } => renderer.render_greenfield(
                    gpu,
                    &view,
                    cfg.format,
                    cfg.width,
                    cfg.height,
                    runtime,
                    self.active as f32,
                ),
            };
            drop(view);
            match result {
                Ok(()) => gpu.queue.present(frame),
                Err(err) => self.error = Some(err.to_string()),
            }
            self.frame_no += 1;
            window.request_redraw();
        }
    }

    impl ApplicationHandler for X11WallpaperApp {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use winit::dpi::LogicalSize;
            use winit::window::Fullscreen;

            let attrs = Window::default_attributes()
                .with_title("Islet Wallpaper")
                .with_inner_size(LogicalSize::new(self.init_w, self.init_h))
                .with_decorations(false)
                .with_visible(false)
                .with_fullscreen(Some(Fullscreen::Borderless(None)));
            let window = match event_loop.create_window(attrs) {
                Ok(w) => Arc::new(w),
                Err(err) => {
                    self.error = Some(format!("create window: {err}"));
                    event_loop.exit();
                    return;
                }
            };
            match window.window_handle() {
                Ok(handle) => match handle.as_raw() {
                    RawWindowHandle::Xlib(xlib) => {
                        if let Err(err) = islet_platform_linux::x11::configure_x11_desktop_window(
                            xlib.window as u32,
                        ) {
                            self.error = Some(err.to_string());
                            event_loop.exit();
                            return;
                        }
                    }
                    RawWindowHandle::Xcb(xcb) => {
                        if let Err(err) = islet_platform_linux::x11::configure_x11_desktop_window(
                            xcb.window.get(),
                        ) {
                            self.error = Some(err.to_string());
                            event_loop.exit();
                            return;
                        }
                    }
                    _ => {
                        self.error = Some("window is not an X11 window".into());
                        event_loop.exit();
                        return;
                    }
                },
                Err(err) => {
                    self.error = Some(format!("window handle: {err}"));
                    event_loop.exit();
                    return;
                }
            }
            let instance = self.instance.take().expect("instance present");
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(err) => {
                    self.error = Some(format!("create surface: {err}"));
                    event_loop.exit();
                    return;
                }
            };
            let gpu = match Gpu::for_surface(instance, &surface) {
                Ok(g) => g,
                Err(err) => {
                    self.error = Some(err.to_string());
                    event_loop.exit();
                    return;
                }
            };
            let size = window.inner_size();
            let scale = window.scale_factor() as f32;
            let mut cfg = match surface.get_default_config(
                &gpu.adapter,
                size.width.max(1),
                size.height.max(1),
            ) {
                Some(c) => c,
                None => {
                    self.error = Some("surface has no default config".into());
                    event_loop.exit();
                    return;
                }
            };
            if let Some(fmt) = surface
                .get_capabilities(&gpu.adapter)
                .formats
                .iter()
                .copied()
                .find(|f| !f.is_srgb())
            {
                cfg.format = fmt;
            }
            cfg.present_mode = wgpu::PresentMode::AutoVsync;
            surface.configure(&gpu.device, &cfg);
            let renderer = match SceneRenderer::new(&gpu) {
                Ok(r) => r,
                Err(err) => {
                    self.error = Some(err.to_string());
                    event_loop.exit();
                    return;
                }
            };
            let logical_w = size.width.max(1) as f32 / scale.max(1e-3);
            let logical_h = size.height.max(1) as f32 / scale.max(1e-3);
            let icons = sample_icons_for(&self.host_config, logical_w, logical_h);
            let scene = match HostScene::build(
                &self.host_config,
                icons,
                logical_w,
                logical_h,
                scale as f64,
                PREVIEW_ACTIVE_START,
            ) {
                Ok(s) => s,
                Err(err) => {
                    self.error = Some(err);
                    event_loop.exit();
                    return;
                }
            };
            window.set_visible(true);
            self.surface = Some(surface);
            self.surface_config = Some(cfg);
            self.gpu = Some(gpu);
            self.renderer = Some(renderer);
            self.scene = Some(scene);
            self.window = Some(window);
        }

        fn window_event(
            &mut self,
            event_loop: &ActiveEventLoop,
            _id: WindowId,
            event: WindowEvent,
        ) {
            match event {
                WindowEvent::CloseRequested => event_loop.exit(),
                WindowEvent::Resized(size) => {
                    if let (Some(surface), Some(gpu), Some(cfg)) = (
                        self.surface.as_ref(),
                        self.gpu.as_ref(),
                        self.surface_config.as_mut(),
                    ) {
                        if size.width > 0 && size.height > 0 {
                            cfg.width = size.width;
                            cfg.height = size.height;
                            surface.configure(&gpu.device, cfg);
                        }
                    }
                }
                WindowEvent::RedrawRequested => {
                    self.draw();
                    if let Some(limit) = self.frames_limit {
                        if self.frame_no >= limit {
                            event_loop.exit();
                        }
                    }
                }
                _ => {}
            }
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
        }
    }

    let event_loop = EventLoop::new().map_err(|e| format!("event loop: {e}"))?;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
        Box::new(event_loop.owned_display_handle()),
    ));
    let mut app = X11WallpaperApp {
        instance: Some(instance),
        window: None,
        surface: None,
        surface_config: None,
        gpu: None,
        renderer: None,
        scene: None,
        host_config: config.clone(),
        active: PREVIEW_ACTIVE_START,
        last: Instant::now(),
        frame_no: 0,
        frames_limit,
        error: None,
        init_w: width as f64,
        init_h: height as f64,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("event loop run: {e}"))?;
    if let Some(err) = app.error {
        return Err(err);
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn run_x11_window(
    _config: &Config,
    _width: u32,
    _height: u32,
    _frames_limit: Option<u64>,
) -> Result<(), String> {
    Err("the X11 desktop-window backend is only available on Linux".into())
}

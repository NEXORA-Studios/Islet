//! Unified runtime dispatch for built-in engines and package-defined themes.

use islet_protocol::{ThemeEvent, ThemeValues};
use islet_render::{
    Gpu, OffscreenTarget, RenderError, RenderRuntime, RenderTheme, SceneRenderer, SunriseExtras,
    SunriseSim,
};
use islet_scene_core::{PackageRuntime, ThemeRuntime};
use islet_theme_greenfield::{GreenfieldRuntime, Viewport as GreenfieldViewport};
use islet_theme_pack::{ThemeEngine, ThemePackage};
use islet_theme_sunrise::{SunriseRuntime, Viewport as SunriseViewport};

pub enum SceneRuntime {
    Sunrise {
        runtime: SunriseRuntime,
        sim: SunriseSim,
    },
    Greenfield(GreenfieldRuntime),
    Generic(PackageRuntime),
}

impl SceneRuntime {
    pub fn new(
        package: &ThemePackage,
        values: &ThemeValues,
        seed: u32,
        logical_w: f32,
        logical_h: f32,
        scale: f64,
        _active_secs: f64,
    ) -> Self {
        match package.engine {
            ThemeEngine::Sunrise => {
                let runtime = SunriseRuntime::with_viewport(
                    seed,
                    SunriseViewport {
                        logical_w,
                        logical_h,
                        scale,
                    },
                    values,
                    false,
                );
                SceneRuntime::Sunrise {
                    runtime,
                    sim: SunriseSim::new(seed),
                }
            }
            ThemeEngine::Greenfield => {
                let runtime = GreenfieldRuntime::with_viewport(
                    seed,
                    GreenfieldViewport {
                        logical_w,
                        logical_h,
                        scale,
                    },
                    values,
                    false,
                );
                SceneRuntime::Greenfield(runtime)
            }
            ThemeEngine::Generic => SceneRuntime::Generic(PackageRuntime::new(
                package.meta,
                seed,
                values,
                logical_w,
                logical_h,
                scale,
                package.field,
            )),
        }
    }

    pub fn apply(&mut self, event: ThemeEvent) {
        match self {
            SceneRuntime::Sunrise { runtime, .. } => runtime.apply(event),
            SceneRuntime::Greenfield(runtime) => runtime.apply(event),
            SceneRuntime::Generic(runtime) => runtime.apply(event),
        }
    }

    pub fn sample_field(&self, x: f32, y: f32) -> f32 {
        match self {
            SceneRuntime::Sunrise { runtime, .. } => runtime.sample_field(x, y),
            SceneRuntime::Greenfield(runtime) => runtime.sample_field(x, y),
            SceneRuntime::Generic(runtime) => runtime.sample_field(x, y),
        }
    }

    pub fn add_ripple(&mut self, x: f32, y: f32, strength: f32, active_secs: f64) {
        if let SceneRuntime::Sunrise { sim, .. } = self {
            sim.add_ripple(x, y, strength, active_secs);
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.apply(ThemeEvent::Pause(paused));
    }

    pub fn step(&mut self, dt: f64, active_secs: f64) {
        match self {
            SceneRuntime::Sunrise { runtime, sim } => {
                runtime.step(dt, active_secs);
                sim.step(runtime, dt, active_secs);
            }
            SceneRuntime::Greenfield(runtime) => runtime.step(dt, active_secs),
            SceneRuntime::Generic(runtime) => runtime.step(dt, active_secs),
        }
    }

    pub fn render(
        &mut self,
        renderer: &mut SceneRenderer,
        gpu: &Gpu,
        target: &OffscreenTarget,
        package: &ThemePackage,
        active_secs: f64,
    ) -> Result<(), RenderError> {
        self.render_view(
            renderer,
            gpu,
            &target.view,
            target.format,
            target.width,
            target.height,
            package,
            active_secs,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_view(
        &mut self,
        renderer: &mut SceneRenderer,
        gpu: &Gpu,
        target_view: &wgpu::TextureView,
        target_format: wgpu::TextureFormat,
        target_w: u32,
        target_h: u32,
        package: &ThemePackage,
        active_secs: f64,
    ) -> Result<(), RenderError> {
        let theme = RenderTheme {
            id: package.id().as_str(),
            engine: package.engine,
            shader: &package.shader,
        };
        let extras: Option<SunriseExtras> = match self {
            SceneRuntime::Sunrise { sim, .. } => Some(sim.extras(active_secs)),
            _ => None,
        };
        let runtime = match self {
            SceneRuntime::Sunrise { runtime, .. } => {
                RenderRuntime::Sunrise(runtime, extras.as_ref().expect("sunrise extras created"))
            }
            SceneRuntime::Greenfield(runtime) => RenderRuntime::Greenfield(runtime),
            SceneRuntime::Generic(runtime) => RenderRuntime::Generic(runtime),
        };
        renderer.render_theme(
            gpu,
            target_view,
            target_format,
            target_w,
            target_h,
            &theme,
            &runtime,
            active_secs as f32,
        )
    }
}

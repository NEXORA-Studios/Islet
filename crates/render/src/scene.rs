//! GPU scene renderer: package shaders, noise/field texture upload, uniform packing and
//! offscreen rendering.

use std::borrow::Cow;
use std::collections::HashMap;
use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use islet_protocol::ThemeEngine;
use islet_scene_core::{Field, MorphField, PackageRuntime, ThemeRuntime};
use islet_theme_greenfield::GreenfieldRuntime;
use islet_theme_sunrise::SunriseRuntime;

use crate::gpu::{Gpu, RenderError};
use crate::sunrise_sim::SunriseExtras;

const NOISE_SIZE: u32 = 256;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SunriseUniforms {
    pub res: [f32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
    pub p2: [f32; 4],
    pub p3: [f32; 4],
    pub kayaks: [[f32; 4]; 4],
    pub ripples: [[f32; 4]; 6],
    pub birds: [[f32; 4]; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GreenfieldUniforms {
    pub res: [f32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
    pub p2: [f32; 4],
}

/// Uniform ABI for third-party `engine: "generic"` theme packages.
///
/// Parameter values are exposed in manifest order through `p1.xyz`, `p2`, `p3`, `p4`
/// (15 values; `p1`'s first slot is time in seconds).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GenericUniforms {
    pub res: [f32; 4],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
    pub p2: [f32; 4],
    pub p3: [f32; 4],
    pub p4: [f32; 4],
}

const BEACH_UNIFORM_SIZE: u64 = std::mem::size_of::<SunriseUniforms>() as u64;
const MEADOW_UNIFORM_SIZE: u64 = std::mem::size_of::<GreenfieldUniforms>() as u64;
const GENERIC_UNIFORM_SIZE: u64 = std::mem::size_of::<GenericUniforms>() as u64;

fn uniform_size(engine: ThemeEngine) -> u64 {
    match engine {
        ThemeEngine::Sunrise => BEACH_UNIFORM_SIZE,
        ThemeEngine::Greenfield => MEADOW_UNIFORM_SIZE,
        ThemeEngine::Generic => GENERIC_UNIFORM_SIZE,
    }
}

struct FieldTextures {
    gw: usize,
    gh: usize,
    from: wgpu::Texture,
    from_view: wgpu::TextureView,
    to: wgpu::Texture,
    to_view: wgpu::TextureView,
}

/// Identity and shader source for the package being rendered.
pub struct RenderTheme<'a> {
    pub id: &'a str,
    pub engine: ThemeEngine,
    pub shader: &'a str,
}

/// Runtime values needed by the renderer. Built-in engine themes keep their specialized
/// entity simulation; user packages use the generic runtime.
pub enum RenderRuntime<'a> {
    Sunrise(&'a SunriseRuntime, &'a SunriseExtras),
    Greenfield(&'a GreenfieldRuntime),
    Generic(&'a PackageRuntime),
}

impl RenderRuntime<'_> {
    fn viewport(&self) -> (f32, f32) {
        match self {
            Self::Sunrise(runtime, _) => {
                let vp = runtime.viewport();
                (vp.logical_w, vp.logical_h)
            }
            Self::Greenfield(runtime) => {
                let vp = runtime.viewport();
                (vp.logical_w, vp.logical_h)
            }
            Self::Generic(runtime) => {
                let vp = runtime.viewport();
                (vp.0, vp.1)
            }
        }
    }

    fn seed(&self) -> u32 {
        match self {
            Self::Sunrise(runtime, _) => runtime.seed(),
            Self::Greenfield(runtime) => runtime.seed(),
            Self::Generic(runtime) => runtime.seed(),
        }
    }

    fn morph(&self) -> &MorphField {
        match self {
            Self::Sunrise(runtime, _) => runtime.morph(),
            Self::Greenfield(runtime) => runtime.morph(),
            Self::Generic(runtime) => runtime.morph(),
        }
    }
}

/// GPU renderer holding shared bindings, per-theme pipelines and field/noise textures.
pub struct SceneRenderer {
    noise_texture: wgpu::Texture,
    noise_view: wgpu::TextureView,
    noise_seed: Option<u32>,
    sampler: wgpu::Sampler,
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<(String, wgpu::TextureFormat), wgpu::RenderPipeline>,
    uniform_buffers: HashMap<String, (u64, wgpu::Buffer)>,
    bind_groups: HashMap<String, wgpu::BindGroup>,
    fields: Option<FieldTextures>,
}

impl SceneRenderer {
    pub fn new(gpu: &Gpu) -> Result<Self, RenderError> {
        let noise_texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("islet-noise"),
            size: wgpu::Extent3d {
                width: NOISE_SIZE,
                height: NOISE_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let noise_view = noise_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("islet-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let bind_group_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("islet-scene-bgl"),
                    entries: &[
                        texture_entry(0),
                        texture_entry(1),
                        texture_entry(2),
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("islet-scene-layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });

        Ok(Self {
            noise_texture,
            noise_view,
            noise_seed: None,
            sampler,
            bind_group_layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            uniform_buffers: HashMap::new(),
            bind_groups: HashMap::new(),
            fields: None,
        })
    }

    fn ensure_noise(&mut self, gpu: &Gpu, seed: u32) -> Result<(), RenderError> {
        if self.noise_seed == Some(seed) {
            return Ok(());
        }
        let image = islet_scene_core::make_noise_image(seed);
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.noise_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &image.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(NOISE_SIZE * 4),
                rows_per_image: Some(NOISE_SIZE),
            },
            wgpu::Extent3d {
                width: NOISE_SIZE,
                height: NOISE_SIZE,
                depth_or_array_layers: 1,
            },
        );
        self.noise_seed = Some(seed);
        Ok(())
    }

    fn ensure_fields(&mut self, gpu: &Gpu, morph: &MorphField) -> Result<(), RenderError> {
        let from = morph.from_field();
        let to = morph.to_field();
        let (gw, gh) = from.grid_dims();
        let need_new = match &self.fields {
            Some(f) => f.gw != gw || f.gh != gh,
            None => true,
        };
        if need_new {
            let make = |label: &str| {
                let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: gw.max(1) as u32,
                        height: gh.max(1) as u32,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R16Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                (texture, view)
            };
            let (from_tex, from_view) = make("islet-field-from");
            let (to_tex, to_view) = make("islet-field-to");
            self.fields = Some(FieldTextures {
                gw,
                gh,
                from: from_tex,
                from_view,
                to: to_tex,
                to_view,
            });
            self.bind_groups.clear();
        }
        let (from_tex, to_tex) = {
            let f = self.fields.as_ref().expect("fields created");
            (f.from.clone(), f.to.clone())
        };
        self.upload_field(gpu, &from_tex, from)?;
        self.upload_field(gpu, &to_tex, to)?;
        Ok(())
    }

    fn upload_field(
        &self,
        gpu: &Gpu,
        texture: &wgpu::Texture,
        field: &Field,
    ) -> Result<(), RenderError> {
        let (gw, gh) = field.grid_dims();
        let row_bytes = gw * 2;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
        let padded = row_bytes.div_ceil(align) * align;
        let mut bytes = vec![0u8; padded * gh];
        for (row, values) in field.data().chunks(gw).enumerate() {
            let base = row * padded;
            for (col, &value) in values.iter().enumerate() {
                let half = f32_to_f16_bits(value);
                bytes[base + col * 2] = (half & 0xff) as u8;
                bytes[base + col * 2 + 1] = (half >> 8) as u8;
            }
        }
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded as u32),
                rows_per_image: Some(gh as u32),
            },
            wgpu::Extent3d {
                width: gw as u32,
                height: gh as u32,
                depth_or_array_layers: 1,
            },
        );
        Ok(())
    }

    fn ensure_uniform_buffer(&mut self, gpu: &Gpu, theme: &RenderTheme<'_>) -> wgpu::Buffer {
        let size = uniform_size(theme.engine);
        if let Some((existing_size, buffer)) = self.uniform_buffers.get(theme.id) {
            if *existing_size == size {
                return buffer.clone();
            }
        }
        self.bind_groups.remove(theme.id);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("islet-{}-uniforms", theme.id)),
            size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.uniform_buffers
            .insert(theme.id.to_string(), (size, buffer.clone()));
        buffer
    }

    fn ensure_bind(&mut self, gpu: &Gpu, theme: &RenderTheme<'_>) {
        let bind = {
            let fields = self.fields.as_ref().expect("fields uploaded before bind");
            let buffer = self
                .uniform_buffers
                .get(theme.id)
                .expect("uniform buffer created")
                .1
                .clone();
            let entries = [
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&self.noise_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&fields.from_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&fields.to_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buffer,
                        offset: 0,
                        size: NonZeroU64::new(uniform_size(theme.engine)),
                    }),
                },
            ];
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("islet-{}-bind", theme.id)),
                layout: &self.bind_group_layout,
                entries: &entries,
            })
        };
        self.bind_groups.insert(theme.id.to_string(), bind);
    }

    fn pipeline_for(
        &mut self,
        gpu: &Gpu,
        theme: &RenderTheme<'_>,
        format: wgpu::TextureFormat,
    ) -> (String, wgpu::TextureFormat) {
        let key = (theme.id.to_string(), format);
        if self.pipelines.contains_key(&key) {
            return key;
        }
        let label = format!("islet-{}-{}", theme.id, theme.engine.as_str());
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(&label),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(theme.shader)),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&label),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        self.pipelines.insert(key.clone(), pipeline);
        key
    }

    fn draw_fullscreen(
        &self,
        gpu: &Gpu,
        pipeline: &wgpu::RenderPipeline,
        bind: &wgpu::BindGroup,
        target_view: &wgpu::TextureView,
        label: &str,
    ) {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit(Some(encoder.finish()));
    }

    /// Render one package theme using its engine-specific uniform layout and shader.
    #[allow(clippy::too_many_arguments)]
    pub fn render_theme(
        &mut self,
        gpu: &Gpu,
        target_view: &wgpu::TextureView,
        target_format: wgpu::TextureFormat,
        target_w: u32,
        target_h: u32,
        theme: &RenderTheme<'_>,
        runtime: &RenderRuntime<'_>,
        time_secs: f32,
    ) -> Result<(), RenderError> {
        self.ensure_noise(gpu, runtime.seed())?;
        self.ensure_fields(gpu, runtime.morph())?;
        let _ = target_h;
        let (logical_w, _) = runtime.viewport();
        let scale = target_w as f32 / logical_w.max(1.0);
        let buffer = self.ensure_uniform_buffer(gpu, theme);

        match theme.engine {
            ThemeEngine::Sunrise => {
                let RenderRuntime::Sunrise(rt, extras) = runtime else {
                    return Err(RenderError::Surface(
                        "sunrise theme requires the sunrise runtime".into(),
                    ));
                };
                let uniforms = build_sunrise_uniforms(rt, extras, time_secs, scale);
                gpu.queue
                    .write_buffer(&buffer, 0, bytemuck::bytes_of(&uniforms));
            }
            ThemeEngine::Greenfield => {
                let RenderRuntime::Greenfield(rt) = runtime else {
                    return Err(RenderError::Surface(
                        "greenfield theme requires the greenfield runtime".into(),
                    ));
                };
                let uniforms = build_greenfield_uniforms(rt, time_secs, scale);
                gpu.queue
                    .write_buffer(&buffer, 0, bytemuck::bytes_of(&uniforms));
            }
            ThemeEngine::Generic => {
                let RenderRuntime::Generic(rt) = runtime else {
                    return Err(RenderError::Surface(
                        "generic theme requires the generic runtime".into(),
                    ));
                };
                let uniforms = build_generic_uniforms(rt, time_secs, scale);
                gpu.queue
                    .write_buffer(&buffer, 0, bytemuck::bytes_of(&uniforms));
            }
        }

        self.ensure_bind(gpu, theme);
        let key = self.pipeline_for(gpu, theme, target_format);
        let pipeline = self.pipelines.get(&key).expect("pipeline created");
        let bind = self.bind_groups.get(theme.id).expect("bind created");
        self.draw_fullscreen(
            gpu,
            pipeline,
            bind,
            target_view,
            &format!("islet-{}-pass", theme.id),
        );
        Ok(())
    }
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// Convert a finite f32 to IEEE-754 half (round-to-zero style approximation acceptable for
/// positive field distances).
pub fn f32_to_f16_bits(value: f32) -> u16 {
    let x = value.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let exp = ((x >> 23) & 0xff) as i32 - 112;
    let mant = x & 0x007f_ffff;
    if exp <= 0 {
        return sign;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    sign | ((exp as u16) << 10) | ((mant >> 13) as u16)
}

fn base_uniforms(
    viewport: (f32, f32),
    grid: (usize, usize),
    seed: u32,
    mix: f64,
) -> ([f32; 4], [f32; 4]) {
    let (gw, gh) = grid;
    let res = [viewport.0, viewport.1, gw as f32, gh as f32];
    let p0 = [0.0, seed as f32, 5.0, mix as f32];
    (res, p0)
}

fn build_sunrise_uniforms(
    runtime: &SunriseRuntime,
    extras: &SunriseExtras,
    time_secs: f32,
    scale: f32,
) -> SunriseUniforms {
    let vp = runtime.viewport();
    let (res, mut p0) = base_uniforms(
        (vp.logical_w, vp.logical_h),
        runtime.morph().to_field().grid_dims(),
        runtime.seed(),
        runtime.morph().mix(),
    );
    p0[0] = scale;
    let v = runtime.values();
    let get = |k: &str, d: f32| v.get(k).unwrap_or(d as f64) as f32;
    let sigma = get("sigma", 128.0);
    let shoal = get("shoal", 110.0);
    let shallow = get("shallow", 260.0);
    SunriseUniforms {
        res,
        p0,
        p1: [time_secs, 22.0, 120.0, shallow],
        p2: [shoal, 1.0, 1.6, sigma],
        p3: [70.0, 0.0, extras.kayak_n, extras.bird_n],
        kayaks: extras.kayaks,
        ripples: extras.ripples,
        birds: extras.birds,
    }
}

fn build_greenfield_uniforms(
    runtime: &GreenfieldRuntime,
    time_secs: f32,
    scale: f32,
) -> GreenfieldUniforms {
    let vp = runtime.viewport();
    let (res, mut p0) = base_uniforms(
        (vp.logical_w, vp.logical_h),
        runtime.morph().to_field().grid_dims(),
        runtime.seed(),
        runtime.morph().mix(),
    );
    p0[0] = scale;
    let v = runtime.values();
    let get = |k: &str, d: f32| v.get(k).unwrap_or(d as f64) as f32;
    let sigma = get("sigma", 72.0);
    let flow = get("flow", 1.0);
    let cover = get("cover", 0.3);
    let show_boy = if get("showBoy", 1.0) >= 0.5 { 1.0 } else { 0.0 };
    let show_cat = if get("showCat", 1.0) >= 0.5 { 1.0 } else { 0.0 };
    GreenfieldUniforms {
        res,
        p0,
        p1: [time_secs, flow, sigma, 10.0],
        p2: [cover, show_boy, show_cat, 0.0],
    }
}

fn build_generic_uniforms(runtime: &PackageRuntime, time_secs: f32, scale: f32) -> GenericUniforms {
    let vp = runtime.viewport();
    let (res, mut p0) = base_uniforms(
        (vp.0, vp.1),
        runtime.morph().to_field().grid_dims(),
        runtime.seed(),
        runtime.morph().mix(),
    );
    p0[0] = scale;
    let values = runtime.values();
    let mut params = [0.0f32; 15];
    for (index, spec) in runtime.meta().params().take(15).enumerate() {
        params[index] = values.get(spec.key).unwrap_or(spec.default_value()) as f32;
    }
    GenericUniforms {
        res,
        p0,
        p1: [time_secs, params[0], params[1], params[2]],
        p2: [params[3], params[4], params[5], params[6]],
        p3: [params[7], params[8], params[9], params[10]],
        p4: [params[11], params[12], params[13], params[14]],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_protocol::{IconRect, ThemeEvent};
    use islet_scene_core::ThemeRuntime;

    #[test]
    fn uniform_struct_sizes_are_stable() {
        assert_eq!(BEACH_UNIFORM_SIZE, 368);
        assert_eq!(MEADOW_UNIFORM_SIZE, 64);
        assert_eq!(GENERIC_UNIFORM_SIZE, 96);
    }

    #[test]
    fn half_float_conversion_basics() {
        assert_eq!(f32_to_f16_bits(0.0), 0);
        assert_eq!(f32_to_f16_bits(1.0), 0x3c00);
        assert_eq!(f32_to_f16_bits(2.0), 0x4000);
        assert_eq!(f32_to_f16_bits(-1.0), 0xbc00);
        assert_eq!(f32_to_f16_bits(65504.0), 0x7bff);
        let bits = f32_to_f16_bits(-129.6);
        assert_eq!(bits & 0x8000, 0x8000);
    }

    fn test_icons() -> Vec<IconRect> {
        (0..2)
            .map(|c| IconRect::new(80.0 + c as f32 * 90.0, 80.0, 76.0, 92.0))
            .collect()
    }

    #[test]
    fn sunrise_shader_renders_a_colourful_scene() {
        let Ok(gpu) = Gpu::headless() else {
            eprintln!("skipping GPU test: no adapter");
            return;
        };
        let mut renderer = SceneRenderer::new(&gpu).unwrap();
        let mut rt = SunriseRuntime::new(42);
        rt.apply(ThemeEvent::Resize {
            logical_w: 640,
            logical_h: 360,
            scale: 1.0,
        });
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: test_icons(),
        });
        rt.step(0.016, 3.0);
        let mut sim = crate::sunrise_sim::SunriseSim::new(42);
        for i in 0..60 {
            sim.step(&rt, 0.033, i as f64 * 0.033);
        }
        let extras = sim.extras(2.0);
        let target =
            crate::gpu::OffscreenTarget::new(&gpu, 640, 360, wgpu::TextureFormat::Rgba8Unorm);
        renderer
            .render_theme(
                &gpu,
                &target.view,
                target.format,
                target.width,
                target.height,
                &RenderTheme {
                    id: "sunrise",
                    engine: ThemeEngine::Sunrise,
                    shader: include_str!("../../../assets/themes/sunrise/shader.wgsl"),
                },
                &RenderRuntime::Sunrise(&rt, &extras),
                2.0,
            )
            .unwrap();
        let pixels = target.read_rgba(&gpu).unwrap();
        let mut sea_blue = 0usize;
        let mut sand_pale = 0usize;
        for px in pixels.as_chunks::<4>().0 {
            let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
            if b > r + 25 && g > r + 10 {
                sea_blue += 1;
            }
            if r > 190 && g > 170 && b > 150 {
                sand_pale += 1;
            }
        }
        assert!(sea_blue > 1000, "expected sea pixels, got {sea_blue}");
        assert!(
            sand_pale > 200,
            "expected sand/cloud pixels, got {sand_pale}"
        );
        assert_eq!(pixels.len(), 640 * 360 * 4);
    }

    #[test]
    fn greenfield_shader_renders_grass_clouds_and_actors() {
        let Ok(gpu) = Gpu::headless() else {
            eprintln!("skipping GPU test: no adapter");
            return;
        };
        let mut renderer = SceneRenderer::new(&gpu).unwrap();
        let mut rt = GreenfieldRuntime::new(7);
        rt.apply(ThemeEvent::Resize {
            logical_w: 640,
            logical_h: 360,
            scale: 1.0,
        });
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: test_icons(),
        });
        rt.step(0.016, 3.0);
        let target =
            crate::gpu::OffscreenTarget::new(&gpu, 640, 360, wgpu::TextureFormat::Rgba8Unorm);
        renderer
            .render_theme(
                &gpu,
                &target.view,
                target.format,
                target.width,
                target.height,
                &RenderTheme {
                    id: "greenfield",
                    engine: ThemeEngine::Greenfield,
                    shader: include_str!("../../../assets/themes/greenfield/shader.wgsl"),
                },
                &RenderRuntime::Greenfield(&rt),
                2.0,
            )
            .unwrap();
        let pixels = target.read_rgba(&gpu).unwrap();
        let mut green = 0usize;
        let mut pale = 0usize;
        let mut dark = 0usize;
        for px in pixels.as_chunks::<4>().0 {
            let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
            if g > r + 8 && g > b + 20 {
                green += 1;
            }
            if r > 200 && g > 200 && b > 200 {
                pale += 1;
            }
            if r < 80 && g < 80 && b < 80 {
                dark += 1;
            }
        }
        assert!(green > 5000, "expected grass pixels, got {green}");
        assert!(pale > 500, "expected cloud pixels, got {pale}");
        assert!(dark > 30, "expected cat/ink pixels, got {dark}");
    }

    #[test]
    fn sunrise_orientation_matches_top_left_logical_coordinates() {
        let Ok(gpu) = Gpu::headless() else {
            eprintln!("skipping GPU test: no adapter");
            return;
        };
        let mut renderer = SceneRenderer::new(&gpu).unwrap();
        let mut rt = SunriseRuntime::new(3);
        rt.apply(ThemeEvent::Resize {
            logical_w: 640,
            logical_h: 360,
            scale: 1.0,
        });
        // Single icon in the upper half (logical center y = 110).
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: vec![IconRect::new(282.0, 64.0, 76.0, 92.0)],
        });
        rt.step(0.016, 3.0);
        let extras = crate::sunrise_sim::SunriseExtras::default();
        let target =
            crate::gpu::OffscreenTarget::new(&gpu, 640, 360, wgpu::TextureFormat::Rgba8Unorm);
        renderer
            .render_theme(
                &gpu,
                &target.view,
                target.format,
                target.width,
                target.height,
                &RenderTheme {
                    id: "sunrise",
                    engine: ThemeEngine::Sunrise,
                    shader: include_str!("../../../assets/themes/sunrise/shader.wgsl"),
                },
                &RenderRuntime::Sunrise(&rt, &extras),
                2.0,
            )
            .unwrap();
        let pixels = target.read_rgba(&gpu).unwrap();
        let mut sum_y = 0.0f64;
        let mut count = 0u64;
        for y in 0..360usize {
            for x in 0..640usize {
                let idx = (y * 640 + x) * 4;
                let (r, g, b) = (
                    pixels[idx] as i32,
                    pixels[idx + 1] as i32,
                    pixels[idx + 2] as i32,
                );
                if r > 200 && g > 175 && b > 150 && (r - b) < 70 {
                    sum_y += y as f64;
                    count += 1;
                }
            }
        }
        assert!(count > 200, "expected sand pixels, got {count}");
        let centroid_y = sum_y / count as f64;
        assert!(
            centroid_y < 200.0,
            "upper icon should produce upper land; centroid y={centroid_y}"
        );
    }
}

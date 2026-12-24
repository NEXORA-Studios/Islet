//! Rendering support shared by all themes.
//!
//! This crate owns:
//! - [`gpu`]: wgpu device/queue setup and offscreen targets with RGBA readback
//! - [`scene`]: the fullscreen WGSL pipelines for sunrise and greenfield, field/noise uploads
//! - [`sunrise_sim`]: deterministic CPU simulation for kayaks, gulls and ripples
//! - resolution rules and shared WGSL utility snippets

pub mod gpu;
pub mod scene;
pub mod sunrise_sim;

pub use gpu::{Gpu, OffscreenTarget, RenderError};
pub use scene::{GenericUniforms, RenderRuntime, RenderTheme, SceneRenderer};
pub use sunrise_sim::{SunriseExtras, SunriseSim};

use islet_protocol::IconRect;

/// Shared WGSL utility snippets kept for future theme shaders.
pub const COMMON_WGSL: &str = r#"
const PI: f32 = 3.14159265358979323846;

fn ss(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

fn rotate(p: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec2<f32>(c * p.x - s * p.y, s * p.x + c * p.y);
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}
"#;

/// Pixel ratio used for the wallpaper surface: `min(scale_factor, 2.0)`.
pub fn wallpaper_render_scale(scale_factor: f64) -> f64 {
    let s = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    s.min(2.0)
}

/// Pixel ratio used for the settings preview.
pub const PREVIEW_RENDER_SCALE: f64 = 0.45;

/// Render target size in physical pixels for a logical viewport and render scale.
pub fn target_size(logical_w: u32, logical_h: u32, render_scale: f64) -> (u32, u32) {
    let scale = if render_scale.is_finite() && render_scale > 0.0 {
        render_scale
    } else {
        1.0
    };
    let w = ((logical_w as f64) * scale).round().max(1.0) as u32;
    let h = ((logical_h as f64) * scale).round().max(1.0) as u32;
    (w, h)
}

/// Pack icons into a contiguous `[cx, cy, hw, hh]` array for shader uploads.
pub fn pack_icon_rects(rects: &[IconRect], max_icons: usize) -> Vec<[f32; 4]> {
    let mut out = vec![[0.0; 4]; max_icons];
    for (slot, rect) in out.iter_mut().zip(rects.iter()) {
        let (cx, cy) = rect.center();
        *slot = [cx, cy, rect.w * 0.5, rect.h * 0.5];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_scale_rules() {
        assert_eq!(wallpaper_render_scale(1.0), 1.0);
        assert_eq!(wallpaper_render_scale(1.5), 1.5);
        assert_eq!(wallpaper_render_scale(2.0), 2.0);
        assert_eq!(wallpaper_render_scale(3.0), 2.0);
        assert_eq!(wallpaper_render_scale(f64::NAN), 1.0);
        assert_eq!(wallpaper_render_scale(0.0), 1.0);
        assert_eq!(PREVIEW_RENDER_SCALE, 0.45);
    }

    #[test]
    fn target_size_rounds_like_the_spec() {
        assert_eq!(target_size(1920, 1080, 1.0), (1920, 1080));
        assert_eq!(target_size(1920, 1080, 1.5), (2880, 1620));
        assert_eq!(target_size(1707, 1067, 1.5), (2561, 1601));
        assert_eq!(target_size(1280, 720, 0.45), (576, 324));
        assert_eq!(target_size(0, 0, 1.0), (1, 1));
        assert_eq!(target_size(800, 600, f64::NAN), (800, 600));
    }

    #[test]
    fn icon_packing_zero_pads_and_centers() {
        let packed = pack_icon_rects(&[IconRect::new(10.0, 20.0, 76.0, 92.0)], 3);
        assert_eq!(packed.len(), 3);
        assert_eq!(packed[0], [48.0, 66.0, 38.0, 46.0]);
        assert_eq!(packed[1], [0.0; 4]);
        assert_eq!(packed[2], [0.0; 4]);
        let many = pack_icon_rects(&[IconRect::new(0.0, 0.0, 1.0, 1.0); 5], 2);
        assert_eq!(many.len(), 2);
    }

    #[test]
    fn common_wgsl_contains_core_helpers() {
        for name in [
            "fn ss(",
            "fn hash12(",
            "fn hash22(",
            "fn rotate(",
            "fn smooth_min(",
        ] {
            assert!(COMMON_WGSL.contains(name), "missing {name}");
        }
    }
}

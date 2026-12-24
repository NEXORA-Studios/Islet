//! Application logo + native tray integration.
//!
//! The logo is authored as SVG and rasterized for the Linux StatusNotifierItem
//! pixmap protocol. Other platforms currently get a clear unavailable error;
//! their native tray backends can use the same SVG source.

use std::sync::Arc;

const LOGO_SVG: &str = include_str!("../../../assets/brand/islet.svg");

#[cfg(target_os = "linux")]
pub use islet_platform_linux::tray::{TrayAction, TrayHandle, TrayPixmap};

/// Render the brand SVG into the pixmap sizes tray hosts commonly request.
#[cfg(target_os = "linux")]
fn tray_pixmaps() -> Result<Vec<TrayPixmap>, String> {
    let tree = usvg::Tree::from_str(LOGO_SVG, &usvg::Options::default())
        .map_err(|e| format!("parse logo SVG: {e}"))?;
    let source_w = tree.size().width();
    let source_h = tree.size().height();
    let mut pixmaps = Vec::new();
    for size in [22u32, 32, 44, 64, 128] {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)
            .ok_or_else(|| format!("allocate {size}px tray pixmap"))?;
        let scale = (size as f32 / source_w).min(size as f32 / source_h);
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        // tiny-skia stores premultiplied RGBA; SNI expects non-premultiplied ARGB32.
        let mut argb = Vec::with_capacity((size * size * 4) as usize);
        for px in pixmap.data().as_chunks::<4>().0 {
            let a = px[3] as u32;
            if a == 0 {
                argb.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let r = (px[0] as u32 * 255 / a).min(255) as u8;
            let g = (px[1] as u32 * 255 / a).min(255) as u8;
            let b = (px[2] as u32 * 255 / a).min(255) as u8;
            argb.extend_from_slice(&[a as u8, r, g, b]);
        }
        pixmaps.push(TrayPixmap {
            width: size as i32,
            height: size as i32,
            argb,
        });
    }
    Ok(pixmaps)
}

/// Rasterize the brand SVG for the native window icon.
pub fn window_icon() -> Option<Arc<image::RgbaImage>> {
    let tree = usvg::Tree::from_str(LOGO_SVG, &usvg::Options::default()).ok()?;
    let size = 256u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let source_w = tree.size().width();
    let source_h = tree.size().height();
    let scale = (size as f32 / source_w).min(size as f32 / source_h);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut rgba = pixmap.data().to_vec();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a == 0 {
            continue;
        }
        for channel in &mut px[..3] {
            *channel = ((*channel as u32 * 255 / a).min(255)) as u8;
        }
    }
    image::RgbaImage::from_raw(size, size, rgba).map(Arc::new)
}

#[cfg(target_os = "linux")]
pub fn start(title: &str, open_label: &str, quit_label: &str) -> Result<TrayHandle, String> {
    islet_platform_linux::tray::start(title, open_label, quit_label, tray_pixmaps()?)
}

#[cfg(not(target_os = "linux"))]
pub fn start(_title: &str, _open_label: &str, _quit_label: &str) -> Result<(), String> {
    Err("native tray icon is not implemented on this platform yet".to_string())
}

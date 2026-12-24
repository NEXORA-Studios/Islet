//! Privacy-preserving share support.
//!
//! Sharing never reads real desktop icons, file names or pixels. This crate owns the
//! deterministic sample-icon model, output size rules, timestamped file names and color
//! conversion helpers. GPU readback and H.264/MP4 encoding are added with the renderer
//! milestone.

use islet_scene_core::rng::hash_unit;

pub const VIDEO_DURATION_SECS: f64 = 12.0;
pub const VIDEO_FPS: u32 = 30;
/// Upper bound for the number of pixels in an exported clip (~2 megapixels).
pub const VIDEO_TARGET_PIXELS: f64 = 2_000_000.0;
pub const THUMBNAIL_WIDTH: u32 = 520;

/// Snapshot export (PNG) or clip export (MP4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareKind {
    Image,
    Video,
}

impl ShareKind {
    pub const fn extension(self) -> &'static str {
        match self {
            ShareKind::Image => "png",
            ShareKind::Video => "mp4",
        }
    }

    pub const fn mime(self) -> &'static str {
        match self {
            ShareKind::Image => "image/png",
            ShareKind::Video => "video/mp4",
        }
    }
}

/// Final full-size snapshot dimensions (logical size x min(scale_factor, 2)).
pub fn snapshot_dimensions(logical_w: u32, logical_h: u32, scale_factor: f64) -> (u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor.min(2.0)
    } else {
        1.0
    };
    let w = ((logical_w as f64) * scale).round().max(1.0) as u32;
    let h = ((logical_h as f64) * scale).round().max(1.0) as u32;
    (w, h)
}

/// Thumbnail dimensions for a canvas of `src_w x src_h`, preserving the aspect ratio.
pub fn thumbnail_dimensions(src_w: u32, src_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 {
        return (THUMBNAIL_WIDTH, 1);
    }
    let h = ((src_h as f64 * THUMBNAIL_WIDTH as f64) / src_w as f64)
        .round()
        .max(1.0) as u32;
    (THUMBNAIL_WIDTH, h)
}

/// Video output dimensions: even width/height, aspect preserved, at most ~2 megapixels.
///
/// The scale factor is capped by the display DPI scale (matching snapshot behavior), so a
/// 1x display is not upscaled beyond its logical size.
pub fn video_dimensions(
    logical_w: u32,
    logical_h: u32,
    scale_factor: f64,
    max_pixels: f64,
) -> (u32, u32) {
    let w = logical_w.max(1) as f64;
    let h = logical_h.max(1) as f64;
    let dpr = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let max_pixels = if max_pixels.is_finite() && max_pixels >= 4.0 {
        max_pixels
    } else {
        VIDEO_TARGET_PIXELS
    };
    let scale = dpr.min((max_pixels / (w * h)).sqrt());
    let even = |v: f64| -> u32 {
        let rounded = (v / 2.0).round().max(1.0) as u32;
        rounded * 2
    };
    (even(w * scale), even(h * scale))
}

/// Which sample glyph is drawn over one icon position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleGlyphKind {
    Folder,
    Document,
    Image,
    App,
}

impl SampleGlyphKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            SampleGlyphKind::Folder => "folder",
            SampleGlyphKind::Document => "document",
            SampleGlyphKind::Image => "image",
            SampleGlyphKind::App => "app",
        }
    }
}

/// New-design palette for the privacy sample icons (independent from the original assets).
pub const SAMPLE_BADGES: [[u8; 3]; 5] = [
    [43, 108, 212],
    [29, 125, 69],
    [200, 55, 44],
    [216, 111, 42],
    [122, 63, 196],
];

pub const SAMPLE_APPS: [[u8; 3]; 4] = [
    [41, 163, 232],
    [155, 93, 229],
    [32, 192, 143],
    [255, 122, 89],
];

/// Deterministic description of the synthetic icon drawn at a logical icon position.
/// The values depend only on the rounded position, never on real icon content or names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleOverlay {
    pub kind: SampleGlyphKind,
    pub badge: usize,
    pub app_style: usize,
    pub label_lines: usize,
    pub label_widths: [f32; 2],
}

const SALT_KIND: u32 = 101;
const SALT_BADGE: u32 = 102;
const SALT_APP: u32 = 103;
const SALT_LINES: u32 = 109;
const SALT_L1: u32 = 110;
const SALT_L2: u32 = 111;

pub fn sample_overlay(icon_x: f32, icon_y: f32) -> SampleOverlay {
    let xi = icon_x.round() as i32;
    let yi = icon_y.round() as i32;
    let kind_u = hash_unit(xi, yi, SALT_KIND);
    let kind = if kind_u < 0.36 {
        SampleGlyphKind::Folder
    } else if kind_u < 0.76 {
        SampleGlyphKind::Document
    } else if kind_u < 0.90 {
        SampleGlyphKind::Image
    } else {
        SampleGlyphKind::App
    };
    let badge = (hash_unit(xi, yi, SALT_BADGE) * SAMPLE_BADGES.len() as f32) as usize;
    let app_style = (hash_unit(xi, yi, SALT_APP) * SAMPLE_APPS.len() as f32) as usize;
    let lines = if hash_unit(xi, yi, SALT_LINES) < 0.45 {
        2
    } else {
        1
    };
    let l1 = 0.50 + 0.42 * hash_unit(xi, yi, SALT_L1);
    let l2 = 0.30 + 0.35 * hash_unit(xi, yi, SALT_L2);
    SampleOverlay {
        kind,
        badge: badge.min(SAMPLE_BADGES.len() - 1),
        app_style: app_style.min(SAMPLE_APPS.len() - 1),
        label_lines: lines,
        label_widths: [l1, l2],
    }
}

/// Format a Unix timestamp (UTC) as `yyyyMMdd-HHmmss` without external date crates.
pub fn format_timestamp_utc(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let rem = unix_secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Default output file name: `<product>-<yyyyMMdd-HHmmss>.<ext>`.
pub fn default_file_name(product_dir: &str, kind: ShareKind, unix_secs: i64) -> String {
    let product = if product_dir.trim().is_empty() {
        "Islet"
    } else {
        product_dir.trim()
    };
    format!(
        "{}-{}.{}",
        product,
        format_timestamp_utc(unix_secs),
        kind.extension()
    )
}

/// BT.709 limited-range RGB -> YUV conversion for a single pixel (Y in 16..=235).
pub fn rgb_to_yuv_limited_bt709(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let y = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
    let cb = (bf - y) / 1.8556;
    let cr = (rf - y) / 1.5748;
    let y8 = (16.0 + 219.0 * y).clamp(16.0, 235.0).round() as u8;
    let cb8 = (128.0 + 224.0 * cb).clamp(16.0, 240.0).round() as u8;
    let cr8 = (128.0 + 224.0 * cr).clamp(16.0, 240.0).round() as u8;
    (y8, cb8, cr8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_and_thumbnail_dimensions() {
        assert_eq!(snapshot_dimensions(1920, 1080, 1.0), (1920, 1080));
        assert_eq!(snapshot_dimensions(1920, 1080, 1.5), (2880, 1620));
        assert_eq!(snapshot_dimensions(1707, 1067, 1.5), (2561, 1601));
        assert_eq!(snapshot_dimensions(1280, 720, 3.0), (2560, 1440));
        assert_eq!(snapshot_dimensions(800, 600, 0.0), (800, 600));
        assert_eq!(thumbnail_dimensions(1920, 1080), (520, 293));
        assert_eq!(thumbnail_dimensions(1920, 1200), (520, 325));
        assert_eq!(thumbnail_dimensions(0, 0), (520, 1));
    }

    #[test]
    fn video_dimensions_are_even_and_within_budget() {
        let (w, h) = video_dimensions(1920, 1080, 1.0, VIDEO_TARGET_PIXELS);
        let base_pixels = w as f64 * h as f64;
        assert!((1_900_000.0..=VIDEO_TARGET_PIXELS * 1.03).contains(&base_pixels));
        assert!((w as f64 / h as f64 - 16.0 / 9.0).abs() < 0.01);
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
        let (w, h) = video_dimensions(1920, 1080, 2.0, VIDEO_TARGET_PIXELS);
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
        let pixels = w as f64 * h as f64;
        assert!(pixels <= VIDEO_TARGET_PIXELS * 1.03, "pixels {pixels}");
        assert!((w as f64 / h as f64 - 16.0 / 9.0).abs() < 0.01);
        let (w, h) = video_dimensions(1280, 720, 2.0, VIDEO_TARGET_PIXELS);
        let pixels = w as f64 * h as f64;
        assert!(pixels <= VIDEO_TARGET_PIXELS * 1.03);
        assert!(pixels > 1_800_000.0, "pixels {pixels}");
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
        let tiny = video_dimensions(1, 1, 1.0, VIDEO_TARGET_PIXELS);
        assert!(tiny.0 >= 2 && tiny.1 >= 2);
        assert_eq!(tiny.0 % 2, 0);
    }

    #[test]
    fn sample_overlays_are_deterministic_and_position_only() {
        let a = sample_overlay(123.4, 567.8);
        let b = sample_overlay(123.2, 567.6);
        assert_eq!(a, b);
        assert_ne!(a, sample_overlay(124.0, 567.0));
        assert!((0..SAMPLE_BADGES.len()).contains(&a.badge));
        assert!((0..SAMPLE_APPS.len()).contains(&a.app_style));
        assert!((1..=2).contains(&a.label_lines));
        assert!((0.5..=0.92).contains(&a.label_widths[0]));
        assert!((0.3..=0.65).contains(&a.label_widths[1]));
    }

    #[test]
    fn sample_glyph_distribution_is_in_expected_ranges() {
        let mut folder = 0;
        let mut document = 0;
        let mut image = 0;
        let mut app = 0;
        let mut two_lines = 0;
        let total = 2000;
        for y in 0..40 {
            for x in 0..50 {
                let o = sample_overlay(x as f32 * 97.0 + 13.0, y as f32 * 113.0 + 7.0);
                match o.kind {
                    SampleGlyphKind::Folder => folder += 1,
                    SampleGlyphKind::Document => document += 1,
                    SampleGlyphKind::Image => image += 1,
                    SampleGlyphKind::App => app += 1,
                }
                if o.label_lines == 2 {
                    two_lines += 1;
                }
            }
        }
        let pct = |n: usize| n as f64 / total as f64;
        assert!((pct(folder) - 0.36).abs() < 0.04, "folder {}", pct(folder));
        assert!((pct(document) - 0.40).abs() < 0.04, "doc {}", pct(document));
        assert!((pct(image) - 0.14).abs() < 0.03, "image {}", pct(image));
        assert!((pct(app) - 0.10).abs() < 0.03, "app {}", pct(app));
        assert!(
            (pct(two_lines) - 0.45).abs() < 0.04,
            "lines {}",
            pct(two_lines)
        );
    }

    #[test]
    fn timestamps_and_file_names() {
        assert_eq!(format_timestamp_utc(0), "19700101-000000");
        assert_eq!(format_timestamp_utc(1_700_000_000), "20231114-221320");
        assert_eq!(format_timestamp_utc(951_782_400), "20000229-000000");
        assert_eq!(
            default_file_name("Islet", ShareKind::Image, 1_700_000_000),
            "Islet-20231114-221320.png"
        );
        assert_eq!(
            default_file_name("Islet", ShareKind::Video, 0),
            "Islet-19700101-000000.mp4"
        );
        assert_eq!(ShareKind::Image.mime(), "image/png");
        assert_eq!(ShareKind::Video.mime(), "video/mp4");
        assert_eq!(VIDEO_DURATION_SECS, 12.0);
        assert_eq!(VIDEO_FPS, 30);
    }

    #[test]
    fn limited_range_yuv_bounds() {
        let (y, _, _) = rgb_to_yuv_limited_bt709(0, 0, 0);
        assert_eq!(y, 16);
        let (y, _, _) = rgb_to_yuv_limited_bt709(255, 255, 255);
        assert_eq!(y, 235);
        let (_y, cb, cr) = rgb_to_yuv_limited_bt709(255, 255, 255);
        assert_eq!((cb, cr), (128, 128));
        for r in [0u8, 64, 128, 255] {
            for g in [0u8, 33, 200, 255] {
                for b in [0u8, 99, 255] {
                    let (y, cb, cr) = rgb_to_yuv_limited_bt709(r, g, b);
                    assert!((16..=235).contains(&y));
                    assert!((16..=240).contains(&cb));
                    assert!((16..=240).contains(&cr));
                }
            }
        }
    }
}

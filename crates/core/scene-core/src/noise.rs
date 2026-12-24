//! Value noise, fBm, tileable variants and the 256x256 RGBA noise texture.

use crate::rng::hash_lattice;

#[inline]
fn fade(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Smooth value noise in `[0, 1)`.
pub fn vnoise(x: f64, y: f64, salt: u32) -> f64 {
    let ix = x.floor();
    let iy = y.floor();
    let fx = x - ix;
    let fy = y - iy;
    let ux = fade(fx);
    let uy = fade(fy);
    let x0 = ix as i64;
    let y0 = iy as i64;
    let a = hash_lattice(x0, y0, salt);
    let b = hash_lattice(x0 + 1, y0, salt);
    let c = hash_lattice(x0, y0 + 1, salt);
    let d = hash_lattice(x0 + 1, y0 + 1, salt);
    let top = a + (b - a) * ux;
    let bottom = c + (d - c) * ux;
    top + (bottom - top) * uy
}

/// 4-octave fBm used for domain warping and large-scale scene masks.
pub fn fbm(x: f64, y: f64, salt: u32) -> f64 {
    let mut amplitude = 0.5;
    let mut sum = 0.0;
    let mut x = x;
    let mut y = y;
    for i in 0..4 {
        sum += amplitude * vnoise(x, y, salt.wrapping_add((i as u32) * 7));
        x = x * 2.03 + 17.1;
        y = y * 2.03 + 17.1;
        amplitude *= 0.5;
    }
    sum
}

#[inline]
fn wrap_mod(value: i64, period: i64) -> i64 {
    ((value % period) + period) % period
}

/// Value noise that repeats with periods `(period_x, period_y)` in lattice cells.
pub fn tile_noise(x: f64, y: f64, period_x: i64, period_y: i64, salt: u32) -> f64 {
    debug_assert!(period_x > 0 && period_y > 0);
    let ix = x.floor();
    let iy = y.floor();
    let fx = x - ix;
    let fy = y - iy;
    let ux = fade(fx);
    let uy = fade(fy);
    let x0 = wrap_mod(ix as i64, period_x);
    let x1 = wrap_mod(ix as i64 + 1, period_x);
    let y0 = wrap_mod(iy as i64, period_y);
    let y1 = wrap_mod(iy as i64 + 1, period_y);
    let a = hash_lattice(x0, y0, salt);
    let b = hash_lattice(x1, y0, salt);
    let c = hash_lattice(x0, y1, salt);
    let d = hash_lattice(x1, y1, salt);
    let top = a + (b - a) * ux;
    let bottom = c + (d - c) * ux;
    top + (bottom - top) * uy
}

/// Tileable fBm over normalized texture coordinates `[0, 1)`.
pub fn tile_fbm(u: f64, v: f64, periods: &[i64], salt: u32) -> f64 {
    let mut sum = 0.0;
    let mut weight = 0.5;
    let mut total = 0.0;
    for (i, &period) in periods.iter().enumerate() {
        let s = salt.wrapping_add((i as u32) * 13);
        sum += weight * tile_noise(u * period as f64, v * period as f64, period, period, s);
        total += weight;
        weight *= 0.5;
    }
    sum / total
}

/// The tileable 256x256 RGBA8 noise texture uploaded by the renderer.
#[derive(Clone, Debug)]
pub struct NoiseImage {
    pub size: usize,
    pub data: Vec<u8>,
}

impl NoiseImage {
    pub fn width(&self) -> u32 {
        self.size as u32
    }

    pub fn height(&self) -> u32 {
        self.size as u32
    }
}

const CHANNEL_PERIODS: [&[i64]; 4] = [
    &[8, 16, 32, 64],
    &[8, 16, 32, 64],
    &[8, 16, 32],
    &[16, 32, 64, 128],
];

/// Build the deterministic noise image for `seed`.
pub fn make_noise_image(seed: u32) -> NoiseImage {
    const S: usize = 256;
    let mut data = vec![0u8; S * S * 4];
    let seed_salt = seed.wrapping_mul(2_654_435_761);
    for y in 0..S {
        let v = y as f64 / S as f64;
        for x in 0..S {
            let u = x as f64 / S as f64;
            let base = (y * S + x) * 4;
            for channel in 0..4 {
                let salt = seed_salt
                    .wrapping_add(100)
                    .wrapping_add((channel as u32) * 50);
                let n = tile_fbm(u, v, CHANNEL_PERIODS[channel], salt);
                let mapped = ((n - 0.5) * 1.9 + 0.5).clamp(0.0, 1.0);
                data[base + channel] = (mapped * 255.0).round() as u8;
            }
        }
    }
    NoiseImage { size: S, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_noise_and_fbm_are_deterministic_and_bounded() {
        let a = vnoise(1.25, 3.75, 42);
        assert_eq!(a, vnoise(1.25, 3.75, 42));
        assert!((0.0..=1.0).contains(&a));
        for i in 0..200 {
            let x = i as f64 * 0.173;
            let y = i as f64 * 0.091;
            let f = fbm(x, y, 5);
            assert!((0.0..=1.0).contains(&f), "fbm out of range: {f}");
        }
        assert_ne!(vnoise(1.25, 3.75, 42), vnoise(1.25, 3.75, 43));
    }

    #[test]
    fn tile_noise_wraps_without_a_seam() {
        let period = 8i64;
        let eps = 1e-6;
        for y in [0.0, 1.3, 3.7, 6.2] {
            let left = tile_noise(eps, y, period, period, 9);
            let right = tile_noise(period as f64 - eps, y, period, period, 9);
            assert!((left - right).abs() < 1e-3, "x seam: {left} vs {right}");
        }
        for x in [0.0, 2.1, 5.5] {
            let top = tile_noise(x, eps, period, period, 9);
            let bottom = tile_noise(x, period as f64 - eps, period, period, 9);
            assert!((top - bottom).abs() < 1e-3, "y seam: {top} vs {bottom}");
        }
        // Continuity across the wrap boundary (no jump beyond normal slope).
        let near_wrap = tile_noise(period as f64 - 0.01, 2.2, period, period, 9);
        let wrapped = tile_noise(0.01, 2.2, period, period, 9);
        let inside = tile_noise(0.01, 2.2, period, period, 9);
        assert!((near_wrap - wrapped).abs() < 0.08);
        assert!((wrapped - inside).abs() < 1e-12);
    }

    #[test]
    fn noise_image_is_tileable_mapped_and_seeded() {
        let img = make_noise_image(7);
        assert_eq!(img.size, 256);
        assert_eq!(img.data.len(), 256 * 256 * 4);
        for channel in 0..4 {
            let mut sum = 0.0f64;
            let mut min = 255u8;
            let mut max = 0u8;
            for idx in 0..(256 * 256) {
                let v = img.data[idx * 4 + channel];
                sum += v as f64;
                min = min.min(v);
                max = max.max(v);
            }
            let mean = sum / (256.0 * 256.0);
            assert!(
                (0.35 * 255.0..0.65 * 255.0).contains(&mean),
                "channel {channel} mean {mean}"
            );
            assert!(
                min < 60 && max > 195,
                "channel {channel} range {min}..{max}"
            );
        }
        // Adjacent pixels across the horizontal texture seam stay continuous.
        let mut max_seam_jump = 0i32;
        let mut max_inner_jump = 0i32;
        for y in 0..256 {
            let a = img.data[(y * 256 + 255) * 4] as i32;
            let b = img.data[(y * 256) * 4] as i32;
            max_seam_jump = max_seam_jump.max((a - b).abs());
            let c = img.data[(y * 256 + 127) * 4] as i32;
            let d = img.data[(y * 256 + 128) * 4] as i32;
            max_inner_jump = max_inner_jump.max((c - d).abs());
        }
        assert!(
            max_seam_jump <= max_inner_jump + 8,
            "seam {max_seam_jump} vs inner {max_inner_jump}"
        );
        let other = make_noise_image(8);
        assert_ne!(img.data, other.data);
        assert_eq!(img.data, make_noise_image(7).data);
    }
}

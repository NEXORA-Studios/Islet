//! CPU signed-distance field around desktop icon rectangles and its cross-fade.

use islet_protocol::IconRect;

use crate::noise::fbm;

/// Grid step in logical pixels.
pub const FIELD_STEP: f32 = 5.0;
/// Default morph duration when icons move (milliseconds).
pub const MORPH_MS: f64 = 1800.0;
/// Opening morph duration when icons first appear (milliseconds).
pub const MORPH_OPENING_MS: f64 = 2600.0;

const WARP_FREQUENCY: f64 = 0.0028;
const WARP_BIAS: f64 = 0.47;
const FAR_LOG: f32 = -30.0;

struct Warp {
    wx: Vec<f32>,
    wy: Vec<f32>,
}

fn build_warp(gw: usize, gh: usize, seed: u32) -> Warp {
    let mut wx = vec![0.0f32; gw * gh];
    let mut wy = vec![0.0f32; gw * gh];
    let salt_x = seed.wrapping_mul(0x9E37_79B1) ^ 0x1357_2468;
    let salt_y = seed.wrapping_mul(0x85EB_CA77) ^ 0x2468_1357;
    for gy in 0..gh {
        for gx in 0..gw {
            let idx = gy * gw + gx;
            let x = gx as f64 * FIELD_STEP as f64;
            let y = gy as f64 * FIELD_STEP as f64;
            wx[idx] = (fbm(x * WARP_FREQUENCY, y * WARP_FREQUENCY, salt_x) - WARP_BIAS) as f32;
            wy[idx] = (fbm(x * WARP_FREQUENCY, y * WARP_FREQUENCY, salt_y) - WARP_BIAS) as f32;
        }
    }
    Warp { wx, wy }
}

/// A sampled signed-distance field. `s < 0` is inside land/cloud, `s > 0` is open sea/sky.
#[derive(Clone, Debug)]
pub struct Field {
    gw: usize,
    gh: usize,
    logical_w: f32,
    logical_h: f32,
    data: Vec<f32>,
}

impl Field {
    pub fn grid_dims(&self) -> (usize, usize) {
        (self.gw, self.gh)
    }

    pub fn logical_size(&self) -> (f32, f32) {
        (self.logical_w, self.logical_h)
    }

    pub fn data(&self) -> &[f32] {
        &self.data
    }

    pub fn is_empty(&self) -> bool {
        self.gw == 0 || self.gh == 0
    }

    /// Bilinear sample in logical pixels, clamped to the grid.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        if self.is_empty() {
            return f32::INFINITY;
        }
        let last_x = (self.gw as f32 - 1.001).max(0.0);
        let last_y = (self.gh as f32 - 1.001).max(0.0);
        let fx = (x / FIELD_STEP).clamp(0.0, last_x);
        let fy = (y / FIELD_STEP).clamp(0.0, last_y);
        let ix = fx.floor() as usize;
        let iy = fy.floor() as usize;
        let tx = fx - ix as f32;
        let ty = fy - iy as f32;
        let i = iy * self.gw + ix;
        let top = self.data[i] * (1.0 - tx) + self.data[i + 1] * tx;
        let bottom = self.data[i + self.gw] * (1.0 - tx) + self.data[i + self.gw + 1] * tx;
        top * (1.0 - ty) + bottom * ty
    }

    /// Element-wise blend used when a new morph interrupts an active one.
    fn blend_to(&self, other: &Field, t: f32) -> Field {
        let n = self.data.len().min(other.data.len());
        let mut data = Vec::with_capacity(n);
        for i in 0..n {
            data.push(self.data[i] * (1.0 - t) + other.data[i] * t);
        }
        Field {
            gw: self.gw,
            gh: self.gh,
            logical_w: self.logical_w,
            logical_h: self.logical_h,
            data,
        }
    }
}

/// Compute the icon field for `rects` in a logical viewport of `logical_w x logical_h`.
pub fn compute_field(
    rects: &[IconRect],
    sigma: f32,
    warp: f32,
    logical_w: f32,
    logical_h: f32,
    seed: u32,
) -> Field {
    let step = FIELD_STEP;
    let gw = ((logical_w / step).ceil() as usize).max(1) + 2;
    let gh = ((logical_h / step).ceil() as usize).max(1) + 2;
    let sigma = sigma.max(1.0);
    let warp = warp.max(0.0);
    let total = gw * gh;

    let mut f1 = vec![0.0f32; total];
    if !rects.is_empty() && sigma > 0.0 {
        let warped = build_warp(gw, gh, seed);
        let wa = warp * 2.2;
        let inv_sigma2 = 1.0 / (sigma * sigma);
        for rect in rects {
            let hw = (rect.w * 0.5 - 4.0).max(0.0);
            let hh = (rect.h * 0.5 - 2.0).max(0.0);
            let chw = hw * 0.5;
            let chh = hh * 0.5;
            let (cx, cy) = rect.center();
            let range = 5.5 * sigma + hw.max(hh) * 0.5 + warp * 1.1;
            let gx0 = (((cx - range) / step).floor() as i64).clamp(0, (gw - 1) as i64) as usize;
            let gx1 = (((cx + range) / step).ceil() as i64).clamp(0, (gw - 1) as i64) as usize;
            let gy0 = (((cy - range) / step).floor() as i64).clamp(0, (gh - 1) as i64) as usize;
            let gy1 = (((cy + range) / step).ceil() as i64).clamp(0, (gh - 1) as i64) as usize;
            for gy in gy0..=gy1 {
                for gx in gx0..=gx1 {
                    let idx = gy * gw + gx;
                    let qx = gx as f32 * step + warped.wx[idx] * wa;
                    let qy = gy as f32 * step + warped.wy[idx] * wa;
                    let dx = ((qx - cx).abs() - chw).max(0.0);
                    let dy = ((qy - cy).abs() - chh).max(0.0);
                    f1[idx] += (-(dx * dx + dy * dy) * inv_sigma2).exp();
                }
            }
        }
    }

    let c0 = (-(0.35f32).ln()).sqrt();
    let f_min = FAR_LOG.exp();
    let mut data = vec![0.0f32; total];
    for (out, &f) in data.iter_mut().zip(f1.iter()) {
        let g = f.max(f_min).ln().max(FAR_LOG);
        *out = sigma * ((-g).max(0.0).sqrt() - c0) - 0.6 * sigma * g.max(0.0);
    }

    Field {
        gw,
        gh,
        logical_w,
        logical_h,
        data,
    }
}

#[inline]
fn ease_in_out_quad(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

/// Holds two fields and interpolates between them at a given active time.
#[derive(Clone, Debug)]
pub struct MorphField {
    from: Field,
    to: Field,
    start_active: f64,
    duration: f64,
    mix: f64,
}

impl MorphField {
    /// Create a field that is already settled.
    pub fn settled(field: Field) -> Self {
        Self {
            from: field.clone(),
            to: field,
            start_active: 0.0,
            duration: 0.0,
            mix: 1.0,
        }
    }

    pub fn mix(&self) -> f64 {
        self.mix
    }

    pub fn from_field(&self) -> &Field {
        &self.from
    }

    pub fn to_field(&self) -> &Field {
        &self.to
    }

    pub fn is_morphing(&self) -> bool {
        self.mix < 1.0
    }

    /// Replace both fields immediately (parameter/seed/size refresh).
    pub fn set_instant(&mut self, field: Field, active_secs: f64) {
        self.from = field.clone();
        self.to = field;
        self.start_active = active_secs;
        self.duration = 0.0;
        self.mix = 1.0;
    }

    /// Start a cross-fade from the current interpolated field to `field`.
    /// Interrupting an active morph is continuous: the current blended field becomes `from`.
    pub fn morph_to(&mut self, field: Field, active_secs: f64, duration_ms: f64) {
        if duration_ms <= 0.0 {
            self.set_instant(field, active_secs);
            return;
        }
        let current = if self.mix >= 1.0 {
            self.to.clone()
        } else {
            self.from.blend_to(&self.to, self.mix as f32)
        };
        self.from = current;
        self.to = field;
        self.start_active = active_secs;
        self.duration = duration_ms / 1000.0;
        self.mix = 0.0;
    }

    /// Advance the cross-fade to `active_secs`.
    pub fn update(&mut self, active_secs: f64) {
        if self.duration <= 0.0 {
            self.mix = 1.0;
            return;
        }
        let progress = (active_secs - self.start_active) / self.duration;
        self.mix = ease_in_out_quad(progress);
    }

    pub fn sample(&self, x: f32, y: f32) -> f32 {
        if self.mix >= 1.0 {
            self.to.sample(x, y)
        } else if self.mix <= 0.0 {
            self.from.sample(x, y)
        } else {
            let a = self.from.sample(x, y);
            let b = self.to.sample(x, y);
            a + (b - a) * self.mix as f32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(cx: f32, cy: f32) -> IconRect {
        IconRect::new(cx - 38.0, cy - 46.0, 76.0, 92.0)
    }

    #[test]
    fn single_icon_center_and_far_field() {
        let sigma = 85.0;
        let field = compute_field(&[icon(138.0, 146.0)], sigma, 0.0, 800.0, 600.0, 1);
        let center = field.sample(138.0, 146.0);
        let expected = -(-(0.35f32).ln()).sqrt() * sigma; // -c0 * sigma, c0 = sqrt(-ln 0.35) ≈ 1.0246
        assert!(
            (center - expected).abs() < 0.05 * sigma,
            "center {center}, expected ~{expected}"
        );
        let near = field.sample(300.0, 146.0);
        let far = field.sample(700.0, 146.0);
        assert!(near > 0.0, "near should be sea/outside: {near}");
        assert!(
            far > near,
            "field should grow away from icons: {far} vs {near}"
        );
        // Empty field is deep open water everywhere.
        let empty = compute_field(&[], sigma, 0.0, 800.0, 600.0, 1);
        let e = empty.sample(400.0, 300.0);
        // Far from every icon the log-sum saturates at ln(exp(-30)) = -30, giving
        // s = (sqrt(30) - c0) * sigma ≈ 4.4526 * sigma.
        let expected_far = ((30.0f32).sqrt() - (-(0.35f32).ln()).sqrt()) * sigma;
        assert!(
            (e - expected_far).abs() < 0.05 * sigma,
            "empty field {e} vs expected {expected_far}"
        );
        assert!(empty.data().iter().all(|&v| v > 0.0));
    }

    #[test]
    fn sigma_expands_field_and_warp_changes_shape() {
        let rect = icon(300.0, 300.0);
        let small = compute_field(&[rect], 40.0, 0.0, 800.0, 600.0, 3);
        let large = compute_field(&[rect], 120.0, 0.0, 800.0, 600.0, 3);
        assert!(small.sample(300.0, 300.0).abs() < large.sample(300.0, 300.0).abs());
        // Find the approximate shoreline along +x: where s crosses zero.
        let boundary = |f: &Field| {
            let mut x = 300.0;
            while f.sample(x, 300.0) < 0.0 && x < 799.0 {
                x += 1.0;
            }
            x
        };
        assert!(boundary(&large) > boundary(&small));
        let straight = compute_field(&[rect], 85.0, 0.0, 800.0, 600.0, 3);
        let warped = compute_field(&[rect], 85.0, 80.0, 800.0, 600.0, 3);
        let diff: f32 = straight
            .data()
            .iter()
            .zip(warped.data().iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(
            diff > 10.0,
            "warp should distort the field, max diff {diff}"
        );
        // warp=0 produces a symmetric field around the icon center.
        assert!((straight.sample(500.0, 300.0) - straight.sample(100.0 + 0.0, 300.0)).abs() < 1.0);
    }

    #[test]
    fn nearby_icons_merge_into_one_landmass() {
        let sigma = 85.0;
        let close = compute_field(
            &[icon(300.0, 300.0), icon(390.0, 300.0)],
            sigma,
            0.0,
            800.0,
            600.0,
            9,
        );
        let mid = close.sample(345.0, 300.0);
        assert!(mid < 0.0, "icons at 90px should merge with sigma 85: {mid}");
        let far = compute_field(
            &[icon(100.0, 300.0), icon(700.0, 300.0)],
            sigma,
            0.0,
            900.0,
            600.0,
            9,
        );
        assert!(
            far.sample(400.0, 300.0) > 0.0,
            "icons at 600px should stay separate"
        );
    }

    #[test]
    fn field_is_deterministic_and_seed_dependent() {
        let rects = [icon(200.0, 200.0), icon(500.0, 350.0)];
        let a = compute_field(&rects, 72.0, 34.0, 800.0, 600.0, 42);
        let b = compute_field(&rects, 72.0, 34.0, 800.0, 600.0, 42);
        let c = compute_field(&rects, 72.0, 34.0, 800.0, 600.0, 43);
        assert_eq!(a.data(), b.data());
        assert_ne!(a.data(), c.data());
    }

    #[test]
    fn morph_eases_and_reaches_target() {
        let old = compute_field(&[icon(200.0, 300.0)], 85.0, 0.0, 800.0, 600.0, 1);
        let new = compute_field(&[icon(500.0, 300.0)], 85.0, 0.0, 800.0, 600.0, 1);
        let mut morph = MorphField::settled(old.clone());
        morph.morph_to(new.clone(), 10.0, MORPH_MS);
        assert_eq!(morph.mix(), 0.0);
        morph.update(10.0);
        assert!((morph.sample(500.0, 300.0) - old.sample(500.0, 300.0)).abs() < 1e-5);
        morph.update(10.9);
        assert!(
            (morph.mix() - 0.5).abs() < 1e-9,
            "midpoint mix {}",
            morph.mix()
        );
        let mid = morph.sample(420.0, 120.0);
        let expected = old.sample(420.0, 120.0) * 0.5 + new.sample(420.0, 120.0) * 0.5;
        assert!((mid - expected).abs() < 1e-4);
        morph.update(11.8);
        assert!((morph.mix() - 1.0).abs() < 1e-9);
        assert!((morph.sample(500.0, 300.0) - new.sample(500.0, 300.0)).abs() < 1e-5);
        // Past the end stays settled.
        morph.update(50.0);
        assert!((morph.mix() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn interrupted_morph_is_continuous() {
        let a = compute_field(&[icon(150.0, 300.0)], 80.0, 10.0, 800.0, 600.0, 2);
        let b = compute_field(&[icon(400.0, 300.0)], 80.0, 10.0, 800.0, 600.0, 2);
        let c = compute_field(&[icon(600.0, 300.0)], 80.0, 10.0, 800.0, 600.0, 2);
        let mut morph = MorphField::settled(a);
        morph.morph_to(b, 0.0, MORPH_MS);
        morph.update(0.9); // mix = 0.5
        let before = morph.sample(420.0, 140.0);
        morph.morph_to(c, 0.9, MORPH_MS);
        let after = morph.sample(420.0, 140.0);
        assert!(
            (before - after).abs() < 1e-4,
            "interrupt jumped: {before} -> {after}"
        );
        assert_eq!(morph.mix(), 0.0);
        morph.update(0.9 + 0.9);
        assert!((morph.mix() - 0.5).abs() < 1e-9);
        morph.update(0.9 + 1.8);
        assert!((morph.mix() - 1.0).abs() < 1e-9);
    }
}

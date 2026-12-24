//! Deterministic, platform-independent random primitives.

/// Small, fast SplitMix64 generator. Every scene element gets its own instance derived
/// from the theme seed so instances never share mutable RNG state.
#[derive(Clone, Debug)]
pub struct Rng64 {
    state: u64,
}

impl Rng64 {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
        }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// Uniform in `[0, 1)`.
    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / (1u64 << 53) as f64)
    }

    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        self.next_f64() as f32
    }

    /// Uniform in `[min, max)`.
    #[inline]
    pub fn range_f64(&mut self, min: f64, max: f64) -> f64 {
        min + (max - min) * self.next_f64()
    }

    #[inline]
    pub fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }

    /// Uniform integer in `0..upper` (returns 0 when `upper == 0`).
    pub fn range_usize(&mut self, upper: usize) -> usize {
        if upper == 0 {
            0
        } else {
            (self.next_u64() % upper as u64) as usize
        }
    }

    /// True with probability `p` (clamped to `[0, 1]`).
    pub fn chance(&mut self, p: f64) -> bool {
        self.next_f64() < p.clamp(0.0, 1.0)
    }
}

/// Integer lattice hash with three salt bits mixed in. Output is well distributed across
/// all bits of the input coordinates.
#[inline]
pub fn hash_u32(x: i32, y: i32, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^ (h >> 16)
}

/// Hash returning a value in `[0, 1)`.
#[inline]
pub fn hash_unit(x: i32, y: i32, salt: u32) -> f32 {
    (hash_u32(x, y, salt) >> 8) as f32 * (1.0 / 16_777_216.0)
}

#[inline]
pub(crate) fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// 64-bit lattice hash for noise functions.
#[inline]
pub(crate) fn hash_lattice(x: i64, y: i64, salt: u32) -> f64 {
    let mut h = (x as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93)
        ^ (y as u64).wrapping_mul(0xA076_1D64_78BD_642F)
        ^ (salt as u64).wrapping_mul(0xE703_7ED1_A0B4_28DB);
    h = mix64(h);
    (h >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_deterministic_and_bounded() {
        let mut a = Rng64::new(12345);
        let mut b = Rng64::new(12345);
        let seq_a: Vec<u64> = (0..8).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..8).map(|_| b.next_u64()).collect();
        assert_eq!(seq_a, seq_b);
        let mut c = Rng64::new(12346);
        assert_ne!(seq_a[0], c.next_u64());
        let mut r = Rng64::new(7);
        for _ in 0..1000 {
            let v = r.next_f64();
            assert!((0.0..1.0).contains(&v));
            let x = r.range_f32(-2.0, 3.0);
            assert!((-2.0..3.0).contains(&x));
            assert!(r.range_usize(5) < 5);
        }
    }

    #[test]
    fn coordinate_hash_is_deterministic_and_decorrelated() {
        assert_eq!(hash_u32(10, 20, 3), hash_u32(10, 20, 3));
        assert_ne!(hash_u32(10, 20, 3), hash_u32(11, 20, 3));
        assert_ne!(hash_u32(10, 20, 3), hash_u32(10, 20, 4));
        // Adjacent coordinates along a row must not form a regular pattern.
        let row: Vec<u32> = (0..32).map(|x| hash_u32(x, 0, 0)).collect();
        let mean = row.iter().map(|&v| v as f64 / u32::MAX as f64).sum::<f64>() / row.len() as f64;
        assert!((0.35..0.65).contains(&mean), "mean was {mean}");
        for x in 0..32 {
            assert!((0.0..=1.0).contains(&hash_unit(x, 0, 9)));
        }
    }
}

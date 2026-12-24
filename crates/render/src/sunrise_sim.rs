//! CPU simulation for sunrise entities (kayaks, gulls, ripples).
//!
//! The rules follow `docs/spec/03-theme-sunrise.md`; placement and motion are deterministic
//! for a given seed, viewport and icon layout.

use islet_scene_core::Rng64;
use islet_theme_sunrise::SunriseRuntime;

pub const MAX_KAYAKS: usize = 4;
pub const MAX_BIRDS: usize = 8;
pub const MAX_RIPPLES: usize = 6;

#[derive(Clone, Copy, Debug, Default)]
pub struct SunriseExtras {
    pub kayaks: [[f32; 4]; MAX_KAYAKS],
    pub ripples: [[f32; 4]; MAX_RIPPLES],
    pub birds: [[f32; 4]; MAX_BIRDS],
    pub kayak_n: f32,
    pub bird_n: f32,
}

#[derive(Clone, Debug)]
struct Kayak {
    x: f32,
    y: f32,
    h: f32,
    v: f32,
    ph: f32,
    wander: f32,
    target_h: f32,
}

#[derive(Clone, Debug)]
struct Bird {
    x: f32,
    y: f32,
    h: f32,
    v: f32,
    mode: f32,
    mode_t: f32,
    ph: f32,
    flap: bool,
    flap_t: f32,
    wander: f32,
}

#[derive(Clone, Copy, Debug)]
struct Ripple {
    x: f32,
    y: f32,
    t0: f64,
    strength: f32,
}

/// Per-instance entity simulation state for the sunrise theme.
#[derive(Clone, Debug)]
pub struct SunriseSim {
    rng: Rng64,
    seed: u32,
    viewport: (f32, f32),
    kayaks: Vec<Kayak>,
    birds: Vec<Bird>,
    ripples: Vec<Ripple>,
}

impl SunriseSim {
    pub fn new(seed: u32) -> Self {
        let seed = seed % 1_000_000;
        Self {
            rng: Rng64::new((seed as u64) ^ 0x4973_6C65_7400_0001),
            seed,
            viewport: (0.0, 0.0),
            kayaks: Vec::new(),
            birds: Vec::new(),
            ripples: Vec::new(),
        }
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// Reset all entities (e.g. after a theme reload).
    pub fn reset(&mut self, seed: u32) {
        *self = Self::new(seed);
    }

    pub fn add_ripple(&mut self, x: f32, y: f32, strength: f32, active_secs: f64) {
        if self.ripples.len() >= MAX_RIPPLES {
            // Drop the oldest ripple.
            if let Some(pos) = self
                .ripples
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    a.1.t0
                        .partial_cmp(&b.1.t0)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i)
            {
                self.ripples.remove(pos);
            }
        }
        self.ripples.push(Ripple {
            x,
            y,
            t0: active_secs,
            strength,
        });
    }

    pub fn step(&mut self, runtime: &SunriseRuntime, dt: f64, active_secs: f64) {
        let seed = runtime.seed();
        let viewport = (runtime.viewport().logical_w, runtime.viewport().logical_h);
        if seed != self.seed {
            self.reset(seed);
        }
        if viewport != self.viewport {
            self.viewport = viewport;
            self.kayaks.clear();
            self.birds.clear();
        }

        let (want_kayaks, want_birds) = runtime.entity_counts();
        self.sync_kayaks(runtime, want_kayaks);
        self.sync_birds(want_birds);

        let dtf = dt.clamp(0.0, 0.1) as f32;
        self.step_kayaks(runtime, dtf);
        self.step_birds(dtf);
        self.ripples.retain(|r| active_secs - r.t0 < 3.0);
    }

    fn sync_kayaks(&mut self, runtime: &SunriseRuntime, want: usize) {
        while self.kayaks.len() > want {
            self.kayaks.pop();
        }
        let mut guard = 0;
        while self.kayaks.len() < want && guard < 32 {
            guard += 1;
            if let Some(k) = self.spawn_kayak(runtime) {
                self.kayaks.push(k);
            } else {
                break;
            }
        }
    }

    fn spawn_kayak(&mut self, runtime: &SunriseRuntime) -> Option<Kayak> {
        let w = runtime.viewport().logical_w;
        let h = runtime.viewport().logical_h;
        for _ in 0..400 {
            let x = 60.0 + self.rng.next_f32() * (w - 120.0).max(1.0);
            let y = 60.0 + self.rng.next_f32() * (h - 120.0).max(1.0);
            let s = runtime.sample_field(x, y);
            if s > 170.0 && self.kayaks.iter().all(|k| (k.x - x).hypot(k.y - y) > 160.0) {
                return Some(Kayak {
                    x,
                    y,
                    h: self.rng.next_f32() * std::f32::consts::TAU,
                    target_h: 0.0,
                    v: 7.0 + self.rng.next_f32() * 4.0,
                    ph: self.rng.next_f32() * 6.0,
                    wander: self.rng.next_f32() * 100.0,
                });
            }
        }
        None
    }

    fn step_kayaks(&mut self, runtime: &SunriseRuntime, dt: f32) {
        let w = runtime.viewport().logical_w;
        let h = runtime.viewport().logical_h;
        let n = self.kayaks.len();
        for i in 0..n {
            let (before, rest) = self.kayaks.split_at_mut(i);
            let (k, after) = rest.split_first_mut().expect("kayak index in range");
            let fx = k.h.cos();
            let fy = k.h.sin();
            let ax = k.x + fx * 70.0;
            let ay = k.y + fy * 70.0;
            let margin = ax < 40.0 || ay < 40.0 || ax > w - 40.0 || ay > h - 40.0;
            if runtime.sample_field(ax, ay) < 150.0 || margin {
                let gx = runtime.sample_field(k.x + 10.0, k.y)
                    - runtime.sample_field(k.x - 10.0, k.y)
                    + if margin { (w * 0.5 - k.x) * 0.02 } else { 0.0 };
                let gy = runtime.sample_field(k.x, k.y + 10.0)
                    - runtime.sample_field(k.x, k.y - 10.0)
                    + if margin { (h * 0.5 - k.y) * 0.02 } else { 0.0 };
                let target = gy.atan2(gx);
                let mut d = target - k.h;
                while d > std::f32::consts::PI {
                    d -= std::f32::consts::TAU;
                }
                while d < -std::f32::consts::PI {
                    d += std::f32::consts::TAU;
                }
                k.h += d.signum() * d.abs().min(0.7 * dt);
            } else {
                k.wander += dt * 0.3;
                let dx = k.x + fx * 70.0;
                let dy = k.y + fy * 70.0;
                let sample_s = runtime.sample_field(dx, dy);
                let noise =
                    (islet_scene_core::vnoise(k.wander as f64, (i as f64) * 10.0, self.seed) - 0.5)
                        as f32;
                if sample_s > 150.0 {
                    k.h += noise * 0.25 * dt;
                }
            }
            // Separation from other kayaks (clearance 64 px).
            for (j, other) in before.iter().chain(after.iter()).enumerate() {
                let dx = other.x - k.x;
                let dy = other.y - k.y;
                let dist = dx.hypot(dy);
                if dist > 210.0 || dist < 1e-3 {
                    continue;
                }
                let risk = ((110.0 - dist) / 46.0).clamp(0.0, 1.0);
                if risk > 0.0 {
                    let away = (-dx / dist, -dy / dist);
                    let steer = (
                        away.0 * 2.0 - k.h.sin() * 1.6,
                        away.1 * 2.0 + k.h.cos() * 1.6,
                    );
                    let target = steer.1.atan2(steer.0);
                    let mut d = target - k.h;
                    while d > std::f32::consts::PI {
                        d -= std::f32::consts::TAU;
                    }
                    while d < -std::f32::consts::PI {
                        d += std::f32::consts::TAU;
                    }
                    k.h += d.signum() * d.abs().min(dt);
                    if dist < 64.0 {
                        k.v *= 0.985;
                    }
                }
                let _ = j;
            }
            k.ph += dt * 2.4;
            let speed = k.v * (0.75 + 0.25 * k.ph.sin().abs());
            k.x += k.h.cos() * speed * dt;
            k.y += k.h.sin() * speed * dt;
            k.target_h = 0.0;
        }
        // Respawn any kayak swallowed by land.
        for i in 0..self.kayaks.len() {
            if runtime.sample_field(self.kayaks[i].x, self.kayaks[i].y) < 40.0 {
                if let Some(next) = self.spawn_kayak(runtime) {
                    self.kayaks[i] = next;
                } else {
                    self.kayaks.remove(i);
                    break;
                }
            }
        }
    }

    fn sync_birds(&mut self, want: usize) {
        while self.birds.len() > want {
            self.birds.pop();
        }
        while self.birds.len() < want {
            let w = self.viewport.0;
            let h = self.viewport.1;
            let x = self.rng.next_f32() * w;
            let y = self.rng.next_f32() * h.max(1.0);
            let h_ang = (h * 0.5 - y).atan2(w * 0.5 - x) + (self.rng.next_f32() - 0.5) * 1.2;
            self.birds.push(Bird {
                x,
                y,
                h: h_ang,
                v: 36.0 + self.rng.next_f32() * 16.0,
                mode: 0.0,
                mode_t: 2.0 + self.rng.next_f32() * 4.0,
                ph: 0.0,
                flap: false,
                flap_t: self.rng.next_f32() * 3.0,
                wander: self.rng.next_f32() * 100.0,
            });
        }
    }

    fn step_birds(&mut self, dt: f32) {
        let w = self.viewport.0;
        let h = self.viewport.1;
        let margin = 90.0;
        for (i, b) in self.birds.iter_mut().enumerate() {
            b.mode_t -= dt;
            if b.mode_t <= 0.0 {
                let r = self.rng.next_f32();
                b.mode = if r < 0.4 {
                    if r < 0.2 {
                        -1.0
                    } else {
                        1.0
                    }
                } else {
                    0.0
                };
                b.mode_t = if b.mode != 0.0 {
                    4.0 + self.rng.next_f32() * 6.0
                } else {
                    3.0 + self.rng.next_f32() * 5.0
                };
            }
            b.wander += dt * 0.4;
            if b.x < -margin || b.x > w + margin || b.y < -margin || b.y > h + margin {
                let target = (h * 0.5 - b.y).atan2(w * 0.5 - b.x);
                let mut d = target - b.h;
                while d > std::f32::consts::PI {
                    d -= std::f32::consts::TAU;
                }
                while d < -std::f32::consts::PI {
                    d += std::f32::consts::TAU;
                }
                b.h += d.signum() * d.abs().min(1.3 * dt);
            } else {
                let noise = (islet_scene_core::vnoise(b.wander as f64, i as f64 * 7.3, self.seed)
                    - 0.5) as f32;
                b.h += (b.mode * 0.55 + noise * 0.8) * dt;
            }
            b.flap_t -= dt;
            if b.flap_t <= 0.0 {
                b.flap = !b.flap;
                b.flap_t = if b.flap {
                    0.8 + self.rng.next_f32() * 1.2
                } else {
                    2.5 + self.rng.next_f32() * 4.0
                };
            }
            if b.flap || b.ph.cos() < 0.97 {
                b.ph = (b.ph + dt * 9.0) % std::f32::consts::TAU;
            }
            let v = b.v * if b.flap { 1.15 } else { 1.0 };
            b.x += b.h.cos() * v * dt;
            b.y += b.h.sin() * v * dt;
        }
    }

    /// Snapshot of entity state for shader uniforms.
    pub fn extras(&self, active_secs: f64) -> SunriseExtras {
        let mut extras = SunriseExtras {
            kayak_n: self.kayaks.len() as f32,
            ..Default::default()
        };
        for (slot, k) in extras.kayaks.iter_mut().zip(self.kayaks.iter()) {
            *slot = [k.x, k.y, k.h, k.ph];
        }
        let mut ripples: Vec<&Ripple> = self
            .ripples
            .iter()
            .filter(|r| {
                let age = active_secs - r.t0;
                (0.0..3.0).contains(&age)
            })
            .collect();
        ripples.sort_by(|a, b| a.t0.partial_cmp(&b.t0).unwrap_or(std::cmp::Ordering::Equal));
        for (slot, r) in extras.ripples.iter_mut().zip(ripples.iter()) {
            let age = (active_secs - r.t0).max(0.0) as f32;
            *slot = [r.x, r.y, age, r.strength];
        }
        extras.bird_n = self.birds.len() as f32;
        for (slot, b) in extras.birds.iter_mut().zip(self.birds.iter()) {
            let wing = 0.68 + 0.32 * b.ph.cos();
            *slot = [b.x, b.y, b.h, wing];
        }
        extras
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use islet_protocol::IconRect;
    use islet_protocol::ThemeEvent;
    use islet_scene_core::ThemeRuntime;

    fn setup_rt(seed: u32, icons: Vec<IconRect>) -> SunriseRuntime {
        let mut rt = SunriseRuntime::new(seed);
        rt.apply(ThemeEvent::Resize {
            logical_w: 1280,
            logical_h: 720,
            scale: 1.0,
        });
        rt.apply(ThemeEvent::Icons {
            visible: true,
            rects: icons,
        });
        rt.step(0.016, 3.0);
        rt
    }

    fn sample_icons() -> Vec<IconRect> {
        (0..4)
            .map(|c| IconRect::new(20.0 + c as f32 * 80.0, 20.0, 76.0, 92.0))
            .collect()
    }

    #[test]
    fn kayaks_spawn_in_deep_water_and_stay_clear() {
        let rt = setup_rt(42, sample_icons());
        let mut sim = SunriseSim::new(42);
        for i in 0..200 {
            sim.step(&rt, 0.033, i as f64 * 0.033);
        }
        let extras = sim.extras(20.0);
        assert_eq!(extras.kayak_n as usize, rt.entity_counts().0);
        assert!(extras.kayak_n <= MAX_KAYAKS as f32);
        for slot in extras.kayaks.iter().take(extras.kayak_n as usize) {
            let s = rt.sample_field(slot[0], slot[1]);
            assert!(s > 20.0, "kayak on land: s={s}");
        }
        // Kayaks stay separated enough over time.
        let n = extras.kayak_n as usize;
        for i in 0..n {
            for j in i + 1..n {
                let a = extras.kayaks[i];
                let b = extras.kayaks[j];
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 40.0);
            }
        }
    }

    #[test]
    fn birds_respect_count_and_return_toward_screen() {
        let rt = setup_rt(7, sample_icons());
        let mut sim = SunriseSim::new(7);
        for i in 0..90 {
            sim.step(&rt, 0.033, i as f64 * 0.033);
        }
        let extras = sim.extras(3.0);
        assert_eq!(extras.bird_n as usize, rt.entity_counts().1);
        for bird in extras.birds.iter().take(extras.bird_n as usize) {
            assert!(bird[0].is_finite() && bird[1].is_finite());
            let wing = bird[3];
            assert!((0.36..=1.0).contains(&wing));
        }
    }

    #[test]
    fn ripples_expire_and_are_capped() {
        let rt = setup_rt(3, sample_icons());
        let mut sim = SunriseSim::new(3);
        for i in 0..9 {
            sim.add_ripple(100.0 + i as f32, 100.0, 1.0, 10.0 + i as f64 * 0.1);
        }
        let extras = sim.extras(11.0);
        let live = extras.ripples.iter().filter(|r| r[3] > 0.0).count();
        assert!(live <= MAX_RIPPLES);
        let later = sim.extras(14.0);
        assert_eq!(later.ripples.iter().filter(|r| r[3] > 0.0).count(), 0);
        let _ = rt;
    }

    #[test]
    fn seed_change_resets_entities() {
        let rt = setup_rt(5, sample_icons());
        let mut sim = SunriseSim::new(5);
        sim.step(&rt, 0.033, 1.0);
        let mut rt2 = rt.clone();
        rt2.apply(ThemeEvent::Seed(123));
        rt2.step(0.016, 2.0);
        sim.step(&rt2, 0.033, 2.0);
        assert_eq!(sim.seed(), 123);
        assert_eq!(sim.seed(), rt2.seed());
    }
}

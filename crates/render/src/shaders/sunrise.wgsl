// Islet sunrise theme ("Sunrise") — fullscreen fragment shader.
// Newly written for the Rust/wgpu renderer from docs/spec/03-theme-sunrise.md.

struct Uniforms {
    res: vec4<f32>,          // logical_w, logical_h, grid_w, grid_h
    p0: vec4<f32>,           // scale, seed, step, mix
    p1: vec4<f32>,           // time, speed, runup, shallow
    p2: vec4<f32>,           // shoal, grain, wave, sigma
    p3: vec4<f32>,           // spacing, debug, kayak_n, bird_n
    kayaks: array<vec4<f32>, 4>,
    ripples: array<vec4<f32>, 6>,
    birds: array<vec4<f32>, 8>,
};

@group(0) @binding(0) var t_noise: texture_2d<f32>;
@group(0) @binding(1) var t_from: texture_2d<f32>;
@group(0) @binding(2) var t_to: texture_2d<f32>;
@group(0) @binding(3) var s_linear: sampler;
@group(0) @binding(4) var<uniform> u: Uniforms;

const SEA0 = vec3<f32>(0.75, 0.94, 0.88);
const SEA1 = vec3<f32>(0.48, 0.88, 0.85);
const SEA2 = vec3<f32>(0.16, 0.77, 0.82);
const SEA3 = vec3<f32>(0.04, 0.67, 0.80);
const SEA4 = vec3<f32>(0.01, 0.57, 0.74);
const SAND0 = vec3<f32>(0.98, 0.94, 0.89);
const SAND1 = vec3<f32>(0.92, 0.86, 0.85);
const SAND2 = vec3<f32>(0.83, 0.77, 0.80);
const SAND3 = vec3<f32>(0.72, 0.68, 0.76);
const WETSAND = vec3<f32>(0.94, 0.87, 0.73);
const FOAM = vec3<f32>(0.99, 0.995, 0.985);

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

fn modf(x: f32, y: f32) -> f32 {
    return x - floor(x / y) * y;
}

fn N(p: vec2<f32>, scale: f32) -> vec4<f32> {
    let uv = p / scale + vec2<f32>(u.p0.y * 0.013, u.p0.y * 0.007);
    return textureSampleLevel(t_noise, s_linear, uv, 0.0);
}

fn field_at(p: vec2<f32>) -> f32 {
    let uv = clamp((p / u.p0.z + 0.5) / u.res.zw, vec2<f32>(0.0), vec2<f32>(1.0));
    let a = textureSampleLevel(t_from, s_linear, uv, 0.0).r;
    let b = textureSampleLevel(t_to, s_linear, uv, 0.0).r;
    return mix(a, b, u.p0.w);
}

fn sea_ramp(v: f32) -> vec3<f32> {
    let x = clamp(v, 0.0, 1.0) * 4.0;
    if (x < 1.0) { return mix(SEA0, SEA1, x); }
    if (x < 2.0) { return mix(SEA1, SEA2, x - 1.0); }
    if (x < 3.0) { return mix(SEA2, SEA3, x - 2.0); }
    return mix(SEA3, SEA4, x - 3.0);
}

fn sand_ramp(v: f32) -> vec3<f32> {
    let x = clamp(v, 0.0, 1.0) * 3.0;
    if (x < 1.0) { return mix(SAND0, SAND1, x); }
    if (x < 2.0) { return mix(SAND1, SAND2, x - 1.0); }
    return mix(SAND2, SAND3, x - 2.0);
}

fn worley(p: vec2<f32>) -> vec2<f32> {
    let i = floor(p);
    let f = fract(p);
    var d1 = 8.0;
    var d2 = 8.0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            let g = vec2<f32>(f32(x), f32(y));
            let c = i + g;
            let r = g + vec2<f32>(hash12(c + vec2<f32>(u.p0.y)), hash12(c + vec2<f32>(u.p0.y + 17.3))) * 0.8 + 0.1 - f;
            let d = dot(r, r);
            if (d < d1) { d2 = d1; d1 = d; } else if (d < d2) { d2 = d; }
        }
    }
    return vec2<f32>(sqrt(d1), sqrt(d2));
}

fn seg_sd(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-5), 0.0, 1.0);
    return length(pa - ba * h);
}

fn hull_sd(q: vec2<f32>) -> f32 {
    let t = clamp(q.x / 22.0, -1.0, 1.0);
    let w = 5.4 * (1.0 - t * t);
    return max(abs(q.y) - w, abs(q.x) - 22.0);
}

fn paddle_sd(q: vec2<f32>, ph: f32) -> vec2<f32> {
    let a = 1.5708 + sin(ph) * 0.55;
    let dir = vec2<f32>(cos(a), sin(a));
    let c = vec2<f32>(0.5, 0.0);
    let shaft = seg_sd(q, c - dir * 13.0, c + dir * 13.0) - 0.7;
    let l1 = rotate(q - (c + dir * 13.5), -a);
    let l2 = rotate(q - (c - dir * 13.5), -a);
    let b1 = length(l1 / vec2<f32>(3.6, 1.6)) - 1.0;
    let b2 = length(l2 / vec2<f32>(3.6, 1.6)) - 1.0;
    return vec2<f32>(shaft, min(b1, b2) * 1.6);
}

fn gull_sd(q: vec2<f32>, span: f32) -> vec3<f32> {
    let body = (length((q - vec2<f32>(0.8, 0.0)) / vec2<f32>(6.2, 1.9)) - 1.0) * 1.9;
    let tail = max(abs(q.y) - 1.4 - (-q.x - 4.0) * 0.25, max(-q.x - 8.5, q.x + 4.0));
    let y = abs(q.y);
    let reach = 15.0 * span;
    let uu = clamp((y - 1.0) / max(reach, 0.01), 0.0, 1.0);
    let lead = 1.0 + 1.3 * sin(uu * 3.14159) - 4.0 * uu * uu;
    let chord = mix(4.4, 1.3, uu);
    let wing = max(max(q.x - lead, lead - chord - q.x), y - reach - 1.0);
    return vec3<f32>(min(body, tail), wing, uu);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    return vec4<f32>(pos[vi], 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let scale = u.p0.x;
    let p = frag.xy / scale;
    let t = u.p1.x;
    let speed = u.p1.y;
    let runup = u.p1.z;
    let shallow = u.p1.w;
    let shoal = u.p2.x;
    let grain = u.p2.y;
    let wave = u.p2.z;
    let sigma = u.p2.w;
    let spacing = u.p3.x;
    let debug = u.p3.y;
    let kayak_n = u.p3.z;
    let bird_n = u.p3.w;

    let gp = floor(frag.xy * 0.78);
    let g1 = hash12(gp + 0.5);
    let g2 = hash12(gp + 7.3);

    let s0 = field_at(p);
    let s = s0 + (N(p, 700.0).r - 0.5) * 10.0;

    // Wave energy: only open water produces waves.
    let grad = vec2<f32>(dpdx(s0), dpdy(s0));
    var nrm = vec2<f32>(0.0, 1.0);
    if (length(grad) > 1e-4) {
        nrm = normalize(grad);
    }
    let s_in = field_at(p - nrm * 45.0);
    let s_out = field_at(p + nrm * 70.0);
    let energy = mix(ss(2.0, -18.0, s_in), 1.0, ss(15.0, 40.0, s)) * ss(25.0, 70.0, s_out);

    var shore_e = 0.0;
    var s_w = s;
    if (s < 4.0 && s > -sigma * 0.78 - 12.0) {
        let f_r = field_at(p + vec2<f32>(10.0, 0.0));
        let f_l = field_at(p - vec2<f32>(10.0, 0.0));
        let f_d = field_at(p + vec2<f32>(0.0, 10.0));
        let f_u = field_at(p - vec2<f32>(0.0, 10.0));
        let g10 = vec2<f32>(f_r - f_l, f_d - f_u);
        var n10 = nrm;
        if (length(g10) > 1e-3) {
            n10 = normalize(g10);
        }
        let sp = p - n10 * s0;
        let e_in = field_at(sp - n10 * 45.0);
        let e_out = field_at(sp + n10 * 70.0);
        shore_e = ss(2.0, -18.0, e_in) * ss(25.0, 70.0, e_out);
        s_w = mix(s, (f_r + f_l + f_d + f_u) * 0.25 + (s - s0), ss(-2.0, -16.0, s));
    }

    let along = N(p, 4200.0).b * 1.2;
    let u_phase = t * speed / spacing + along;
    let fu = modf(u_phase, 1.0);
    let cyc = floor(u_phase);

    var col = vec3<f32>(0.0);

    if (s > 2.0) {
        // ---------------- sea ----------------
        let depth = pow(clamp((s - shoal * 0.45) / (shallow * 1.3), 0.0, 1.0), 0.62);
        col = sea_ramp(depth + (g1 - 0.5) * 0.09 * grain);

        let drift = vec2<f32>(t * 2.2, t * 0.9);
        col *= 1.0 + (N(p + drift * 4.0, 1600.0).r - 0.5) * 0.07 * ss(0.0, shoal + 40.0, s);

        // Glitter: two rotated cell layers clustered by a large-scale mask.
        let deep_k = ss(shallow * 0.35, shallow * 1.1, s);
        let glitter = ss(0.32, 0.72, N(p + drift * 3.0, 520.0).g) * deep_k;
        var spark = 0.0;
        for (var layer = 0; layer < 2; layer = layer + 1) {
            let fl = f32(layer);
            let cs = select(23.0, 37.0, layer == 0);
            let ang = select(-1.13, 0.62, layer == 0);
            let q = rotate(p, ang) / cs + vec2<f32>(fl * 17.3);
            let cell = floor(q);
            let f = fract(q);
            let seedc = cell + vec2<f32>(fl * 51.7 + u.p0.y * 0.1);
            if (hash12(seedc) > select(0.11, 0.16, layer == 0) * glitter) {
                continue;
            }
            let c = vec2<f32>(0.15) + 0.7 * vec2<f32>(hash12(seedc + 1.3), hash12(seedc + 2.9));
            let life = fract(t * (0.3 + 0.35 * hash12(seedc + 8.1)) + hash12(seedc + 5.7));
            let tw = ss(0.0, 0.1, life) * (1.0 - ss(0.2, 0.45, life));
            let r = 0.7 + 0.9 * hash12(seedc + 3.3);
            spark = max(spark, (1.0 - ss(r * 0.5, r * 1.5, length((f - c) * cs))) * tw);
        }
        col = mix(col, vec3<f32>(0.95, 1.0, 1.0), spark * 0.85);

        // Clear shallows: sand bed showing through tinted water.
        let k = clamp(ss(shoal * 0.15, shoal * 1.25, s) + (g2 - 0.5) * 0.16 * grain, 0.0, 1.0);
        if (k < 1.0) {
            let bed = mix(vec3<f32>(0.97, 0.91, 0.79), vec3<f32>(0.88, 0.90, 0.77), ss(0.0, shoal, s));
            let tint = mix(vec3<f32>(0.93, 0.99, 0.96), vec3<f32>(0.62, 0.92, 0.88), ss(0.0, shoal * 0.9, s));
            col = mix(bed * tint, col, k);
        }
        col = mix(col, mix(sand_ramp((g1 - 0.5) * 0.1 * grain), WETSAND, 0.6), 1.0 - ss(2.0, 38.0, s));

        // Kayak shadows on the shallow sea floor.
        var shadow = 0.0;
        for (var i = 0u; i < 4u; i = i + 1u) {
            if (f32(i) >= kayak_n) { break; }
            let ky = u.kayaks[i];
            let q2 = rotate(p - ky.xy - vec2<f32>(8.0, 13.0), -ky.z);
            let sd = hull_sd(q2);
            let pd = paddle_sd(q2, ky.w);
            shadow = max(shadow, ss(1.6, -1.6, min(sd, min(pd.x, pd.y))));
        }
        col = mix(col, col * vec3<f32>(0.62, 0.78, 0.84), shadow * 0.7);

        // Ripples.
        var rip = 0.0;
        for (var i = 0u; i < 6u; i = i + 1u) {
            let r = u.ripples[i];
            if (r.w <= 0.0) { continue; }
            let dist = length(p - r.xy);
            let rad = r.z * 80.0;
            rip = max(rip, (1.0 - ss(0.8, 2.0, abs(dist - rad))) * exp(-r.z * 1.4) * r.w);
            rip = max(rip, (1.0 - ss(0.6, 1.6, abs(dist - rad * 0.6))) * exp(-r.z * 1.8) * r.w * 0.6);
        }
        col = mix(col, FOAM, step(g2, rip * 0.95));

        // Waves rolling toward the shore.
        let dd = s - 2.0;
        let ph = (s + t * speed) / spacing + along;
        let fr = fract(ph);
        let dpx = min(fr, 1.0 - fr) * spacing;
        let vis = (1.0 - ss(spacing * 0.45, spacing * 1.35, s)) * ss(0.0, 4.0, dd) * energy;
        let brk = 1.0 - ss(8.0, 55.0, s);
        let cw = wave * (1.0 + 0.8 * brk);
        let crest = (1.0 - ss(0.7 * cw, 1.9 * cw, dpx)) * vis * (0.55 + 0.4 * brk);
        let crest_spray = exp(-fr * spacing / (7.0 * cw)) * vis * (0.25 + 0.4 * brk);
        let burst = exp(-fu * 4.5) * ss(0.0, 0.04, fu);
        let spray = exp(-dd / (6.0 * wave)) * burst * energy * 0.45;
        let foam = max(crest, step(g2, max(spray, crest_spray)));
        col = mix(col, FOAM, foam);
    } else {
        // ---------------- sand ----------------
        let wet = ss(-7.0 - 3.0 * shore_e, 1.0, s) * 0.2;
        col = mix(sand_ramp((g1 - 0.5) * 0.1 * grain), WETSAND, wet * 3.0);
        col *= 1.0 - 0.03 * ss(0.4, 0.8, N(p, 900.0).r) * (1.0 - wet);
    }

    // ---------------- thin water running up the sunrise ----------------
    let reach_base = min(runup * 0.25 * shore_e * (0.85 + 0.3 * N(p, 900.0).g), sigma * 0.78);
    let wk = (1.0 - ss(2.0, 38.0, s)) * mix(1.0, energy, ss(2.0, 10.0, s));
    if ((s < 4.0 && reach_base > 0.5) || (s >= 4.0 && wk > 0.01)) {
        let on_sand = step(s, 4.0);
        let wl = worley((p - nrm * fu * 8.0) / 7.0);
        let lace_net = (1.0 - ss(0.03, 0.1, wl.y - wl.x)) * ss(0.4, 0.62, N(p + vec2<f32>(t * 2.0, 0.0), 120.0).g);
        var wet_mem = 0.0;
        var film_a = 0.0;
        var fronts = array<f32, 3>(0.0, 0.0, 0.0);
        var ages = array<f32, 3>(0.0, 0.0, 0.0);
        var amps = array<f32, 3>(0.0, 0.0, 0.0);
        var feathers = array<f32, 3>(0.0, 0.0, 0.0);
        for (var j = 0; j < 3; j = j + 1) {
            let a = fu + f32(j);
            let amp = reach_base * (0.5 + 0.5 * hash12(vec2<f32>(cyc - f32(j), 3.7)));
            var front = 0.0;
            if (a < 0.45) {
                front = mix(3.0, -amp, 1.0 - pow(1.0 - a / 0.45, 2.2));
            } else {
                front = mix(-amp, 3.0, ss(0.45, 1.4, a));
            }
            let reached = ss(-amp - 4.0, -amp + 12.0, s_w);
            wet_mem = max(wet_mem, reached * (1.0 - ss(0.45, 2.8, a)) * ss(0.2, 0.45, a));
            let alpha = select(0.42 * (1.0 - ss(0.45, 1.4, a)), 0.42, a < 0.45);
            let feather = 1.0 + 16.0 * ss(0.45, 1.1, a);
            film_a = max(film_a, ss(front - 1.0, front + feather, s_w) * alpha * 1.6);
            fronts[j] = front;
            ages[j] = a;
            amps[j] = amp;
            feathers[j] = feather;
        }
        let mark = WETSAND * 0.97;
        col = mix(col, mark, wet_mem * 0.18 * wk);
        col = mix(col, mix(col * vec3<f32>(0.98, 0.96, 0.90), WETSAND, 0.6), film_a * wk);
        for (var jj = 0; jj < 3; jj = jj + 1) {
            let j = 2 - jj;
            let front = fronts[j];
            let a = ages[j];
            let cov = ss(front - 1.0, front + feathers[j], s_w);
            let lace = lace_net * cov * ss(0.4, 0.6, a) * (1.0 - ss(0.7, 1.4, a)) * wk;
            col = mix(col, FOAM, lace * 0.75);
            let edge_k = select(1.0 - ss(0.45, 1.05, a), 1.0, a < 0.45);
            let d = s_w - front;
            let line_e = (1.0 - ss(0.8 * wave, 1.9 * wave, abs(d - 0.9 * wave))) * edge_k * on_sand;
            let spray_e = exp(-max(d, 0.0) / (5.0 * wave)) * cov * edge_k * 0.5 * on_sand;
            col = mix(col, FOAM, max(line_e * 0.95, step(g1, spray_e)));
        }
    }

    // ---------------- kayaks ----------------
    for (var i = 0u; i < 4u; i = i + 1u) {
        if (f32(i) >= kayak_n) { break; }
        let ky = u.kayaks[i];
        let q = rotate(p - ky.xy, -ky.z);
        if (dot(q, q) > 900.0) { continue; }
        let sd = hull_sd(q);
        let pd = paddle_sd(q, ky.w);
        let mh = ss(0.7, -0.7, sd);
        if (mh > 0.0) {
            let tt = clamp(q.x / 22.0, -1.0, 1.0);
            let wd = 5.4 * (1.0 - tt * tt);
            var hull = mix(vec3<f32>(0.99, 0.84, 0.16), vec3<f32>(1.0, 0.93, 0.45), 1.0 - ss(0.2, 0.7, abs(q.y) / max(wd, 0.5)));
            hull = mix(hull, vec3<f32>(0.90, 0.64, 0.10), ss(0.78, 1.0, abs(q.y) / max(wd, 0.5)));
            hull = mix(hull, vec3<f32>(0.97, 0.96, 0.9), 1.0 - ss(1.0, 1.6, length(q - vec2<f32>(13.0, 0.0))));
            hull = mix(hull, vec3<f32>(0.97, 0.96, 0.9), 1.0 - ss(1.0, 1.6, length(q - vec2<f32>(-12.0, 0.0))));
            hull = mix(hull, vec3<f32>(0.30, 0.24, 0.20), 1.0 - ss(0.0, 0.6, length((q - vec2<f32>(-1.0, 0.0)) / vec2<f32>(6.0, 2.8)) - 1.0));
            col = mix(col, hull, mh);
        }
        let body = ss(0.5, -0.5, length(q - vec2<f32>(-1.5, 0.0)) - 3.3);
        col = mix(col, vec3<f32>(0.96, 0.55, 0.18), body);
        let head = ss(0.5, -0.5, length(q - vec2<f32>(0.2, 0.0)) - 2.0);
        col = mix(col, vec3<f32>(0.22, 0.17, 0.16), head);
        let sh = ss(0.5, -0.5, pd.x);
        col = mix(col, vec3<f32>(0.28, 0.24, 0.26), sh);
        let bl = ss(0.5, -0.5, pd.y);
        col = mix(col, vec3<f32>(0.90, 0.28, 0.22), bl);
    }

    // ---------------- gulls ----------------
    for (var i = 0u; i < 8u; i = i + 1u) {
        if (f32(i) >= bird_n) { break; }
        let b = u.birds[i];
        let d0 = p - b.xy;
        let d1 = d0 - vec2<f32>(34.0, 55.0);
        if (dot(d1, d1) < 400.0) {
            let g = gull_sd(rotate(d1, -b.z), b.w);
            col = mix(col, col * vec3<f32>(0.70, 0.74, 0.84), ss(1.8, -1.8, min(g.x, g.y)) * 0.28);
        }
        if (dot(d0, d0) < 400.0) {
            let g = gull_sd(rotate(d0, -b.z), b.w);
            let wing_c = mix(vec3<f32>(0.80, 0.84, 0.88), vec3<f32>(0.20, 0.22, 0.26), ss(0.72, 0.8, g.z));
            col = mix(col, wing_c, ss(0.6, -0.6, g.y));
            col = mix(col, vec3<f32>(0.99, 0.99, 0.98), ss(0.6, -0.6, g.x));
            let beak = length(rotate(d0, -b.z) - vec2<f32>(7.2, 0.0)) - 0.9;
            col = mix(col, vec3<f32>(0.98, 0.78, 0.22), ss(0.5, -0.5, beak));
        }
    }

    if (debug > 0.5) {
        col = mix(col, vec3<f32>(0.90, 0.15, 0.15), 1.0 - ss(0.0, 1.5, abs(s0)));
    }
    col *= 1.0 + (g2 - 0.5) * 0.035 * grain;
    return vec4<f32>(col, 1.0);
}

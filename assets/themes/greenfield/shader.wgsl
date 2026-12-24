// Islet greenfield theme ("Greenfield") — fullscreen fragment shader.
// Newly written for the Rust/wgpu renderer from docs/spec/04-theme-greenfield.md.

struct Uniforms {
    res: vec4<f32>,   // logical_w, logical_h, grid_w, grid_h
    p0: vec4<f32>,    // scale, seed, step, mix
    p1: vec4<f32>,    // time, flow, sigma, edge
    p2: vec4<f32>,    // cover, showBoy, showCat, debug
};

@group(0) @binding(0) var t_noise: texture_2d<f32>;
@group(0) @binding(1) var t_from: texture_2d<f32>;
@group(0) @binding(2) var t_to: texture_2d<f32>;
@group(0) @binding(3) var s_linear: sampler;
@group(0) @binding(4) var<uniform> u: Uniforms;

const G_LIGHT = vec3<f32>(0.77, 0.84, 0.53);
const G_MID = vec3<f32>(0.62, 0.75, 0.42);
const G_DEEP = vec3<f32>(0.52, 0.68, 0.36);
const INK = vec3<f32>(0.24, 0.38, 0.18);
const SHADOW = vec3<f32>(0.56, 0.66, 0.52);
const CLOUD_HI = vec3<f32>(1.0, 1.0, 0.99);
const CLOUD_BODY = vec3<f32>(0.90, 0.93, 0.96);
const CLOUD_SH = vec3<f32>(0.80, 0.85, 0.90);
const LIGHT = vec2<f32>(-0.6, -0.8);
const SHADOW_OFF = vec2<f32>(115.0, 156.0);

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

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

fn seg_d(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-5), 0.0, 1.0);
    return length(pa - ba * h);
}

// Pen-and-wash grass strokes: one short stroke per 12x6 cell, clustered by noise.
fn grass_ink(p: vec2<f32>) -> f32 {
    let g = vec2<f32>(12.0, 6.0);
    let c0 = floor(p / g);
    var ink = 0.0;
    for (var j = -1; j <= 1; j = j + 1) {
        let c = c0 + vec2<f32>(0.0, f32(j));
        let cp = (c + vec2<f32>(0.5)) * g;
        let h = hash12(c + vec2<f32>(3.1));
        let dens = 0.75 * ss(0.42, 0.72, N(cp, 900.0).r) * ss(0.35, 0.6, N(cp + vec2<f32>(50.0), 380.0).g) + 0.02;
        if (h > dens) { continue; }
        let ang = (N(cp, 1400.0).g - 0.5) * 0.7 + (hash12(c + vec2<f32>(7.7)) - 0.5) * 0.3;
        let len = 2.5 + 3.0 * hash12(c + vec2<f32>(1.9));
        let ctr = cp + (vec2<f32>(hash12(c + vec2<f32>(4.3)), hash12(c + vec2<f32>(5.9))) - vec2<f32>(0.5)) * vec2<f32>(2.0, 3.0);
        let dir = vec2<f32>(cos(ang), sin(ang)) * len;
        let d = seg_d(p, ctr - dir, ctr + dir);
        ink = max(ink, (1.0 - ss(0.2, 0.9, d)) * (0.35 + 0.45 * hash12(c + vec2<f32>(9.1))));
    }
    return ink;
}

// Procedural sky clouds and icon cloud puffs. Returns signed distance (<0 inside cloud).
fn sky_cloud_dist(q: vec2<f32>) -> f32 {
    let t = u.p1.x;
    let flow = u.p1.y;
    let want = clamp(u.p2.x, 0.0, 1.0) * 10.0;
    let w = u.res.x;
    let h = u.res.y;
    var d = 1e5;
    for (var i = 0u; i < 10u; i = i + 1u) {
        if (f32(i) >= want) { break; }
        let fi = f32(i);
        let h1 = hash12(vec2<f32>(fi * 13.7 + 1.1, 3.3));
        let h2 = hash12(vec2<f32>(fi * 7.3 + 5.9, 8.1));
        let h3 = hash12(vec2<f32>(fi * 3.1 + 2.7, 4.4));
        let speed = 0.7 + 0.6 * h3;
        let halfw = 190.0;
        let x = modf(h1 * (w + halfw * 2.0) + t * flow * 10.0 * speed, w + halfw * 2.0) - halfw;
        let y = 90.0 + h2 * max(h - 220.0, 40.0);
        let size = 58.0 + 34.0 * h3;
        let center = vec2<f32>(x, y);
        let c0 = center + vec2<f32>(0.0, 0.0);
        let c1 = center + vec2<f32>(-0.95 * size, 0.12 * size);
        let c2 = center + vec2<f32>(0.92 * size, 0.16 * size);
        let c3 = center + vec2<f32>(0.05 * size, -0.48 * size);
        var cd = length(q - c0) - size * 0.72;
        cd = smooth_min(cd, length(q - c1) - size * 0.56, 16.0);
        cd = smooth_min(cd, length(q - c2) - size * 0.5, 16.0);
        cd = smooth_min(cd, length(q - c3) - size * 0.6, 16.0);
        d = min(d, cd);
    }
    return d;
}

fn cloud_dist(q: vec2<f32>) -> f32 {
    // Cloud around icons: body from the field plus soft noise billows.
    let d_body = field_at(q) - u.p1.w + 57.0;
    let n = N(q, 48.0);
    let d_puff = d_body + (n.r - 0.5) * 22.0 + (n.g - 0.5) * 10.0;
    let d_sky = sky_cloud_dist(q);
    return min(d_puff, d_sky);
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
    let grain_cell = floor(frag.xy * 0.8);
    let gp = hash12(grain_cell + 0.5);

    // Grass: watercolor washes + paper grain + ink strokes.
    let w1 = N(p, 1900.0).b;
    let w2 = N(p + vec2<f32>(311.0, 0.0), 650.0).g;
    var col = mix(G_MID, G_LIGHT, ss(0.3, 0.75, w1 * 0.7 + w2 * 0.3));
    col = mix(col, G_DEEP, ss(0.45, 0.85, N(p + vec2<f32>(977.0, 0.0), 1300.0).r) * 0.4);
    col *= 1.0 + 0.05 * (0.5 - (p.x + p.y) / (u.res.x + u.res.y));
    col *= 1.0 + (gp - 0.5) * 0.035;
    col = mix(col, INK, grass_ink(p) * 0.75);

    // Procedural actors (new sprite art pending in assets/greenfield).
    let show_boy = u.p2.y > 0.5;
    let show_cat = u.p2.z > 0.5;
    if (show_boy) {
        // Kite + boy silhouette near the lower left.
        let boy = vec2<f32>(u.res.x * 0.30, u.res.y * 0.66);
        let sway = vec2<f32>(sin(t * 0.9) * 3.0, sin(t * 1.7) * 1.2);
        let bq = p - boy - sway;
        // shadow
        let sh = length((p - boy - vec2<f32>(14.0, 10.0)) / vec2<f32>(18.0, 7.0)) - 1.0;
        col = mix(col, col * SHADOW, ss(0.25, -0.25, sh) * 0.55);
        // body
        let body = seg_d(bq, vec2<f32>(0.0, -44.0), vec2<f32>(0.0, -6.0)) - 6.5;
        let head = length(bq - vec2<f32>(0.0, -58.0)) - 7.2;
        let arm = seg_d(bq, vec2<f32>(-2.0, -34.0), vec2<f32>(-26.0, -46.0)) - 2.2;
        let leg1 = seg_d(bq, vec2<f32>(-1.0, -6.0), vec2<f32>(-7.0, 12.0)) - 2.6;
        let leg2 = seg_d(bq, vec2<f32>(1.0, -6.0), vec2<f32>(8.0, 12.0)) - 2.6;
        let person = min(min(body, head), min(arm, min(leg1, leg2)));
        let shirt = select(vec3<f32>(0.86, 0.33, 0.27), vec3<f32>(0.78, 0.88, 0.78), bq.y < -30.0 && body < head);
        col = mix(col, vec3<f32>(0.97, 0.82, 0.62), ss(1.2, -1.2, head));
        col = mix(col, vec3<f32>(0.30, 0.26, 0.24), ss(1.2, -1.2, head) * ss(0.0, -8.0, bq.y - (-58.0)));
        col = mix(col, shirt, ss(1.2, -1.2, body) * (1.0 - ss(1.2, -1.2, head)));
        col = mix(col, vec3<f32>(0.25, 0.30, 0.42), ss(1.2, -1.2, min(leg1, leg2)));
        col = mix(col, vec3<f32>(0.97, 0.82, 0.62), ss(1.0, -1.0, arm));
        // Kite
        let kc = boy + vec2<f32>(118.0 + sin(t * 0.72) * 14.0, -132.0 + sin(t * 0.49 + 0.6) * 8.0);
        let kq = rotate(p - kc, sin(t * 0.7) * 0.12 + 0.2);
        let diamond = abs(kq.x) / 32.0 + abs(kq.y) / 42.0;
        if (diamond < 1.15) {
            var fabric = select(
                select(vec3<f32>(0.94, 0.77, 0.44), vec3<f32>(0.35, 0.57, 0.64), kq.x >= 0.0),
                select(vec3<f32>(0.95, 0.77, 0.42), vec3<f32>(0.88, 0.43, 0.33), kq.x >= 0.0),
                kq.y >= 0.0
            );
            let seams = 1.0 - ss(0.35, 0.9, min(abs(kq.x), abs(kq.y)));
            fabric = mix(fabric, vec3<f32>(0.98, 0.92, 0.71), seams * 0.65);
            col = mix(col, fabric, ss(1.06, 0.96, diamond));
        }
        // String
        let hand = boy + vec2<f32>(-26.0, -46.0) + sway * 0.4;
        let line_d = seg_d(p, hand, kc);
        col = mix(col, vec3<f32>(0.94, 0.92, 0.77), (1.0 - ss(0.3, 1.0, line_d)) * 0.85);
    }
    if (show_cat) {
        let cat = vec2<f32>(u.res.x * 0.66, u.res.y * 0.74);
        let tail_ang = sin(t * 0.7) * 0.18 * ss(0.0, 0.6, sin(t * 0.12));
        let cq = p - cat;
        let lq = rotate(cq - vec2<f32>(12.0, -2.0), tail_ang);
        let b_shadow = length((cq - vec2<f32>(10.0, 8.0)) / vec2<f32>(34.0, 9.0)) - 1.0;
        col = mix(col, col * SHADOW, ss(0.25, -0.25, b_shadow) * 0.45);
        let body = length(cq / vec2<f32>(26.0, 12.0)) - 1.0;
        let head = length((cq - vec2<f32>(-24.0, -7.0)) / vec2<f32>(11.0, 10.0)) - 1.0;
        let ear1 = seg_d(cq, vec2<f32>(-31.0, -15.0), vec2<f32>(-27.0, -23.0)) - 2.6;
        let ear2 = seg_d(cq, vec2<f32>(-20.0, -16.0), vec2<f32>(-17.0, -23.0)) - 2.6;
        let tail = seg_d(lq, vec2<f32>(22.0, -2.0), vec2<f32>(40.0, -10.0)) - 3.0;
        let cat_mask = min(min(body * 12.0, head * 10.5), min(min(ear1, ear2), tail));
        col = mix(col, vec3<f32>(0.13, 0.13, 0.15), ss(1.2, -1.2, cat_mask));
    }

    // Cloud shadow: same cloud shape shifted to the lower right.
    let sd = cloud_dist(p - SHADOW_OFF);
    col = mix(col, col * SHADOW, ss(3.0, -3.0, sd) * 0.85);

    // Cloud: cartoon puffs, slight tone variation, bright rim facing upper-left light.
    let d = cloud_dist(p);
    if (d < 1.5) {
        var hi = 0.0;
        if (d > -21.0) {
            hi = ss(-1.0, 1.0, cloud_dist(p + LIGHT * 20.0));
        }
        let tone = 0.45 + (N(p, 700.0).g - 0.5) * 0.35;
        var cc = mix(CLOUD_BODY, CLOUD_SH, clamp(tone, 0.0, 1.0) * 0.6);
        cc = mix(cc, CLOUD_HI, hi);
        col = mix(col, cc, ss(1.0, -1.0, d));
    }
    if (u.p2.w > 0.5) {
        col = mix(col, vec3<f32>(0.90, 0.15, 0.15), 1.0 - ss(0.0, 1.5, abs(d)));
    }
    col *= 1.0 + (gp - 0.5) * 0.035;
    return vec4<f32>(col, 1.0);
}

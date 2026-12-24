// Islet generic theme shader template.
//
// Bindings:
//   @binding(0) noise texture (tileable RGBA noise, seeded per theme)
//   @binding(1) morph-from icon distance field (R16Float; negative inside icons)
//   @binding(2) morph-to icon distance field
//   @binding(3) linear sampler
//   @binding(4) uniform block (see below)
//
// Logical coordinates: p = frag.xy / u.p0.x (top-left origin, scale in u.p0.x).
// Field lookup: uv = (p / u.p0.z + 0.5) / u.res.zw; mix from/to by u.p0.w.
// Parameters appear in manifest order in p1.yzw, p2, p3, p4 (15 slots max).

struct Uniforms {
    res: vec4<f32>, // logical_w, logical_h, grid_w, grid_h
    p0: vec4<f32>,  // scale, seed, field_step, morph_mix
    p1: vec4<f32>,  // time, param[0], param[1], param[2]
    p2: vec4<f32>,  // param[3..7]
    p3: vec4<f32>,  // param[7..11]
    p4: vec4<f32>,  // param[11..15]
};

@group(0) @binding(0) var t_noise: texture_2d<f32>;
@group(0) @binding(1) var t_from: texture_2d<f32>;
@group(0) @binding(2) var t_to: texture_2d<f32>;
@group(0) @binding(3) var s_linear: sampler;
@group(0) @binding(4) var<uniform> u: Uniforms;

fn field_at(p: vec2<f32>) -> f32 {
    let uv = clamp((p / u.p0.z + 0.5) / u.res.zw, vec2<f32>(0.0), vec2<f32>(1.0));
    let a = textureSampleLevel(t_from, s_linear, uv, 0.0).r;
    let b = textureSampleLevel(t_to, s_linear, uv, 0.0).r;
    return mix(a, b, u.p0.w);
}

fn ss(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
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
    let p = frag.xy / u.p0.x;
    let t = u.p1.x;
    let sigma = max(u.p1.y, 1.0);
    let glow = clamp(u.p1.w, 0.0, 1.0); // param[2]: glow
    let s = field_at(p);
    let n = textureSampleLevel(t_noise, s_linear, p / 800.0 + vec2<f32>(t * 0.008, 0.0), 0.0).r;
    let land = ss(sigma * 0.02, -sigma * 0.02, s);
    let water = mix(vec3<f32>(0.10, 0.42, 0.62), vec3<f32>(0.20, 0.70, 0.74), n);
    let sand = vec3<f32>(0.96, 0.89, 0.73);
    let col = mix(water, sand, land) + vec3<f32>(0.25, 0.20, 0.08) * glow * land;
    return vec4<f32>(col, 1.0);
}

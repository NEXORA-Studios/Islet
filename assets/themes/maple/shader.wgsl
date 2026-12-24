// Islet generic theme: Maple (枫林)
// Flat pastel autumn grove on warm paper, with an open clearing around icons.

struct Uniforms {
    res: vec4<f32>, // logical_w, logical_h, grid_w, grid_h
    p0: vec4<f32>,  // scale, seed, field_step, morph_mix
    p1: vec4<f32>,  // time, sigma, warp, density
    p2: vec4<f32>,  // wind, leaves, 0, 0
    p3: vec4<f32>,
    p4: vec4<f32>,
};

@group(0) @binding(0) var t_noise: texture_2d<f32>;
@group(0) @binding(1) var t_from: texture_2d<f32>;
@group(0) @binding(2) var t_to: texture_2d<f32>;
@group(0) @binding(3) var s_linear: sampler;
@group(0) @binding(4) var<uniform> u: Uniforms;

fn ss(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn rot(p: vec2<f32>, a: f32) -> vec2<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec2<f32>(c * p.x - s * p.y, s * p.x + c * p.y);
}

fn field_at(p: vec2<f32>) -> f32 {
    let uv = clamp((p / u.p0.z + 0.5) / u.res.zw, vec2<f32>(0.0), vec2<f32>(1.0));
    let a = textureSampleLevel(t_from, s_linear, uv, 0.0).r;
    let b = textureSampleLevel(t_to, s_linear, uv, 0.0).r;
    return mix(a, b, u.p0.w);
}

fn ellipse_mask(q: vec2<f32>, c: vec2<f32>, rx: f32, ry: f32, ang: f32) -> f32 {
    let r = rot(q - c, -ang);
    let d = length(vec2<f32>(r.x / max(rx, 0.001), r.y / max(ry, 0.001)));
    return ss(1.02, 0.975, d);
}

fn seg_mask(q: vec2<f32>, a: vec2<f32>, b: vec2<f32>, width: f32) -> f32 {
    let pa = q - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 0.0001), 0.0, 1.0);
    let d = length(pa - ba * h);
    return ss(width + 0.7, width - 0.7, d);
}

fn leaf_color(h: f32) -> vec3<f32> {
    let pink = vec3<f32>(0.95, 0.67, 0.70);
    let coral = vec3<f32>(0.91, 0.47, 0.41);
    let peach = vec3<f32>(0.96, 0.73, 0.58);
    let mustard = vec3<f32>(0.93, 0.72, 0.36);
    let amber = vec3<f32>(0.89, 0.56, 0.30);
    let sage = vec3<f32>(0.63, 0.74, 0.55);
    let olive = vec3<f32>(0.73, 0.76, 0.48);
    let mist = vec3<f32>(0.64, 0.75, 0.85);
    let slate = vec3<f32>(0.48, 0.60, 0.73);
    let rust = vec3<f32>(0.80, 0.38, 0.31);

    var pal = array<vec3<f32>, 10>(
        pink, coral, peach, mustard, amber, sage, olive, mist, slate, rust
    );
    let idx = i32(floor(h * 9.999));
    var c = pal[idx];
    if (idx == 0 || idx == 2 || idx == 4) {
        c = mix(c, vec3<f32>(1.0, 0.86, 0.78), 0.35);
    }
    return c;
}

fn pick_color(style: i32, h: f32, layer: f32) -> vec3<f32> {
    let paper = vec3<f32>(0.985, 0.965, 0.925);
    let pink = vec3<f32>(0.95, 0.67, 0.70);
    let coral = vec3<f32>(0.91, 0.47, 0.41);
    let peach = vec3<f32>(0.96, 0.73, 0.58);
    let mustard = vec3<f32>(0.93, 0.72, 0.36);
    let sage = vec3<f32>(0.63, 0.74, 0.55);
    let mist = vec3<f32>(0.64, 0.75, 0.85);
    let slate = vec3<f32>(0.48, 0.60, 0.73);
    let rust = vec3<f32>(0.80, 0.38, 0.31);
    let cream = vec3<f32>(0.97, 0.86, 0.62);

    var c = pink;
    if (style == 0) {
        // Round lollipop tree: pink / peach / mustard / cream.
        c = mix(mix(pink, peach, h), mustard, ss(0.62, 1.0, h) * 0.65);
    } else if (style == 1) {
        // Spiral tree: coral / mustard / slate / pink.
        c = mix(mix(coral, mustard, ss(0.15, 0.75, h)), slate, ss(0.72, 1.0, h) * 0.7);
    } else if (style == 2) {
        // Tall oval / chevron tree: coral / mist / peach / rust.
        c = mix(mix(coral, mist, ss(0.1, 0.62, h)), peach, ss(0.7, 1.0, h) * 0.75);
    } else if (style == 3) {
        // Triangle pine: sage / slate / mist / olive.
        c = mix(mix(sage, slate, ss(0.15, 0.75, h)), mist, ss(0.7, 1.0, h) * 0.55);
    } else if (style == 4) {
        // Bare-branch tree: tiny leaf accents pink / mustard / sage.
        c = mix(pink, mustard, h);
    } else if (style == 5) {
        // Cloud canopy: peach / pink / cream / coral.
        c = mix(mix(peach, pink, h), coral, ss(0.7, 1.0, h) * 0.55);
    } else {
        // Sapling: sage / mustard / mist.
        c = mix(sage, mustard, ss(0.2, 0.9, h));
    }

    let haze = mix(0.26, 0.02, clamp(layer * 0.55, 0.0, 1.0));
    return mix(c, paper, haze);
}

// One flat-vector tree inside its cell. Returns (rgb, alpha).
fn tree_at(
    q: vec2<f32>,
    time: f32,
    wind: f32,
    sigma: f32,
    cell_size: f32,
    offset: vec2<f32>,
    seed: f32,
    density: f32,
    layer: f32,
) -> vec4<f32> {
    let shifted = q + offset;
    let cell = floor(shifted / cell_size);
    let origin = cell * cell_size - offset;

    let h0 = hash12(cell + vec2<f32>(seed * 0.017 + layer * 13.0, 1.7));
    if (h0 < 1.0 - density) {
        return vec4<f32>(0.0);
    }
    let h1 = hash12(cell + vec2<f32>(seed * 0.031 + layer * 5.3, 2.9));
    let h_style = fract(h1 * 7.13);
    let hx = fract(h0 * 13.37);
    let hy = fract(h1 * 19.19);
    let hz = fract(h0 * 7.73 + h1 * 3.1);
    let hc = fract(h1 * 11.7 + h0 * 5.3);
    let hd = fract(h0 * 23.1 + h1 * 7.9);

    let style = i32(floor(h_style * 7.0));

    var height = cell_size * (0.60 + 0.26 * hz);
    if (style == 4) {
        height = cell_size * (0.56 + 0.24 * hz);
    }
    if (style == 6) {
        height = cell_size * (0.32 + 0.14 * hz);
    }
    let width = height * (0.42 + 0.28 * (0.35 + hc * 0.45));

    let max_x = max(cell_size - width, cell_size * 0.16) * 0.34;
    let base_x = origin.x + cell_size * 0.5 + (hx - 0.5) * 2.0 * max_x;
    let base_y = origin.y + cell_size * (0.90 + (hy - 0.5) * 0.06);

    // Skip trees rooted inside the icon clearing (trees outside may still overhang it,
    // which keeps silhouettes whole instead of clipping them at a pixel mask).
    let s_base = field_at(vec2<f32>(base_x, base_y));
    if (s_base < sigma * 0.10) {
        return vec4<f32>(0.0);
    }

    let l_raw = q - vec2<f32>(base_x, base_y);

    // Gentle wind sway: crowns bend more than the base.
    let un = clamp(-l_raw.y / max(height, 1.0), 0.0, 1.0);
    let phase = hd * 6.28 + base_x * 0.011 + layer * 1.9;
    let gust = sin(time * 0.8 + phase) * 0.7 + sin(time * 1.45 + phase * 1.6) * 0.3;
    let sway = gust * height * 0.024 * wind * un * un;
    let l = vec2<f32>(l_raw.x - sway, l_raw.y);
    let margin = height * 0.03 * wind + 3.0;
    if (abs(l_raw.x) > width * 0.62 + margin || l_raw.y > 4.0 || l_raw.y < -height - 4.0) {
        return vec4<f32>(0.0);
    }

    let crown_col = pick_color(style, hc, layer);
    let dark_col = crown_col * 0.72;
    let ink = vec3<f32>(0.20, 0.17, 0.16);
    let soft_ink = vec3<f32>(0.35, 0.28, 0.25);

    let trunk_w = max(height * 0.010, 1.1);
    var col = ink;
    var alpha = 0.0;

    // Trunk from the ground into the crown.
    let trunk_top = -height * mix(0.52, 0.20, hc);
    let trunk = seg_mask(l, vec2<f32>(0.0, 0.0), vec2<f32>(0.0, trunk_top), trunk_w)
        + seg_mask(l, vec2<f32>(0.0, trunk_top * 0.55), vec2<f32>(-width * 0.14, trunk_top * 0.78), trunk_w * 0.7)
        + seg_mask(l, vec2<f32>(0.0, trunk_top * 0.68), vec2<f32>(width * 0.15, trunk_top * 0.90), trunk_w * 0.7);
    alpha = max(alpha, clamp(trunk, 0.0, 1.0));

    var crown = 0.0;
    var detail = 0.0;

    if (style == 0) {
        // Round / oval slanted lollipop crown.
        let cy = -height * 0.64;
        let ang = (hd - 0.5) * 0.55;
        let main = ellipse_mask(l, vec2<f32>(0.0, cy), width * 0.48, height * 0.33, ang);
        let lobe = ellipse_mask(l, vec2<f32>(width * 0.12, cy + height * 0.11), width * 0.34, height * 0.24, 0.0);
        crown = max(main, lobe);
        // Soft inner brush line.
        detail = ellipse_mask(l, vec2<f32>(0.0, cy), width * 0.38, height * 0.27, ang)
            * (1.0 - ellipse_mask(l, vec2<f32>(0.0, cy), width * 0.36, height * 0.255, ang));
    } else if (style == 1) {
        // Round crown with a warm spiral.
        let cy = -height * 0.64;
        let rx = width * 0.47;
        let ry = height * 0.32;
        let c = l - vec2<f32>(0.0, cy);
        let d = length(vec2<f32>(c.x / rx, c.y / ry));
        crown = ss(1.02, 0.975, d);
        let a = atan2(c.y, c.x);
        let spiral = fract(a / 6.28318 * 1.5 + d * 2.1);
        detail = crown * ss(0.10, 0.03, abs(spiral - 0.5)) * 0.85;
    } else if (style == 2) {
        // Tall oval tree with chevron / herringbone marks.
        let cy = -height * 0.62;
        let rx = width * 0.36;
        let ry = height * 0.40;
        let d = length(vec2<f32>(l.x / rx, (l.y - cy) / ry));
        crown = ss(1.02, 0.975, d);
        let zig = fract((l.y + abs(l.x) * 0.9) / max(height * 0.095, 1.0));
        detail = crown * ss(0.13, 0.05, abs(zig - 0.5)) * 0.45;
    } else if (style == 3) {
        // Triangle fir with a few V branch marks.
        let top = -height;
        let tree_w = width * 0.50;
        let hn = clamp(-l.y / height, 0.0, 1.0);
        let tier = fract(hn * 3.0 + 0.1);
        let hw = tree_w * (1.0 - hn * 0.92) * (0.82 + 0.18 * ss(0.0, 0.25, tier));
        crown = ss(hw + 1.0, hw - 1.0, abs(l.x))
            * step(top, l.y)
            * step(l.y, -height * 0.10);
        let zig = fract((hn * 4.0 + abs(l.x) / max(tree_w * 2.0, 1.0)) * 1.0);
        detail = crown * ss(0.12, 0.03, abs(zig - 0.5)) * 0.25;
    } else if (style == 4) {
        // Bare branch tree with tiny leaves.
        crown = 0.0;
        let b1 = seg_mask(l, vec2<f32>(0.0, -height * 0.42), vec2<f32>(-width * 0.30, -height * 0.68), trunk_w * 0.75);
        let b2 = seg_mask(l, vec2<f32>(0.0, -height * 0.52), vec2<f32>(width * 0.29, -height * 0.76), trunk_w * 0.75);
        let b3 = seg_mask(l, vec2<f32>(0.0, -height * 0.62), vec2<f32>(-width * 0.14, -height * 0.90), trunk_w * 0.65);
        let b4 = seg_mask(l, vec2<f32>(-width * 0.16, -height * 0.56), vec2<f32>(-width * 0.36, -height * 0.55), trunk_w * 0.55);
        let b5 = seg_mask(l, vec2<f32>(width * 0.15, -height * 0.66), vec2<f32>(width * 0.36, -height * 0.62), trunk_w * 0.55);
        alpha = max(alpha, clamp(max(max(b1, b2), max(b3, max(b4, b5))), 0.0, 1.0));
        let la = leaf_color(fract(hc + 0.13));
        let lb = leaf_color(fract(hc + 0.57));
        let l1 = ellipse_mask(l, vec2<f32>(-width * 0.35, -height * 0.71), 5.0, 2.4, -0.5);
        let l2 = ellipse_mask(l, vec2<f32>(width * 0.33, -height * 0.79), 4.6, 2.2, 0.45);
        let l3 = ellipse_mask(l, vec2<f32>(-width * 0.17, -height * 0.92), 4.2, 2.1, -0.2);
        let l4 = ellipse_mask(l, vec2<f32>(width * 0.39, -height * 0.64), 4.0, 2.0, 0.7);
        let l5 = ellipse_mask(l, vec2<f32>(-width * 0.40, -height * 0.56), 4.4, 2.2, -0.8);
        col = mix(col, la, max(l1, l3));
        col = mix(col, lb, max(max(l2, l4), l5));
        alpha = max(alpha, max(max(l1, l3), max(max(l2, l4), l5)) * 0.9);
    } else if (style == 5) {
        // Cloud canopy: overlapping soft lobes.
        let cy = -height * 0.65;
        let m0 = ellipse_mask(l, vec2<f32>(0.0, cy), width * 0.39, height * 0.26, 0.0);
        let m1 = ellipse_mask(l, vec2<f32>(-width * 0.24, cy + height * 0.06), width * 0.30, height * 0.21, 0.0);
        let m2 = ellipse_mask(l, vec2<f32>(width * 0.24, cy + height * 0.04), width * 0.30, height * 0.20, 0.0);
        let m3 = ellipse_mask(l, vec2<f32>(width * 0.02, cy - height * 0.12), width * 0.27, height * 0.19, 0.0);
        crown = max(max(m0, m1), max(m2, m3));
        detail = 0.0;
    } else {
        // Small sapling / shrub.
        let cy = -height * 0.52;
        let m0 = ellipse_mask(l, vec2<f32>(0.0, cy), width * 0.38, height * 0.36, 0.0);
        let m1 = ellipse_mask(l, vec2<f32>(-width * 0.20, cy + height * 0.12), width * 0.27, height * 0.26, 0.0);
        let m2 = ellipse_mask(l, vec2<f32>(width * 0.20, cy + height * 0.10), width * 0.27, height * 0.25, 0.0);
        crown = max(max(m0, m1), m2);
        detail = 0.0;
    }

    if (crown > 0.0) {
        col = mix(col, crown_col, crown);
        col = mix(col, soft_ink, detail);
        alpha = max(alpha, crown);
    }

    // Slight flattened value shift for far layers.
    col *= mix(0.96, 1.0, layer * 0.5);
    return vec4<f32>(col, alpha);
}

fn apply_layer(
    col: vec3<f32>,
    q: vec2<f32>,
    time: f32,
    wind: f32,
    sigma: f32,
    cell_size: f32,
    offset: vec2<f32>,
    seed: f32,
    density: f32,
    layer: f32,
) -> vec3<f32> {
    let t = tree_at(q, time, wind, sigma, cell_size, offset, seed, density, layer);
    return mix(col, t.rgb, t.a);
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
    let density = clamp(u.p1.w, 0.0, 1.0);
    let wind = clamp(u.p2.x, 0.0, 2.0);
    let leaves = clamp(u.p2.y, 0.0, 1.0);
    let s = field_at(p);
    let seed = u.p0.y;

    let n_wash = textureSampleLevel(t_noise, s_linear, p / 900.0, 0.0).r;
    let n_mid = textureSampleLevel(t_noise, s_linear, p / 340.0 + vec2<f32>(t * 0.002, 0.0), 0.0).g;
    let n_fine = textureSampleLevel(t_noise, s_linear, p / 80.0, 0.0).b;

    // Warm rice-paper background with very soft watercolor washes.
    var bg = mix(vec3<f32>(0.987, 0.970, 0.934), vec3<f32>(0.968, 0.944, 0.892), n_wash * 0.65 + n_mid * 0.35);
    bg += (n_fine - 0.5) * vec3<f32>(0.02, 0.018, 0.012);

    // Sparse tiny grass ticks and fallen-leaf flecks on the paper meadow.
    let gcell = floor(p / 27.0);
    let gh = hash12(gcell + vec2<f32>(seed * 0.023, 5.1));
    let gl = fract(p / 27.0) - vec2<f32>(0.5);
    let tick = ss(0.055, 0.0, abs(gl.x + (gl.y + 0.22) * 0.30))
        * step(-0.26, gl.y) * step(gl.y, 0.20)
        * step(0.76, gh);
    let tick2 = ss(0.05, 0.0, abs(gl.x - 0.16 + (gl.y + 0.18) * 0.35))
        * step(-0.22, gl.y) * step(gl.y, 0.18)
        * step(0.87, gh);
    bg = mix(bg, vec3<f32>(0.40, 0.34, 0.29), max(tick, tick2) * 0.35);

    // Ground fallen leaves: tiny pastel dashes.
    let fcell = floor(p / 44.0);
    let fh = hash12(fcell + vec2<f32>(seed * 0.031, 8.7));
    let fl = fract(p / 44.0) - vec2<f32>(0.5);
    let leaf_local = rot(fl - (vec2<f32>(fh, fract(fh * 7.3)) - vec2<f32>(0.5)) * 0.6, fh * 6.28);
    let ground_leaf = ss(1.03, 0.90, length(vec2<f32>(leaf_local.x / 0.075, leaf_local.y / 0.032)))
        * step(0.72, fh);
    bg = mix(bg, leaf_color(fract(fh * 3.7)) * 0.96, ground_leaf * (0.35 + 0.4 * leaves));

    // Three airy tree layers, far to near.
    var col = bg;
    col = apply_layer(col, p, t, wind, sigma, 88.0, vec2<f32>(13.0, 29.0), seed, density * 0.62, 0.0);
    col = apply_layer(col, p, t, wind, sigma, 132.0, vec2<f32>(57.0, 19.0), seed, density * 0.78, 0.55);
    col = apply_layer(col, p, t, wind, sigma, 186.0, vec2<f32>(29.0, 83.0), seed, density * 0.55, 1.0);

    // Drifting maple leaves caught by the breeze.
    let drift = vec2<f32>(t * wind * 11.0, -t * wind * 6.0);
    let dcell = floor((p - drift) / 150.0);
    let dh = hash12(dcell + vec2<f32>(seed * 0.041, 3.3));
    let dl = fract((p - drift) / 150.0) - vec2<f32>(0.5);
    let wob = sin(t * 1.3 * wind + dh * 6.28) * 0.14;
    let leaf_p = dl - (vec2<f32>(fract(dh * 5.7), fract(dh * 9.1)) - vec2<f32>(0.5)) * 0.7;
    let leaf_ang = t * 0.9 * wind + dh * 6.28;
    let leaf_r = rot(vec2<f32>(leaf_p.x - wob, leaf_p.y), -leaf_ang);
    let falling = ss(1.03, 0.86, length(vec2<f32>(leaf_r.x / 0.085, leaf_r.y / 0.040)))
        * step(1.0 - leaves * 0.62, dh);
    col = mix(col, leaf_color(fract(dh * 4.3)) * 0.98, falling * 0.9);

    // Icon clearing: trees are skipped at placement time around the icons, so the
    // clearing stays an open paper meadow without hard-clipped tree fragments.
    var out = col;

    // Soft warm wash from the upper-left.
    let glow = clamp(1.0 - (p.x / u.res.x * 0.55 + p.y / u.res.y * 0.45), 0.0, 1.0);
    out = mix(out, out * vec3<f32>(1.02, 1.00, 0.96), glow * 0.6);

    // Fine print grain.
    out += (hash12(floor(frag.xy * 0.7)) - 0.5) * 0.010;
    return vec4<f32>(out, 1.0);
}

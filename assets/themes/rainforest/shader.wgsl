// Islet generic theme: Rainforest (雨林)
// Flat illustrated rainforest: layered trees of varied silhouettes surround an open
// grassy clearing around desktop icons.

struct Uniforms {
    res: vec4<f32>, // logical_w, logical_h, grid_w, grid_h
    p0: vec4<f32>,  // scale, seed, field_step, morph_mix
    p1: vec4<f32>,  // time, sigma, warp, density
    p2: vec4<f32>,  // sun, bloom, wind, 0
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

fn field_at(p: vec2<f32>) -> f32 {
    let uv = clamp((p / u.p0.z + 0.5) / u.res.zw, vec2<f32>(0.0), vec2<f32>(1.0));
    let a = textureSampleLevel(t_from, s_linear, uv, 0.0).r;
    let b = textureSampleLevel(t_to, s_linear, uv, 0.0).r;
    return mix(a, b, u.p0.w);
}

fn ellipse_mask(q: vec2<f32>, c: vec2<f32>, rx: f32, ry: f32) -> f32 {
    let d = length(vec2<f32>((q.x - c.x) / max(rx, 0.001), (q.y - c.y) / max(ry, 0.001)));
    return ss(1.015, 0.985, d);
}

fn pick_color(style: i32, h: f32, layer: f32) -> vec3<f32> {
    let deep = vec3<f32>(0.10, 0.27, 0.21);
    let forest = vec3<f32>(0.16, 0.39, 0.26);
    let emerald = vec3<f32>(0.22, 0.47, 0.31);
    let olive = vec3<f32>(0.36, 0.52, 0.34);
    let sage = vec3<f32>(0.49, 0.64, 0.40);
    let lightg = vec3<f32>(0.60, 0.74, 0.46);
    let teal = vec3<f32>(0.16, 0.40, 0.40);
    let bluegreen = vec3<f32>(0.27, 0.51, 0.48);
    let darkteal = vec3<f32>(0.10, 0.24, 0.25);

    var c = deep;
    if (style == 0) {
        // Tiered pine: deep greens and teals.
        c = mix(mix(deep, forest, ss(0.0, 0.6, h)), teal, ss(0.65, 1.0, h) * 0.65);
    } else if (style == 1) {
        // Cypress: teal / blue-green / dark.
        c = mix(mix(teal, bluegreen, ss(0.0, 0.55, h)), darkteal, ss(0.6, 1.0, h) * 0.75);
    } else if (style == 2) {
        // Round canopy: forest green to light sage.
        c = mix(mix(forest, emerald, h), sage, ss(0.62, 1.0, h) * 0.7);
    } else if (style == 3) {
        // Spruce tiers: deep to emerald.
        c = mix(mix(darkteal * 1.2, forest, h), emerald, ss(0.55, 1.0, h) * 0.5);
    } else if (style == 4) {
        // Poplar: olive / sage / bluegreen.
        c = mix(mix(olive, bluegreen, h * 0.6), lightg, ss(0.62, 1.0, h) * 0.65);
    } else if (style == 5) {
        // Low bush: lighter greens.
        c = mix(mix(emerald, olive, h), lightg, ss(0.6, 1.0, h) * 0.55);
    } else {
        // Tall fir: darkest silhouettes.
        c = mix(darkteal, deep, ss(0.25, 0.9, h)) * 0.92;
    }

    // Distant layers are slightly washed out; foreground stays saturated.
    let haze = mix(0.20, 0.0, clamp(layer * 0.5, 0.0, 1.0));
    return mix(c, vec3<f32>(0.62, 0.74, 0.52), haze);
}

fn hmix(hc: f32, style: i32) -> f32 {
    if (style == 4 || style == 5) {
        return 0.42 + hc * 0.42;
    }
    if (style == 1 || style == 6) {
        return 0.30 + hc * 0.35;
    }
    return hc * 0.60;
}

// Draws a single flat-vector tree rooted in its cell. Returns (rgb, alpha).
fn tree_at(
    q: vec2<f32>,
    time: f32,
    wind: f32,
    cell_size: f32,
    offset: vec2<f32>,
    seed: f32,
    density: f32,
    bloom: f32,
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

    var height = cell_size * (0.68 + 0.24 * hz);
    if (style == 5) {
        height = cell_size * (0.38 + 0.12 * hz);
    }
    if (style == 6) {
        height = cell_size * (0.72 + 0.20 * hz);
    }
    let width = height * (0.54 + 0.24 * hmix(hc, style));

    // Keep the whole silhouette inside its cell so no neighbor lookup is needed.
    let max_x = max(cell_size - width, cell_size * 0.12) * 0.34;
    let base_x = origin.x + cell_size * 0.5 + (hx - 0.5) * 2.0 * max_x;
    let base_y = origin.y + cell_size * (0.955 + (hy - 0.5) * 0.04);
    let l_raw = q - vec2<f32>(base_x, base_y);

    // Gentle wind sway: the crown bends more than the trunk base.
    let un = clamp(-l_raw.y / max(height, 1.0), 0.0, 1.0);
    let phase = hd * 6.28 + base_x * 0.013 + layer * 1.7;
    let gust = sin(time * 0.85 + phase) * 0.65 + sin(time * 1.55 + phase * 1.7) * 0.35;
    let sway = gust * height * 0.028 * wind * un * un;
    let l = vec2<f32>(l_raw.x - sway, l_raw.y);
    let sway_margin = height * 0.032 * wind + 2.0;

    if (abs(l_raw.x) > width * 0.62 + sway_margin || l_raw.y > 3.0 || l_raw.y < -height - 3.0) {
        return vec4<f32>(0.0);
    }

    // Skip whole trees whose silhouette would touch the icon clearing. This keeps the
    // clearing edge from slicing any crown or trunk in half.
    let sigma = max(u.p1.y, 1.0);
    let crown_r = max(width * 0.55, height * 0.45) + sway_margin;
    let clear_s = sigma * 0.23 + 6.0 + crown_r;
    let tree_base = vec2<f32>(base_x, base_y);
    let tree_crown = vec2<f32>(base_x, base_y - height * 0.62);
    if (field_at(tree_base) < clear_s || field_at(tree_crown) < clear_s) {
        return vec4<f32>(0.0);
    }

    let tree_col = pick_color(style, hc, layer);
    let outline_dark = tree_col * 0.82;
    let trunk_beige = vec3<f32>(0.76, 0.67, 0.49);
    let trunk_dark = vec3<f32>(0.32, 0.25, 0.18);
    let trunk_col = mix(trunk_beige, trunk_dark, step(0.55, hd));

    // Trunk: visible below the crown.
    var col = trunk_col;
    var alpha = 0.0;
    if (style != 5) {
        let tw = max(width * 0.034, 1.2);
        let lean = sin(hd * 6.28) * width * 0.012;
        let tx = l.x - lean * (-l.y / max(height, 1.0));
        let trunk_mask = ss(tw + 0.8, tw - 0.8, abs(tx))
            * step(-height * 0.26, l.y)
            * step(l.y, 1.5);
        alpha = max(alpha, trunk_mask);
    }

    var crown = 0.0;
    var pattern = 0.0;

    if (style == 0) {
        // Tiered triangular pine.
        let hn = clamp(-l.y / height, 0.0, 1.0);
        let tier = fract(hn * 4.0 + 0.15);
        let hw = width * 0.5 * (1.0 - hn) * (0.78 + 0.22 * ss(0.0, 0.22, tier));
        crown = ss(hw + 1.1, hw - 1.1, abs(l.x))
            * step(-height, l.y)
            * step(l.y, -height * 0.10);
        pattern = ss(0.12, 0.0, abs(tier - 0.72));
    } else if (style == 1) {
        // Tall teardrop cypress.
        let cy = -height * 0.55;
        let ry = height * 0.47;
        let rx = width * 0.46;
        let vn = (l.y - cy) / ry;
        let taper = mix(0.58, 1.0, ss(-1.0, 0.25, vn));
        let d = length(vec2<f32>(l.x / max(rx * taper, 0.001), (l.y - cy) / ry));
        crown = ss(1.015, 0.985, d) * step(l.y, 0.0);
        pattern = ss(0.10, 0.0, abs(fract((l.y + cy) / (height * 0.085)) - 0.5));
    } else if (style == 2) {
        // Round canopy tree (clustered circles).
        let cy = -height * 0.66;
        let rx = width * 0.46;
        let ry = height * 0.33;
        let m0 = ellipse_mask(l, vec2<f32>(0.0, cy), rx, ry);
        let m1 = ellipse_mask(l, vec2<f32>(-rx * 0.62, cy + ry * 0.28), rx * 0.68, ry * 0.80);
        let m2 = ellipse_mask(l, vec2<f32>(rx * 0.62, cy + ry * 0.26), rx * 0.68, ry * 0.80);
        let m3 = ellipse_mask(l, vec2<f32>(0.0, cy - ry * 0.35), rx * 0.66, ry * 0.62);
        crown = max(max(m0, m1), max(m2, m3));
        pattern = ss(0.10, 0.0, abs(fract((l.y + abs(l.x) * 0.55) / (height * 0.095)) - 0.55));
    } else if (style == 3) {
        // Scalloped spruce tiers.
        let t0 = ellipse_mask(l, vec2<f32>(0.0, -height * 0.17), width * 0.50, height * 0.15);
        let t1 = ellipse_mask(l, vec2<f32>(0.0, -height * 0.35), width * 0.43, height * 0.14);
        let t2 = ellipse_mask(l, vec2<f32>(0.0, -height * 0.53), width * 0.36, height * 0.13);
        let t3 = ellipse_mask(l, vec2<f32>(0.0, -height * 0.71), width * 0.28, height * 0.12);
        let t4 = ellipse_mask(l, vec2<f32>(0.0, -height * 0.88), width * 0.19, height * 0.11);
        crown = max(max(max(t0, t1), max(t2, t3)), t4);
        pattern = 0.0;
    } else if (style == 4) {
        // Slim rounded poplar.
        let cy = -height * 0.56;
        let rx = width * 0.34;
        let ry = height * 0.47;
        crown = ellipse_mask(l, vec2<f32>(0.0, cy), rx, ry) * step(l.y, 1.0);
        pattern = ss(0.08, 0.0, abs(fract(l.x / max(rx * 0.42, 1.0)) - 0.5)) * ss(-0.2, -0.8, l.y / height - 0.5);
    } else if (style == 5) {
        // Low rounded bush / understory plant.
        let b0 = ellipse_mask(l, vec2<f32>(-width * 0.22, -height * 0.42), width * 0.34, height * 0.42);
        let b1 = ellipse_mask(l, vec2<f32>(width * 0.22, -height * 0.40), width * 0.34, height * 0.40);
        let b2 = ellipse_mask(l, vec2<f32>(0.0, -height * 0.62), width * 0.40, height * 0.42);
        crown = max(max(b0, b1), b2);
        pattern = ss(0.10, 0.0, abs(fract(l.x / (width * 0.16)) - 0.5)) * 0.6;
    } else {
        // Tall dark fir with narrow tiers.
        let hn = clamp(-l.y / height, 0.0, 1.0);
        let tier = fract(hn * 5.0 + 0.1);
        let hw = width * 0.44 * (1.0 - hn) * (0.76 + 0.24 * ss(0.0, 0.20, tier));
        crown = ss(hw + 1.0, hw - 1.0, abs(l.x))
            * step(-height, l.y)
            * step(l.y, -height * 0.08);
        pattern = ss(0.14, 0.0, abs(tier - 0.7));
    }

    if (crown > 0.0) {
        col = mix(col, tree_col, crown);
        col = mix(col, outline_dark, pattern * crown * 0.22);
        alpha = max(alpha, crown);

        // Small blossoms on bushes and rounded canopies.
        if (bloom > 0.01 && (style == 5 || style == 2)) {
            let fa = hd * 6.28;
            let pc = vec2<f32>(cos(fa), sin(fa)) * width * 0.22;
            let fl = ellipse_mask(l, vec2<f32>(pc.x, -height * 0.50 + pc.y * 0.5), 2.4, 2.4);
            let fcol = mix(vec3<f32>(1.0, 0.92, 0.72), vec3<f32>(0.94, 0.48, 0.36), step(0.55, hc));
            col = mix(col, fcol, fl * crown * bloom * 0.9);
        }
    }

    return vec4<f32>(col, alpha);
}


// Composite one forest layer over the background color.
fn apply_layer(
    col: vec3<f32>,
    q: vec2<f32>,
    time: f32,
    wind: f32,
    cell_size: f32,
    offset: vec2<f32>,
    seed: f32,
    density: f32,
    bloom: f32,
    layer: f32,
) -> vec3<f32> {
    let t = tree_at(q, time, wind, cell_size, offset, seed, density, bloom, layer);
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
    let sun = clamp(u.p2.x, 0.0, 1.0);
    let bloom = clamp(u.p2.y, 0.0, 1.0);
    let wind = clamp(u.p2.z, 0.0, 2.5);
    let s = field_at(p);
    let seed = u.p0.y;

    let n_wash = textureSampleLevel(t_noise, s_linear, p / 900.0, 0.0).r;
    let n_mid = textureSampleLevel(t_noise, s_linear, p / 310.0 + vec2<f32>(t * 0.003, 0.0), 0.0).g;
    let n_fine = textureSampleLevel(t_noise, s_linear, p / 70.0, 0.0).b;

    // Pale sage paper background (also the lawn color under the trees).
    var bg = mix(vec3<f32>(0.74, 0.83, 0.57), vec3<f32>(0.80, 0.87, 0.62), n_wash * 0.7 + n_mid * 0.3);
    bg += (n_fine - 0.5) * vec3<f32>(0.025, 0.03, 0.015);

    // Tiny grass ticks scattered over the lawn and forest floor.
    let gcell = floor(p / 22.0);
    let gh = hash12(gcell + vec2<f32>(seed * 0.023, 5.1));
    let gl = fract(p / 22.0) - vec2<f32>(0.5);
    let tick_x = gl.x + (gl.y + 0.25) * 0.28;
    let tick = ss(0.06, 0.0, abs(tick_x))
        * step(-0.28, gl.y) * step(gl.y, 0.20)
        * step(0.66, gh);
    let tick_side = ss(0.055, 0.0, abs(gl.x + (gl.y - 0.02) * 0.55))
        * step(-0.22, gl.y) * step(gl.y, 0.18)
        * step(0.82, gh);
    bg = mix(bg, vec3<f32>(0.40, 0.58, 0.33), max(tick, tick_side) * 0.48);

    // Open lawn: soft mowing sheen and gentle light patches, no objects.
    let stripe = 0.5 + 0.5 * sin((p.x * 0.55 + p.y * 0.84) * 0.030 + sin(p.y * 0.012) * 0.8);
    bg *= 0.985 + 0.03 * stripe;
    let lawn_light = ss(0.55, 0.9, n_mid) * 0.06;
    bg += vec3<f32>(0.55, 0.62, 0.32) * lawn_light * (0.5 + 0.5 * sun);

    // Three illustrated tree layers, far to near.
    var col = bg;
    col = apply_layer(col, p, t, wind, 46.0, vec2<f32>(7.0, 13.0), seed, density * 0.95, bloom * 0.5, 0.0);
    col = apply_layer(col, p, t, wind, 64.0, vec2<f32>(31.0, 19.0), seed, density * 0.95, bloom * 0.6, 0.3);
    col = apply_layer(col, p, t, wind, 88.0, vec2<f32>(53.0, 41.0), seed, density, bloom * 0.75, 0.65);
    col = apply_layer(col, p, t, wind, 118.0, vec2<f32>(17.0, 67.0), seed, density * 0.95, bloom * 0.9, 1.0);
    col = apply_layer(col, p, t, wind, 158.0, vec2<f32>(97.0, 23.0), seed, density * 0.86, bloom, 1.3);

    // Foreground ferns near the bottom edge.
    let f1 = ellipse_mask(p, vec2<f32>(u.res.x * 0.08, u.res.y - 16.0), 36.0, 46.0);
    let f2 = ellipse_mask(p, vec2<f32>(u.res.x * 0.20, u.res.y - 8.0), 28.0, 34.0);
    let f3 = ellipse_mask(p, vec2<f32>(u.res.x * 0.82, u.res.y - 12.0), 38.0, 42.0);
    let f4 = ellipse_mask(p, vec2<f32>(u.res.x * 0.93, u.res.y - 4.0), 30.0, 36.0);
    let fern = max(max(f1, f2), max(f3, f4));
    col = mix(col, vec3<f32>(0.12, 0.34, 0.21), fern * 0.92);
    let fern_rib = ellipse_mask(p, vec2<f32>(u.res.x * 0.08, u.res.y - 16.0), 4.0, 44.0);
    col = mix(col, vec3<f32>(0.37, 0.54, 0.33), fern_rib * 0.45);

    // Warm sunlight wash from the upper-left.
    let light_dir = clamp(1.0 - (p.x / u.res.x * 0.55 + p.y / u.res.y * 0.45), 0.0, 1.0);
    col += vec3<f32>(0.10, 0.09, 0.03) * light_dir * sun;
    let dapple = ss(0.62, 0.88, n_mid) * sun * 0.10;
    col += vec3<f32>(0.50, 0.54, 0.25) * dapple;

    // Icon clearing: keep the icon region as an open pale-green lawn.
    let edge_wobble = (n_fine - 0.5) * sigma * 0.16 + (n_mid - 0.5) * sigma * 0.10;
    let forest_mask = ss(-5.0, 5.0, s + edge_wobble - sigma * 0.10);
    var out = mix(bg, col, forest_mask);

    // A soft shrub fringe at the tree line frames the open lawn.
    let fringe = clamp(4.0 * forest_mask * (1.0 - forest_mask), 0.0, 1.0);
    let fringe_col = mix(vec3<f32>(0.15, 0.35, 0.20), vec3<f32>(0.27, 0.48, 0.29), n_mid);
    out = mix(out, fringe_col, fringe * 0.65);

    // Flat print grain.
    out += (hash12(floor(frag.xy * 0.7)) - 0.5) * 0.012;
    return vec4<f32>(out, 1.0);
}

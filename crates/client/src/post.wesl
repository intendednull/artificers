// C3 composite (post.rs): replaces C2's nearest blit at screen resolution.
//   world target (one texel per cell, nearest) → lit by the blurred light buffer (bilinear)
//   → skyline-masked diagonal noir rain in cell space → vignette → film grain.

import bevy_sprite_render::mesh2d::{vertex_output::VertexOutput, view_bindings::{globals, view}};

struct PostParams {
    frame_rect: vec4<f32>,      // xy target size (cells), zw grid cell of texel (0,0)
    light: vec4<f32>,       // x margin (cells), y downsample, zw light buffer size
    grid: vec4<f32>,        // xy grid size, z feature bits, w colorblind mode (0..=3)
    shade: vec4<f32>,       // x light gain, y bloom strength, z vignette, w grain
    rain: vec4<f32>,        // x drop chance per lane cycle, y speed cells/s, z slant (tan), w splash alpha
    rain_color: vec4<f32>,  // linear rgb
    rain_fg: vec4<f32>,     // x/y streak length range, z alpha, w share of the drops
    rain_bg: vec4<f32>,
    vignette: vec4<f32>,    // x/y ramp start/end, fraction of the half-diagonal
    impact_flash: vec4<f32>, // rgb linear screen flash tint, w dynamic exposure/core boost
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var world: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var light: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var light_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var skyline: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> params: PostParams;

const F_LIGHT: u32 = 1u;
const F_RAIN: u32 = 2u;
const F_VIGNETTE: u32 = 4u;
const F_GRAIN: u32 = 8u;
const LIGHT_RANGE: f32 = 2.0;
// Rain lane cycle length (cells).
const RAIN_PERIOD: f32 = 64.0;

fn hash2(x: i32, y: i32) -> f32 {
    var h = u32(x) * 747796405u + u32(y) * 2891336453u + 1442695041u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return f32(h & 0xffffu) / 65536.0;
}

fn sky_at(x: i32) -> i32 {
    let v = textureLoad(skyline, vec2<i32>(x, 0), 0);
    return i32(v.r | (v.g << 8u));
}

// One rain layer's alpha at grid cell c. `seed` decorrelates layers; `spd_k` slows the back one.
fn rain_layer(c: vec2<i32>, t: f32, layer: vec4<f32>, seed: i32, spd_k: f32) -> f32 {
    if (layer.z <= 0.0) {
        return 0.0;
    }
    // Sheared lanes: a drop keeps its lane while falling, so it travels diagonally.
    let lane = i32(floor(f32(c.x) - f32(c.y) * params.rain.z));
    let h0 = hash2(lane, 17 + seed);
    let spd = params.rain.y * spd_k * (0.85 + 0.3 * hash2(lane, 31 + seed));
    let u = f32(c.y) - t * spd + h0 * RAIN_PERIOD;
    let k = floor(u / RAIN_PERIOD);
    let fr = u - k * RAIN_PERIOD;
    let len = mix(layer.x, layer.y, hash2(lane + seed, i32(k)));
    // Each drop slot is filled with the layer's share of the configured density.
    if (fr >= len || hash2(lane * 3 + seed, i32(k)) >= params.rain.x * layer.w) {
        return 0.0;
    }
    // Brightest at the leading (lowest) end.
    return layer.z * (0.45 + 0.55 * (fr / len));
}

// Rain alpha at grid cell c: open sky only (above the column's first solid/liquid).
fn rain_at(c: vec2<i32>, t: f32) -> f32 {
    let grid = vec2<i32>(params.grid.xy);
    if (any(c < vec2(0)) || any(c >= grid)) {
        return 0.0;
    }
    let roof = sky_at(c.x);
    if (c.y >= roof) {
        return 0.0;
    }
    if (c.y == roof - 1) {
        // 1 px splash ticks on exposed roofs, held ~2–3 frames (24 Hz).
        let s = hash2(c.x, i32(floor(t * 24.0)));
        return select(0.0, params.rain.w, s < params.rain.x * 0.5);
    }
    let fg = rain_layer(c, t, params.rain_fg, 0, 1.0);
    let bg = rain_layer(c, t, params.rain_bg, 101, 0.75);
    return max(fg, bg);
}

// High-contrast LMS daltonization remap (1 = Deuteranopia, 2 = Protanopia, 3 = Tritanopia).
fn apply_colorblind(c: vec3<f32>, mode: u32) -> vec3<f32> {
    let rgb = max(c, vec3(0.0));
    let l = 17.8824 * rgb.r + 43.5161 * rgb.g + 4.11935 * rgb.b;
    let m = 3.45565 * rgb.r + 27.1554 * rgb.g + 3.86714 * rgb.b;
    let s = 0.0299566 * rgb.r + 0.184309 * rgb.g + 1.46709 * rgb.b;
    var ls = l;
    var ms = m;
    var ss = s;
    if (mode == 1u) {
        ms = 0.494207 * l + 1.24827 * s;
    } else if (mode == 2u) {
        ls = 2.02344 * m - 2.52581 * s;
    } else if (mode == 3u) {
        ss = -0.395913 * l + 0.801109 * m;
    } else {
        return rgb;
    }
    let sr = 0.0809444 * ls - 0.130504 * ms + 0.116721 * ss;
    let sg = -0.0102485 * ls + 0.0540193 * ms - 0.113615 * ss;
    let sb = -0.000365297 * ls - 0.00412161 * ms + 0.693511 * ss;
    let err = rgb - vec3(sr, sg, sb);
    var shift = vec3(0.0);
    if (mode == 1u) {
        shift = vec3(0.15 * err.g, 0.70 * err.r + 0.25 * err.g, 0.85 * err.r - 0.95 * err.g);
    } else if (mode == 2u) {
        shift = vec3(0.0, 0.75 * err.r, 0.85 * err.r + 0.25 * err.g);
    } else {
        shift = vec3(0.85 * err.b, -0.55 * err.b, 0.25 * err.r);
    }
    return max(rgb + shift, vec3(0.0));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let feats = u32(params.grid.z);
    let size = params.frame_rect.xy;
    let p = vec2<i32>(clamp(floor(in.uv * size), vec2(0.0), size - vec2(1.0)));
    let base = textureLoad(world, p, 0).rgb;
    var col = base;
    let t = globals.time;

    if ((feats & F_LIGHT) != 0u) {
        let ds = params.light.y;
        let luv = (vec2<f32>(p) + vec2(0.5) + vec2(params.light.x)) / (params.light.zw * ds);
        let l = textureSample(light, light_sampler, luv).rgb * LIGHT_RANGE;
        col = base + base * l * params.shade.x + l * params.shade.y * 0.55
            + l * l * params.impact_flash.w * 0.48;
    }

    let cell = vec2<i32>(params.frame_rect.zw) + p;
    if ((feats & F_RAIN) != 0u) {
        col = mix(col, params.rain_color.rgb, rain_at(cell, t));
    }

    if ((feats & F_VIGNETTE) != 0u) {
        let q = (in.position.xy - view.viewport.xy) / view.viewport.zw * 2.0 - vec2(1.0);
        let v = smoothstep(params.vignette.x, params.vignette.y, length(q) * 0.70711);
        col *= 1.0 - params.shade.z * v;
    }

    let flash_energy = params.impact_flash.w;
    let flash_rgb = params.impact_flash.rgb;
    if (flash_energy > 0.001 || dot(flash_rgb, flash_rgb) > 0.00001) {
        // Multiplicative exposure punch + luminance-weighted flash tint so blasts roar while dark skies stay crisp.
        let lum = min(dot(col, vec3(0.333)), 1.0);
        col = col * (1.0 + flash_energy * 0.42) + flash_rgb * (0.35 + lum * 0.85);
        let excess = max(col - vec3(0.92), vec3(0.0));
        col = col - excess * (excess / (excess + vec3(0.45))) * 0.68;
    }

    if ((feats & F_GRAIN) != 0u) {
        // Per cell, re-rolled 12 times a second: pixel-sized grain, not screen noise.
        let g = hash2(cell.x + i32(floor(t * 12.0)) * 7919, cell.y) - 0.5;
        col *= 1.0 + g * params.shade.w * 2.0;
    }
    let cb_mode = u32(params.grid.w);
    if (cb_mode != 0u) {
        col = apply_colorblind(col, cb_mode);
    }
    return vec4(max(col, vec3(0.0)), 1.0);
}

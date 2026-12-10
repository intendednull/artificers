// C3 composite (post.rs): replaces C2's nearest blit at screen resolution.
//   world target (one texel per cell, nearest) → lit by the blurred light buffer (bilinear)
//   → skyline-masked diagonal noir rain in cell space → vignette → film grain.

import bevy_sprite_render::mesh2d::{vertex_output::VertexOutput, view_bindings::{globals, view}};

struct PostParams {
    target: vec4<f32>,      // xy target size (cells), zw grid cell of texel (0,0)
    light: vec4<f32>,       // x margin (cells), y downsample, zw light buffer size
    grid: vec4<f32>,        // xy grid size, z feature bits
    shade: vec4<f32>,       // x light gain, y bloom strength, z vignette, w grain
    rain: vec4<f32>,        // x drop chance per lane cycle, y speed cells/s, z slant (tan)
    rain_color: vec4<f32>,  // linear rgb, a = alpha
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
// Rain lane cycle length (cells) and drop length.
const RAIN_PERIOD: f32 = 64.0;
const RAIN_LEN: f32 = 5.0;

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

// Rain intensity 0..1 at grid cell c.
fn rain_at(c: vec2<i32>, t: f32) -> f32 {
    let grid = vec2<i32>(params.grid.xy);
    if (any(c < vec2(0)) || any(c >= grid)) {
        return 0.0;
    }
    let roof = sky_at(c.x);
    if (c.y > roof) {
        return 0.0;
    }
    if (c.y == roof - 1 || c.y == roof) {
        // Splash flecks where rain meets the roofline.
        let s = hash2(c.x, i32(floor(t * 14.0)));
        return select(0.0, 0.7, s < params.rain.x * 0.35 && c.y == roof - 1);
    }
    // Sheared lanes: a drop keeps its lane while falling, so it travels diagonally.
    let lane = i32(floor(f32(c.x) - f32(c.y) * params.rain.z));
    let h0 = hash2(lane, 17);
    let spd = params.rain.y * (0.85 + 0.3 * hash2(lane, 31));
    let u = f32(c.y) - t * spd + h0 * RAIN_PERIOD;
    let k = floor(u / RAIN_PERIOD);
    let fr = u - k * RAIN_PERIOD;
    if (fr >= RAIN_LEN || hash2(lane, i32(k)) >= params.rain.x) {
        return 0.0;
    }
    // Brightest at the leading (lowest) end.
    return 0.35 + 0.65 * (fr / RAIN_LEN);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let feats = u32(params.grid.z);
    let size = params.target.xy;
    let p = vec2<i32>(clamp(floor(in.uv * size), vec2(0.0), size - vec2(1.0)));
    let base = textureLoad(world, p, 0).rgb;
    var col = base;
    let t = globals.time;

    if ((feats & F_LIGHT) != 0u) {
        let ds = params.light.y;
        let luv = (vec2<f32>(p) + vec2(0.5) + vec2(params.light.x)) / (params.light.zw * ds);
        let l = textureSample(light, light_sampler, luv).rgb * LIGHT_RANGE;
        col = base + base * l * params.shade.x + l * l * params.shade.y * 0.6;
    }

    let cell = vec2<i32>(params.target.zw) + p;
    if ((feats & F_RAIN) != 0u) {
        let r = rain_at(cell, t);
        col = mix(col, params.rain_color.rgb, r * params.rain_color.a);
    }

    if ((feats & F_VIGNETTE) != 0u) {
        let q = (in.position.xy - view.viewport.xy) / view.viewport.zw * 2.0 - vec2(1.0);
        let v = smoothstep(0.35, 1.45, length(q * vec2(1.0, 0.85)));
        col *= 1.0 - params.shade.z * v * 1.6;
    }

    if ((feats & F_GRAIN) != 0u) {
        // Per cell, re-rolled 12 times a second: pixel-sized grain, not screen noise.
        let g = hash2(cell.x + i32(floor(t * 12.0)) * 7919, cell.y) - 0.5;
        col *= 1.0 + g * params.shade.w * 2.0;
    }
    return vec4(max(col, vec3(0.0)), 1.0);
}

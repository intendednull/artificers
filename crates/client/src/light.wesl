// C3 emissive pass (post.rs): one texel per `ds × ds` cells, quarter res by default.
// Averages each cell's emissive glow (LUT row 4 B = emissive, row 6 = glow colour), adds fire
// and arc glow for BURNING / CHARGED cells, flickers Flicker materials, then adds the cosmetic
// point lights. Output is light / LIGHT_RANGE (2.0) in Rgba8Unorm.

import bevy_sprite_render::mesh2d::{vertex_output::VertexOutput, view_bindings::globals};

const MAX_LIGHTS: u32 = 48u;

struct EmitParams {
    origin: vec4<f32>,   // xy cell of texel (0,0), z downsample, w light count
    grid: vec4<f32>,     // xy grid size, zw flicker Hz range
    misc: vec4<f32>,     // x flicker depth (fraction)
    lights: array<vec4<f32>, 96>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var cells: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var lut: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> params: EmitParams;

const BURNING: u32 = 2u;
const CHARGED: u32 = 4u;
const ANIM_FLICKER: u32 = 1u;
const TOP_CRUST: u32 = 2u;
const FIRE_GLOW: vec3<f32> = vec3(1.0, 0.262, 0.018);   // #FF8C24 linear
const ARC_GLOW: vec3<f32> = vec3(0.205, 0.888, 1.0);    // #7DF2FF linear

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3(0.055)) / 1.055, vec3(2.4));
    return select(hi, lo, c <= vec3(0.04045));
}

fn hash2(x: i32, y: i32) -> f32 {
    var h = u32(x) * 747796405u + u32(y) * 2891336453u + 1442695041u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return f32(h & 0xffffu) / 65536.0;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let ds = i32(params.origin.z);
    let texel = vec2<i32>(floor(in.position.xy));
    let base = vec2<i32>(params.origin.xy) + texel * ds;
    let grid = vec2<i32>(params.grid.xy);
    let t = globals.time;

    var sum = vec3(0.0);
    for (var dy = 0; dy < ds; dy++) {
        for (var dx = 0; dx < ds; dx++) {
            let c = base + vec2(dx, dy);
            if (any(c < vec2(0)) || any(c >= grid)) {
                continue;
            }
            let cell = textureLoad(cells, c, 0);
            let p = textureLoad(lut, vec2<i32>(i32(cell.r), 4), 0);
            var e = p.b;
            if (e > 0.0) {
                var glow = srgb_to_linear(textureLoad(lut, vec2<i32>(i32(cell.r), 6), 0).rgb);
                let top = u32(round(textureLoad(lut, vec2<i32>(i32(cell.r), 5), 0).b * 255.0));
                if (u32(round(p.a * 255.0)) == ANIM_FLICKER || top == TOP_CRUST) {
                    // Fire/Ember/Lava flicker: per 8×8-cell patch, a rate in the flicker_hz
                    // range, ± flicker depth. Time-only: deterministic per frame.
                    let hz = mix(params.grid.z, params.grid.w, hash2(c.x >> 3, c.y >> 3));
                    let ph = hash2(c.y >> 3, c.x >> 3) * 6.2832;
                    e *= 1.0 + params.misc.x * sin(t * hz * 6.2832 + ph);
                }
                sum += glow * e;
            }
            if ((cell.b & BURNING) != 0u) {
                sum += FIRE_GLOW * 0.6;
            }
            if ((cell.b & CHARGED) != 0u) {
                sum += ARC_GLOW * 0.5;
            }
        }
    }
    sum /= f32(ds * ds);

    let centre = vec2<f32>(base) + vec2(f32(ds) * 0.5);
    let n = min(u32(params.origin.w), MAX_LIGHTS);
    for (var i = 0u; i < n; i++) {
        let pr = params.lights[2u * i];
        let col = params.lights[2u * i + 1u].rgb;
        let d = length(centre - pr.xy) / max(pr.w, 1.0);
        let f = max(0.0, 1.0 - d);
        let f2 = f * f;
        // Blazing incandescent core + wide radial bloom halo so detonations and spells roar.
        sum += col * (f2 * 0.88 + f2 * f2 * 0.85);
    }
    return vec4(min(sum * 0.5, vec3(1.0)), 1.0);
}

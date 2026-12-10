// World pass (tech §2.8): cells → material LUT → colour, nearest by construction, plus a first
// pass of UA §1.3 terrain auto-shading. C1 spike; C2 owns the full pass.
//
// Bindings (CellMaterial in world_render.rs):
//   0 cells: Rgba8Uint, R = mat, G = aux, B = flags, A = shade (tech §2.3)
//   1 lut:   Rgba8Unorm, 64 × 4: rows 0–2 sRGB tones, row 3 = (alpha, shaded, emissive, anim)
//   2 shading: x = rim gain, y = under-shadow, z = auto-shading on

import bevy_sprite_render::mesh2d::{vertex_output::VertexOutput, view_bindings::globals};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var cells: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var lut: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> shading: vec4<f32>;

const BURNING: u32 = 2u;
const CHARGED: u32 = 4u;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3(0.055)) / 1.055, vec3(2.4));
    return select(hi, lo, c <= vec3(0.04045));
}

fn mat_at(p: vec2<i32>, size: vec2<i32>) -> u32 {
    return textureLoad(cells, clamp(p, vec2(0), size - vec2(1)), 0).r;
}

fn params(m: u32) -> vec4<f32> {
    return textureLoad(lut, vec2<i32>(i32(m), 3), 0);
}

// Solid or powder: takes the rim and under-shadow (LUT row 3, G).
fn shaded(m: u32) -> bool {
    return params(m).g > 0.5;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(cells, 0));
    let p = clamp(vec2<i32>(floor(in.uv * vec2<f32>(size))), vec2(0), size - vec2(1));
    let c = textureLoad(cells, p, 0);
    let t = globals.time;

    // Placeholder backdrop (the parallax pass is C2): noir.void at the top to noir.slate_panel.
    let back = mix(srgb_to_linear(vec3(0.035, 0.039, 0.059)),
                   srgb_to_linear(vec3(0.102, 0.118, 0.169)), in.uv.y);
    let m = c.r;
    if m == 0u {
        return vec4(back, 1.0);
    }

    let prm = params(m);
    let anim = u32(round(prm.a * 255.0));
    var tone = min(c.a % 3u, 2u);
    let up = mat_at(p + vec2(0, -1), size);
    // Liquid meniscus: the top row of a liquid takes the highlight tone (UA §1.2 B, Water).
    if anim == 1u && up == 0u {
        tone = 2u;
    }
    var col = srgb_to_linear(textureLoad(lut, vec2<i32>(i32(m), i32(tone)), 0).rgb);

    // Animation from the time uniform alone: no upload needed for flicker or shimmer.
    let phase = f32(p.x) * 1.7 + f32(p.y) * 0.9;
    if anim == 2u {
        col *= 0.8 + 0.25 * sin(t * 11.0 + phase);
    } else if anim == 1u {
        col *= 0.96 + 0.04 * sin(t * 2.0 + f32(p.x) * 0.35 + f32(p.y) * 0.6);
    }
    if (c.b & BURNING) != 0u {
        let ember = srgb_to_linear(vec3(1.0, 0.42, 0.10));
        col = mix(col, ember, 0.35 + 0.25 * sin(t * 9.0 + phase));
    }
    if (c.b & CHARGED) != 0u {
        col = mix(col, vec3(0.6, 0.9, 1.0), 0.3 + 0.3 * step(0.7, sin(t * 23.0 + phase)));
    }

    // UA §1.3 auto-shading, 1 px each: exposed top edge brightens (cool rim), exposed bottom
    // edge darkens. "Exposed" = the neighbour is not a solid or powder.
    if shading.z > 0.5 && shaded(m) {
        let down = mat_at(p + vec2(0, 1), size);
        if !shaded(up) {
            col = col * (1.0 + shading.x) + vec3(0.0, 0.004, 0.012);
        } else if !shaded(down) {
            col *= 1.0 - shading.y;
        }
    }

    return vec4(mix(back, col, prm.r), 1.0);
}

// World pass (tech §2.8, UA §1.2–§1.3): cells → material LUT → micro-pattern → auto-shading,
// composited over a procedural parallax backdrop. Nearest by construction: one cell per fragment.
//
// Bindings (CellMaterial in world_render.rs, LUT layout in palette.rs):
//   0 cells:  Rgba8Uint, R = mat, G = aux, B = flags, A = shade (tech §2.3)
//   1 lut:    Rgba8Unorm, 64 × 8 (tones, params, pattern, glow, wet tint)
//   2 params: WorldParams (render.ron constants, feature bits)
//
// The quad is the grid plus a 1-cell ring, drawn as the arena border.

import bevy_sprite_render::mesh2d::{vertex_output::VertexOutput, view_bindings::{globals, view}};

struct WorldParams {
    edges: vec4<f32>,       // x cool rim, y under-shadow 1, z under-shadow 2, w wet sheen
    misc: vec4<f32>,        // x warm rim, y warm tint mix, z feature bits, w Lab sand id or zero
    occl_depth: vec4<f32>,  // step depths in px, ascending (255 = unused)
    occl_pct: vec4<f32>,
    warm_tint: vec4<f32>,
    zenith: vec4<f32>,
    mid: vec4<f32>,
    horizon: vec4<f32>,
    border: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var cells: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var lut: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> params: WorldParams;

const BURNING: u32 = 2u;
const CHARGED: u32 = 4u;

const F_SHADED: u32 = 1u;
const F_WETTING: u32 = 2u;

const ANIM_FLICKER: u32 = 1u;
const ANIM_LIQUID: u32 = 2u;
const ANIM_WISP: u32 = 3u;
const ANIM_GLINT: u32 = 4u;

const PAT_COARSE: u32 = 1u;
const PAT_PLANKS: u32 = 2u;
const PAT_PANELS: u32 = 3u;
const PAT_RIPPLE: u32 = 4u;
const PAT_CLUMPS: u32 = 5u;

const TOP_MENISCUS: u32 = 1u;
const TOP_CRUST: u32 = 2u;
const TOP_BUBBLES: u32 = 3u;
const TOP_SHEEN: u32 = 4u;

const EDGE_SOFT: u32 = 2u;
const EDGE_RUNES: u32 = 3u;
// Bedrock rune flecks (Neon C3 P2).
const RUNE_INK: vec3<f32> = vec3(0.0194, 0.0152, 0.0369); // #262036
// Petrol shimmer partner of the Oil highlight tone (Neon's C2 note: #583E7A / #3B7A8C).
const SHEEN_TEAL: vec3<f32> = vec3(0.0436, 0.1946, 0.2623);

const FEAT_SHADING: u32 = 1u;
const FEAT_BACKDROP: u32 = 2u;

// ---------------------------------------------------------------------------------- helpers

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3(0.055)) / 1.055, vec3(2.4));
    return select(hi, lo, c <= vec3(0.04045));
}

// PCG-style integer hash → [0, 1).
fn hash2(x: i32, y: i32) -> f32 {
    var h = u32(x) * 747796405u + u32(y) * 2891336453u + 1442695041u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return f32(h & 0xffffu) / 65536.0;
}

fn mat_at(p: vec2<i32>, size: vec2<i32>) -> u32 {
    return textureLoad(cells, clamp(p, vec2(0), size - vec2(1)), 0).r;
}

fn lut_row(m: u32, row: i32) -> vec4<f32> {
    return textureLoad(lut, vec2<i32>(i32(m), row), 0);
}

fn bits(v: f32) -> u32 {
    return u32(round(v * 255.0));
}

fn mat_flags(m: u32) -> u32 {
    return bits(lut_row(m, 4).g);
}

fn is_shaded(m: u32) -> bool {
    return (mat_flags(m) & F_SHADED) != 0u;
}

fn tone_color(m: u32, tone: u32) -> vec3<f32> {
    return srgb_to_linear(lut_row(m, i32(tone)).rgb);
}

// Weighted pick over a dark / mid / highlight ramp: `dark` and `dark + mid` are cut points.
fn pick(v: f32, dark: f32, mid: f32) -> u32 {
    if v < dark { return 0u; }
    if v < dark + mid { return 1u; }
    return 2u;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

// ---------------------------------------------------------------------------------- backdrop
// Three procedural layers, all kept within the 8–18 % luminance band (CD §5.1, Neon C1 review):
// far rain-veiled gothic spires, mid arcades and iron pipes, near drifting dust.
// `q` is in cells (y down); `cam` is the camera offset from the arena centre, in cells (y down).

fn backdrop(q: vec2<f32>, cam: vec2<f32>, size: vec2<f32>, t: f32) -> vec3<f32> {
    let zenith = params.zenith.rgb;
    let mid = params.mid.rgb;
    let horizon = params.horizon.rgb;
    let v = clamp(q.y / size.y, 0.0, 1.0);
    var col = mix(zenith, horizon, smoothstep(0.0, 1.0, v));

    // Far: spires (parallax 0.25).
    let f = q - cam * 0.75;
    let bw = 14.0;
    let bx = i32(floor(f.x / bw));
    let u = fract(f.x / bw);
    if hash2(bx, 11) > 0.18 {
        var top = size.y - 70.0 - hash2(bx, 12) * 90.0;
        if hash2(bx, 13) > 0.45 {
            top -= (1.0 - abs(2.0 * u - 1.0)) * (10.0 + hash2(bx, 14) * 22.0); // pointed roof
        }
        if f.y > top {
            // Rain-veiled: farther up reads lighter (haze), never above the horizon tone.
            var s = mix(mid * 0.85, horizon * 0.95, 0.35 + 0.35 * v);
            // A few dim lit windows.
            let wx = i32(floor(f.x / 3.0));
            let wy = i32(floor(f.y / 5.0));
            if (i32(floor(f.x)) % 3) == 1 && (i32(floor(f.y)) % 5) < 2 && hash2(wx, wy) > 0.93 {
                s = mix(s, srgb_to_linear(vec3(0.30, 0.22, 0.10)), 0.5);
            }
            col = s;
        }
    }

    // Mid: arcade with iron pipes (parallax 0.5).
    let m = q - cam * 0.5;
    let period = 56.0;
    let ux = (m.x / period - floor(m.x / period)) * period;
    let arcade_top = size.y - 110.0;
    if m.y > arcade_top {
        let r = 22.0;
        let dx = ux - 30.0;
        let spring = arcade_top + 34.0; // where the arch springs from the pillars
        let open = ux > 8.0 && ux < 52.0 && (m.y > spring || (m.y > spring - sqrt(max(r * r - dx * dx, 0.0))));
        if !open {
            col = mid * 0.78;
        }
    }
    let pipe_y = arcade_top - 14.0;
    if (m.y > pipe_y && m.y < pipe_y + 2.0) || (m.y > pipe_y + 5.0 && m.y < pipe_y + 6.0) {
        col = mix(col, mid, 0.85);
        if (i32(floor(m.x)) % 40) < 2 {
            col = mid * 1.05; // joints
        }
    }

    // Near: dust motes drifting down-right (parallax 0.85).
    let d = q - cam * 0.15 + vec2(t * 1.5, t * 3.0);
    let cx = i32(floor(d.x / 9.0));
    let cy = i32(floor(d.y / 9.0));
    if hash2(cx, cy) > 0.86 {
        let mx = i32(floor(d.x)) - cx * 9;
        let my = i32(floor(d.y)) - cy * 9;
        if mx == i32(hash2(cy, cx) * 8.0) && my == i32(hash2(cx + 7, cy) * 8.0) {
            col = mix(col, horizon * 1.25, 0.6);
        }
    }
    // Clamp to the luminance ceiling (≤ 20 %).
    let l = luma(col);
    if l > 0.2 {
        col *= 0.2 / l;
    }
    return col;
}

// ---------------------------------------------------------------------------------- materials

// The tone of a cell from its material's micro-pattern (Neon C1 review).
fn pattern_tone(m: u32, c: vec4<u32>, p: vec2<i32>, size: vec2<i32>, up: u32, t: f32) -> u32 {
    let row5 = lut_row(m, 5);
    let pat = bits(row5.r);
    let top = bits(row5.b);
    let count = max(bits(row5.a), 1u);
    let exposed_top = !is_shaded(up) && (mat_flags(up) & 4u) == 0u && up != m;
    switch pat {
        case PAT_COARSE: {
            // 70 % coarse 4×2 blocks + 30 % fine grain; ~30 % dark / 55 % mid / 15 % highlight.
            let v = 0.7 * hash2(p.x >> 2u, p.y >> 1u) + 0.3 * hash2(p.x, p.y + 977);
            return pick(v, 0.30, 0.55);
        }
        case PAT_PLANKS: {
            if (p.y & 3) == 0 { return 0u; } // plank seam every 4 rows
            return pick(hash2(p.x >> 3u, p.y), 0.2, 0.6);
        }
        case PAT_PANELS: {
            let lx = p.x & 15;
            let ly = p.y % 12;
            if lx == 0 || ly == 0 { return 0u; } // panel seams
            if lx == 2 && ly == 2 { return 2u; } // rivets
            if exposed_top { return 2u; }       // brass edge
            return 1u;
        }
        case PAT_RIPPLE: {
            if exposed_top && (top == TOP_MENISCUS || top == TOP_SHEEN) { return 2u; }
            // Calm body: slow horizontal ripples, mostly mid/dark.
            let shift = i32(floor(t * 2.0));
            let v = hash2((p.x + shift) >> 2u, p.y);
            return pick(v, 0.35, 0.55);
        }
        case PAT_CLUMPS: {
            if exposed_top && top == TOP_CRUST { return 0u; }
            if top == TOP_BUBBLES && hash2(p.x, i32(floor(f32(p.y) + t * 6.0))) > 0.9 {
                return 2u; // rising bubbles
            }
            // Soft horizontal clumps: 1-D value noise along each 2-row band, drifting slowly.
            let fx = (f32(p.x) + t * 1.5) / 5.0 + hash2(p.y >> 1u, 3) * 7.0;
            let i = i32(floor(fx));
            let band = p.y >> 1u;
            let v = mix(hash2(i, band), hash2(i + 1, band), smoothstep(0.0, 1.0, fract(fx)));
            if top == TOP_BUBBLES { return pick(v, 0.12, 0.88); } // smooth body
            return pick(v, 0.3, 0.45);
        }
        default: {
            return (c.a % count);
        }
    }
}

// Depth of a shaded cell, in occlusion steps: the largest step whose ring (4 axis samples at
// that distance) is still all shaded.
fn occlusion(p: vec2<i32>, size: vec2<i32>) -> f32 {
    var amount = 0.0;
    for (var i = 0; i < 4; i++) {
        let d = params.occl_depth[i];
        if d > 254.0 { break; }
        let k = i32(d);
        if !(is_shaded(mat_at(p + vec2(k, 0), size)) && is_shaded(mat_at(p - vec2(k, 0), size))
            && is_shaded(mat_at(p + vec2(0, k), size)) && is_shaded(mat_at(p - vec2(0, k), size))) {
            break;
        }
        amount = params.occl_pct[i];
    }
    return amount;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(cells, 0));
    let sizef = vec2<f32>(size);
    let q = in.uv * (sizef + vec2(2.0)) - vec2(1.0);
    let p = vec2<i32>(floor(q));
    if p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y {
        return vec4(params.border.rgb, 1.0);
    }
    let t = globals.time;
    let feat = u32(params.misc.z);
    let cam = vec2(view.world_position.x, -view.world_position.y);

    let c = textureLoad(cells, p, 0);
    let m = c.r;
    // A workshop has real layers behind the terrain. Other maps have
    // their procedural sky baked into the cell material as before.
    // In Practice a dry painting supplies the art behind the actual
    // Bedrock colliders. Water, sand and anything a player paints remain live.
    let sluice = params.misc.w < -0.5;
    if (m == 0u && abs(params.misc.w) > 0.5) || (sluice && m == 1u) { discard; }
    var back = params.zenith.rgb;
    if (feat & FEAT_BACKDROP) != 0u {
        back = backdrop(q, cam, sizef, t);
    } else {
        back = mix(params.zenith.rgb, params.horizon.rgb, q.y / sizef.y);
    }

    if m == 0u {
        return vec4(back, 1.0);
    }

    let prm = lut_row(m, 4);
    let flags = bits(prm.g);
    let anim = bits(prm.a);
    let up = mat_at(p + vec2(0, -1), size);
    let tone = pattern_tone(m, c, p, size, up, t);
    var col = tone_color(m, tone);
    // Positive values of misc.w select the Lab sand. Darken the cross-section under the bronze
    // lip, with a lit surface that follows each actual grain as it falls.
    // The normal cell flags, reflections and material shading still apply.
    if params.misc.w > 0.5 && m == u32(max(0.0,params.misc.w)) {
        let depth = smoothstep(0.0, 12.0, f32(p.y - (size.y - 46)));
        let grain = hash2(p.x, p.y * 7 + 3);
        let amber = mix(vec3(0.295, 0.111, 0.052), vec3(0.077, 0.038, 0.043), depth);
        col = mix(amber * (0.82 + grain * 0.29), col, 0.17);
        if up != m {
            col = mix(col, vec3(0.545, 0.225, 0.081), 0.50 + 0.3 * grain);
        }
    }
    // Neon C3 carry-over: below the top 3 px, ripple highlights soften 25 % toward mid so deep
    // water reads calm, not streaky.
    if tone == 2u && bits(lut_row(m, 5).r) == PAT_RIPPLE && up == m
        && mat_at(p + vec2(0, -2), size) == m && mat_at(p + vec2(0, -3), size) == m {
        col = mix(col, tone_color(m, 1u), 0.25);
    }
    var alpha = prm.r;
    // Oil's 1 px iridescent top: shimmer between its highlight tone and teal.
    if bits(lut_row(m, 5).b) == TOP_SHEEN && up == 0u {
        col = mix(col, SHEEN_TEAL, 0.5 + 0.5 * sin(t * 1.7 + f32(p.x) * 0.45));
    }

    if sluice && m == 15u {
        // The highlight follows the true free surface including new pools,
        // never a fixed row from the illustration.
        let lit = 0.5 + 0.5 * sin(0.32 * f32(p.x) + 2.7 * t);
        col = mix(col, vec3(0.009,0.245,0.260),0.67);
        if up == 0u {
            col = mix(vec3(0.065,0.55,0.52),vec3(0.58,1.0,0.87),lit);
        }
        alpha = 0.96;
    }

    // Animation from the time uniform alone (no upload).
    let phase = f32(p.x) * 1.7 + f32(p.y) * 0.9;
    if anim == ANIM_FLICKER {
        col *= 0.8 + 0.25 * sin(t * 11.0 + phase);
    } else if anim == ANIM_LIQUID {
        col *= 0.97 + 0.03 * sin(t * 2.0 + f32(p.x) * 0.35 + f32(p.y) * 0.6);
    } else if anim == ANIM_WISP {
        alpha *= 0.85 + 0.15 * sin(t * 1.3 + f32(p.x) * 0.21 + f32(p.y) * 0.13);
    } else if anim == ANIM_GLINT {
        // Sparse glints that wander over time.
        if hash2(p.x * 3 + i32(floor(t * 3.0)), p.y) > 0.985 {
            col = tone_color(m, 2u) * 1.15;
        }
    }
    if (c.b & BURNING) != 0u {
        let ember = srgb_to_linear(vec3(1.0, 0.42, 0.10));
        col = mix(col, ember, 0.35 + 0.25 * sin(t * 9.0 + phase));
    }
    if (c.b & CHARGED) != 0u {
        col = mix(col, vec3(0.6, 0.9, 1.0), 0.3 + 0.3 * step(0.7, sin(t * 23.0 + phase)));
    }

    // UA §1.3 auto-shading (render.ron). "Exposed" = the neighbour is not solid or powder.
    if (feat & FEAT_SHADING) != 0u && (flags & F_SHADED) != 0u {
        let down = mat_at(p + vec2(0, 1), size);
        let left = mat_at(p + vec2(-1, 0), size);
        let right = mat_at(p + vec2(1, 0), size);
        let edge = bits(lut_row(m, 6).a);
        // Soft materials break their rim: ~1/3 of 2-px runs drop it, the rest rim at 60 %.
        let soft = edge == EDGE_SOFT;
        let rim_k = select(1.0, select(0.6, 0.0, hash2(p.x >> 1u, p.y + 41) < 0.33), soft);
        if edge == EDGE_RUNES && hash2(p.x, p.y * 3 + 7) < 0.04 {
            col = RUNE_INK;
        } else if !is_shaded(up) {
            if bits(lut_row(m, 5).g) == 1u {
                col = mix(col * (1.0 + params.misc.x * rim_k), params.warm_tint.rgb, params.misc.y * rim_k);
            } else {
                col = col * (1.0 + params.edges.x * rim_k) + vec3(0.0, 0.004, 0.012) * rim_k; // cool moonlit
            }
        } else if !is_shaded(down) {
            col *= 1.0 - params.edges.y;
        } else if !is_shaded(mat_at(p + vec2(0, 2), size)) {
            col *= 1.0 - params.edges.z;
        } else {
            col *= 1.0 - occlusion(p, size);
        }
        // Wet sheen: touching a wetting liquid (tinted per liquid, row 7).
        for (var i = 0; i < 4; i++) {
            var n = up;
            if i == 1 { n = down; }
            if i == 2 { n = left; }
            if i == 3 { n = right; }
            if (mat_flags(n) & F_WETTING) != 0u {
                let tint = lut_row(n, 7);
                col *= 1.0 + params.edges.w;
                if tint.a > 0.5 {
                    col = mix(col, srgb_to_linear(tint.rgb), params.edges.w);
                }
                break;
            }
        }
    }

    return vec4(mix(back, col, alpha), 1.0);
}

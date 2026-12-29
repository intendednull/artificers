// World pass (tech §2.8, UA §1.2–§1.3): cells → material LUT → micro-pattern → auto-shading,
// composited over a procedural parallax backdrop. Nearest by construction: one cell per fragment.
//
// Bindings (CellMaterial in world_render.rs, LUT layout in palette.rs):
//   0 cells:  Rg8Uint, R = mat, G = flags and shade (top two bits)
//   1 lut:    Rgba8Unorm, 64 × 8 (tones, params, pattern, glow, wet tint)
//   3 sky:    shared biome matte (sRGB)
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
    pigments: array<vec4<f32>, 4>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var cells: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var lut: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> params: WorldParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sky: texture_2d<f32>;

const BURNING: u32 = 2u;
const CHARGED: u32 = 4u;

const F_SHADED: u32 = 1u;
const F_WETTING: u32 = 2u;
const F_LIQUID: u32 = 4u;

const ANIM_FLICKER: u32 = 1u;
const ANIM_WISP: u32 = 3u;
const ANIM_GLINT: u32 = 4u;

const PAT_COARSE: u32 = 1u;
const PAT_PLANKS: u32 = 2u;
const PAT_PANELS: u32 = 3u;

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
const FEAT_REDUCED: u32 = 4u;
const FEAT_FULL_TIDE: u32 = 8u;
const FEAT_WAITING_FIRE: u32 = 16u;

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

// While the world stands its flames do too. Draw loose ones a cell beside or above their place, another way about
// six times a second, about as lively as when they burn. Everything they rest on or in stays where it is.
fn waiting_flame(own: vec4<u32>, p: vec2<i32>, size: vec2<i32>, t: f32) -> vec4<u32> {
    let flame = own.r != 0u && bits(lut_row(own.r, 4).a) == ANIM_FLICKER;
    if own.r != 0u && !flame { return own; }
    // Neighbours change at different moments.
    let beat = i32(floor(t * 6.0 + 4.0 * hash2(p.x >> 1u, p.y >> 1u)));
    let side = i32(floor(3.0 * hash2(p.x + 31 * beat, p.y))) - 1;
    let below = i32(floor(2.0 * hash2(p.x, p.y + 17 * beat)));
    let lit = textureLoad(cells, clamp(p + vec2(side, below), vec2(0), size - vec2(1)), 0);
    if lit.r != 0u && bits(lut_row(lit.r, 4).a) == ANIM_FLICKER {
        // Another of its three colours as well.
        let shade = u32(floor(4.0 * hash2(p.x + beat, p.y - beat)));
        return vec4(lit.r, (lit.g & 6u) | (shade << 6u), 0u, 0u);
    }
    if flame && lit.r == 0u { return vec4(0u); }
    return own;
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

// The matte follows the far plane. Near pollen moves independently.
// Parallax fades out at each edge so the finite sky never tiles.
fn arena_sky(q: vec2<f32>, cam: vec2<f32>, size: vec2<f32>, t: f32) -> vec3<f32> {
    let uv = q / size;
    let depth = 4.0 * uv * (vec2(1.0) - uv);
    let st = clamp(uv - 0.32 * depth * cam / size, vec2(0.0), vec2(0.99999));
    let dim = vec2<f32>(textureDimensions(sky, 0));
    var color = textureLoad(sky, vec2<i32>(st * dim), 0).rgb;
    let d = vec2<i32>(floor(q - cam * 0.15 + vec2(t * 1.5, t * 2.0)));
    if hash2(d.x, d.y) > 0.999 {
        color = mix(color, params.pigments[2].rgb, 0.32);
    }
    return color * min(1.0, 0.18 / max(luma(color), 0.001));
}

// Pigment follows actual material boundaries after every cut or spill.
// Keep the LUT pattern (including panel seams) and all reactive overlays.
fn mineral(m: u32, p: vec2<i32>, size: vec2<i32>, up: u32, tone: u32) -> vec3<f32> {
    let trim = params.pigments[2].rgb;
    var body = params.pigments[0].rgb;
    var grain = hash2(p.x >> 2u, p.y >> 1u);
    if m == 3u {
        body = params.pigments[1].rgb;
        // Ragged turf, frost or copper crust on the top few dirt cells.
        if up == 0u {
            let sparkle = hash2(p.x, p.y);
            if trim.g > 2.0 * trim.b && trim.g > trim.r && sparkle < 0.08 {
                return vec3(1.0, 0.74, 0.38);
            }
            return trim * (0.86 + 0.30 * sparkle);
        }
        if up == m {
            for (var i = 2; i <= 5; i += 1) {
                let above = mat_at(p - vec2(0, i), size);
                if above == 0u && f32(i) <= 3.0 + grain * 3.0 {
                    return mix(trim, body, f32(i - 1) * 0.21);
                }
                if above != m { break; }
            }
        }
    } else if m == 5u {
        body = params.pigments[3].rgb;
        grain = hash2(p.x >> 4u, p.y / 12);
        if (p.y % 12) == 1 && ((p.x + p.y) & 7) < 3 {
            body = mix(body, trim, 0.58);
        }
    } else {
        // Offset rock courses and small inclusions in the masonry.
        let course = p.y / 8;
        let bx = (p.x + 7 * (course & 1)) % 17;
        if bx == 0 || (p.y & 7) == 0 { body *= 0.70; }
        if hash2(p.x, p.y) > 0.987 { body = mix(body, trim, 0.22); }
    }
    if up == 0u { return mix(body, trim, 0.54); }
    return body * (0.43 + 0.37 * f32(tone) + 0.35 * grain);
}

// ---------------------------------------------------------------------------------- materials

// The tone of a cell from its material's micro-pattern (Neon C1 review).
fn pattern_tone(m: u32, c: vec4<u32>, p: vec2<i32>, up: u32) -> u32 {
    let row5 = lut_row(m, 5);
    let pat = bits(row5.r);
    let count = max(bits(row5.a), 1u);
    let exposed_top = !is_shaded(up) && (mat_flags(up) & F_LIQUID) == 0u && up != m;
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
        default: {
            return ((c.g >> 6u) % count);
        }
    }
}

// A second layer of light through the real liquid cells. The neighbours shape
// the surface, falling sheets and deep pools. We never warp the cell boundary.
// Two crossing waves refract a moving band of light into shorter glints.
fn liquid_light(m: u32, p: vec2<i32>, size: vec2<i32>, up: u32, t: f32) -> vec3<f32> {
    let top = bits(lut_row(m, 5).b);
    let dark = tone_color(m, 0u);
    let mid = tone_color(m, 1u);
    let light = tone_color(m, 2u);
    let x = f32(p.x);
    let y = f32(p.y);
    let left = mat_at(p + vec2(-1, 0), size);
    let right = mat_at(p + vec2(1, 0), size);
    let down = mat_at(p + vec2(0, 1), size);
    let surface = up != m && (mat_flags(up) & (F_SHADED | F_LIQUID)) == 0u;
    let lip = left == 0u || right == 0u;
    let falling = lip && (down == 0u || up == m);
    // Four discrete bands of depth are enough at one cell per fragment.
    var depth = 0.0;
    if up == m {
        depth = 0.22;
        if mat_at(p - vec2(0, 3), size) == m {
            depth = 0.46;
            if mat_at(p - vec2(0, 7), size) == m {
                depth = select(0.73, 1.0, mat_at(p - vec2(0, 14), size) == m);
            }
        }
    }
    let swell = sin(0.17*x + 1.6*t + 0.6*sin(y*0.15));
    let cross_wave = sin(0.088*x - 0.23*y - 1.07*t);
    let wave = 0.5 + 0.25*(swell + cross_wave);
    let stripe = sin(0.83*y + 1.8*swell + 2.7*cross_wave + 1.1*t);
    let caustic = smoothstep(0.78, 0.99, stripe)*smoothstep(0.27, 0.88, wave);
    let glint = smoothstep(0.57, 0.92, wave);
    var body = mix(dark, mid, (0.73 + 0.26*wave) * (1.0 - 0.76*depth));
    body = mix(body, light, caustic*(0.44 - 0.31*depth));
    var rim = mix(light, vec3(1.0), 0.14 + 0.47*glint);
    if top == TOP_CRUST {
        // A slowly folding skin of cooled rock broken by yellow seams.
        let fold = sin(0.28*x + cross_wave*2.5 + 0.37*t) + sin(0.44*y - swell);
        let fissure = 1.0 - smoothstep(0.0, 0.42, abs(fold));
        body = mix(mix(dark, mid, 0.48 + 0.22*fold), light, 0.93*fissure);
        rim = mix(dark*0.44, light, fissure);
    } else if top == TOP_SHEEN {
        let film = mix(light, SHEEN_TEAL, 0.5 + 0.5*sin(0.34*x + 1.8*t + cross_wave));
        rim = mix(film, vec3(0.49, 0.82, 0.88), 0.4*glint);
        body = mix(body, film, (1.0-depth)*(0.19 + caustic*0.56));
    } else if top == TOP_BUBBLES {
        // Tiny rising bubbles, staggered vertically so neighbouring columns
        // never pop in unison. Lit on top with a dark crescent underneath.
        let lane = p.x >> 3u;
        let by = y + t*5.0 + 61.0*hash2(lane, 7);
        let spot = vec2(f32(p.x & 7) - 2.0 - 3.0*hash2(lane, i32(floor(by/11.0))),
                        fract(by/11.0)*11.0 - 5.5);
        let r2 = dot(spot, spot);
        if r2 < 3.6 {
            body = select(mix(dark, mid, 0.3), light, spot.y < -0.3 || spot.x < -0.8);
        }
    } else if top != TOP_MENISCUS {
        // Slime and Arcane Flux have two-tone marbling in the palette.
        body = mix(body, light, smoothstep(0.65, 0.99, stripe)*0.62);
    }
    if surface { return rim; }
    if falling {
        let streak = 0.5 + 0.5*sin(y*0.59 - t*6.5 + x*0.35);
        return mix(body, light, 0.15 + 0.5*streak);
    }
    if down != m { return body*0.76; }
    return body;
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

// The last rise leaves lethal heat even when the liquid drains away.
// Draw behind actors and aiming marks. The scalloped rim and cinders
// stay legible with motion disabled and without the optional bloom pass.
fn final_tide_color(base: vec3<f32>, p: vec2<i32>, size: vec2<i32>, m: u32, feat: u32, t: f32) -> vec3<f32> {
    if (feat & FEAT_FULL_TIDE) == 0u { return base; }
    let clock = select(t, 0.0, (feat & FEAT_REDUCED) != 0u);
    let uv = vec2<f32>(p);
    let d = min(p, size - vec2(1) - p);
    let edge_dist = f32(min(d.x, d.y));
    let height = uv.y / f32(size.y);
    let arc = sin(uv.x * 0.107 + uv.y * 0.046 + 2.3 * clock);
    let ripple = 0.5 + 0.5 * sin(uv.y * 0.12 + arc + 2.8 * clock);
    let rim = 1.0 - smoothstep(0.0, 17.0 + 5.0 * arc, edge_dist);
    let fire = vec3(1.0, 0.12, 0.008);
    let gold = vec3(1.0, 0.50, 0.075);
    var col = base * vec3(1.0, 0.85, 0.79);
    col += fire * (0.046 + 0.052 * height + 0.024 * ripple + 0.18 * rim);
    if m == 0u {
        // One small floating coal per irregular patch of air. Keep clear
        // space between them so the terrain and projectiles stand out.
        let drift = vec2<i32>(p.x, p.y + i32(floor(clock * 11.0)));
        let tile = drift / vec2(16, 19);
        let seed = hash2(tile.x, tile.y);
        let spark = tile * vec2(16, 19) + vec2<i32>(i32(2.0 + seed * 12.0), i32(1.0 + fract(seed * 31.0) * 15.0));
        let offset = abs(drift - spark);
        if offset.x == 0 && offset.y <= 1 && seed > 0.34 {
            col = mix(col, gold, select(0.23, 0.85, offset.y == 0));
        }
    } else if bits(lut_row(m, 5).b) == TOP_CRUST {
        col += mix(fire, gold, ripple) * (0.2 + 0.18 * ripple);
    }
    // Alternating bright coals on the outline read even on a fiery map.
    if edge_dist < 2.0 {
        let along = select(p.y, p.x, d.x > d.y);
        col = mix(fire, gold, select(0.0, 1.0, (along % 12) < 6));
    }
    return col;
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

    var c = textureLoad(cells, p, 0);
    if (feat & FEAT_WAITING_FIRE) != 0u && (feat & FEAT_REDUCED) == 0u {
        c = waiting_flame(c, p, size, t);
    }
    let m = c.r;
    // A workshop has real layers behind the terrain. Other maps have
    // their procedural sky baked into the cell material as before.
    // In Practice a dry painting supplies the art behind the actual
    // Bedrock colliders. Water, sand and anything a player paints remain live.
    let sluice = params.misc.w < -0.5;
    if (m == 0u && abs(params.misc.w) > 0.5) || (sluice && m == 1u) { discard; }
    var back = params.zenith.rgb;
    if (feat & FEAT_BACKDROP) != 0u {
        if params.pigments[0].a > 0.5 && abs(params.misc.w) < 0.5 {
            back = arena_sky(q, cam, sizef, t);
        } else {
            back = backdrop(q, cam, sizef, t);
        }
    } else {
        back = mix(params.zenith.rgb, params.horizon.rgb, q.y / sizef.y);
    }

    if m == 0u {
        return vec4(final_tide_color(back, p, size, m, feat, t), 1.0);
    }

    let prm = lut_row(m, 4);
    let flags = bits(prm.g);
    let anim = bits(prm.a);
    let up = mat_at(p + vec2(0, -1), size);
    var col: vec3<f32>;
    if (flags & F_LIQUID) != 0u {
        let wave_time = select(t, 0.0, (feat & FEAT_REDUCED) != 0u);
        col = liquid_light(m, p, size, up, wave_time);
    } else {
        let tone = pattern_tone(m, c, p, up);
        if params.pigments[0].a > 0.5 && abs(params.misc.w) < 0.5 && (m == 2u || m == 3u || m == 5u) {
            col = mineral(m, p, size, up, tone);
        } else {
            col = tone_color(m, tone);
        }
    }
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
    var alpha = prm.r;
    if sluice && m == 15u {
        // The highlight follows the true free surface including new pools,
        // never a fixed row from the illustration.
        let lit = 0.5 + 0.5 * sin(0.32 * f32(p.x) + 2.7 * select(t, 0.0, (feat & FEAT_REDUCED) != 0u));
        col = mix(col, vec3(0.009,0.245,0.260),0.52);
        if up == 0u {
            col = mix(vec3(0.065,0.55,0.52),vec3(0.58,1.0,0.87),lit);
        }
        alpha = 0.96;
    }

    // Animation from the time uniform alone (no upload).
    let phase = f32(p.x) * 1.7 + f32(p.y) * 0.9;
    if anim == ANIM_FLICKER {
        col *= 0.8 + 0.25 * sin(t * 11.0 + phase);
    } else if anim == ANIM_WISP {
        alpha *= 0.85 + 0.15 * sin(t * 1.3 + f32(p.x) * 0.21 + f32(p.y) * 0.13);
    } else if anim == ANIM_GLINT {
        // Sparse glints that wander over time.
        if hash2(p.x * 3 + i32(floor(t * 3.0)), p.y) > 0.985 {
            col = tone_color(m, 2u) * 1.15;
        }
    }
    if (c.g & BURNING) != 0u {
        let ember = srgb_to_linear(vec3(1.0, 0.42, 0.10));
        col = mix(col, ember, 0.35 + 0.25 * sin(t * 9.0 + phase));
    }
    if (c.g & CHARGED) != 0u {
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

    return vec4(final_tide_color(mix(back, col, alpha), p, size, m, feat, t), 1.0);
}

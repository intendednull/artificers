// Decoupled gas/fluid presentation pass (Option A prototype).
//
// The 64×36 integer snapshot arrives in two RGBA8 textures and one RG8 texture.
//   0 gas_dens: R = combustible gas, G = flame, B = steam, A = gust (0..1)
//   1 gas_vel:  RG = velocity * 0.125 + 0.5, B = acid mist, A = aether
//   6 gas_neutral: R = neutral density, G = the look of each gas (unfiltered)
//   2 cells:    the real Rgba8Uint world cell texture (exact pixel-accurate terrain clip!)
//   3 lut:      the real material LUT (row 4 .g bit 0 = F_SHADED for solid/powder)
//   4 params:   GasParams uniform (time, mode: 0=enhanced / 1=raw, grid_w, grid_h)

import bevy_sprite_render::mesh2d::{vertex_output::VertexOutput, view_bindings::globals};

struct GasParams {
    // x = time (s), y = mode (0.0 enhanced, 1.0 raw), z = grid_w, w = grid_h
    cfg: vec4<f32>,
    // x = intensity, y = active (0/1), z = unused, w = unused
    extra: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var gas_dens: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var gas_vel: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var cells: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var lut: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var<uniform> params: GasParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var gas_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var gas_neutral: texture_2d<f32>;

const F_SHADED: u32 = 1u;
const F_LIQUID: u32 = 4u;

// Where contact starts to hurt, as in `sim/gas.rs`, of the densest gas.
const BURNS: f32 = 900.0 / 4096.0;
const CHOKES: f32 = 900.0 / 4096.0;
const SCALDS: f32 = 1100.0 / 4096.0;

fn hash2(ix: i32, iy: i32) -> f32 {
    var h = u32(ix) * 747796405u + u32(iy) * 2891336453u + 1442695041u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return f32(h & 0xffffu) / 65536.0;
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2(3.0) - 2.0 * f);
    let ix = i32(i.x);
    let iy = i32(i.y);
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p: vec2<f32>) -> f32 {
    let n1 = value_noise(p);
    let n2 = value_noise(p * 2.03 + vec2(11.7, 3.1));
    return n1 * 0.65 + n2 * 0.35;
}

// A warped layer of overlapping rounded puffs. The nearest two surfaces give
// both the light-facing slope and a narrow occlusion valley at their join.
fn billow(p: vec2<f32>) -> vec2<f32> {
    let tile = vec2<i32>(floor(p));
    let local = fract(p);
    var nearest = 8.0;
    var second = 8.0;
    var slope = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let seed = hash2(tile.x + x, tile.y + y);
            let center = vec2<f32>(f32(x), f32(y)) + vec2(0.03) + 0.94 * fract(vec2(seed, seed * 237.0));
            let v = local - center;
            let d = dot(v, v) + seed * 0.27;
            second = min(second, max(d, nearest));
            if d < nearest {
                nearest = d;
                slope = dot(v, vec2(-0.6, -0.8));
            }
        }
    }
    let seam = smoothstep(0.0, 0.44, second - nearest);
    return vec2(1.0 - smoothstep(0.03, 0.64, nearest), slope * seam + 0.08 * (seam - 1.0));
}

fn cell_flags(p: vec2<i32>, size: vec2<i32>) -> u32 {
    let cp = clamp(p, vec2(0), size - vec2(1));
    let m = textureLoad(cells, cp, 0).r;
    if m == 0u {
        return 0u;
    }
    return u32(round(textureLoad(lut, vec2<i32>(i32(m), 4), 0).g * 255.0));
}

fn is_solid(p: vec2<i32>, size: vec2<i32>) -> bool {
    return (cell_flags(p, size) & F_SHADED) != 0u;
}

fn sample_dens_uv(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(gas_dens, gas_sampler, uv, 0.0);
}

fn sample_vel_uv(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(gas_vel, gas_sampler, uv, 0.0);
}

fn neutral_density(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(gas_neutral, gas_sampler, uv, 0.0).r;
}

// These IDs follow gas_render/flavor.rs. Read them without interpolation:
// two overlapping materials must never blend into a third by accident.
//
// One byte names the look of each gas in the cell on its own: white, heavy, oil
// and flame. Zero is the plain look of that gas. Steam and Flux have only one.
fn looks_at(uv: vec2<f32>, size: vec2<i32>) -> vec4<u32> {
    let p = clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2(0), size - vec2(1));
    let code = u32(round(textureLoad(gas_neutral, p, 0).g * 255.0));
    let white = (code >> 5u) & 3u;
    let oil = (code >> 3u) & 3u;
    return vec4(
        select(0u, white + 11u, white > 0u),
        code & 7u,
        select(0u, oil + 4u, oil > 0u),
        (code >> 7u) * 11u,
    );
}

fn weigh(density: f32) -> f32 {
    return density * density;
}

// The share of a cloud kept for a gas dense enough to hurt, whatever else is
// there. `hurts` is where the simulation starts its damage. Three can hurt.
fn kept(density: f32, hurts: f32) -> f32 {
    return 0.25 * smoothstep(hurts * 0.7, hurts, density);
}

fn stroke(dist: f32, width: f32) -> f32 {
    return clamp(1.0 - abs(dist) / width, 0.0, 1.0);
}

// One mark carried by the cloud: the offset from its center, then its radius.
// The position hash scatters them, sizes them from half to full and leaves about
// a third of the places empty. Each property belongs to its place, so a mark
// never pulses or pops.
fn mark_at(flow: vec2<f32>) -> vec3<f32> {
    let row = floor(flow.y);
    let at = vec2(flow.x + row * 0.38, flow.y);
    let seed = hash2(i32(floor(at.x)), i32(row));
    if seed < 0.33 { return vec3(9.0, 9.0, 0.18); }
    let radius = 0.18 + 0.18 * fract(seed * 7.0);
    let spread = fract(vec2(seed * 41.0, seed * 237.0)) * 2.0 - vec2(1.0);
    return vec3(abs(fract(at) - vec2(0.5) - spread * (0.43 - radius)), radius);
}

fn facet(flow: vec2<f32>) -> f32 {
    let p = mark_at(flow);
    return stroke(p.x + p.y - p.z, 0.075);
}

fn star(flow: vec2<f32>) -> f32 {
    let p = mark_at(flow);
    return stroke(min(p.x, p.y), 0.10) * clamp(1.5 - (p.x + p.y) / (p.z * 0.95), 0.0, 1.0);
}

// Short jagged arcs, two places long.
fn bolt(flow: vec2<f32>) -> f32 {
    let row = floor(flow.y);
    let along = flow.x * 0.5 + row * 0.38;
    let seed = hash2(i32(floor(along)), i32(row));
    if seed < 0.33 { return 0.0; }
    let zig = (abs(fract(along * 2.0) - 0.5) - 0.25) * select(-0.9, 0.9, fract(seed * 7.0) > 0.5);
    let y = flow.y - row - 0.5 - 0.2 * (fract(seed * 41.0) * 2.0 - 1.0);
    return stroke(y - zig, 0.10);
}

// Match the practice renderer in linear color. A common billow forms the
// moving volume. Element-specific rings, facets and arcs follow its folds.
fn tint_cloud(base: vec3<f32>, alpha: f32, id: u32, uv: vec2<f32>, flow: vec2<f32>, fine: f32, time: f32) -> vec3<f32> {
    if id == 0u || id == 10u { return base; }
    let light = max(base.r, max(base.g, base.b));
    let at = uv + vec2(0.14, 0.16) * time;
    let v = abs(fract(at) - vec2(0.5));
    // Marks go when the cloud behind them goes.
    let fade = smoothstep(0.15, 0.70, alpha);
    switch id {
        case 1u: { return mix(base, vec3(0.84, 1.0, 0.05), stroke(fine - 0.78, 0.055) * 0.58 * fade); }
        case 2u: { let ring = mark_at(flow); return mix(light * vec3(0.018, 0.42, 0.147), vec3(0.71, 0.26, 1.0), stroke(length(ring.xy) - ring.z, 0.075) * 0.90 * fade); }
        case 3u: { return mix(light * vec3(1.2, 0.015, 0.50), vec3(1.0, 0.54, 1.0), facet(flow) * fade); }
        case 4u: { return mix(light * vec3(0.027, 0.21, 1.2), vec3(0.83, 1.0, 1.0), bolt(flow) * fade); }
        case 5u: { return mix(light * vec3(0.23, 0.084, 0.71), vec3(0.11, 0.60, 0.64), stroke(fine - 0.5, 0.07) * 0.72 * fade); }
        // Compact amber grains in charcoal, dark crossed seams in sulfur.
        case 6u: {
            let p = mark_at(flow);
            return mix(light * vec3(0.32, 0.13, 0.10), vec3(1.0, 0.38, 0.02), stroke(p.x + p.y, p.z) * fade);
        }
        case 7u: {
            let p = mark_at(flow);
            let ends = clamp((p.z - max(p.x, p.y)) / 0.09, 0.0, 1.0);
            let seams = stroke(p.x - p.y, 0.095) * ends * 0.85;
            return mix(light * vec3(1.0, 0.79, 0.015), vec3(0.155, 0.068, 0.007), seams * fade);
        }
        case 8u: {
            // Three rising wisps per tile, the usual sign for steam.
            let p = fract((uv + vec2(0.14, 0.16) * time) * vec2(3.0, 1.0));
            let wave = p.x - 0.5 + 0.17 * sin(6.2832 * p.y);
            return mix(base, vec3(0.073, 0.26, 0.57), stroke(wave, 0.20) * stroke(v.y, 0.44) * 0.80 * fade);
        }
        case 9u: { return mix(base, vec3(0.95, 0.57, 1.0), star(flow) * fade); }
        case 11u: { return mix(base * vec3(0.89, 0.11, 0.20), vec3(1.0, 0.27, 0.004), stroke(fine - 0.45, 0.055) * fade); }
        case 12u: { return mix(light * vec3(0.08, 0.69, 1.0), vec3(0.79, 1.0, 1.0), facet(flow) * 0.89 * fade); }
        case 13u: { return mix(light * vec3(0.57, 0.54, 1.0), vec3(1.0), star(flow) * fade); }
        default: { return base; }
    }
}

// Light a cloud throws on the stone beside it, in the cloud's own color.
fn rim_light(id: u32, channel: vec3<f32>) -> vec3<f32> {
    switch id {
        case 2u: { return vec3(0.05, 0.72, 0.33); }
        case 3u: { return vec3(1.0, 0.07, 0.45); }
        case 4u: { return vec3(0.10, 0.45, 1.0); }
        case 5u: { return vec3(0.33, 0.14, 0.85); }
        case 6u: { return vec3(1.0, 0.46, 0.03); }
        case 7u: { return vec3(1.0, 0.79, 0.08); }
        default: { return channel; }
    }
}

fn fire_halo(uv: vec2<f32>, inv_gs: vec2<f32>) -> f32 {
    let rad_a = 0.9;
    let rad_b = 1.343;
    var h = sample_dens_uv(uv + vec2(rad_a, 0.0) * inv_gs).g
        + sample_dens_uv(uv - vec2(rad_a, 0.0) * inv_gs).g
        + sample_dens_uv(uv + vec2(0.0, rad_a) * inv_gs).g
        + sample_dens_uv(uv - vec2(0.0, rad_a) * inv_gs).g;
    h += (sample_dens_uv(uv + vec2(rad_b, rad_b) * inv_gs).g
        + sample_dens_uv(uv + vec2(-rad_b, rad_b) * inv_gs).g
        + sample_dens_uv(uv + vec2(rad_b, -rad_b) * inv_gs).g
        + sample_dens_uv(uv + vec2(-rad_b, -rad_b) * inv_gs).g) * 0.65;
    return h / 6.6;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if params.extra.y < 0.5 {
        discard;
    }
    let world_size = vec2<i32>(textureDimensions(cells, 0));
    let world_f = vec2<f32>(world_size);
    let px = in.uv * world_f;
    let ipx = vec2<i32>(floor(px));
    let gs_f = vec2<f32>(params.cfg.z, params.cfg.w);
    let gs = vec2<i32>(gs_f);
    let inv_gs = vec2(1.0) / gs_f;

    let flags = cell_flags(ipx, world_size);
    if (flags & F_LIQUID) != 0u {
        discard;
    }
    let solid = (flags & F_SHADED) != 0u;
    if solid {
        // Subtle warm fire rim light cast onto the exposed stone edge facing active flames!
        if params.cfg.y > 0.5 {
            discard;
        }
        let open_edge = !is_solid(ipx + vec2(0, -1), world_size)
            || !is_solid(ipx + vec2(0, 1), world_size)
            || !is_solid(ipx + vec2(-1, 0), world_size)
            || !is_solid(ipx + vec2(1, 0), world_size);
        if !open_edge {
            discard;
        }
        let d_rim = sample_dens_uv(in.uv);
        let vb_rim = sample_vel_uv(in.uv);
        let glow_f = clamp(d_rim.g * 1.65, 0.0, 1.0);
        let glow_m = clamp(d_rim.r * 0.85, 0.0, 1.0);
        let glow_b = clamp(vb_rim.b * 0.55, 0.0, 1.0);
        let glow_e = clamp(vb_rim.a * 0.65, 0.0, 1.0);
        let rim_a = max(max(glow_f * 0.72, glow_m * 0.42), max(glow_b * 0.28, glow_e * 0.34));
        if rim_a < 0.02 {
            discard;
        }
        let looks = looks_at(in.uv, gs);
        let rim_col = vec3(1.0, 0.44, 0.08) * glow_f
            + rim_light(looks.z, vec3(0.33, 0.14, 0.85)) * glow_m
            + rim_light(looks.y, vec3(0.16, 0.91, 0.04)) * glow_b
            + vec3(0.24, 0.85, 0.84) * glow_e;
        return vec4(rim_col, rim_a);
    }

    // ------------------------------------------------------------------ RAW 64×36 MODE
    if params.cfg.y > 0.5 {
        let gp = clamp(vec2<i32>(floor(in.uv * vec2<f32>(gs))), vec2(0), gs - vec2(1));
        let d = textureLoad(gas_dens, gp, 0);
        let white = textureLoad(gas_neutral, gp, 0).r;
        let vb = textureLoad(gas_vel, gp, 0);
        let m = d.r;
        let f = d.g;
        let s = d.b;
        let g = d.a;
        let br = vb.b;
        let et = vb.a;
        let looks = looks_at(in.uv, gs);
        var col = vec3(0.0);
        var a = 0.0;
        if g > 0.03 {
            col = vec3(0.18, 0.62, 0.85);
            a = clamp(g * 0.42, 0.0, 0.48);
        }
        if white > 0.03 {
            let wa = clamp(white * 0.90, 0.0, 0.90);
            col = mix(col, tint_cloud(vec3(0.90, 0.94, 1.0), 1.0, looks.x, vec2(0.25), vec2(0.25), 0.25, 0.0), select(wa, 1.0, a < 0.05));
            a = max(a, wa);
        }
        if s > 0.03 {
            let sa = clamp(s * 0.55, 0.0, 0.58);
            col = mix(col, tint_cloud(vec3(0.55, 0.70, 0.82), 1.0, 8u, vec2(0.25), vec2(0.25), 0.25, 0.0), select(sa, 1.0, a < 0.05));
            a = max(a, sa);
        }
        if et > 0.03 {
            let ea = clamp(et * 0.80, 0.0, 0.82);
            col = mix(col, tint_cloud(vec3(0.06, 0.62, 0.64), 1.0, 9u, vec2(0.25), vec2(0.25), 0.25, 0.0), select(ea, 1.0, a < 0.05));
            a = max(a, ea);
        }
        if br > 0.03 {
            let ba = clamp(br * 0.84, 0.0, 0.86);
            col = mix(col, tint_cloud(vec3(0.17, 0.88, 0.02), 1.0, looks.y, vec2(0.25), vec2(0.25), 0.25, 0.0), select(ba, 1.0, a < 0.05));
            a = max(a, ba);
        }
        if m > 0.025 {
            let ma = clamp(m * 0.86, 0.0, 0.86);
            col = mix(col, tint_cloud(vec3(0.33, 0.12, 1.0), 1.0, looks.z, vec2(0.25), vec2(0.25), 0.25, 0.0), select(ma, 1.0, a < 0.05));
            a = max(a, ma);
        }
        if f > 0.025 {
            var fc = select(vec3(0.95, 0.16, 0.015), vec3(1.0, 0.78, 0.12), f > 0.55);
            fc = tint_cloud(fc, 1.0, looks.w, vec2(0.25), vec2(0.25), 0.25, 0.0);
            let fa = clamp(f * 1.05, 0.0, 0.96);
            col = mix(col, fc, select(fa, 1.0, a < 0.05));
            a = max(a, fa);
        }
        // Faint grid outline so exact 64×36 sim cells read clearly!
        let cell_f = fract(in.uv * vec2<f32>(gs));
        let on_grid = cell_f.x < 0.09 || cell_f.y < 0.09;
        if on_grid && a > 0.05 {
            col = col * 0.62;
        }
        if a < 0.015 {
            discard;
        }
        return vec4(col, a);
    }

    // ------------------------------------------------------------------ ENHANCED CLIENT PASS
    let t = globals.time;
    let d_base = sample_dens_uv(in.uv);
    let vel_raw = sample_vel_uv(in.uv);
    let vel = (vel_raw.rg - vec2(0.5)) * 8.0; // coarse cells/tick
    let speed = length(vel);

    // Early-out before noise/warp when a pixel is outside any gas/wind cloud (S8).
    let dmax = max(max(d_base.r, d_base.g), max(d_base.b, d_base.a));
    let bemax = max(max(vel_raw.b, vel_raw.a), neutral_density(in.uv));
    if max(dmax, bemax) < 0.008 && speed < 0.55 {
        // Check whether a nearby flame still casts a halo onto this empty cell.
        let probe_f = sample_dens_uv(in.uv + vec2(1.35, 0.0) * inv_gs).g
            + sample_dens_uv(in.uv - vec2(1.35, 0.0) * inv_gs).g
            + sample_dens_uv(in.uv + vec2(0.0, 1.35) * inv_gs).g
            + sample_dens_uv(in.uv - vec2(0.0, 1.35) * inv_gs).g;
        if probe_f <= 0.01 {
            discard;
        }
        let halo_only = fire_halo(in.uv, inv_gs);
        if halo_only <= 0.02 {
            discard;
        }
        let b_a = clamp(halo_only * 0.52, 0.0, 0.55);
        return vec4(vec3(0.95, 0.24, 0.03) * b_a * params.extra.x, clamp(b_a * 0.78, 0.0, 1.0));
    }

    // Low frequency displacement follows the flow. Keep the warp smaller than
    // a cell so the silhouette stays attached to the simulated plume.
    let drift = vel / (1.0 + speed * 0.7);
    let w_uv = px * 0.04 - drift * 0.24 + vec2(-t * 0.38, t * 0.32);
    let warp = vec2(fbm2(w_uv), fbm2(w_uv + vec2(19.2, 7.4))) - vec2(0.5);
    let uv_warped = in.uv + warp * (1.15 * inv_gs);
    let d_raw = sample_dens_uv(uv_warped);
    let be_raw = sample_vel_uv(uv_warped).ba;
    let b_uv = px * 0.046 - drift * 0.32 + warp * 1.68 + vec2(t * 0.15, t * 0.34);
    let puff = billow(b_uv);
    let fine = fbm2(b_uv * 3.8 - warp * 2.2 + vec2(0.0, t * 0.78));
    let fold = 1.0 - abs(2.0 * fine - 1.0);
    let lobe = puff.x * 0.54 + (fold - 0.2) * 0.46;
    let puff_lit = puff.y * 0.72 + (fine - 0.5) * 0.52;
    let d_lit_uv = uv_warped - vec2(0.29, 0.39) * inv_gs;
    let d_lit = sample_dens_uv(d_lit_uv);
    let be_lit = sample_vel_uv(d_lit_uv).ba;

    let shape = 0.69 + lobe * 0.64;
    let m = d_raw.r * shape;
    let f = d_raw.g * shape;
    let s = d_raw.b * shape;
    let g = d_raw.a;
    let br = be_raw.x * shape;
    let et = be_raw.y * shape;

    // Flame-gated 8-tap radial halo for atmospheric fire bloom (zero extra render target!).
    var halo_f = 0.0;
    if d_base.g > 0.004 || f > 0.004 {
        halo_f = fire_halo(in.uv, inv_gs);
    } else {
        let probe_f = sample_dens_uv(in.uv + vec2(1.35, 0.0) * inv_gs).g
            + sample_dens_uv(in.uv - vec2(1.35, 0.0) * inv_gs).g
            + sample_dens_uv(in.uv + vec2(0.0, 1.35) * inv_gs).g
            + sample_dens_uv(in.uv - vec2(0.0, 1.35) * inv_gs).g;
        if probe_f > 0.01 {
            halo_f = fire_halo(in.uv, inv_gs);
        }
    }

    // Looks belong to whole coarse cells. Shift the lookup by up to half a cell
    // along the folds, so two clouds meet in a wavy seam and not in steps.
    let seam = clamp((vec2(fine, puff.x) - vec2(0.5)) * 2.0, vec2(-0.5), vec2(0.5));
    let looks = looks_at(uv_warped + seam * inv_gs, gs);
    // Marks ride the same flow offset as the swirl.
    let flow = px * 0.040 - drift * 0.32 + warp * 0.50 + vec2(0.15, 0.34) * t;
    let mark_uv = px * 0.040 - drift * 0.18 + warp * 0.24;

    // A gas that can hurt keeps a set share of the cloud, so none hides another.
    // The rest is shared by the square of the density, so the thickest shows
    // most. Fire burns over the gases that do no harm, as deep as it covers them.
    let fire_cover = smoothstep(0.026, 0.22, f) * 0.99 * step(0.015, f);
    let calm = 1.0 - fire_cover;
    // Color and weight. The gases that do no harm are one blend.
    var mild = vec4(0.0);
    var flame = vec4(0.0);
    var heavy = vec4(0.0);
    var steam = vec4(0.0);
    var cover = 0.0;

    var col = vec3(0.0);
    var alpha = 0.0;

    // Orient short dashes in local coordinates. Rotating world coordinates by a
    // per-pixel direction would smear them into spirals at every velocity change.
    if g > 0.04 || speed > 0.48 {
        let lane = floor(px / 11.0);
        let seed = hash2(i32(lane.x), i32(lane.y));
        let dir = vel / max(speed, 0.05);
        let v = px - (lane + vec2(0.25) + fract(vec2(seed * 13.0, seed * 41.0)) * 0.5) * 11.0;
        let across = dot(v, vec2(-dir.y, dir.x)) + (seed - 0.5) * 4.0;
        let along = dot(v, dir) - (fract(seed * 7.0 + t * 2.0) - 0.5) * 10.0;
        let dash = (1.0 - smoothstep(0.1, 0.85, abs(across))) * (1.0 - smoothstep(1.0, 3.7, abs(along)));
        alpha = dash * smoothstep(0.48, 0.85, seed) * smoothstep(0.12, 0.85, speed) * min(0.67, g + 0.08);
        if alpha > 0.04 { col = vec3(0.70, 0.94, 1.0); }
    }

    // A plain cast catches cool white light. Tinted layers can flow through it.
    let white = neutral_density(uv_warped);
    if white > 0.018 {
        let shade = clamp((white - neutral_density(d_lit_uv)) * 1.65, -0.25, 0.28);
        let light = clamp(0.48 + (lobe - 0.5) * 0.64 + puff_lit * 0.68 + shade, 0.0, 1.0);
        let valley = vec3(0.15, 0.17, 0.21);
        let pearl = vec3(0.68, 0.73, 0.80);
        let wc = select(mix(pearl, vec3(1.0), light * 2.0 - 1.0), mix(valley, pearl, light * 2.0), light < 0.5);
        let wa = smoothstep(0.018, 0.32, white * shape) * 0.95;
        mild += vec4(tint_cloud(wc, wa, looks.x, mark_uv, flow, fine, t), 1.0) * (weigh(white * shape) * calm);
        cover = max(cover, wa);
    }

    // Water casts pale blue-white steam, with firelight along the surface.
    if s > 0.02 {
        let macro_shade = clamp((d_raw.b - d_lit.b) * 2.8, -0.45, 0.50);
        let sl = clamp(0.42 + (lobe - 0.48) * 0.72 + puff_lit * 0.65 + macro_shade * 0.55, 0.0, 1.2);
        let warm = clamp(halo_f * 1.6, 0.0, 1.0);
        let s_shadow = vec3(0.045, 0.085, 0.14);
        let s_mid = vec3(0.40, 0.58, 0.74);
        let s_crest = vec3(0.90, 0.98, 1.0);
        var sc = select(
            mix(s_mid, s_crest, clamp((sl - 0.52) / 0.55, 0.0, 1.0)),
            mix(s_shadow, s_mid, sl / 0.52),
            sl < 0.52,
        );
        sc = mix(sc, vec3(0.96, 0.46, 0.16), warm * 0.68);
        let sa = smoothstep(0.02, 0.42, s) * 0.88;
        steam = vec4(tint_cloud(sc, sa, 8u, mark_uv, flow, fine, t), weigh(s));
        cover = max(cover, sa);
    }

    // Acid mist rolls downwards, from bottle green to luminous lime.
    if br > 0.02 {
        let macro_shade = clamp((be_raw.x - be_lit.x) * 3.0, -0.45, 0.50);
        let bl = clamp(0.34 + (lobe - 0.5) * 0.62 + puff_lit * 0.70 + macro_shade * 0.55, 0.0, 1.25);
        let brine_shadow = vec3(0.003, 0.052, 0.006);
        let brine_mid = vec3(0.12, 0.64, 0.015);
        let brine_crest = vec3(0.61, 1.0, 0.22);
        var bc = select(
            mix(brine_mid, brine_crest, clamp((bl - 0.52) / 0.52, 0.0, 1.0)),
            mix(brine_shadow, brine_mid, bl / 0.52),
            bl < 0.52,
        );
        bc = mix(bc, vec3(0.75, 1.0, 0.38), clamp(g * 0.35 + max(speed - 0.9, 0.0) * 0.18, 0.0, 0.38));
        let ba = smoothstep(0.018, 0.34, br) * 0.94;
        heavy = vec4(tint_cloud(bc, ba, looks.y, mark_uv, flow, fine, t), weigh(br));
        cover = max(cover, ba);
    }

    // 2c. Buoyant Arcane Flux: violet valleys, cyan body and orchid crests, as in the liquid.
    if et > 0.02 {
        let macro_shade = clamp((be_raw.y - be_lit.y) * 3.0, -0.45, 0.50);
        let el = clamp(0.34 + (lobe - 0.5) * 0.62 + puff_lit * 0.72 + macro_shade * 0.55, 0.0, 1.25);
        let eth_shadow = vec3(0.070, 0.012, 0.17);
        let eth_mid = vec3(0.035, 0.58, 0.60);
        let eth_crest = vec3(0.78, 0.55, 1.0);
        let ec = select(
            mix(eth_mid, eth_crest, clamp((el - 0.52) / 0.52, 0.0, 1.0)),
            mix(eth_shadow, eth_mid, el / 0.52),
            el < 0.52,
        );
        let ea = smoothstep(0.018, 0.32, et) * 0.92;
        mild += vec4(tint_cloud(ec, ea, 9u, mark_uv, flow, fine, t), 1.0) * (weigh(et) * calm);
        cover = max(cover, ea);
    }

    // Oil vapor is violet, also where the cell is named for another cloud.
    if m > 0.02 {
        let macro_shade = clamp((d_raw.r - d_lit.r) * 3.2, -0.50, 0.55);
        let ml = clamp(0.33 + (lobe - 0.50) * 0.60 + puff_lit * 0.78 + macro_shade * 0.60, 0.0, 1.3);
        let rim_edge = clamp(abs(d_raw.r - d_lit.r) * 4.2 + max(puff_lit, 0.0) * 0.45, 0.0, 1.0);

        let oil_shadow = vec3(0.049, 0.018, 0.15);
        let oil_mid = vec3(0.29, 0.105, 0.89);
        let oil_crest = vec3(0.60, 0.40, 1.0);
        let oil_rim = vec3(0.70, 0.62, 1.0);

        var mc = select(
            mix(oil_mid, oil_crest, clamp((ml - 0.50) / 0.50, 0.0, 1.0)),
            mix(oil_shadow, oil_mid, ml / 0.50),
            ml < 0.50,
        );
        mc = mix(mc, oil_rim, rim_edge * 0.24 * smoothstep(0.12, 0.55, m));

        let ma = smoothstep(0.015, 0.36, m) * 0.95;
        mild += vec4(tint_cloud(mc, ma, looks.z, mark_uv, flow, fine, t), 1.0) * (weigh(m) * calm);
        cover = max(cover, ma);
    }

    // Fire shares the gas contours. A bright moving front, hot pockets and
    // a thin gold rim surround the darker, already burnt interior.
    if f > 0.015 {
        let front = min(1.0, f * m * 8.0);
        let heat = smoothstep(0.04, 0.55, f);
        let rim = smoothstep(0.08, 0.30, abs(d_raw.g - d_lit.g));
        let boil = (fold - 0.15) * 0.33 + fine * 0.32 + puff.x * 0.54 + puff_lit * 0.68;
        let temp = heat * 0.44 + boil * 1.04 + front * 0.21 + rim * 0.18 - 0.51;
        var fc = mix(vec3(0.056, 0.002, 0.006), vec3(0.47, 0.022, 0.002), smoothstep(0.04, 0.32, temp));
        fc = mix(fc, vec3(1.0, 0.205, 0.012), smoothstep(0.30, 0.55, temp));
        fc = mix(fc, vec3(1.0, 0.72, 0.12), smoothstep(0.53, 0.78, temp));
        fc = mix(fc, vec3(1.0, 0.98, 0.82), smoothstep(0.73, 0.91, temp));
        let spark = hash2(ipx.x, ipx.y + i32(t * 24.0));
        fc += vec3(1.0, 0.82, 0.36) * smoothstep(0.949, 0.999, spark) * heat;
        let fa = fire_cover;
        flame = vec4(tint_cloud(fc, fa, looks.w, mark_uv, flow, fine, t), weigh(f));
        cover = max(cover, fa);
    }
    let total = mild.w + flame.w + heavy.w + steam.w;
    if total > 0.0 {
        let sure = vec3(kept(d_raw.g, BURNS), kept(be_raw.x, CHOKES), kept(d_raw.b, SCALDS));
        let share = sure + vec3(flame.w, heavy.w, steam.w) * (1.0 - sure.x - sure.y - sure.z) / total;
        // Fire just hot enough to burn is dark. Among other gases it glows, or it
        // would only look like a shadow in them.
        let glowing = mix(flame.rgb, vec3(1.0, 0.205, 0.012), (1.0 - share.x) * 0.7);
        // Patches that drift with the cloud, each in the color of one gas:
        // blended, fire and steam would be beige and name neither.
        let patch_at = 0.06 + 0.88 * smoothstep(0.1, 0.9, value_noise(flow * 1.4 + vec2(5.3)));
        let below = smoothstep(vec3(patch_at - 0.06), vec3(patch_at + 0.06), vec3(share.x, share.x + share.y, 1.0 - share.z));
        let cloud = glowing * below.x
            + heavy.rgb * (below.y - below.x)
            + mild.rgb / max(mild.w, 1e-6) * (below.z - below.y)
            + steam.rgb * (1.0 - below.z);
        col = mix(col, cloud, cover);
        alpha = max(alpha, cover);
    }
    // Limit bounce light to the outskirts, keeping the soot valleys dark.
    let glow = min(halo_f * 0.82, 0.52) * (1.0 - smoothstep(0.04, 0.25, f));
    col += vec3(1.0, 0.19, 0.012) * glow;
    alpha = max(alpha, glow * 0.8);

    if alpha < 0.01 {
        discard;
    }
    return vec4(col * params.extra.x, clamp(alpha, 0.0, 1.0));
}

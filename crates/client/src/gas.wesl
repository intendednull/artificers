// Decoupled gas/fluid presentation pass (Option A prototype).
//
// Consumes the tiny 64×36 integer-sim snapshot uploaded as two Rgba8Unorm textures:
//   0 gas_dens: R = miasma, G = flame, B = steam, A = gust (0..1)
//   1 gas_vel:  R = vx * 0.125 + 0.5, G = vy * 0.125 + 0.5 (velocity in coarse cells/tick)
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

const F_SHADED: u32 = 1u;
const F_LIQUID: u32 = 4u;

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

fn fbm3(p: vec2<f32>) -> f32 {
    let n1 = value_noise(p);
    let n2 = value_noise(p * 2.03 + vec2(11.7, 3.1));
    let n3 = value_noise(p * 4.11 + vec2(27.3, 19.4));
    return n1 * 0.56 + n2 * 0.29 + n3 * 0.15;
}

fn is_solid(p: vec2<i32>, size: vec2<i32>) -> bool {
    let cp = clamp(p, vec2(0), size - vec2(1));
    let m = textureLoad(cells, cp, 0).r;
    if m == 0u {
        return false;
    }
    let flags = u32(round(textureLoad(lut, vec2<i32>(i32(m), 4), 0).g * 255.0));
    return (flags & F_SHADED) != 0u;
}

fn is_liquid(p: vec2<i32>, size: vec2<i32>) -> bool {
    let cp = clamp(p, vec2(0), size - vec2(1));
    let m = textureLoad(cells, cp, 0).r;
    if m == 0u {
        return false;
    }
    let flags = u32(round(textureLoad(lut, vec2<i32>(i32(m), 4), 0).g * 255.0));
    return (flags & F_LIQUID) != 0u;
}

fn catmull_rom(p0: vec4<f32>, p1: vec4<f32>, p2: vec4<f32>, p3: vec4<f32>, t: f32) -> vec4<f32> {
    let t2 = t * t;
    let t3 = t2 * t;
    return 0.5 * (
        (2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3
    );
}

fn load_dens(cx: i32, cy: i32, gs: vec2<i32>) -> vec4<f32> {
    let p = clamp(vec2(cx, cy), vec2(0), gs - vec2(1));
    return textureLoad(gas_dens, p, 0);
}

fn sample_dens_bicubic(gpos: vec2<f32>, gs: vec2<i32>) -> vec4<f32> {
    let gp = clamp(gpos, vec2(0.0), vec2<f32>(gs) - vec2(1.0));
    let ip = vec2<i32>(floor(gp));
    let f = gp - vec2<f32>(ip);
    var rows: array<vec4<f32>, 4>;
    for (var r = 0; r < 4; r++) {
        let ty = ip.y - 1 + r;
        rows[r] = catmull_rom(
            load_dens(ip.x - 1, ty, gs),
            load_dens(ip.x, ty, gs),
            load_dens(ip.x + 1, ty, gs),
            load_dens(ip.x + 2, ty, gs),
            f.x,
        );
    }
    return max(catmull_rom(rows[0], rows[1], rows[2], rows[3], f.y), vec4(0.0));
}

fn sample_vel_bilinear(gpos: vec2<f32>, gs: vec2<i32>) -> vec4<f32> {
    let gp = clamp(gpos, vec2(0.0), vec2<f32>(gs) - vec2(1.001));
    let ip = vec2<i32>(floor(gp));
    let f = gp - vec2<f32>(ip);
    let v00 = textureLoad(gas_vel, ip, 0);
    let v10 = textureLoad(gas_vel, clamp(ip + vec2(1, 0), vec2(0), gs - vec2(1)), 0);
    let v01 = textureLoad(gas_vel, clamp(ip + vec2(0, 1), vec2(0), gs - vec2(1)), 0);
    let v11 = textureLoad(gas_vel, clamp(ip + vec2(1, 1), vec2(0), gs - vec2(1)), 0);
    return mix(mix(v00, v10, f.x), mix(v01, v11, f.x), f.y);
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
    let gs = vec2<i32>(i32(params.cfg.z), i32(params.cfg.w));
    let g_base = in.uv * vec2<f32>(gs) - vec2(0.5);

    let solid = is_solid(ipx, world_size);
    if is_liquid(ipx, world_size) {
        discard;
    }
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
        let d_rim = sample_dens_bicubic(g_base, gs);
        let f_rim = d_rim.g;
        let m_rim = d_rim.r;
        let glow_f = clamp(f_rim * 1.4, 0.0, 1.0);
        let glow_m = clamp(m_rim * 0.55, 0.0, 1.0);
        let rim_a = max(glow_f * 0.65, glow_m * 0.28);
        if rim_a < 0.02 {
            discard;
        }
        let rim_col = vec3(1.0, 0.40, 0.08) * glow_f + vec3(0.08, 0.65, 0.48) * glow_m;
        return vec4(rim_col, rim_a);
    }

    // ------------------------------------------------------------------ RAW 64×36 MODE
    if params.cfg.y > 0.5 {
        let gp = clamp(vec2<i32>(floor(in.uv * vec2<f32>(gs))), vec2(0), gs - vec2(1));
        let d = textureLoad(gas_dens, gp, 0);
        let vb = textureLoad(gas_vel, gp, 0);
        let m = d.r;
        let f = d.g;
        let s = d.b;
        let g = d.a;
        let br = vb.b;
        let et = vb.a;
        var col = vec3(0.0);
        var a = 0.0;
        if g > 0.03 {
            col = vec3(0.18, 0.62, 0.85);
            a = clamp(g * 0.42, 0.0, 0.48);
        }
        if s > 0.03 {
            let sa = clamp(s * 0.55, 0.0, 0.58);
            col = mix(col, vec3(0.32, 0.30, 0.36), sa);
            a = max(a, sa);
        }
        if et > 0.03 {
            let ea = clamp(et * 0.80, 0.0, 0.82);
            col = mix(col, vec3(0.16, 0.52, 0.96), select(ea, 1.0, a < 0.05));
            a = max(a, ea);
        }
        if br > 0.03 {
            let ba = clamp(br * 0.84, 0.0, 0.86);
            col = mix(col, vec3(0.56, 0.72, 0.14), select(ba, 1.0, a < 0.05));
            a = max(a, ba);
        }
        if m > 0.025 {
            let ma = clamp(m * 0.86, 0.0, 0.86);
            col = mix(col, vec3(0.68, 0.18, 0.90), select(ma, 1.0, a < 0.05));
            a = max(a, ma);
        }
        if f > 0.025 {
            let fc = select(vec3(0.95, 0.16, 0.015), vec3(1.0, 0.78, 0.12), f > 0.55);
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
    let vel_raw = sample_vel_bilinear(g_base, gs);
    let vel = (vel_raw.rg - vec2(0.5)) * 8.0; // coarse cells/tick
    let speed = length(vel);

    // Early-out before bicubic taps and fBM when a pixel is outside any gas/wind cloud (S8).
    let gp_lo = clamp(vec2<i32>(floor(g_base)), vec2(0), gs - vec2(1));
    let gp_hi = clamp(gp_lo + vec2(1, 1), vec2(0), gs - vec2(1));
    let c0 = textureLoad(gas_dens, gp_lo, 0);
    let c1 = textureLoad(gas_dens, vec2(gp_hi.x, gp_lo.y), 0);
    let c2 = textureLoad(gas_dens, vec2(gp_lo.x, gp_hi.y), 0);
    let c3 = textureLoad(gas_dens, gp_hi, 0);
    let dmax = max(max(c0, c1), max(c2, c3));
    let bemax = max(
        max(textureLoad(gas_vel, gp_lo, 0).ba, textureLoad(gas_vel, vec2(gp_hi.x, gp_lo.y), 0).ba),
        max(textureLoad(gas_vel, vec2(gp_lo.x, gp_hi.y), 0).ba, textureLoad(gas_vel, gp_hi, 0).ba),
    );
    // Allow a small margin for halo/warp outside flame edges.
    if max(max(max(dmax.r, dmax.g), max(dmax.b, dmax.a)), max(bemax.x, bemax.y)) < 0.008 && speed < 0.55 {
        discard;
    }

    // Sub-cell velocity-warped curl/fBM displacement (gives silky billowing tendrils!).
    let w_uv = px * 0.032 - vel * 0.14 + vec2(-t * 0.42, t * 0.18);
    let na = fbm3(w_uv) - 0.5;
    let nb = fbm3(w_uv + vec2(19.2, 7.4)) - 0.5;
    let warp_amp = 0.52 + min(speed, 2.2) * 0.18;
    let g_warped = g_base + vec2(na, nb) * warp_amp;

    let d_raw = sample_dens_bicubic(g_warped, gs);
    let be_raw = sample_vel_bilinear(g_warped, gs).ba;
    let wisp = fbm3(px * 0.068 - vel * 0.24 + vec2(t * 0.28, -t * 0.22));

    var m = d_raw.r;
    var f = d_raw.g;
    var s = d_raw.b;
    let g = d_raw.a;
    var br = be_raw.x;
    var et = be_raw.y;
    if br > 0.002 {
        br = clamp(br + (wisp - 0.42) * 0.26 * sqrt(br), 0.0, 1.25);
    }
    if et > 0.002 {
        et = clamp(et + (wisp - 0.40) * 0.34 * sqrt(et), 0.0, 1.25);
    }

    if m > 0.002 {
        m = clamp(m + (wisp - 0.39) * 0.36 * sqrt(m), 0.0, 1.35);
    }
    if f > 0.002 {
        f = clamp(f + (wisp - 0.32) * 0.48 * sqrt(f), 0.0, 1.50);
    }
    if s > 0.002 {
        s = clamp(s + (wisp - 0.43) * 0.32 * s, 0.0, 1.15);
    }

    // Fast 8-tap radial halo for atmospheric fire bloom (zero extra render target!).
    var halo_f = 0.0;
    let rad_a = 0.9;
    let rad_b = 1.9;
    halo_f += sample_dens_bicubic(g_base + vec2(rad_a, 0.0), gs).g;
    halo_f += sample_dens_bicubic(g_base - vec2(rad_a, 0.0), gs).g;
    halo_f += sample_dens_bicubic(g_base + vec2(0.0, rad_a), gs).g;
    halo_f += sample_dens_bicubic(g_base - vec2(0.0, rad_a), gs).g;
    halo_f += sample_dens_bicubic(g_base + vec2(rad_b, rad_b) * 0.707, gs).g * 0.65;
    halo_f += sample_dens_bicubic(g_base + vec2(-rad_b, rad_b) * 0.707, gs).g * 0.65;
    halo_f += sample_dens_bicubic(g_base + vec2(rad_b, -rad_b) * 0.707, gs).g * 0.65;
    halo_f += sample_dens_bicubic(g_base + vec2(-rad_b, -rad_b) * 0.707, gs).g * 0.65;
    halo_f = halo_f / 6.6;

    var col = vec3(0.0);
    var alpha = 0.0;

    // 1. Smooth flow-aligned Gust wind ribbons (low-frequency stretched noise — zero moiré!).
    if g > 0.025 || speed > 0.55 {
        let dir = select(vec2(1.0, 0.0), vel / max(speed, 0.001), speed > 0.08);
        let perp = vec2(-dir.y, dir.x);
        // Sample smoothly with fixed world axes softly biased along velocity to prevent curl moiré.
        let along = dot(px, mix(vec2(1.0, 0.0), dir, 0.45));
        let across = dot(px, mix(vec2(0.0, 1.0), perp, 0.45));
        let s1 = fbm3(vec2(along * 0.018 - t * 3.8, across * 0.068));
        let s2 = value_noise(vec2(along * 0.012 - t * 2.4 + 9.0, across * 0.042 + 4.0));
        let ribbon = clamp((s1 * 0.65 + s2 * 0.35 - 0.44) * 3.2, 0.0, 1.0);
        let vis = clamp(g * 0.85 + max(speed - 0.55, 0.0) * 0.32, 0.0, 1.0);
        let ga = vis * (0.08 + ribbon * 0.38);
        let gcol = mix(vec3(0.08, 0.30, 0.52), vec3(0.55, 0.88, 1.0), ribbon);
        col = gcol * ga;
        alpha = ga;
    }

    // 2. Warm billowing steam / ash haze.
    if s > 0.02 {
        let warm = clamp(halo_f * 1.4, 0.0, 1.0);
        let s_base = mix(vec3(0.08, 0.075, 0.11), vec3(0.38, 0.36, 0.42), min(s, 1.0));
        let s_lit = mix(s_base, vec3(0.68, 0.28, 0.10), warm * 0.62);
        let sa = smoothstep(0.015, 0.58, s) * 0.78;
        col = mix(col, s_lit, sa);
        alpha = max(alpha, sa);
    }

    // 2b. Heavy sinking Choke Brine mist (vivid chartreuse-lime pool hugging craters & ledges).
    if br > 0.02 {
        let brine_edge = vec3(0.14, 0.22, 0.02);
        let brine_core = vec3(0.56, 0.84, 0.10);
        let brine_rim = vec3(0.88, 1.0, 0.42);
        var bc = mix(brine_edge, brine_core, clamp(br * 1.45, 0.0, 1.0));
        bc = mix(bc, brine_rim, clamp(g * 0.7 + max(speed - 0.6, 0.0) * 0.25, 0.0, 0.55));
        let ba = smoothstep(0.015, 0.34, br) * 0.94;
        col = mix(col, bc, ba);
        alpha = max(alpha, ba);
    }

    // 2c. Buoyant Aether Bloom haze (luminous cerulean-cyan mist curling beneath ceilings).
    if et > 0.02 {
        let eth_edge = vec3(0.05, 0.18, 0.42);
        let eth_mid = vec3(0.12, 0.56, 0.96);
        let eth_core = vec3(0.58, 0.92, 1.0);
        let ec = select(
            mix(eth_mid, eth_core, clamp((et - 0.30) / 0.55, 0.0, 1.0)),
            mix(eth_edge, eth_mid, et / 0.30),
            et < 0.30,
        );
        let ea = smoothstep(0.015, 0.32, et) * 0.90;
        col = mix(col, ec, ea);
        alpha = max(alpha, ea);
    }

    // 3. Swirling alchemical Miasma (colourblind-safe vivid violet-magenta, distinct from lime Brine!).
    if m > 0.02 {
        let dx = sample_dens_bicubic(g_warped + vec2(0.35, 0.0), gs).r
            - sample_dens_bicubic(g_warped - vec2(0.35, 0.0), gs).r;
        let dy = sample_dens_bicubic(g_warped + vec2(0.0, 0.35), gs).r
            - sample_dens_bicubic(g_warped - vec2(0.0, 0.35), gs).r;
        let grad = sqrt(dx * dx + dy * dy);
        let edge_glow = clamp(grad * 4.5, 0.0, 1.0);
        let shade = clamp((dx * -0.45 + dy * -0.75) * 3.0, -0.22, 0.26);

        let deep_plum = vec3(0.18, 0.03, 0.32);
        let violet_mid = vec3(0.52, 0.14, 0.82);
        let magenta_core = vec3(0.86, 0.34, 0.98);
        let rim_lilac = vec3(0.98, 0.72, 1.0);

        var mc = select(
            mix(violet_mid, magenta_core, clamp((m - 0.28) / 0.60, 0.0, 1.0)),
            mix(deep_plum, violet_mid, m / 0.28),
            m < 0.28,
        );
        mc = max(mc + vec3(shade * 0.22, shade * 0.08, shade * 0.28), vec3(0.0));
        mc = mix(mc, rim_lilac, edge_glow * 0.52);

        let ma = smoothstep(0.015, 0.36, m) * 0.94;
        col = mix(col, mc, ma);
        alpha = max(alpha, ma);
    }

    // 4. Shape-following Combustion Wave + incandescent white-gold ignition crest!
    let ignition_front = clamp(f * m * 8.5, 0.0, 1.2);
    if f > 0.015 {
        let crimson = vec3(0.32, 0.015, 0.008);
        let amber = vec3(0.95, 0.14, 0.012);
        let gold = vec3(1.0, 0.58, 0.07);
        let white_hot = vec3(1.0, 0.96, 0.68);
        let heat = clamp(f * 1.2 + ignition_front * 0.85, 0.0, 1.5);
        var fc = white_hot;
        if heat < 0.30 {
            fc = mix(crimson, amber, heat / 0.30);
        } else if heat < 0.68 {
            fc = mix(amber, gold, (heat - 0.30) / 0.38);
        } else {
            fc = mix(gold, white_hot, clamp((heat - 0.68) / 0.52, 0.0, 1.0));
        }
        let fa = smoothstep(0.015, 0.42, f) * 0.96;
        col = mix(col, fc, fa);
        alpha = max(alpha, fa);
    }

    // 5. Additive fire halo (strictly outside solid terrain).
    if halo_f > 0.02 {
        let b_a = clamp(halo_f * 0.52, 0.0, 0.55);
        col += vec3(0.95, 0.24, 0.03) * b_a;
        alpha = max(alpha, b_a * 0.78);
    }

    if alpha < 0.01 {
        discard;
    }
    return vec4(col * params.extra.x, clamp(alpha, 0.0, 1.0));
}

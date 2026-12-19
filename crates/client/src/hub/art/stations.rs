//! Living brass for the Artificers' Lab. Original first-party pixel art by
//! GPT-6 Codex over GPT-6.3 Astra's station sprites, MIT OR Apache-2.0.
use super::*;

/// Frames loop every eight steps. Align the bottom center to the station's foot.
pub fn station(id: &str, frame: u8) -> (u32, u32, Vec<u8>) {
    let render = |w, h, paint: fn(&mut Canvas, usize)| {
        let mut c = Canvas::new(w, h);
        paint(&mut c, usize::from(frame % 8));
        (w as u32, h as u32, c.rgba)
    };
    match id {
        "customize" => render(56, 68, mirror),
        "crafting" => render(64, 58, anvil),
        "simulator" => render(92, 86, simulator),
        "worlds" => render(64, 66, table),
        "dummy" => render(28, 28, range::target),
        _ => (1, 1, vec![0; 4]),
    }
}

const BOB: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
const PULSE: [i32; 8] = [0, 1, 3, 5, 6, 5, 3, 1];

// A knot-to-tip brush for the cast roots. Each knot gives the distance from
// the tool's axis, the row and a radius. Lay the whole silhouette down before
// its inner faces so the grain can run continuously through a bend.
fn bough(c: &mut Canvas, axis: i32, dir: i32, knots: &[(i32, i32, i32)]) {
    for (dx, dy, dr, col) in [
        (0, 0, 1, INK),
        (0, 0, 0, 0x392535),
        (0, -1, -1, 0x815044),
        (-1, 0, -1, 0x573543),
        (-1, -1, -2, 0xad6946),
    ] {
        for pair in knots.windows(2) {
            let (x, y, r) = pair[0];
            let (u, v, s) = pair[1];
            let n = (u - x).abs().max((v - y).abs()).max(1);
            for k in 0..=n {
                let at = |a, b| (a * (n - k) + b * k + n / 2) / n;
                let a = axis + dir * (at(x, u) + dx);
                let b = at(y, v) + dy;
                let width = at(r, s) + dr;
                if width > 0 {
                    c.oval(a, b, width, width, col);
                } else if width == 0 {
                    c.dot(a, b, col);
                }
            }
        }
    }
}

fn vein(c: &mut Canvas, axis: i32, dir: i32, points: &[(i32, i32)], col: Rgb) {
    for pair in points.windows(2) {
        let [(x, y), (u, v)] = [pair[0], pair[1]];
        c.line(axis + dir * x, y, axis + dir * u, v, col);
    }
}

/// A two-tone bevel, with a single glint on the upper left of the setting.
fn bezel(c: &mut Canvas, x: i32, y: i32, r: i32, stone: Rgb) {
    c.jewel(x, y, r, INK);
    c.jewel(x, y, r - 1, COPPER);
    c.line(x - r + 1, y, x, y - r + 1, GOLD);
    c.jewel(x, y, r - 2, RUST);
    c.jewel(x, y, r - 3, stone);
    for j in 0..r - 3 {
        c.rect(x - j, y - r + 3 + j, j + 1, 1, mix(stone, ICE, 1, 2));
        c.rect(x, y + r - 3 - j, j + 1, 1, mix(stone, IRON, 1, 3));
    }
    c.dot(x, y - 1, ICE);
}

fn step(c: &mut Canvas, x: i32, y: i32, w: i32, edge: Rgb) {
    c.rect(x - w, y, 2 * w + 1, 5, INK);
    c.rect(x - w + 1, y, 2 * w - 1, 1, edge);
    c.rect(x - w + 1, y + 1, 2 * w - 1, 2, IRON);
    c.rect(x - w + 1, y + 1, 3, 2, STEEL);
    c.rect(x + w - 4, y + 1, 3, 2, 0x413344);
}

/// A winding angle in 256 steps, made from the eight octants of a circle.
fn turn(x: i32, y: i32) -> i32 {
    let (u, v) = (x.abs(), y.abs());
    let q = 32 * u.min(v) / u.max(v).max(1);
    let a = if u > v { q } else { 64 - q };
    let a = if x < 0 { 128 - a } else { a };
    if y < 0 { 256 - a } else { a }
}

fn simulator(c: &mut Canvas, f: usize) {
    let phase = f as i32;
    let heart = mix(CYAN, ICE, PULSE[f], 8);
    let (x, y) = (46, 42);
    c.glow(x, y, 45, 0x27dabd, 90);
    // A hammered rim and three slow streams behind the suspended crystal.
    for v in -36..=36 {
        for u in -36..=36 {
            let r2: i32 = u * u + v * v;
            let r = (r2 * 4).isqrt();
            let a = turn(u, v);
            let face = mix(0x5d3542, BRASS, 38 - v - u / 2, 64);
            let color = match r {
                0..=47 => {
                    let swirl = (a * 3 + 4 * r - phase * 32).rem_euclid(256);
                    let mist = mix(0x101b3a, 0x13637c, r, 48);
                    let wave = match swirl {
                        0..=5 if r >= 23 => 0x73eadc,
                        0..=31 => 0x1aadad,
                        32..=80 => 0x138088,
                        _ => mist,
                    };
                    mix(mist, wave, r, 78)
                }
                48..=49 => 0x009ca9,
                50..=51 => CYAN,
                52..=53 => ICE,
                54..=55 => 0x1bb1b7,
                56..=57 => 0x125567,
                58..=59 => 0x132038,
                60..=61 => face,
                62..=64 if a % 32 < 2 => 0x724037,
                62..=64 => mix(0x242133, 0x395154, 36 - v, 82),
                65 => INK,
                66..=68 => mix(RUST, 0x946044, 36 - v, 65),
                69..=70 if a % 32 < 2 => RUST,
                69..=70 => mix(face, GOLD, (-v - 12).max(0), 34),
                71..=73 => INK,
                _ => continue,
            };
            c.dot(x + u, y + v, color);
        }
    }
    // Floating motes rise inside the gate.
    for i in 0..30 {
        let u = fleck(i, 42, 41) - 20;
        let v = (fleck(i, 53, 40) + 40 - 5 * phase) % 40 - 20;
        if u * u + v * v < 483 {
            c.dot(x + u, y + v, if i % 4 == 0 { ICE } else { CYAN });
        }
    }
    for dir in [-1, 1] {
        // Small antler above the rim and a longer buttress behind the stairs.
        bough(
            c,
            x,
            dir,
            &[
                (31, 27, 2),
                (29, 22, 2),
                (30, 17, 1),
                (29, 14, 1),
                (25, 11, 0),
                (24, 8, 0),
            ],
        );
        vein(c, x, dir, &[(29, 18), (29, 15), (25, 11), (24, 8)], BRASS);
        bough(
            c,
            x,
            dir,
            &[
                (33, 50, 3),
                (31, 60, 4),
                (32, 69, 3),
                (36, 73, 3),
                (39, 79, 2),
                (45, 84, 0),
            ],
        );
        vein(
            c,
            x,
            dir,
            &[(30, 63), (31, 68), (35, 73), (36, 76)],
            0x855436,
        );
        vein(c, x, dir, &[(34, 75), (38, 80), (44, 84)], 0x77503e);
    }
    // Crown, luminous keystone and suspended cut crystal inside the portal.
    c.rect(x - 7, 7, 15, 6, INK);
    c.rect(x - 6, 8, 13, 2, BRASS);
    bezel(c, x, 9, 9, heart);
    c.glow(x, 9, 10, CYAN, 60);
    let cy = y + BOB[f] - 1;
    c.glow(x, cy, 21, 0x09dbd8, 72);
    for dir in [-1, 1] {
        c.path(
            &[(x, cy - 16), (x + dir * 12, cy), (x + dir * 6, cy + 8)],
            0x27bfc1,
        );
        c.path(&[(x, cy - 11), (x + dir * 8, cy), (x, cy + 11)], ICE);
        c.path(&[(x, cy - 10), (x + dir * 7, cy), (x, cy + 10)], heart);
    }
    c.jewel(x, cy, 4, heart);
    c.rect(x, cy - 6, 1, 14, ICE);
    c.rect(x, cy + 13, 1, 9, CYAN);
    for i in 0..4 {
        let w = 8 + 3 * i;
        c.rect(x - w, 63 + i * 3, w * 2 + 1, 3, 0x13334b);
        c.rect(x - w, 63 + i * 3, w * 2 + 1, 1, 0x42cfc8);
    }
    step(c, x, 74, 25, 0x499696);
    step(c, x, 78, 32, 0x6c777b);
    step(c, x, 82, 38, 0x828099);
    c.rect(x - 20, 78, 41, 1, 0x58e8de);
    c.rect(x - 23, 82, 47, 1, 0x369b9e);
    c.glow(x, 73, 12, CYAN, 68);
    // Paired shoots catch the rim like fingers, with a narrow seam of
    // reflected amber light where they meet over the plinth.
    for d in [-1, 1] {
        bough(
            c,
            x,
            d,
            &[
                (21, 66, 2),
                (21, 61, 2),
                (18, 56, 1),
                (18, 53, 1),
                (20, 51, 0),
            ],
        );
        vein(c, x, d, &[(17, 56), (17, 53), (20, 51)], 0xdca965);
        bough(
            c,
            x,
            d,
            &[
                (0, 84, 3),
                (2, 77, 3),
                (7, 73, 3),
                (16, 70, 3),
                (22, 65, 3),
                (26, 60, 3),
                (33, 56, 3),
                (36, 50, 3),
                (35, 44, 2),
                (37, 40, 2),
                (41, 37, 2),
                (42, 33, 1),
                (40, 29, 0),
                (38, 28, 0),
            ],
        );
        vein(
            c,
            x,
            d,
            &[(35, 46), (35, 42), (38, 39), (41, 37), (42, 34)],
            0x9c6143,
        );
        vein(c, x, d, &[(36, 41), (39, 38), (41, 37)], 0xe0a05a);
        vein(c, x, d, &[(42, 33), (40, 29), (38, 28)], 0xdfac6a);
        vein(
            c,
            x,
            d,
            &[(22, 64), (26, 59), (31, 56), (34, 52), (34, 48)],
            0x8e5944,
        );
        vein(c, x, d, &[(24, 61), (26, 59), (29, 57)], 0xdd9b55);
        vein(c, x, d, &[(33, 53), (34, 50), (34, 47)], 0x669188);
        bough(c, x, d, &[(1, 82, 2), (7, 82, 2), (13, 85, 0), (19, 85, 0)]);
    }
    for d in [-1, 1] {
        vein(
            c,
            x,
            d,
            &[(0, 83), (0, 78), (4, 73), (10, 70), (15, 69), (19, 66)],
            0xc67532,
        );
        vein(
            c,
            x,
            d,
            &[(0, 84), (1, 78), (5, 74), (10, 72), (13, 71)],
            0xffc35a,
        );
        vein(c, x, d, &[(0, 83), (4, 81), (8, 82), (11, 84)], 0x9c5b3e);
    }
    c.glow(x, 80, 11, 0xf99129, 99);
    c.rect(x, 78, 1, 5, GOLD);
    c.dot(x, 79, 0xfff5bd);
}
fn mirror(c: &mut Canvas, f: usize) {
    let lilac = mix(0xc28bff, 0xffedfe, PULSE[f], 10);
    let (x, y) = (28, 31);
    c.glow(x, y, 28, 0x9a59ff, 119);
    // Two fine shoots, tipped in gold, rise behind the pivot stones.
    for d in [-1, 1] {
        bough(
            c,
            x,
            d,
            &[
                (19, 35, 2),
                (22, 29, 1),
                (21, 25, 1),
                (22, 21, 0),
                (20, 16, 0),
            ],
        );
        vein(c, x, d, &[(22, 28), (21, 25), (22, 21), (20, 16)], 0xc38352);
        vein(c, x, d, &[(15, 19), (13, 13), (14, 9), (13, 7)], INK);
        vein(c, x, d, &[(15, 18), (14, 13), (15, 9), (14, 7)], 0xbb7447);
    }
    step(c, x, 63, 21, BRASS);
    c.rect(x - 10, 63, 21, 1, lilac);
    c.rect(x - 8, 61, 17, 2, 0x513665);
    c.glow(x, 60, 12, 0xb376ff, 87);
    for v in -25_i32..=25 {
        for u in -18_i32..=18 {
            // Longer lower point where the glass is cradled by the roots.
            let radius: i32 = u * u * 4 + v * v * 3 / 2 + u.abs() * (v - 9).max(0) * 3;
            let r = radius.isqrt();
            let angle = turn(u * 3, v * 2);
            let col = match r {
                0..=26 => {
                    let slope = u + v + 5 - BOB[f];
                    let base = mix(0x593b99, 0xbd81ff, v + u / 2 + 17, 40);
                    match slope {
                        -13..=-8 | 10..=11 => mix(base, 0xfff0ff, 4, 8),
                        -5..=-4 | 15..=19 => mix(base, 0xffecff, 2, 8),
                        _ => base,
                    }
                }
                27..=28 => lilac,
                29 => 0x4f305e,
                30..=31 => COPPER,
                32..=33 if angle % 32 == 0 => BRASS,
                32..=33 => mix(RUST, BRASS, 20 - u - v, 41),
                34 => mix(COPPER, GOLD, 22 - v, 38),
                35..=36 => INK,
                _ => continue,
            };
            c.dot(x + u, y + v, col);
        }
    }
    for d in [-1, 1] {
        // A spreading foot behind each shoulder, a hook inside the glass.
        bough(
            c,
            x,
            d,
            &[
                (14, 48, 2),
                (15, 55, 3),
                (19, 59, 3),
                (22, 63, 2),
                (27, 66, 0),
            ],
        );
        vein(c, x, d, &[(16, 54), (18, 57), (21, 60), (22, 62)], 0x97583e);
        bough(c, x, d, &[(7, 55, 2), (9, 50, 1), (10, 46, 1), (9, 43, 0)]);
        vein(c, x, d, &[(8, 51), (10, 46), (9, 43)], 0xca874c);
        bough(
            c,
            x,
            d,
            &[
                (16, 66, 0),
                (14, 63, 2),
                (8, 60, 2),
                (7, 56, 3),
                (10, 52, 3),
                (18, 48, 3),
                (22, 45, 2),
                (23, 41, 1),
                (20, 36, 1),
                (19, 32, 1),
            ],
        );
        vein(
            c,
            x,
            d,
            &[(6, 55), (9, 51), (16, 48), (20, 45), (21, 42)],
            0xb86c42,
        );
        vein(c, x, d, &[(9, 59), (13, 62), (16, 63)], 0xab6748);
        vein(c, x, d, &[(7, 54), (10, 51), (12, 50)], 0xf0ad5b);
        vein(c, x, d, &[(22, 44), (23, 41), (21, 38)], 0xbb764f);
        vein(c, x, d, &[(10, 57), (14, 60), (17, 60)], 0x3c2632);
        bezel(c, x + d * 19, y, 4, lilac);
    }
    // A thread on the shadowed foot and two hairline offshoots.
    c.path(&[(1, 65), (5, 62), (7, 59), (10, 58), (12, 55)], 0xab7239);
    c.path(&[(6, 61), (5, 58), (6, 56)], 0x82552e);
    c.path(&[(8, 59), (12, 58), (14, 56)], 0x835736);
    c.dot(5, 61, 0xc49049);
    bezel(c, x, 8, 8, lilac);
    bezel(c, x, 56, 5, lilac);
    c.glow(x, y, 13, 0xe7b7ff, 73);
    c.glint(x + 5, y - 7, 2, 0xfff4ff);
    c.glint(x - 6, y + 8, 1, 0xffdcfc);
    let sparkle = [
        (-9, -7),
        (-8, -10),
        (-5, -14),
        (-2, -15),
        (2, -15),
        (5, -14),
        (8, -10),
        (9, -7),
    ][f];
    c.glint(x + sparkle.0, y + sparkle.1, 1, ICE);
}

fn anvil(c: &mut Canvas, f: usize) {
    let hot = mix(0xff902c, 0xffec9c, PULSE[f], 7);
    c.glow(31, 26, 31, 0xff5625, 90);
    step(c, 32, 54, 21, 0xb47747);
    // A cast iron firebox encased in two heavy pieces of reclaimed timber.
    c.rect(11, 41, 43, 14, INK);
    c.rect(12, 42, 41, 11, 0x4c2531);
    c.rect(13, 42, 39, 1, 0x8c4835);
    c.rect(14, 52, 37, 1, 0x774036);
    c.rect(18, 53, 29, 1, 0xc0713a);
    for j in 0..13 {
        let x = 14 + j * 3;
        c.rect(x, 45, 2, 6, 0x391728);
        let n = 3 + fleck(j, f as i32, 4);
        c.rect(x, 51 - n, 2, n, 0xf0431e);
        c.rect(x, 52 - n, 1, n - 1, hot);
    }
    c.glow(32, 48, 12, 0xff7732, 51);
    // Hand-shaped iron horn, waist and heel.
    for (j, (left, right)) in [
        (15, 55),
        (3, 56),
        (4, 56),
        (6, 56),
        (8, 56),
        (10, 55),
        (13, 55),
        (16, 49),
        (21, 45),
        (24, 43),
        (25, 42),
        (25, 41),
        (25, 41),
        (24, 42),
        (22, 44),
        (19, 46),
        (17, 48),
        (16, 49),
        (16, 49),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 23 + j as i32;
        c.rect(left - 1, y, right - left + 3, 1, INK);
        let shade = match j {
            0..=1 => 0xf1c780,
            2 => 0xa17970,
            3..=5 => STEEL,
            17 => COPPER,
            _ => IRON,
        };
        c.rect(left, y, right - left + 1, 1, shade);
        c.rect(left, y, 2, 1, if j < 5 { GOLD } else { 0x77829a });
        c.dot(right, y, if j < 5 { BRASS } else { 0x714348 });
    }
    for d in [-1, 1] {
        bough(
            c,
            32,
            d,
            &[
                (29, 57, 0),
                (25, 55, 1),
                (23, 51, 2),
                (22, 46, 2),
                (20, 42, 2),
                (14, 38, 2),
                (12, 35, 1),
                (14, 32, 0),
            ],
        );
        bough(
            c,
            32,
            d,
            &[(25, 56, 0), (22, 53, 1), (18, 52, 1), (16, 54, 0)],
        );
        vein(
            c,
            32,
            d,
            &[(23, 50), (21, 43), (18, 40), (14, 38), (12, 35)],
            0xba6841,
        );
        vein(c, 32, d, &[(20, 41), (17, 39), (15, 38)], 0xf4ab5b);
        vein(c, 32, d, &[(25, 55), (22, 52), (19, 52)], 0xb77847);
        c.dot(32 + d * 22, 45, 0xe69a4e);
    }
    c.rect(18, 24, 35, 1, hot);
    c.rect(23, 28, 22, 1, COPPER);
    bezel(c, 33, 33, 6, hot);
    c.glow(33, 33, 9, 0xff7d16, 67);
    c.rect(22, 21, 19, 2, 0xdc3824);
    c.rect(25, 20, 12, 2, 0xff922c);
    c.rect(27, 20, 8, 1, 0xffffae);
    // The enchanted hammer pivots from a fixed grip on the right, winds up smoothly,
    // strikes squarely onto the hot ingot on frame four, then rebounds cleanly.
    const PIVOT_X: i32 = 50;
    const PIVOT_Y: i32 = 16;
    const ARM: i32 = 19;
    // (cos, sin) in Q8 (256 = 1.0) for angle above horizontal pointing left:
    // f0 rest -> f1 wind-up -> f2 coiled peak -> f3 fast snap -> f4 IMPACT -> f5 rebound -> f6 lift -> f7 settle
    let (cq, sq) = [
        (237, 96),
        (224, 124),
        (220, 131),
        (248, 62),
        (256, 0),
        (251, 49),
        (244, 79),
        (240, 89),
    ][f];
    let hx = PIVOT_X - (ARM * cq + 128) / 256;
    let hy = PIVOT_Y - (ARM * sq + 128) / 256;
    let impact = f == 4;
    if impact {
        c.rect(23, 19, 17, 2, 0xffffe0);
        c.glow(31, 20, 15, 0xffd268, 125);
        c.oval(31, 20, 11, 2, 0xffa842);
        c.oval(31, 20, 7, 1, 0xffffe8);
    } else if f == 5 {
        c.glow(31, 20, 12, 0xff9a36, 78);
    } else {
        c.glow(31, 20, 10, 0xff7b28, 36 + PULSE[f] * 7);
    }
    // Slight motion streak during the fast downward snap (frame 3).
    if f == 3 {
        for k in 1..=3 {
            let ty = hy - k * 2;
            c.rect(hx - 4, ty, 9, 1, mix(0xff9a36, 0xffec9c, 3 - k, 3));
        }
    }
    // Handle (fixed pivot -> hammer head centre) with two-pass outline + brass banding.
    for pass in 0..2 {
        for i in 0..=ARM {
            let sx = PIVOT_X - (i * cq + 128) / 256;
            let sy = PIVOT_Y - (i * sq + 128) / 256;
            if pass == 0 {
                c.rect(sx - 1, sy - 2, 3, 5, INK);
            } else {
                let col = if i % 4 == 0 { COPPER } else { RUST };
                c.rect(sx, sy - 1, 1, 3, col);
                c.dot(sx, sy - 1, BRASS);
            }
        }
    }
    // Ornate pivot pommel cap (anchored so the handle never floats).
    bezel(c, PIVOT_X, PIVOT_Y, 3, if impact { 0xffffb8 } else { hot });
    // True rotated hammer head: u along handle axis (-cq, -sq), v perpendicular (-sq, cq).
    let head_px = |u: i32, v: i32| {
        (
            hx + (-u * cq - v * sq + 128 * (if -u * cq - v * sq >= 0 { 1 } else { -1 })) / 256,
            hy + (-u * sq + v * cq + 128 * (if -u * sq + v * cq >= 0 { 1 } else { -1 })) / 256,
        )
    };
    let head_half_u = |v: i32| if v.abs() >= 3 { 5 } else { 4 };
    for v in -5..=5 {
        let hu = head_half_u(v) + 1;
        for u in -hu..=hu {
            let (px, py) = head_px(u, v);
            c.rect(px - 1, py - 1, 3, 3, INK);
        }
    }
    for v in -4..=4 {
        let hu = head_half_u(v);
        for u in -hu..=hu {
            let (px, py) = head_px(u, v);
            let col = if v == 4 {
                if impact { 0xffffd8 } else { GOLD }
            } else if v == -4 || v == 3 {
                GOLD
            } else if v.abs() == 2 {
                COPPER
            } else if u == -hu {
                0x7d8aa8
            } else if u == hu {
                0x31364c
            } else {
                STEEL
            };
            c.dot(px, py, col);
        }
    }
    bezel(c, hx, hy, 3, if impact { 0xffffd0 } else { hot });
    // Sparks burst outward on impact (frames 4..=7); gentle coals drift on wind-up (0..=3).
    if f >= 4 {
        let age = (f - 4) as i32; // 0 = impact, 1..3 = arc & fade
        for i in 0..14 {
            let dir = if i % 2 == 0 { 1 } else { -1 };
            let spread = 3 + (i % 5);
            let rise = 3 + (i % 4);
            let u = 31 + dir * (7 + age * spread + fleck(i, 11, 3));
            let v = 20 - age * rise + (age * age) - 1;
            let col = match age {
                0 => 0xffffc8,
                1 => GOLD,
                2 => 0xff8a30,
                _ => 0xd94826,
            };
            let h = if age <= 1 { 2 } else { 1 };
            c.rect(u, v, 1, h, col);
        }
    } else {
        for i in 0..4 {
            let phase = (f as i32 + i * 2) % 6;
            let u = 26 + i * 4 + fleck(i, f as i32, 3) - 1;
            let v = 19 - phase * 2;
            c.dot(u, v, if phase < 2 { 0xff9a36 } else { 0xc84a2a });
        }
    }
}

fn table(c: &mut Canvas, f: usize) {
    // The reclaimed oak chart case has chased brass corners and an open
    // lower shelf. Leave a clean silhouette around the orbital glint.
    c.rect(9, 59, 46, 4, INK);
    c.rect(10, 59, 44, 1, 0xbe7947);
    c.rect(10, 60, 44, 2, RUST);
    for x in [11, 53] {
        c.rect(x - 4, 47, 9, 17, INK);
        c.rect(x - 2, 48, 5, 15, 0x52323b);
        c.rect(x - 2, 48, 1, 15, 0x996043);
        c.rect(x + 1, 50, 1, 6, 0x73423a);
        c.rect(x - 3, 56, 7, 1, 0xac6440);
        c.rect(x - 5, 61, 11, 5, INK);
        c.rect(x - 4, 61, 9, 1, BRASS);
        c.rect(x - 3, 62, 7, 2, 0x784039);
    }
    step(c, 32, 42, 28, BRASS);
    c.rect(6, 44, 53, 5, RUST);
    c.rect(6, 44, 53, 1, COPPER);
    c.rect(14, 45, 37, 9, INK);
    c.rect(15, 45, 35, 8, 0x9c5940);
    c.rect(16, 46, 33, 6, 0x452e39);
    for x in [20, 25, 39, 44] {
        c.rect(x, 46, 1, 6, 0x8f5543);
    }
    c.jewel(32, 49, 3, 0xb87442);
    c.jewel(32, 49, 2, 0x422937);
    c.dot(32, 49, BRASS);
    c.rect(15, 45, 35, 1, 0xe3a159);
    c.rect(21, 41, 18, 2, BRASS);
    // Brass meridian and polar spindle.
    c.glow(30, 24, 30, 0xe49934, 61);
    c.rect(26, 37, 9, 5, COPPER);
    c.line(21, 41, 40, 4, BRASS);
    for v in -19..=19 {
        for u in -19..=19 {
            let d: i32 = u * u + v * v;
            let col = match d {
                0..=208 => {
                    // The atlas is fixed under the moving satellite. Each
                    // vertical run gives one coastline at the globe's equator.
                    let coast = [
                        (-3, 1),
                        (-4, 2),
                        (-5, 2),
                        (-8, 1),
                        (-8, 1),
                        (-9, 3),
                        (-7, 7),
                        (-7, 8),
                        (-8, 6),
                        (-8, 2),
                        (-6, 0),
                        (-5, -2),
                        (-6, -4),
                        (-8, -6),
                        (-9, -7),
                        (-6, -6),
                        (-6, -3),
                        (-4, -2),
                        (-6, 0),
                        (-5, 3),
                        (-4, 4),
                        (-3, 6),
                        (-4, 5),
                        (-5, 7),
                        (-5, 8),
                        (-6, 4),
                        (-4, 3),
                        (-5, -1),
                        (-5, 0),
                    ];
                    let (top, bottom) = coast[(u + 14) as usize];
                    let sun = 20 + u + v;
                    if (top..=bottom).contains(&v) || (u + 1).abs() + (v - 8).abs() < 3 {
                        mix(0xffec8d, 0x60986a, sun + fleck(u, v, 7), 36)
                    } else {
                        mix(0x50f5d4, 0x173774, sun, 37)
                    }
                }
                209..=232 => 0xa6f9df,
                233..=257 => INK,
                316..=355 if u * 2 + v > 0 => mix(COPPER, GOLD, 18 - v, 42),
                356..=389 if u * 2 + v > 0 => RUST,
                _ => continue,
            };
            c.dot(30 + u, 23 + v, col);
        }
    }
    // A copper fork grows out of the map chest and catches the meridian.
    bough(
        c,
        0,
        1,
        &[
            (23, 42, 1),
            (29, 40, 2),
            (36, 39, 2),
            (42, 34, 2),
            (50, 29, 2),
            (53, 23, 2),
            (53, 17, 2),
            (51, 12, 2),
            (47, 8, 1),
            (40, 5, 1),
        ],
    );
    bough(
        c,
        0,
        1,
        &[
            (35, 42, 1),
            (38, 37, 2),
            (41, 34, 2),
            (47, 31, 2),
            (53, 31, 1),
            (57, 29, 1),
            (59, 26, 0),
        ],
    );
    c.path(
        &[(34, 41), (38, 36), (41, 33), (45, 31), (50, 30), (53, 27)],
        0xb36c3e,
    );
    c.path(&[(41, 33), (45, 31), (48, 31)], 0xe6954a);
    c.path(
        &[
            (49, 30),
            (52, 26),
            (53, 22),
            (53, 17),
            (50, 12),
            (46, 8),
            (41, 6),
        ],
        0xb37143,
    );
    c.path(&[(48, 9), (45, 7), (41, 6)], 0xe5aa67);
    c.path(&[(23, 41), (29, 40), (33, 38)], 0xc87739);
    // A tiny, unlit branching vein on the outside fork.
    c.path(
        &[(46, 33), (51, 32), (54, 30), (57, 29), (59, 26)],
        0x986136,
    );
    c.path(&[(53, 31), (56, 31), (58, 30)], 0x815332);
    c.path(&[(56, 29), (56, 27), (57, 26)], 0xa06533);
    c.dot(54, 30, 0xb68142);
    // Tilted orbit. The rear half disappears behind the globe.
    for u in -24..=24 {
        let h = (576i32 - u * u).isqrt() / 4;
        for v in [h, -h] {
            let y = 24 + v - u / 3;
            if v >= 0 || u.abs() > 14 {
                c.dot(30 + u, y, if v >= 0 { GOLD } else { BRASS });
            }
        }
    }
    bezel(c, 40, 5, 4, CYAN);
    let (x, y) = [
        (6, 32),
        (13, 33),
        (30, 30),
        (47, 23),
        (54, 16),
        (47, 15),
        (30, 18),
        (13, 25),
    ][f];
    c.glow(x, y, 6, 0xffca50, 123);
    c.glint(x, y, 1, 0xfff8bf);
    c.glint(21, 16, 1, ICE);
}

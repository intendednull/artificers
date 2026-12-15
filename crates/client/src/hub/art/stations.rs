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
        "dummy" => render(40, 48, target),
        _ => (1, 1, vec![0; 4]),
    }
}

const BOB: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
const PULSE: [i32; 8] = [0, 1, 3, 5, 6, 5, 3, 1];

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
    // A nested bronze armature and a vortex of three coiling streams.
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
                    mix(mist, wave, r, 52)
                }
                48..=49 => 0x009ca9,
                50..=51 => CYAN,
                52..=53 => ICE,
                54..=55 => 0x1bb1b7,
                56..=57 => 0x125567,
                58..=59 => 0x132038,
                60..=61 => face,
                62..=66 if a % 16 < 2 => INK,
                62..=66 if a % 16 == 3 => 0x949183,
                62..=66 => mix(IRON, STEEL, 36 - v, 76),
                67..=68 => face,
                69..=70 => {
                    if a % 64 < 20 {
                        GOLD
                    } else {
                        COPPER
                    }
                }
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
        let col = x + dir * 34;
        // Braced blackstone uprights, inset bronze faces, slender current bars.
        for j in 0..48 {
            let w = match j {
                0..=9 => j / 2,
                10..=36 => 4,
                _ => 5,
            };
            let dx = col + dir * (6 - j / 4).max(0);
            c.rect(dx - w, 27 + j, 2 * w + 1, 1, INK);
            if w > 1 {
                c.rect(dx - w + 1, 27 + j, 2 * w - 1, 1, IRON);
                c.dot(
                    dx - dir * (w - 1),
                    27 + j,
                    if j < 17 { GOLD } else { COPPER },
                );
                c.dot(dx + dir * (w - 1), 27 + j, STEEL);
            }
        }
        c.rect(col - 1, 52, 3, 13, 0x104452);
        c.rect(col, 52, 1, 13, CYAN);
        c.rect(col, 63 - phase, 1, 2, ICE);
        c.rect(col - 5, 66, 11, 4, INK);
        c.rect(col - 4, 66, 9, 1, BRASS);
        c.rect(col - 4, 67, 9, 2, RUST);
        bezel(c, col, 46, 6, heart);
        bezel(c, x + dir * 22, 19, 5, CYAN);
        c.path(
            &[
                (x + dir * 24, 14),
                (x + dir * 28, 11),
                (x + dir * 29, 17),
                (x + dir * 26, 22),
            ],
            BRASS,
        );
        c.glow(col, 46, 9, CYAN, 62);
        c.glow(x + dir * 22, 19, 8, CYAN, 55);
        // Threshold brackets.
        step(c, col, 71, 7, BRASS);
        step(c, col, 75, 9, STEEL);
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
    step(c, x, 74, 24, CYAN);
    step(c, x, 78, 40, BRASS);
    step(c, x, 82, 44, 0x848194);
    c.rect(x - 22, 78, 45, 1, 0x58e8de);
    c.rect(x - 25, 82, 51, 1, 0x369b9e);
    c.glow(x, 73, 12, CYAN, 68);
}

fn mirror(c: &mut Canvas, f: usize) {
    let lilac = mix(0xc28bff, 0xffedfe, PULSE[f], 10);
    let (x, y) = (28, 31);
    c.glow(x, y, 28, 0x9a59ff, 119);
    // The mirror tilts on a pair of ornate pivot screws.
    for dir in [-1, 1] {
        let u = x + dir * 20;
        for j in 0..31 {
            let dx = u - dir * (j.min(30 - j) / 3);
            c.rect(dx - 2, y + j, 5, 1, INK);
            c.rect(dx - 1, y + j, 3, 1, COPPER);
            c.dot(
                dx - dir,
                y + j,
                if (11..18).contains(&j) { BRASS } else { GOLD },
            );
        }
        c.rect(u - 4, 59, 9, 4, INK);
        c.rect(u - 3, 59, 7, 1, BRASS);
        c.rect(u - 2, 60, 5, 2, RUST);
        c.rect(u - 1, 22, 3, 10, COPPER);
        c.jewel(u, 21, 3, INK);
        c.jewel(u, 21, 2, lilac);
        c.path(
            &[
                (u, 37),
                (u + dir * 5, 43),
                (u + dir * 4, 48),
                (u + dir * 2, 48),
            ],
            BRASS,
        );
        c.path(&[(x, 13), (x + dir * 14, 6), (x + dir * 12, 14)], BRASS);
    }
    c.rect(24, 50, 9, 12, INK);
    c.rect(26, 51, 5, 12, COPPER);
    c.rect(27, 52, 2, 11, GOLD);
    for v in -25..=25 {
        for u in -18..=18 {
            let radius: i32 = u * u * 4 + v * v * 2;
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
                32..=33 if angle % 16 == 0 => GOLD,
                32..=33 => mix(RUST, BRASS, 20 - u - v, 41),
                34 => GOLD,
                35..=36 => INK,
                _ => continue,
            };
            c.dot(x + u, y + v, col);
        }
    }
    for dir in [-1, 1] {
        bezel(c, x + dir * 19, y, 5, lilac);
        c.path(
            &[
                (x + dir * 8, 51),
                (x + dir * 12, 55),
                (x + dir * 10, 58),
                (x + dir * 8, 57),
            ],
            BRASS,
        );
    }
    bezel(c, x, 8, 8, lilac);
    bezel(c, x, 55, 5, lilac);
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
    step(c, x, 63, 24, BRASS);
    c.rect(x - 9, 63, 19, 1, lilac);
}

fn anvil(c: &mut Canvas, f: usize) {
    let hot = mix(0xff902c, 0xffec9c, PULSE[f], 7);
    c.glow(31, 26, 31, 0xff5625, 90);
    step(c, 32, 54, 25, BRASS);
    // Bank of coals under the iron feet.
    c.rect(11, 41, 43, 13, INK);
    c.rect(12, 42, 41, 10, RUST);
    c.rect(13, 42, 39, 1, COPPER);
    for j in 0..13 {
        let x = 14 + j * 3;
        c.rect(x, 45, 2, 6, 0x391728);
        let n = 2 + fleck(j, f as i32, 4);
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
    c.rect(18, 24, 35, 1, hot);
    c.rect(23, 28, 22, 1, COPPER);
    bezel(c, 33, 33, 6, hot);
    c.glow(33, 33, 9, 0xff7d16, 67);
    c.rect(22, 21, 19, 2, 0xdc3824);
    c.rect(25, 20, 12, 2, 0xff922c);
    c.rect(27, 20, 8, 1, 0xffffae);
    // The hovering hammer swings down from the right, striking on frame four.
    let (x, y, tilt) = [
        (26, 9, 5),
        (26, 8, 5),
        (27, 9, 4),
        (28, 12, 3),
        (30, 15, 0),
        (29, 13, 1),
        (27, 11, 3),
        (26, 10, 4),
    ][f];
    for i in 1..=20 {
        let v = y - tilt * i / 12;
        c.rect(x + i, v - 2, 1, 5, INK);
        c.rect(x + i, v - 1, 1, 3, if i % 3 == 0 { COPPER } else { RUST });
        c.dot(x + i, v - 1, BRASS);
    }
    for j in -6..=5 {
        let u = x + j * tilt / 10;
        let w = if (-3..3).contains(&j) { 5 } else { 7 };
        c.rect(u - w, y + j, 2 * w + 1, 1, INK);
        if j != -6 && j != 5 {
            c.rect(
                u - w + 1,
                y + j,
                2 * w - 1,
                1,
                match j {
                    -5 | 3 => GOLD,
                    -4 | 4 => COPPER,
                    _ => STEEL,
                },
            );
            c.dot(u - w + 1, y + j, BRASS);
        }
    }
    bezel(c, x, y - 1, 4, hot);
    c.glow(30, 21, 11, 0xff9a36, 48 + PULSE[f] * 14);
    for i in 0..18 {
        let age = (f as i32 + i) % 8;
        let dx = if i % 2 == 0 { 1 } else { -1 };
        let u = 30 + dx * (5 + age * 2 + fleck(i, 7, 5));
        let v = 20 - age * (2 + i % 3) + age * age / 4;
        if age < 7 {
            c.rect(
                u,
                v,
                1,
                if age < 4 { 2 } else { 1 },
                if age < 3 { GOLD } else { 0xff692e },
            );
        }
    }
}

fn table(c: &mut Canvas, f: usize) {
    // A folding oak map table with a parchment draped over the near edge.
    c.rect(11, 57, 41, 4, INK);
    c.rect(12, 57, 40, 1, COPPER);
    for x in [11, 51] {
        c.rect(x - 4, 47, 9, 18, INK);
        c.rect(x - 2, 47, 5, 16, RUST);
        c.rect(x - 2, 47, 2, 16, COPPER);
        c.rect(x - 3, 54, 7, 1, BRASS);
        c.rect(x - 5, 62, 11, 4, INK);
        c.rect(x - 4, 62, 9, 2, COPPER);
    }
    step(c, 31, 45, 29, BRASS);
    c.rect(5, 47, 53, 3, RUST);
    c.rect(5, 47, 53, 1, COPPER);
    c.rect(14, 44, 28, 8, 0xb4774a);
    c.rect(14, 44, 28, 3, GOLD);
    c.rect(17, 47, 22, 4, 0xe1a663);
    c.path(
        &[(20, 48), (22, 48), (23, 49), (26, 49), (28, 48), (35, 48)],
        0x885642,
    );
    for j in 0..3 {
        let x = 44 + j % 2 * 2;
        c.rect(
            x,
            42 - j * 3,
            13,
            3,
            [0x603642, 0x2c686b, 0x934037][j as usize],
        );
        c.rect(x + 1, 43 - j * 3, 8, 1, 0xdeb983);
    }
    // Brass meridian and polar spindle.
    c.glow(30, 24, 30, 0xe49934, 61);
    c.rect(26, 37, 9, 7, COPPER);
    c.rect(22, 42, 16, 2, BRASS);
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
                316..=355 if u * 2 + v > 0 => mix(BRASS, GOLD, 18 - v, 34),
                356..=389 if u * 2 + v > 0 => RUST,
                _ => continue,
            };
            c.dot(30 + u, 23 + v, col);
        }
    }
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
    bezel(c, 40, 5, 4, GOLD);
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

fn target(c: &mut Canvas, f: usize) {
    for x in [15, 24] {
        c.rect(x - 2, 16, 6, 32, INK);
        c.rect(x - 1, 16, 4, 32, RUST);
        c.rect(x - 1, 16, 1, 32, BRASS);
    }
    c.rect(10, 34, 21, 4, INK);
    c.rect(11, 35, 19, 2, COPPER);
    // A little fabric streamer catches the same breeze as the sky bridges.
    for j in 0..15 {
        let y = 11 + (PULSE[(f + j as usize / 3) % 8] - 3) * j / 12;
        let h = 8 - j / 4;
        c.rect(23 + j, y, 1, h, 0x8b2d39);
        c.rect(23 + j, y, 1, h - 2, 0xdb5035);
        c.dot(23 + j, y, 0xffae5b);
    }
    for (r, color) in [
        (15, INK),
        (14, 0x704235),
        (13, 0xd68b50),
        (12, 0x9e3032),
        (11, 0xe55538),
        (9, 0xffdc98),
        (7, 0xc83231),
        (5, 0xffe2a6),
        (3, 0xcf2632),
    ] {
        c.oval(18, 19, r, r, color);
    }
    c.dot(17, 18, GOLD);
    for (x, y) in [(5, 19), (31, 19), (18, 6), (18, 32)] {
        c.dot(x, y, INK);
        c.dot(x, y - 1, GOLD);
    }
}

//! Worn heartwood over an iron casting and a flush engraved plate.
use super::*;

pub(super) fn draw(c: &mut Canvas) {
    let planks = [
        (0, 44, 0x2b2026, 109, 20),
        (44, 94, 0x30232a, 542, 67),
        (94, 151, 0x2b2027, 157, 120),
        (151, 198, 0x302329, 479, 182),
        (198, 246, 0x33242a, 88, 219),
        (246, 298, 0x2d2229, 579, 261),
        (298, 346, 0x36262b, 411, 326),
    ];
    for (top, end, color, x, y) in planks {
        timber(c, top, end, color, (x, y));
    }
    // Oxidized corner bindings disappear behind the desktop instruments.
    for side in [1, -1] {
        let x0 = if side == 1 { 0 } else { WIDTH - 1 };
        for y in 0..165 {
            for d in 0..(136 - y * 4 / 5) {
                let rim = 136 - y * 4 / 5 - d;
                let color = match rim {
                    1 => INK,
                    2 | 5 => 0x634338,
                    3 => 0x3f2c30,
                    _ => hammered(x0 + side * d, y),
                };
                c.put(x0 + side * d, y, color);
            }
        }
        for (x, y) in [(11, 22), (74, 42), (16, 100)] {
            stud(c, x0 + side * x, y);
        }
    }
    dial(c);
    iron_edge(c);
    dividers(c);
    // Scratches on the varnish catch just the edge of a candle's reflection.
    for i in 0..420 {
        let x = fleck(17, i, WIDTH);
        let y = fleck(i, 216, HEIGHT);
        c.tint(x, y, 0xb9956a, 17 + fleck(x, y, 42));
        if i % 9 == 0 {
            c.tint(x - 1, y, COPPER, 48);
            c.tint(x + 1, y, INK, 154);
        }
    }
}

fn timber(c: &mut Canvas, top: i32, end: i32, wood: Color, (kx, ky): Point) {
    for y in top..end {
        for x in 0..WIDTH {
            let edge = ((x - 320).abs() - 210).max(0);
            let cold = (236 - y).max(0) / 5 + edge / 3;
            let base = mix(wood, 0x111626, cold);
            let grain = fleck(x, y, 5) - 2 + fleck(x / 7, y, 4) - 2;
            c.put(x, y, shade(base, grain));
        }
    }
    // Long strands split and bend around the heart of each knot.
    for i in 0..(end - top) * 5 {
        let start = fleck(top + 11, i, WIDTH + 130) - 130;
        let length = 12 + fleck(i, top + 9, 196);
        let row = top + 2 + fleck(top + 27, i, end - top - 4);
        let color = if i % 3 == 0 { 0xb45c38 } else { INK };
        let opacity = if i % 3 == 0 {
            6 + fleck(i, 45, 18)
        } else {
            26 + fleck(i, 8, 57)
        };
        let drift = fleck(i, top + 6, 9) - 4;
        for offset in 0..length {
            let x = start + offset;
            let bow = ((x + 19 * row) as f32 / 27.).sin() * 1.4
                + ((x - 6 * row) as f32 / 13.).sin() * 0.65;
            let y = row + drift * offset / length + bow.round() as i32;
            let (u, v) = (x - kx, y - ky);
            let split = v * 1600 / (u * u + v * v * 25 + 210);
            let y = y + split;
            if y > top && y < end - 1 {
                let a = (offset.min(length - offset) * 16).min(255);
                c.tint(x, y, color, opacity * a / 255);
            }
        }
    }
    // Short, asymmetrical whorls of end grain. Taper the outermost tree
    // rings into the surrounding plank and break them where it has split.
    c.pool(kx, ky, 33, 8, 0x110e1a, 136);
    let size = 9 + fleck(kx, ky, 10);
    let tilt = fleck(top, kx, 5) - 2;
    for i in -size * 2..=size * 2 {
        let x = kx + i;
        let bent = ky + i * tilt / size;
        let length = size + 4 - i.abs();
        for side in [-1, 1] {
            let y = bent + side * (size * 9 / (i * i / 3 + 29));
            let warmth = if side < 0 { BRONZE } else { 0x492930 };
            c.tint(x, y + side, INK, (length + 7) * 6);
            c.tint(x, y + side * 2, warmth, (length + 4) * 3);
            c.tint(x, bent + side, 0x100d17, length * 8);
            c.tint(x, bent, INK, length * 11);
        }
        c.tint(x, bent + 2, COPPER, fleck(i, top, 2) * length);
    }
    for x in 0..WIDTH {
        let y = top + i32::from(fleck(x / 13, top + 2, 9) == 0);
        c.put(x, top, 0x0d111c);
        c.tint(x, y + 1, INK, 184);
        c.tint(x, y + 2, 0xa16847, 23 + fleck(x / 3, y, 21));
        c.tint(x, y - 1, INK, 58 + fleck(x / 7, y, 78));
    }
    for i in 0..21 {
        let x = fleck(i, top + 13, WIDTH);
        let y = top + fleck(i, top + 91, end - top);
        let n = 3 + fleck(x, y, 18);
        for j in 0..n {
            let at = y + j / 8;
            c.tint(x + j, at, INK, 100 - j * 4);
            c.tint(x + j, at + 1, COPPER, 24 - j);
        }
    }
}

fn hammered(x: i32, y: i32) -> Color {
    let facet = fleck((x + (y / 3) % 2 * 3) / 6, y / 3, 6) - 3;
    shade(IRON, facet + fleck(x, y, 5) - 2)
}

fn stud(c: &mut Canvas, x: i32, y: i32) {
    c.oval(x + 1, y + 1, 4, 3, INK);
    c.oval(x, y, 3, 3, 0x31262b);
    c.oval(x, y, 2, 2, 0x644036);
    c.rect(x - 1, y - 1, 2, 1, 0xa26a42);
    c.put(x + 2, y, PATINA);
    c.line((x - 1, y + 1), (x + 1, y - 1), 0x261f26);
}

fn iron_edge(c: &mut Canvas) {
    for x in 0..WIDTH {
        let lit = fleck(x / 4, 1, 24);
        let oxide = fleck(x / 15, 32, 5) == 1;
        c.put(x, 341, 0x17131d);
        c.put(
            x,
            342,
            if oxide {
                PATINA
            } else {
                shade(0x694133, lit / 3)
            },
        );
        c.put(x, 344, 0x603a31);
        for y in 345..HEIGHT {
            let value = match y {
                345 | 348 => INK,
                346 => mix(0x45373c, 0x925b3b, lit * 4),
                347 => 0x282633,
                349 => {
                    if oxide {
                        0x263f43
                    } else {
                        0x373746
                    }
                }
                357 => 0x131523,
                358 => 0x242733,
                _ => hammered(x, y),
            };
            c.put(x, y, value);
        }
    }
    for i in 0..9 {
        let x = 23 + i * 75;
        c.line((x + 5, 350), (x + 2, 357), 0x101424);
        stud(c, x - 4, 353);
    }
}

fn dial(c: &mut Canvas) {
    let (cx, cy) = (331, 188);
    let polar = |r: i32, angle: f32| {
        let (s, t) = angle.to_radians().sin_cos();
        (
            cx + (r as f32 * t).round() as i32,
            cy + (r as f32 * s * 0.82).round() as i32,
        )
    };
    c.oval(cx, cy + 2, 153, 126, INK);
    for j in -125_i32..=125 {
        for i in -153..=153 {
            let dy = j * 100 / 82;
            let r = (i * i + dy * dy).isqrt();
            if r > 152 {
                continue;
            }
            let (x, y) = (cx + i, cy + j);
            let mut color = match r {
                152 | 147 | 134 | 116 => 0x101221,
                151 | 149 | 137 | 118 => 0x553831,
                146 | 133 | 115 | 74 | 63 => 0x383039,
                138..=145 => 0x24252e,
                119..=132 => 0x181c29,
                _ => hammered(x, y),
            };
            if r > 115 && fleck(x / 6, y / 4, 12) == 0 {
                color = mix(color, PATINA, 96);
            }
            c.put(x, y, shade(color, fleck(x, y, 5) - 2));
        }
    }
    for n in 0..96 {
        let a = n as f32 * 3.75;
        let major = n % 4 == 0;
        let inner = if major { 123 } else { 128 };
        c.line(
            polar(inner, a),
            polar(132, a),
            if major { 0x534039 } else { 0x36303a },
        );
        if n % 12 == 0 {
            let (x, y) = polar(142, a);
            c.jewel(x, y, 6, 0x604134);
            c.jewel(x, y, 4, 0x181d29);
            c.jewel(x, y, 2, 0x355053);
        }
    }
    // The radial pinstripes and tarnished brass rose are deliberately faint
    // in the pockets between the spell chain, selectors and ingredient rows.
    for n in 0..8 {
        let a = n as f32 * 45.;
        let tip = polar(if n % 2 == 0 { 110 } else { 88 }, a);
        for sign in [-1., 1.] {
            c.path(&[tip, polar(29, a + sign * 22.5), polar(19, a)], 0x46343a);
        }
        c.line(polar(34, a), tip, 0x39303a);
        let (x, y) = polar(101, a + 22.5);
        c.jewel(x, y, 4, 0x463434);
        c.jewel(x, y, 3, IRON);
        c.put(x, y, 0x476060);
    }
    for i in 0..12 {
        let a = 30. * i as f32 + 7.;
        c.line(polar(55, a), polar(55, a + 90.), 0x252837);
        let (x, y) = polar(67, a);
        c.gleam(x, y, 1, 0x564039);
    }
    c.jewel(cx, cy, 21, 0x503633);
    c.jewel(cx, cy, 19, INK);
    c.jewel(cx, cy, 14, PATINA);
    c.jewel(cx, cy, 12, IRON);
    c.jewel(cx, cy, 6, 0x465354);
    c.pool(cx, cy, 110, 84, 0x141828, 79);
}

fn dividers(c: &mut Canvas) {
    // A pair of measuring dividers left below the book rack.
    c.pool(53, 219, 51, 18, INK, 118);
    for (tip, knee, grip) in [
        ((18, 213), (42, 210), (48, 208)),
        ((34, 232), (49, 221), (54, 219)),
    ] {
        for (dy, color) in [
            (3, INK),
            (2, 0x111521),
            (1, 0x6b4334),
            (0, 0x352b30),
            (-1, 0x825538),
        ] {
            c.path(
                &[(70, 204 + dy), (grip.0, grip.1 + dy), (knee.0, knee.1 + dy)],
                color,
            );
        }
        c.line(knee, tip, 0x151726);
        c.line((knee.0, knee.1 - 1), tip, 0x595361);
        c.rect(knee.0 - 2, knee.1 - 2, 4, 4, 0x6e4432);
    }
    c.oval(68, 204, 6, 5, INK);
    c.oval(68, 203, 5, 4, 0x704831);
    c.oval(68, 203, 4, 3, 0x262333);
    c.jewel(68, 203, 2, 0x90613d);
    c.put(68, 202, 0xc48a4b);
    c.path(&[(44, 206), (45, 217), (51, 224)], STEEL);
    c.rect(42, 212, 8, 4, BRONZE);
    c.rect(43, 212, 6, 1, COPPER);
    c.rect(45, 213, 2, 2, 0x976441);
    c.put(46, 212, 0xc6975f);
    c.rect(40, 209, 3, 1, 0xba8350);
    c.rect(48, 220, 2, 1, 0xac7d51);
    c.path(&[(60, 205), (63, 204), (64, 203)], 0xb28250);
    c.path(&[(58, 213), (62, 209), (65, 207)], 0x9e6940);
    c.rect(24, 211, 5, 1, 0x82736c);
    c.line((36, 230), (39, 228), 0x8a7970);
}

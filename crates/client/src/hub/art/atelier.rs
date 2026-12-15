//! A salvaged engine hall built into an older observatory.
use super::*;

const MORTAR: Rgb = 0x111522;
const BASALT: Rgb = 0x22273a;
const EDGE: Rgb = 0x394157;
const PATINA: Rgb = 0x366267;

pub fn architecture() -> Vec<u8> {
    let mut c = Canvas::scene();
    masonry(&mut c, 0, 288);
    for (x, r, spring) in [(76, 53, 104), (436, 53, 104), (256, 106, 135)] {
        window(&mut c, x, r, spring);
    }
    for (x, y, r) in [(99, 36, 24), (113, 59, 14), (415, 18, 33), (469, 19, 18)] {
        gear(&mut c, x, y, r);
    }
    for x in [18, 373, 494] {
        pillar(&mut c, x);
    }
    for (x, y, end, height, sag) in [(15, 44, 124, 47, 29), (380, 32, 500, 45, 28)] {
        for i in 0..=end - x {
            let n = end - x;
            let v = y + i * (height - y) / n + 4 * sag * i * (n - i) / (n * n);
            c.rect(x + i, v, 1, 3, INK);
            c.dot(x + i, v, if i % 6 == 0 { 0x8d6248 } else { 0x473545 });
        }
    }
    for (x, y, n) in [
        (24, 53, 21),
        (385, 53, 28),
        (474, 141, 31),
        (44, 169, 12),
        (452, 63, 13),
    ] {
        ivy(&mut c, x, y, n);
    }
    workshop(&mut c);
    range::back(&mut c);
    canopy::roof(&mut c);
    canopy::ledges(&mut c);
    canopy::desk(&mut c);
    // Heartwood is rooted over the masonry and under the hanging lights.
    heartwood::draw(&mut c);
    // A dormant focusing lens above the central window.
    c.jewel(256, 21, 13, INK);
    c.jewel(256, 21, 11, 0x815446);
    c.jewel(256, 21, 10, BASALT);
    c.jewel(256, 21, 7, PATINA);
    c.jewel(256, 21, 6, MORTAR);
    c.jewel(256, 21, 3, 0x398786);
    c.rect(256, 18, 1, 7, 0x63aeb4);
    for (x, y, start) in [
        (30, 104, 65),
        (105, 98, 65),
        (169, 77, 48),
        (345, 87, 68),
        (402, 107, 49),
        (484, 119, 53),
    ] {
        lantern(&mut c, x, y, start);
    }
    c.glow(101, 201, 12, 0xf68237, 59);
    c.rect(100, 204, 3, 7, 0xa87554);
    c.rect(100, 204, 1, 7, 0xe9ba73);
    c.oval(101, 201, 1, 2, 0xfc9c4a);
    c.rect(101, 201, 1, 2, 0xffeda6);
    c.rgba
}

/// Front of the indestructible sill. The live sand pit to its right stays exposed.
pub fn foundation() -> Vec<u8> {
    let mut c = Canvas::scene();
    masonry(&mut c, 236, 288);
    for i in 0..20 {
        let x = i * 21;
        c.rect(x, 236, 21, 9, INK);
        c.rect(x, 236, 20, 6, STEEL);
        c.rect(x + 1, 236, 18, 1, 0x8b91a0);
        c.rect(x + 2, 238, 18, 4, BASALT);
        c.rect(x + 4, 239, 12, 1, EDGE);
        c.rect(x + 1, 243, 20, 1, 0x664039);
    }
    c.rect(20, 248, 380, 5, INK);
    c.rect(20, 249, 380, 2, 0x1b5d66);
    c.rect(20, 249, 380, 1, 0x309a98);
    for (x, w, gem) in [
        (64, 22, 0xdcb2ff),
        (140, 24, 0xffb347),
        (256, 36, CYAN),
        (372, 25, 0xf3d77c),
    ] {
        c.rect(x - w, 236, w * 2, 6, INK);
        c.rect(x - w, 236, w * 2, 1, BRASS);
        c.rect(x - w + 1, 237, w * 2 - 2, 3, RUST);
        for dir in [-1, 1] {
            c.line(x + dir * (w - 1), 236, x + dir * (w - 7), 242, COPPER);
            c.line(x + dir * (w - 9), 238, x + dir * 4, 238, COPPER);
            c.line(x + dir * (w - 10), 241, x + dir * 3, 241, 0x986148);
        }
        c.jewel(x, 242, 7, INK);
        c.jewel(x, 242, 6, COPPER);
        c.jewel(x, 242, 5, RUST);
        c.jewel(x, 242, 3, gem);
        c.dot(x, 241, ICE);
        c.glow(x, 242, 13, gem, 51);
    }
    for x in [16, 103, 190, 319, 401] {
        c.rect(x - 5, 245, 11, 35, INK);
        c.rect(x - 4, 246, 9, 30, BASALT);
        c.rect(x - 3, 246, 7, 1, EDGE);
        c.jewel(x, 250, 2, 0x82503f);
        c.dot(x, 249, BRASS);
    }
    canopy::paving(&mut c);
    c.rgba[..236 * W * 4].fill(0);
    for y in 236..254 {
        let start = (y * W + 420) * 4;
        c.rgba[start..(y + 1) * W * 4].fill(0);
    }
    range::front(&mut c);
    c.rgba
}

fn masonry(c: &mut Canvas, start: i32, end: i32) {
    c.rect(0, start, 512, end - start, MORTAR);
    for y in (start..end).step_by(12) {
        let mut x = -fleck(y, 13, 23);
        while x < 512 {
            let width = 15 + fleck(x, y, 21);
            let fill = mix(0x161a28, BASALT, fleck(x, y, 7), 6);
            c.rect(x, y, width - 1, 11, fill);
            c.rect(x + 1, y, width - 2, 1, mix(fill, EDGE, 1, 4));
            c.rect(x, y, 1, 2, MORTAR);
            for i in 0..5 {
                c.rect(
                    x + fleck(x, i, width - 3),
                    y + fleck(y, i, 10),
                    2,
                    1,
                    mix(fill, MORTAR, 1, 2),
                );
            }
            x += width;
        }
    }
}

fn window(c: &mut Canvas, x: i32, r: i32, spring: i32) {
    let large = r > 80;
    let width = if large { 23 } else { 14 };
    let sill = 201;
    let outer = r + width;
    // Stepped inner bevels and wedge-shaped arch stones.
    for y in (spring - outer).max(0)..sill {
        let v = (spring - y).max(0);
        for u in -outer..=outer {
            let d = (u * u + v * v).isqrt() - r;
            if d < 0 {
                let i = (y * c.w + x + u) as usize * 4;
                c.rgba[i..i + 4].fill(0);
            } else if d < width {
                let a = u.abs();
                let wedge = if v == 0 {
                    y - spring
                } else {
                    let q = a.min(v) * 64 / a.max(v);
                    if a < v { q } else { 128 - q }
                };
                let span = if large { 16 } else { 26 };
                let rock = mix(BASALT, EDGE, fleck(wedge / span, 1, 8), 9);
                let color = match d {
                    0 => 0x80969e,
                    1 => 0x485970,
                    2 => 0x313c52,
                    3 | 7 => MORTAR,
                    4 => 0x88614a,
                    5 => 0x584143,
                    _ if d == width - 1 => INK,
                    _ if d == width - 3 => 0x564047,
                    _ if d == width - 5 => MORTAR,
                    _ if wedge % span == 0 => MORTAR,
                    _ if wedge % span == 1 => EDGE,
                    _ if fleck(u, y, 22) == 0 => BASALT,
                    _ => rock,
                };
                c.dot(x + u, y, color);
            }
        }
    }
    // The outer edge of each arch has dropped stones, filled joints
    // and old patches where only the inner brick ring is intact.
    for (i, v) in [(12, 32), (36, 47), (4, 21), (22, 8)] {
        let px = x + r - i;
        let py = spring - v;
        for q in 0..8 {
            let u = px + q;
            let y = py - q + fleck(q, i, 2);
            if c.rgba[((y * c.w + u) * 4 + 3) as usize] > 230 {
                c.dot(u, y, INK);
                c.dot(u, y + 1, 0x4c4150);
            }
        }
    }
    // Bronze handrail on the gallery looking out over the chasm.
    for u in (x - r..x + r).step_by(12) {
        c.rect(u, sill - 16, 3, 17, 0x202138);
        c.rect(u, sill - 16, 1, 17, 0x665369);
        c.jewel(u + 1, sill - 7, 3, 0x342f46);
    }
    c.rect(x - r, sill - 17, r * 2, 3, 0x252139);
    c.rect(x - r, sill - 17, r * 2, 1, 0x816068);
    c.rect(x - r, sill - 2, r * 2, 5, INK);
    c.rect(x - r, sill - 2, r * 2, 1, 0x555371);
}

fn pillar(c: &mut Canvas, x: i32) {
    c.rect(x - 12, 0, 25, 234, INK);
    for j in -10i32..=10 {
        let color = match j.abs() {
            10 => 0x47445a,
            9 | 6 => 0x303549,
            8 | 4 => 0x151a2a,
            7 => 0x22283b,
            _ => BASALT,
        };
        c.rect(x + j, 0, 1, 230, color);
    }
    for y in [28, 106, 117, 192, 205] {
        for (width, dy, h, col) in [
            (15, 0, 7, INK),
            (14, 1, 4, 0x433340),
            (16, 0, 1, 0x875647),
            (13, 2, 2, 0x674442),
            (12, 5, 1, 0x32283b),
        ] {
            c.rect(x - width, y + dy, width * 2 + 1, h, col);
        }
        c.jewel(x, y + 3, 3, INK);
        c.jewel(x, y + 3, 2, COPPER);
        c.dot(x, y + 2, BRASS);
    }
    for y in [6, 62, 90, 135, 158, 172, 215] {
        c.rect(x - 8, y, 17, 1, MORTAR);
        c.rect(x - 7, y + 1, 11, 1, 0x3b3745);
        let side = if y % 3 == 0 { 1 } else { -1 };
        c.path(
            &[
                (x + 3 * side, y),
                (x, y + 3),
                (x + side, y + 5),
                (x - 2 * side, y + 8),
            ],
            0x151927,
        );
        if y < 125 {
            continue;
        }
        c.rect(x - 8, y + 4, 3, 1, 0x413b48);
        c.rect(x + 6, y - 2, 2, 1, 0x37384a);
    }
    // Faded red pennants with a woven eye device.
    let y = if (40..=470).contains(&x) { 36 } else { 41 };
    for i in -8i32..=8 {
        let h = 53 - i.abs() + fleck(i, x, 5);
        c.rect(
            x + i,
            y,
            1,
            h,
            match i.abs() {
                8 => 0x302132,
                6 => 0x8b533d,
                3 | 4 => 0x612637,
                _ => 0x752e39,
            },
        );
        c.dot(x + i, y + h - 4, BRASS);
    }
    c.rect(x - 10, y - 1, 21, 2, 0x935d41);
    c.jewel(x, y + 19, 6, 0xd5935b);
    c.jewel(x, y + 19, 5, 0x642734);
    c.jewel(x, y + 19, 2, 0xe4ac68);
    c.rect(x, y + 26, 1, 10, 0xb47346);
    c.rect(x, y + 7, 1, 5, 0xb47346);
}

fn gear(c: &mut Canvas, x: i32, y: i32, r: i32) {
    for v in -r..=r {
        for u in -r..=r {
            let d = (u * u + v * v).isqrt();
            let spoke = u.abs().min(v.abs()).min((u.abs() - v.abs()).abs());
            let tooth = (u.abs().min(v.abs()) * r / d.max(1)) % 8 < 4;
            if d < r - 2 && (spoke <= 1 || d <= 4 || d > r - 6) || d < r && tooth && d > r - 5 {
                c.dot(
                    x + u,
                    y + v,
                    match d {
                        4 => 0x85553e,
                        k if k == r - 5 => 0x85543b,
                        k if k == r - 3 => 0x382733,
                        _ if u + v < 0 => 0x5e4039,
                        _ => 0x3d2d38,
                    },
                );
            }
        }
    }
}

fn lantern(c: &mut Canvas, x: i32, y: i32, start: i32) {
    c.oval(x, start, 2, 3, INK);
    c.oval(x, start, 1, 2, COPPER);
    c.dot(x, start, INK);
    c.rect(x, start, 1, y - start, INK);
    for j in (start..y - 4).step_by(5) {
        c.rect(x - 1, j, 3, 3, INK);
        c.rect(x - 1, j, 1, 2, 0x795140);
    }
    c.glow(x, y, 37, 0xff7a36, 54);
    c.glow(x, y, 14, 0xfe8a2a, 110);
    c.jewel(x, y - 5, 5, INK);
    c.rect(x - 5, y - 5, 11, 12, INK);
    c.rect(x - 6, y - 5, 13, 2, COPPER);
    c.rect(x - 4, y - 3, 9, 8, 0xd56b31);
    c.rect(x - 2, y - 3, 5, 8, 0xffba45);
    c.rect(x - 1, y - 2, 3, 6, 0xfff5ac);
    c.rect(x - 5, y + 5, 11, 1, BRASS);
    c.jewel(x, y + 8, 2, RUST);
    c.dot(x, y + 8, GOLD);
    c.glow(x, y, 8, 0xffc33d, 48);
}

fn ivy(c: &mut Canvas, x: i32, y: i32, n: i32) {
    for d in -3i32..=3 {
        let length = (n - 5 * d.abs()) * (2 + fleck(x, d, 4)) / 4;
        let mut u = x + d * 3;
        for j in 0..length {
            u += fleck(u, j, 3) - 1;
            c.dot(u, y + j, 0x162333);
            if fleck(u, j, 5) < 2 {
                let a = u + fleck(u, x, 5) - 2;
                c.oval(a, y + j, 2, 1, 0x1a313b);
                c.rect(
                    a - 1,
                    y + j - 1,
                    2,
                    1,
                    if j % 4 == 0 { PATINA } else { 0x254450 },
                );
            }
        }
    }
}

fn workshop(c: &mut Canvas) {
    // Warm below the gallery, cool in the open air above it.
    for y in 122..236 {
        for x in 0..512 {
            c.tint(x, y, 0x101122, (y - 122).min(66));
        }
    }
    // The gauge sits below the living conduit, in its original housing.
    for (r, color) in [(7, INK), (6, 0x75483b), (5, 0x36293a), (4, 0xc08959)] {
        c.oval(173, 193, r, r, color);
    }
    c.line(173, 194, 175, 191, INK);
    c.dot(173, 193, 0x892e27);

    // The narrow shelves are built into the two outer buttresses.
    for x in [3, 477] {
        c.rect(x, 144, 32, 92, INK);
        for y in [144, 165, 186, 207, 228] {
            c.rect(x, y, 33, 4, 0x392837);
            c.rect(x, y, 33, 1, 0x785041);
            if y == 144 {
                continue;
            }
            let mut u = x + 2;
            while u < x + 27 {
                let w = 2 + fleck(u, y, 4);
                let h = 8 + fleck(y, u, 9);
                let binding =
                    [0x544138, 0x283e4b, 0x62313a, 0x513542, 0x37415a][fleck(u, 3, 5) as usize];
                c.rect(u, y - h, w, h, binding);
                c.rect(u, y - h, w, 1, mix(binding, 0xe8ad75, 1, 4));
                c.rect(u, y - h + 3, w, 1, 0x805942);
                c.rect(u + 1, y - 3, w - 1, 1, 0x725040);
                u += w + 1;
            }
        }
    }
    for (x, w) in [(82, 40), (155, 44), (312, 38), (395, 30)] {
        c.rect(x, 212, w, 24, 0x191925);
        c.rect(x - 1, 211, w + 2, 5, INK);
        c.rect(x, 211, w, 1, 0x805448);
        c.rect(x, 212, w, 2, 0x4c2d35);
        for j in 0..2 {
            c.rect(x + 3, 217 + j * 9, w - 6, 8, 0x372531);
            c.rect(x + 3, 217 + j * 9, w - 6, 1, 0x50333a);
            c.rect(x + w / 2 - 1, 219 + j * 9, 3, 1, 0x936044);
        }
    }
    for (x, y, n) in [(85, 211, 3), (181, 211, 1), (315, 211, 2), (402, 211, 3)] {
        for j in 0..n {
            let u = x + fleck(j, x, 4);
            c.rect(u, y - j * 4 - 4, 14, 4, 0x532c3a);
            c.rect(u + 1, y - j * 4 - 3, 11, 2, 0x976a50);
            c.rect(u, y - j * 4 - 4, 14, 1, 0x7b4240);
        }
    }
    // Retorts and wax tapers throw small pools of light onto the desks.
    for (x, y, k) in [(179, 211, 0x286d78), (322, 203, 0x5f4760)] {
        c.rect(x - 2, y - 13, 5, 8, INK);
        c.oval(x, y - 5, 5, 5, INK);
        c.rect(x - 1, y - 13, 3, 7, 0x3d4655);
        c.oval(x, y - 5, 4, 4, k);
        c.rect(x - 2, y - 13, 5, 2, 0x9a5942);
        c.rect(x - 2, y - 7, 1, 2, 0x9db1ab);
        c.rect(x - 2, y - 6, 5, 1, mix(k, ICE, 1, 3));
    }
    for (x, y) in [(14, 144), (334, 211), (487, 144)] {
        c.glow(x, y - 8, 19, 0xf68237, 58);
        c.rect(x - 1, y - 7, 3, 7, 0x9e7256);
        c.rect(x - 1, y - 7, 1, 7, 0xe6b16a);
        c.oval(x, y - 10, 1, 2, 0xf88c35);
        c.rect(x, y - 10, 1, 2, 0xffefa2);
    }
    for i in 0..6 {
        let x = fleck(i, 917, 512);
        let y = 64 + fleck(i, 566, 162);
        let color = if i % 3 == 0 { GOLD } else { CYAN };
        c.tint(x, y, color, 48 + fleck(x, y, 94));
    }
    // Gently carry the station colors out beyond their sprite boundaries.
    for (x, y, r, col) in [
        (63, 207, 43, 0xaf72ff),
        (140, 205, 49, 0xff6c23),
        (256, 194, 69, 0x24cdbb),
        (372, 208, 42, 0xe99b4a),
        (457, 225, 26, 0xe76448),
    ] {
        c.glow(x, y, r, col, 76);
    }
}

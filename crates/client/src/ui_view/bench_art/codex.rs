//! A field book with an engraved celestial dial and a pressed sprig.
use super::*;

pub(super) fn draw(c: &mut Canvas) {
    c.pool(44, 289, 79, 70, 0xb85021, 69);
    c.pool(65, 252, 31, 37, 0x264461, 40);
    for (x, y) in [
        (13, 249),
        (35, 242),
        (41, 235),
        (14, 272),
        (16, 264),
        (46, 248),
        (51, 252),
        (34, 230),
    ] {
        c.tint(x, y, HONEY, 130);
        c.tint(x + 1, y, COPPER, 51);
    }
    c.pool(29, 285, 28, 9, INK, 210);
    candle(c, 38, 267, 282);
    candle(c, 23, 252, 285);
    ink(c);
    volume(c);
    seal(c);
}

fn candle(c: &mut Canvas, x: i32, top: i32, foot: i32) {
    let flame = top - 7;
    c.pool(x, flame, 30, 31, 0xee681d, 54);
    c.pool(x, flame, 12, 15, 0xff8420, 103);
    c.oval(x, foot, 11, 4, INK);
    c.oval(x, foot - 1, 10, 3, 0x74382a);
    c.oval(x, foot - 2, 9, 2, 0xc5783f);
    c.oval(x, foot - 3, 8, 2, 0x462530);
    c.rect(x - 4, foot - 7, 9, 5, BRONZE);
    c.rect(x - 2, foot - 7, 2, 5, 0xc77236);
    c.rect(x + 3, foot - 7, 1, 5, 0x4d2628);
    c.oval(x, foot - 8, 7, 2, INK);
    c.oval(x, foot - 9, 7, 2, COPPER);
    c.rect(x - 5, foot - 9, 10, 1, HONEY);
    c.rect(x - 2, foot + 1, 6, 1, HONEY);
    for (i, col) in [
        0x855039, 0xc07f42, 0xeab15f, 0xca8c50, 0xb47543, 0x824633, 0x5d3130,
    ]
    .into_iter()
    .enumerate()
    {
        let sx = x + i as i32 - 3;
        for j in top..foot - 9 {
            c.put(sx, j, shade(col, -(j - top) * 2 - fleck(sx, j, 8)));
        }
    }
    for (u, n) in [(-3, 5), (0, 3), (1, 8), (3, 4)] {
        c.rect(x + u, top + 1, 1, n, 0x894b32);
        c.rect(x + u - 1, top, 1, n, HONEY);
        c.put(x + u - 1, top + n - 1, 0xe9af61);
    }
    c.oval(x, top, 4, 1, 0xd48136);
    c.rect(x - 2, top - 1, 4, 1, 0xffce68);
    c.rect(x - 2, top, 1, 4, 0xffc470);
    c.rect(x + 1, top, 1, 3, 0xffaf48);
    c.rect(x, top - 4, 1, 5, 0x623030);
    for (dx, dy, w) in [
        (1, -6, 0),
        (1, -5, 0),
        (0, -4, 0),
        (0, -3, 1),
        (0, -2, 1),
        (-1, -1, 1),
        (0, 0, 2),
        (0, 1, 2),
        (0, 2, 1),
        (0, 3, 0),
    ] {
        c.rect(x + dx - w, flame + dy, 2 * w + 1, 1, 0xff9838);
    }
    c.rect(x, flame - 2, 1, 5, WARM);
    c.rect(x - 1, flame, 2, 2, 0xfffbd6);
    c.pool(x, flame, 7, 8, GOLD, 50);
    c.put(x - 1, flame - 9, HONEY);
    c.rect(x - 4, foot - 9, 3, 1, 0xffbd61);
    c.put(x + 5, foot - 9, 0xfeb864);
}

fn ink(c: &mut Canvas) {
    let (x, y) = (61, 275);
    c.pool(x, y + 5, 17, 6, INK, 185);
    c.facet(
        &[
            (x - 5, y - 8),
            (x + 6, y - 8),
            (x + 11, y - 2),
            (x + 9, y + 5),
            (x - 8, y + 6),
            (x - 10, y - 2),
        ],
        INK,
    );
    c.facet(
        &[
            (x - 5, y - 6),
            (x + 5, y - 6),
            (x + 9, y - 2),
            (x + 7, y + 3),
            (x - 7, y + 4),
            (x - 8, y - 2),
        ],
        0x24233c,
    );
    c.facet(
        &[
            (x - 8, y - 2),
            (x - 4, y - 5),
            (x - 3, y + 2),
            (x - 6, y + 4),
        ],
        0x704153,
    );
    c.rect(x - 7, y - 2, 1, 4, 0xd07e53);
    c.rect(x + 6, y - 1, 1, 4, 0x406273);
    c.jewel(x, y, 4, BRONZE);
    c.jewel(x, y, 3, IRON);
    c.jewel(x, y, 1, 0x5ba195);
    c.oval(x, y - 7, 7, 2, COPPER);
    c.rect(x - 5, y - 10, 11, 4, BRONZE);
    c.rect(x - 4, y - 9, 3, 3, HONEY);
    c.oval(x, y - 10, 6, 2, 0xb57a43);
    c.oval(x, y - 10, 4, 1, INK);

    // Split barbs, an ivory quill and a rain-blue eye near the tip.
    c.line((61, 266), (77, 250), INK);
    c.line((60, 266), (75, 251), 0xeab96e);
    for y in 232..267 {
        for x in 58..102 {
            let dx = x - 61;
            let dy = 266 - y;
            let t = (dx * 9 + dy * 10 + 9) / 18;
            if !(5..=32).contains(&t) {
                continue;
            }
            let d = dx - dy + ((t - 14) * (t - 14)) / 76;
            let mut width = ((t - 5) * (33 - t) * 3_i32 / 4).isqrt();
            let ridge = t - d.abs() / 2;
            if (d > 0 && [8, 16, 18].contains(&ridge)) || (d < 0 && [5, 13, 19].contains(&ridge)) {
                width /= 2;
            }
            if d.abs() > width {
                continue;
            }
            let col = if d.abs() == width {
                INK
            } else if d.abs() == width - 1 && d < 0 {
                0xc18968
            } else if d == 0 {
                0xc4baa0
            } else if d == 1 {
                0x263044
            } else if d < 0 {
                if ridge % 3 == 1 { 0x475875 } else { 0x677891 }
            } else if ridge % 3 == 1 {
                0x202340
            } else {
                0x374463
            };
            c.put(x, y, col);
        }
    }
    c.path(
        &[
            (79, 245),
            (82, 242),
            (85, 241),
            (85, 243),
            (81, 247),
            (79, 247),
            (79, 245),
        ],
        0x4f918e,
    );
    c.line((81, 245), (83, 243), INK);
    c.put(82, 243, 0x85c3b9);
    c.line((63, 262), (67, 258), 0xffce82);
    c.line((62, 262), (65, 264), BRONZE);
}

// A slight rotation in the page plane gives the near edge thickness.
// Invert it for solid fills, project details back onto the curved leaves.
fn page(u: i32, v: i32) -> Point {
    let d = u.abs().min(32);
    let y = v - (d * (32 - d) + 24) / 48;
    (
        52 + u + (y + 3).div_euclid(6),
        286 + y - (u + 3).div_euclid(6),
    )
}

fn volume(c: &mut Canvas) {
    c.pool(56, 323, 60, 27, INK, 220);
    c.pool(49, 312, 61, 36, INK, 202);
    for y in 266..343 {
        for x in 9..105 {
            let (dx, dy) = (x - 52, y - 286);
            let u = (36 * dx - 6 * dy + 18_i32).div_euclid(37);
            let v = (6 * dx + 36 * dy + 18_i32).div_euclid(37);
            let d = u.abs();
            let edge = (v + 3).min(43 - v).min(39 - d);
            let wear = fleck(x, y, 10) - 5;
            if d <= 40 && (40 - d) + (v + 3).min(47 - v) >= 2 && (-3..=47).contains(&v) {
                let leather = match edge {
                    ..=-3 => INK,
                    -2 => 0x391c26,
                    -1 => 0x65302c,
                    0 => 0x331a20,
                    1 => 0x8f4732,
                    2 => 0x451e23,
                    3 if (u + v) % 4 != 0 => 0xb76e3a,
                    _ => 0x682a2c,
                };
                let corner = (39 - d) + (v + 3).min(43 - v);
                let col = if edge >= 0 && corner < 10 {
                    match (edge, corner) {
                        (0, _) | (_, 9) => 0x48252a,
                        (1, _) | (_, 7) => 0xc18343,
                        _ => 0x86502d,
                    }
                } else {
                    leather
                };
                c.put(x, y, shade(col, wear));
            }
            if d <= 34 {
                let curve = (d.min(32) * (32 - d.min(32)) + 24) / 48;
                let p = v + curve;
                if (0..=41).contains(&p) {
                    let thickness = match p {
                        37 | 39 => 0x624036,
                        38 | 40 => 0x996345,
                        41 => 0x36202a,
                        _ => 0x4a2a2d,
                    };
                    c.put(x, y, shade(thickness, wear));
                }
                if d <= 32 && (0..=36).contains(&p) {
                    let shade_edge = (32 - d).min(p).min(36 - p);
                    let warm = if u < 0 { 0xc78b51 } else { 0xaf7d52 };
                    let mut color = mix(warm, 0x714037, p * 2);
                    if shade_edge == 0 {
                        color = 0x653730
                    } else if shade_edge == 1 {
                        color = 0xe4a865
                    } else if shade_edge == 3 {
                        color = 0x915336
                    } else if wear == 4 && fleck(x, y + 7, 3) == 1 {
                        color = 0x895139
                    }
                    let crease = match d {
                        0 => 235,
                        1 => 167,
                        2 => 102,
                        3 => 64,
                        4..=6 => 30,
                        _ => 0,
                    };
                    if u < 0 {
                        color = mix(color, 0xffca7a, ((36 - p) * 2 - d).max(0));
                    }
                    color = mix(color, 0x311b26, crease);
                    c.put(x, y, shade(color, wear));
                }
            }
        }
    }
    // Brass corner shoes and the projecting clasp on the fore-edge.
    for u in [-36, 36] {
        for v in [1, 39] {
            let (x, y) = page(u, v);
            c.jewel(x, y, 2, 0x46202a);
            c.jewel(x, y, 1, 0xb87840);
            c.put(x - 1, y - 1, 0xf0ba6e);
        }
    }
    c.facet(&[(87, 297), (97, 296), (99, 301), (89, 303)], 0x3a1c25);
    c.line((87, 298), (97, 297), 0xb36836);
    c.jewel(94, 299, 3, HONEY);
    c.jewel(94, 299, 2, IRON);
    c.jewel(94, 299, 1, GLASS);
    c.put(94, 298, MINT);

    // A solar diagram cut into the left leaf. The reverse holds an actual
    // pressed specimen. There is no lettering at this scale.
    for (r, color) in [(11, 0x835035), (9, 0x713931)] {
        let mut prev = page(-16 + r, 18);
        for i in 1..=48 {
            let (s, t) = (i as f32 * std::f32::consts::TAU / 48.).sin_cos();
            let next = page(
                -16 + (t * r as f32).round() as i32,
                18 + (s * r as f32).round() as i32,
            );
            c.line(prev, next, color);
            prev = next;
        }
    }
    let (x, y) = page(-16, 18);
    let mut prev = page(-16, 5);
    for (u, v) in [
        (-14, 15),
        (-6, 18),
        (-14, 21),
        (-16, 31),
        (-19, 21),
        (-27, 18),
        (-19, 15),
        (-16, 5),
    ] {
        let next = page(u, v);
        c.line(prev, next, 0x69362d);
        prev = next;
    }
    c.jewel(x, y, 4, 0x6d342c);
    c.jewel(x, y, 2, 0x32424a);
    c.jewel(x, y, 1, 0x5e9878);
    c.put(x, y - 1, 0xffcf72);
    c.put(x, y, WARM);
    for (u, v) in [(-16, 10), (-16, 25), (-24, 18), (-9, 18)] {
        let (x, y) = page(u, v);
        c.put(x, y, 0xf8b85b);
    }
    for (u, v) in [(-27, 8), (-6, 8), (-27, 29), (-6, 29)] {
        let (x, y) = page(u, v);
        c.jewel(x, y, 1, 0x7f3b30);
        c.put(x, y, 0xedaa5a);
    }
    let twig = [(63, 314), (67, 305), (71, 301), (72, 295), (80, 286)];
    c.path(&twig, 0x493031);
    for (x, y, dx, dy) in [
        (67, 305, -3, -7),
        (69, 303, 9, -2),
        (71, 298, -4, -6),
        (73, 294, 7, -1),
        (76, 290, -1, -5),
    ] {
        c.facet(
            &[
                (x, y),
                (x + dx / 2 - 1, y + dy / 2 - 2),
                (x + dx, y + dy),
                (x + dx / 2 + 1, y + dy / 2 + 2),
            ],
            0x34423a,
        );
        c.line((x, y), (x + dx, y + dy), 0x577257);
        c.put(x + dx, y + dy, 0x807e49);
    }
    for (x, y) in [(80, 286), (82, 289), (65, 296), (78, 299)] {
        c.jewel(x, y, 2, 0x79382b);
        c.jewel(x, y, 1, 0xc56130);
        c.put(x, y - 1, 0xffbd5e);
    }
    // Folded gold ribbon with two sharp, uneven tails.
    c.facet(
        &[(56, 309), (60, 309), (63, 330), (59, 336), (55, 326)],
        0x472329,
    );
    c.facet(&[(56, 310), (59, 310), (62, 329), (58, 331)], 0xb16c2c);
    c.line((56, 310), (59, 329), 0xf2b34b);
    c.facet(&[(59, 328), (63, 329), (56, 344), (50, 343)], 0x82402b);
    c.facet(&[(60, 329), (62, 330), (55, 342), (51, 343)], 0xe89f3e);
    c.line((60, 330), (52, 343), 0xffdd79);
    c.line((56, 338), (55, 341), 0xa35d29);
    c.facet(&[(56, 340), (55, 344), (51, 344)], 0x312029);
    c.line((57, 340), (56, 344), 0xe3a64b);
}

fn seal(c: &mut Canvas) {
    c.pool(91, 334, 13, 5, 0x090e19, 180);
    c.oval(90, 333, 6, 4, 0x351722);
    c.oval(90, 332, 6, 3, 0x973737);
    c.oval(90, 332, 4, 2, 0x5f2029);
    c.jewel(90, 332, 1, 0xc96439);
    c.rect(86, 330, 3, 1, 0xdb6741);
    c.put(97, 334, 0x9e3835);
    c.put(96, 328, 0x6c292d);
}

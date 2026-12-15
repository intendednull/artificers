//! A coil of copper around a hand-blown still, its last drop about to fall.
use super::*;

pub(super) fn draw(c: &mut Canvas) {
    c.pool(548, 307, 95, 58, 0x061026, 122);
    c.pool(553, 337, 76, 12, 0x040811, 234);
    c.pool(525, 306, 47, 41, 0x137479, 88);
    c.pool(525, 303, 28, 26, 0x21dbba, 61);
    c.pool(578, 330, 39, 20, 0x1c6d8b, 102);
    c.pool(604, 318, 26, 24, 0x19737a, 50);
    stand(c);
    c.pool(525, 330, 33, 20, 0xe95821, 89);
    burner(c);
    tube(c);
    globe(c);
    receiver(c);
    crystals(c);
    // Pinprick refractions on the front edge of the bench.
    for (x, y, n, color) in [
        (521, 343, 11, HONEY),
        (527, 346, 3, COPPER),
        (573, 340, 9, GLASS),
        (581, 341, 7, 0x5e75a7),
        (586, 339, 4, MINT),
        (603, 345, 5, GLASS),
    ] {
        for i in 0..n {
            c.tint(x + i, y, color, 30 + fleck(x + i, y, 71));
        }
    }
}

fn stand(c: &mut Canvas) {
    c.oval(555, 335, 14, 4, INK);
    c.oval(555, 334, 13, 3, 0x473237);
    c.oval(555, 333, 11, 2, STEEL);
    c.oval(555, 332, 10, 2, IRON);
    c.rect(545, 334, 6, 1, COPPER);
    c.rect(561, 334, 5, 1, PATINA);
    c.rect(553, 276, 5, 57, INK);
    c.rect(554, 276, 1, 56, 0x866348);
    c.rect(555, 276, 1, 56, 0x414558);
    c.rect(553, 272, 5, 6, INK);
    c.rect(554, 272, 2, 6, STEEL);
    c.rect(554, 272, 1, 5, 0x9e764c);
    for y in [278, 304, 329] {
        c.rect(551, y - 2, 9, 5, INK);
        c.rect(552, y - 1, 7, 3, BRONZE);
        c.rect(552, y - 1, 6, 1, HONEY);
        c.put(553, y, 0xffbe69);
        c.put(557, y + 1, PATINA);
    }
    c.path(&[(555, 305), (550, 305), (544, 298)], INK);
    c.path(&[(555, 304), (550, 304), (544, 297)], STEEL);
    c.rect(553, 302, 6, 5, IRON);
    c.jewel(555, 304, 4, 0x784034);
    c.jewel(555, 304, 2, 0xdf9144);
    c.line((554, 305), (556, 303), 0x713033);
    // Small brass adjustment wheel and elbow on the feed pipe.
    c.path(&[(555, 314), (561, 314), (564, 311), (564, 297)], 0x080e19);
    c.path(&[(556, 313), (561, 313), (563, 311), (563, 296)], 0x8a5039);
    c.rect(559, 301, 9, 3, INK);
    c.oval(563, 297, 5, 5, INK);
    c.oval(563, 297, 4, 4, COPPER);
    c.oval(563, 297, 3, 3, IRON);
    c.gleam(563, 297, 3, 0x664239);
    c.jewel(563, 297, 1, HONEY);
    c.rect(561, 294, 2, 1, GOLD);
}

fn burner(c: &mut Canvas) {
    c.oval(525, 338, 19, 4, INK);
    c.oval(525, 337, 12, 4, 0x692d27);
    c.oval(525, 336, 11, 3, 0xb2512a);
    c.oval(525, 335, 10, 3, 0xf48f35);
    c.oval(525, 334, 9, 2, 0x421b25);
    c.rect(522, 337, 6, 1, 0xf9c862);
    for (dx, top, w) in [(-4, 326, 2), (0, 321, 3), (4, 325, 2)] {
        for y in top..335 {
            let r = (y - top) * w / (333 - top);
            let x = 525 + dx + i32::from(y % 5 < 2);
            c.rect(x - r, y, 2 * r + 1, 1, 0xf46025);
            if r > 0 {
                c.rect(x - r + 1, y, 2 * r - 1, 1, GOLD);
            }
        }
    }
    c.oval(525, 332, 2, 2, WARM);
    c.pool(525, 330, 15, 13, 0xff9022, 76);
    for s in [-1, 1] {
        for (d, col) in [(1, INK), (0, 0x30232b), (-1, COPPER), (-2, INK)] {
            c.line((525 + s * (10 + d), 316), (525 + s * (17 + d), 339), col);
        }
        c.rect(523 + s * 17, 338, 5, 3, INK);
        c.rect(524 + s * 17, 338, 3, 1, 0x86503a);
    }
}

fn tube(c: &mut Canvas) {
    let arc = [
        (525, 289),
        (525, 279),
        (528, 273),
        (533, 269),
        (539, 267),
        (547, 267),
        (554, 269),
        (578, 283),
        (582, 287),
        (583, 291),
    ];
    // The shadow and glint travel over the bend as continuous strokes.
    for (dx, dy, col) in [
        (0, 3, INK),
        (-3, 0, INK),
        (0, -3, INK),
        (2, 0, INK),
        (0, 2, PATINA),
        (-2, 0, GLASS),
        (0, -2, GLASS),
        (1, 0, 0x164352),
        (0, 1, 0x14333f),
        (-1, -1, 0x467d83),
        (0, 0, 0x264e61),
    ] {
        for pair in arc.windows(2) {
            let point = |(x, y): Point| (x + dx, y + dy);
            c.line(point(pair[0]), point(pair[1]), col);
        }
    }
    c.path(&[(526, 274), (531, 269), (537, 266), (543, 266)], 0x91ddc7);
    c.rect(532, 268, 3, 1, ICE);
    c.rect(544, 266, 3, 1, MINT);
    c.rect(524, 277, 1, 4, ICE);
    for i in 0..6 {
        let x = 552 + i * 4;
        let y = 268 + (i * 7 + 1) / 3;
        for (d, color) in [(2, INK), (1, 0x6e3831), (0, COPPER), (-1, 0x341f29)] {
            c.line((x - 1 + d, y + 4), (x + 3 + d, y - 3), color);
        }
        c.line((x + 1, y + 1), (x + 3, y - 3), HONEY);
        c.put(x + 2, y - 1, GOLD);
        c.put(x - 1, y + 4, 0x418084);
    }
    c.rect(580, 289, 7, 3, INK);
    c.rect(581, 289, 5, 2, GLASS);
    c.rect(582, 290, 3, 1, MINT);
    c.line((577, 281), (581, 285), 0x73b8b5);
    c.rect(565, 276, 2, 1, 0xffcd74);
    c.pool(583, 295, 8, 8, 0x18e7af, 36);
    c.jewel(583, 295, 1, MINT);
    c.put(583, 293, 0x30b39c);
    c.put(583, 295, ICE);
}

fn globe(c: &mut Canvas) {
    // The lower half is lit through the glass by the burner. The dark
    // crescent at the back keeps the liquid distinct from its reflection.
    let (x, y) = (525, 303);
    c.oval(x, y, 20, 20, INK);
    c.oval(x, y, 19, 19, 0x477c85);
    c.oval(x, y, 18, 18, 0x1c3f4b);
    c.oval(x, y, 17, 17, 0x101e30);
    c.oval(x - 2, y - 2, 14, 14, 0x152b40);
    c.rect(520, 279, 11, 9, INK);
    c.rect(521, 280, 9, 9, GLASS);
    c.rect(522, 279, 7, 12, 0x193745);
    c.rect(523, 283, 1, 6, 0x386070);
    c.rect(518, 280, 15, 5, INK);
    c.rect(519, 280, 13, 4, BRONZE);
    c.rect(519, 280, 12, 1, HONEY);
    c.rect(520, 282, 11, 1, COPPER);
    c.rect(521, 281, 3, 2, GOLD);
    c.put(529, 282, PATINA);
    for j in 1_i32..=17 {
        let width = (17 * 17 - j * j).isqrt();
        for i in -width..=width {
            let rim = (width - i.abs()).min(16 - j);
            let color = if rim < 1 {
                0x11434e
            } else if rim == 1 {
                0x1c7776
            } else if rim == 2 {
                0x22a598
            } else {
                mix(0x137c7b, 0x52e9b5, (j - 3) * 19 - i * 3)
            };
            c.put(x + i, y + j, shade(color, fleck(i, j, 8) - 4));
        }
    }
    c.oval(x, y + 1, 17, 3, 0x133b4b);
    c.oval(x, y, 17, 3, 0x77e5c6);
    c.oval(x, y - 1, 16, 2, 0x218c86);
    c.oval(x, y - 1, 14, 1, 0x1c676a);
    c.rect(521, 305, 7, 1, ICE);
    c.path(&[(510, 300), (512, 295), (516, 291), (519, 290)], 0x609aa0);
    c.path(&[(510, 298), (511, 295), (514, 292), (516, 291)], 0xb0e3cc);
    c.path(&[(538, 294), (540, 297), (541, 300)], GLASS);
    c.path(&[(542, 307), (540, 312), (537, 315)], MINT);
    c.path(&[(507, 302), (508, 307), (510, 311)], 0x90dbc3);
    c.rect(511, 296, 2, 3, ICE);
    c.gleam(514, 293, 2, ICE);
    c.rect(535, 288, 2, 1, GLASS);
    for (dx, dy, r) in [(-6, 8, 2), (3, 11, 1), (9, 4, 1), (-2, -5, 1), (5, -9, 2)] {
        c.oval(x + dx, y + dy, r, r, 0x299b95);
        c.put(x + dx, y + dy, 0x135061);
        c.put(x + dx - 1, y + dy - 1, 0xa5f8d6);
        c.put(x + dx, y + dy - r, MINT);
    }
    c.pool(523, 313, 14, 9, MINT, 75);
    c.rect(519, 316, 5, 1, 0x8ef2c4);
    c.put(526, 316, 0x9aeec4);
    c.rect(533, 312, 3, 1, 0x61dbb0);
    c.rect(522, 320, 7, 1, 0xffb65c);
    c.rect(519, 321, 12, 1, 0xb17040);
    // Curved tripod cradle.
    c.path(
        &[
            (508, 314),
            (513, 319),
            (521, 322),
            (530, 322),
            (538, 319),
            (542, 314),
        ],
        INK,
    );
    c.path(
        &[
            (508, 315),
            (513, 320),
            (521, 323),
            (530, 323),
            (538, 320),
            (542, 315),
        ],
        COPPER,
    );
    c.rect(516, 321, 3, 1, HONEY);
    c.rect(523, 323, 5, 1, 0xffce70);
}

fn receiver(c: &mut Canvas) {
    c.pool(583, 336, 24, 7, INK, 183);
    for y in 301..=333 {
        let w = (4 + (y - 311).max(0) * 2 / 3).min(16);
        let col = if y < 320 {
            0x152b40
        } else {
            mix(0x23556c, 0x605ca1, (y - 320) * 16)
        };
        c.rect(582 - w, y, 2 * w + 3, 1, INK);
        c.rect(583 - w, y, 2 * w + 1, 1, 0x376379);
        c.rect(584 - w, y, 2 * w - 1, 1, col);
        c.put(583 - w, y, GLASS);
        c.put(582 + w, y, 0x446383);
    }
    c.oval(583, 333, 17, 3, INK);
    c.oval(583, 332, 16, 3, GLASS);
    c.oval(583, 331, 15, 3, 0x333b6e);
    c.oval(583, 330, 13, 3, 0x6969b2);
    c.oval(583, 320, 10, 2, 0x61c6c5);
    c.oval(583, 319, 9, 1, 0x307d90);
    c.oval(583, 300, 7, 2, INK);
    c.oval(583, 301, 6, 2, 0x50888b);
    c.oval(583, 300, 6, 1, 0x99d9c4);
    c.rect(579, 300, 9, 1, 0x0b2733);
    c.rect(580, 304, 1, 6, 0x94dad3);
    c.path(&[(580, 312), (575, 319), (572, 324)], 0x719caf);
    c.line((574, 321), (572, 325), ICE);
    c.rect(570, 329, 3, 1, 0x98b3d2);
    c.rect(577, 334, 5, 1, 0x8dd5c4);
    c.rect(585, 332, 5, 1, 0x878dd0);
    c.rect(579, 327, 3, 1, 0x6c85c2);
    c.line((588, 313), (595, 324), 0x446480);
    c.rect(578, 307, 11, 2, BRONZE);
    c.rect(578, 307, 10, 1, HONEY);
    c.jewel(585, 309, 2, BRONZE);
    c.jewel(585, 309, 1, GOLD);
    for (x, y) in [(581, 325), (585, 328), (590, 325), (585, 317)] {
        c.put(x, y, 0xb1f4de);
    }
}

fn crystals(c: &mut Canvas) {
    // Irregular planes of tourmaline with a different shade on each face.
    for (x, y, w, h, s, light, mid, dark) in [
        (608, 330, 6, 28, 5, 0x74d5bf, 0x347b86, 0x204258),
        (610, 331, 4, 17, 11, 0x7d9cba, 0x444577, 0x23294e),
        (607, 332, 4, 20, -6, 0x79aaa9, 0x275b74, 0x142b45),
        (615, 335, 3, 10, 9, 0x55ada5, 0x2c6572, 0x20384f),
        (498, 335, 4, 20, -5, 0xb38999, 0x645178, 0x39304c),
        (501, 337, 3, 14, 4, 0xcb9e89, 0x71536b, 0x412840),
        (495, 338, 3, 12, -8, 0x917680, 0x63495d, 0x2c253c),
        (602, 342, 3, 7, -5, 0x73b2a8, 0x376278, 0x17263f),
    ] {
        c.pool(x, y + 1, w * 3, 5, INK, 158);
        let apex = (x + s, y - h);
        let left = (x + s * 3 / 4 - w, y - h * 3 / 4);
        let right = (x + s * 3 / 4 + w, y - h * 3 / 4);
        let ridge = (x + s * 2 / 3 - 1, y - h * 2 / 3);
        c.facet(&[apex, right, ridge, left], light);
        c.facet(&[left, ridge, (x - 1, y), (x - w, y - 1)], mid);
        c.facet(&[ridge, right, (x + w, y - 2), (x - 1, y)], dark);
        c.line(left, (x - w, y - 1), light);
        c.line(apex, ridge, mid);
        c.line(ridge, (x - 1, y), mid);
        c.line(right, (x + w, y - 2), INK);
        c.line((x - w, y - 1), (x + w, y), INK);
        c.put(left.0, left.1, 0xd9dbc5);
    }
    c.gleam(610, 307, 1, ICE);
    c.path(&[(615, 332), (615, 326), (620, 321)], 0x5673a3);
    c.path(&[(606, 326), (608, 330), (615, 331)], 0x397484);
    c.line((493, 332), (497, 336), 0x936080);
    c.put(493, 323, 0x94798d);
    c.put(494, 324, 0xbe858d);
    for (x, y, col) in [
        (490, 337, HONEY),
        (620, 337, GLASS),
        (607, 339, GLASS),
        (567, 340, STEEL),
        (603, 333, STEEL),
        (500, 302, COPPER),
        (501, 330, GOLD),
        (540, 343, COPPER),
        (517, 342, HONEY),
    ] {
        c.jewel(x, y, 1, col);
        c.put(x, y + 1, INK);
    }
}

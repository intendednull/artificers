//! Original pixel art for the practice cavern. GPT-6.3 Astra, MIT OR Apache-2.0.
//! The distant masonry and sky are one cached backdrop. Every bright edge
//! in front comes from the current cells, actors or live projectile bodies.

use super::{H, W, draw_ring, fill_rect, plot, plot_blend};
use sim::tables::{DeliveryKind, ModuleKind, ModuleProps};
use std::sync::OnceLock;
use ui::docs::{PREVIEW_GROUND, PREVIEW_ORIGIN, PREVIEW_W, PreviewFrame, SkinDoc};

type Rgba = [u8; 4];
const INK: Rgba = [9, 12, 22, 255];
const LIGHT: Rgba = [255, 245, 216, 255];

fn shade([r, g, b, a]: Rgba, d: i16) -> Rgba {
    let shift = |v| (i16::from(v) + d).clamp(0, 255) as u8;
    [shift(r), shift(g), shift(b), a]
}

pub(super) fn backdrop() -> &'static [u8] {
    static CHAMBER: OnceLock<Vec<u8>> = OnceLock::new();
    CHAMBER.get_or_init(|| {
        let mut px = vec![0; usize::from(W) * usize::from(H) * 4];
        // Distant sky in a bronze sighting ring. Keep the centre quiet
        // so thin aim lines remain distinct on the small editor preview.
        for y in 0..i32::from(H) {
            for x in 0..i32::from(W) {
                let dx = x - 80;
                let dy = y - 39;
                let r2 = dx * dx + dy * dy;
                let mut c = [12, 15, 27, 255];
                if r2 <= 33 * 33 {
                    let beam = (77..83).contains(&(x + y / 3)) || (88..91).contains(&(x + y / 3));
                    c = shade([16, 25, 43, 255], (y / 7 + if beam { 3 } else { 0 }) as i16);
                    let ridge = 61 - ((x / 4 * 13 + x / 9 * 7) % 6) - dx.abs() / 3;
                    if y >= ridge {
                        c = [21, 29, 44, 255];
                    }
                    if y < ridge && (x * 79 + y * 47 + x * y) % 97 == 1 {
                        c = [62, 81, 100, 255];
                    }
                } else if r2 <= 41 * 41 {
                    let sector = (dy as f32).atan2(dx as f32) * 12. / std::f32::consts::PI;
                    c = if (sector - sector.round()).abs() < 0.09 {
                        INK
                    } else {
                        [26, 33, 46, 255]
                    };
                }
                if y >= 67 {
                    c = shade(c, -((y - 67) / 4) as i16);
                }
                plot(&mut px, x, y, c);
            }
        }
        for (radius, color) in [
            (33, [45, 59, 73, 255]),
            (35, [22, 25, 37, 255]),
            (39, [67, 54, 46, 255]),
            (41, [28, 35, 47, 255]),
        ] {
            draw_ring(&mut px, 80, 39, radius, color);
        }
        for i in 0..24 {
            let (sy, cx) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
            let x = 80 + (cx * 38.0).round() as i32;
            let y = 39 + (sy * 38.0).round() as i32;
            fill_rect(&mut px, x - 1, y - 1, 3, 3, [49, 42, 41, 255]);
            plot(
                &mut px,
                x,
                y,
                if i % 3 == 0 {
                    [64, 123, 128, 255]
                } else {
                    [99, 77, 55, 255]
                },
            );
        }
        // Recessed pillars, hanging chains and two cool light sources.
        // None are added to the collision grid.
        for side in [-1, 1] {
            let post = 80 + 45 * side;
            for offset in -4..=4 {
                let c = match offset {
                    -4 | 4 => [37, 42, 53, 255],
                    -3 | 3 => [15, 18, 30, 255],
                    _ => [24, 29, 44, 255],
                };
                fill_rect(&mut px, post + offset, 0, 1, 112, c);
            }
            for y in [12, 14, 54, 75, 81] {
                fill_rect(&mut px, post - 6, y, 13, 3, [12, 17, 28, 255]);
                fill_rect(&mut px, post - 6, y, 13, 1, [49, 47, 49, 255]);
            }
            for n in 0..12 {
                plot(&mut px, post, 21 + n * 2, [36, 57, 69, 255]);
            }
            let lamp = 80 + side * 64;
            for dy in -15..=15 {
                for dx in -14..=14 {
                    let k = 225 - dy * dy - dx * dx;
                    if k > 0 {
                        plot_blend(&mut px, lamp + dx, 34 + dy, [21, 93, 106, (k / 3) as u8]);
                    }
                }
            }
            for y in 0..31 {
                plot(
                    &mut px,
                    lamp,
                    y,
                    if y % 3 == 0 {
                        [68, 55, 48, 255]
                    } else {
                        [43, 38, 38, 255]
                    },
                );
            }
            for (row, width) in [1, 3, 7, 5, 3, 3, 3, 5, 5, 1].into_iter().enumerate() {
                fill_rect(
                    &mut px,
                    lamp - width / 2,
                    29 + row as i32,
                    width,
                    1,
                    [94, 70, 47, 255],
                );
            }
            fill_rect(&mut px, lamp - 1, 32, 3, 4, [35, 118, 121, 255]);
            fill_rect(&mut px, lamp, 33, 1, 3, [117, 186, 173, 255]);
        }
        px
    })
}

// The two rows of bronze fasteners are sampled from real wood cells.
// A missing plank or a broken floor never leaves a floating foreground prop.
pub(super) fn wood(c: Rgba, x: usize, y: usize, exposed: bool) -> Rgba {
    let grain = (x + 1) % 4;
    let line = (y + 2) % 10;
    if exposed {
        return shade(c, 46);
    }
    if line == 0 {
        return shade(c, -36);
    }
    if line == 1 {
        return if grain == 2 {
            [218, 156, 75, 255]
        } else {
            [94, 85, 74, 255]
        };
    }
    if grain == 0 {
        return shade(c, -28);
    }
    let wear = (x * 31 + y / 4 * 13) % 9;
    shade(c, if grain == 1 { 20 } else { wear as i16 - 6 })
}

// The brightest single shockwave lights the stone. Choosing one source
// keeps overlapping blasts from washing out the room in a powder chain.
pub(super) fn light(px: &mut [u8], r: &super::FxRing) {
    let radius = r.max_r.clamp(9, 31);
    let energy = i32::from(r.max_age.saturating_sub(r.age)) * 92 / i32::from(r.max_age.max(1));
    for y in -radius..=radius {
        for x in -radius..=radius {
            let d = radius * radius - x * x - y * y;
            if d <= 0 {
                continue;
            }
            let mut color = r.color;
            color[3] = (d * energy / (radius * radius)) as u8;
            plot_blend(px, r.x + x, r.y + y, color);
        }
    }
}

/// Surface highlights stop at actual holes. The vertical facets and the
/// masonry are only for crystal and stone, not liquids or other terrain.
pub(super) fn terrain(c: Rgba, x: usize, y: usize, crystal: bool, exposed: bool) -> Rgba {
    let delta = if crystal {
        let facet = ((x * 13) % 19) % 7;
        let stripe = if (x + y * 2) % 37 < 2 { 22 } else { 0 };
        let rim = if exposed { 54 } else { 0 };
        [-21, -11, 6, 21, 7, 3, -5][facet] + stripe + rim
    } else if exposed {
        if (x + 5 * y) % 13 < 3 { 18 } else { 36 }
    } else {
        let row = y % 6;
        let seam = (x + 5 * (y / 6)) % 13;
        if row == 1 || seam == 0 {
            -14
        } else if row == 2 {
            4
        } else if seam == 1 {
            -3
        } else {
            -7
        }
    };
    shade(c, delta)
}

#[derive(Debug)]
struct Pixel {
    x: i32,
    y: i32,
    c: Rgba,
}

/// Saved layers only. The hat and robe poses are shared with Wardrobe.
/// Rotate the actual Focus around the raised hand in world-aim coordinates.
pub(super) struct Caster {
    doc: SkinDoc,
    poses: [Vec<Pixel>; 3],
    focus: [Option<Rgba>; 40],
}

impl Caster {
    pub(super) fn matches(&self, doc: &SkinDoc) -> bool {
        self.doc == *doc
    }
    pub(super) fn new(doc: &SkinDoc) -> Self {
        let colour = |v| content::resolve_pixel(v, &doc.custom).map(|[r, g, b]| [r, g, b, 255]);
        let mut robes = doc.clone();
        robes.layers[2].fill(0);
        let poses = PreviewFrame::ALL.map(|pose| {
            robes
                .preview_frame(pose, false)
                .into_iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    let c = colour(v)?;
                    let x = i32::try_from(i % usize::from(PREVIEW_W)).ok()? - PREVIEW_ORIGIN.0 - 8;
                    let y = i32::try_from(i / usize::from(PREVIEW_W)).ok()?
                        - i32::from(PREVIEW_GROUND)
                        + 7;
                    Some(Pixel { x, y, c })
                })
                .collect()
        });
        let focus = std::array::from_fn(|i| doc.layers[2].get(i).copied().and_then(colour));
        Caster {
            doc: doc.clone(),
            poses,
            focus,
        }
    }

    pub(super) fn draw(&self, px: &mut [u8], cx: i32, cy: i32, aim: u16, age: u32, still: bool) {
        let pose = if still {
            0
        } else if age < 9 {
            2
        } else {
            ((age / 32) % 2) as usize
        };
        let (sin, cos) = (f32::from(aim) * std::f32::consts::TAU / 65536.).sin_cos();
        let face = if cos < 0. { -1 } else { 1 };
        for p in &self.poses[pose] {
            for (ox, oy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                plot(px, cx + p.x * face + ox, cy + p.y + oy, INK);
            }
        }
        for p in &self.poses[pose] {
            plot(px, cx + p.x * face, cy + p.y, p.c);
        }
        let hand_x = cx + face * if pose == 2 { 5 } else { 4 };
        let hand_y = cy - if pose == 2 { 3 } else { 1 };
        // Inverse sample so a diagonal shaft stays connected. Positive
        // aim is up, whereas pixel Y increases downwards.
        for dy in -10..=10 {
            for dx in -10..=10 {
                let x = (dx as f32 * cos - dy as f32 * sin).round() as i32;
                let y = ((dx as f32 * sin + dy as f32 * cos) * face as f32 + 2.0).floor() as i32;
                if (0..10).contains(&x)
                    && (0..4).contains(&y)
                    && let Some(c) = self.focus[(y * 10 + x) as usize]
                {
                    plot(px, hand_x + dx, hand_y + dy, c);
                }
            }
        }
    }
}

pub(super) fn dummy(px: &mut [u8], cx: i32, cy: i32, flash: bool) {
    const WOOD: [&[u8; 13]; 15] = [
        b".....ggg.....",
        b"....gwwbg....",
        b"....wb#bw....",
        b"....bwwwb....",
        b"...##bbb##...",
        b"gggbrrlrrbggg",
        b"wbbrrlllrrbbw",
        b"bbbblrrrlbbbb",
        b"...blrlrlb...",
        b"....lrrrl....",
        b"....rlllr....",
        b".....gwb.....",
        b".....bwb.....",
        b".....bwb.....",
        b"....bbbbb....",
    ];
    for (y, row) in WOOD.into_iter().enumerate() {
        for (x, p) in row.iter().enumerate() {
            let colour = match p {
                b'.' => continue,
                b'#' => INK,
                b'r' => [230, 70, 73, 255],
                b'l' => LIGHT,
                _ if flash => LIGHT,
                b'g' => [241, 174, 79, 255],
                b'b' => [99, 63, 54, 255],
                _ => [178, 111, 69, 255],
            };
            plot(px, cx - 6 + x as i32, cy - 8 + y as i32, colour);
        }
    }
}

/// One-to-one sprites keep a fan of mixed projectiles readable at phone size.
pub(super) fn shot(px: &mut [u8], x: i32, y: i32, module: Option<&ModuleProps>, tint: Rgba) {
    let Some(m) = module else { return };
    let shape: [&[u8; 7]; 7] = match m.kind {
        ModuleKind::Delivery(DeliveryKind::Lob) if m.id == "canister" => [
            b".......", b"..ggg..", b"..dcd..", b"..lcl..", b"..dcd..", b"..ggg..", b".......",
        ],
        ModuleKind::Delivery(DeliveryKind::Lob | DeliveryKind::Mine) => [
            b"....g.l", b"...ggg.", b"..ddd..", b".dlccd.", b".dcccd.", b".dcccd.", b"..ddd..",
        ],
        ModuleKind::Delivery(DeliveryKind::Flask | DeliveryKind::Transmute) => [
            b"..ggg..", b"..l.d..", b"..l.d..", b".lcccd.", b"dlccccc", b"dcccccd", b".ddddd.",
        ],
        ModuleKind::Delivery(DeliveryKind::Construct(_)) => [
            b"...d...", b"..dld..", b".dlccd.", b"dlccccd", b".dcccd.", b"..dcd..", b"...d...",
        ],
        ModuleKind::Delivery(DeliveryKind::Saw) => [
            b"...l...", b".l.ccc.", b".ccdc..", b"ccdlccc", b"..cdcc.", b".ccc.l.", b"...l...",
        ],
        _ => [
            b".......", b".......", b"...c...", b"..clc..", b"...c...", b".......", b".......",
        ],
    };
    for (dy, row) in shape.into_iter().enumerate() {
        for (dx, index) in row.iter().enumerate() {
            let c = match index {
                b'l' => LIGHT,
                b'd' => INK,
                b'c' => tint,
                b'g' => [255, 180, 78, 255],
                _ => continue,
            };
            plot(px, x + dx as i32 - 3, y + dy as i32 - 3, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_points_up_for_a_positive_quarter_turn_and_follows_custom_ink() {
        let mut doc = SkinDoc::preset(1);
        doc.custom[0] = [3, 233, 185];
        doc.layers[2].fill(0);
        doc.layers[2][19] = ui::docs::CUSTOM_COLOUR;
        let caster = Caster::new(&doc);
        for (angle, higher) in [(16384, true), (49152, false)] {
            let mut px = backdrop().to_vec();
            caster.draw(&mut px, 80, 65, angle, 20, true);
            let tip = px
                .chunks_exact(4)
                .position(|p| p == [3, 233, 185, 255])
                .unwrap();
            let y = tip / usize::from(W);
            assert_eq!(y < 65, higher);
            assert!(y.abs_diff(65) >= 8);
        }
        // A boost can send the character past the visible border.
        caster.draw(&mut backdrop().to_vec(), -3, 1, 32768, 2, false);
    }

    #[test]
    fn the_six_flight_shapes_differ_with_colour_removed() {
        let cat = crate::play::real_catalog();
        let mut shapes = std::collections::BTreeSet::new();
        for key in [
            "spark_bolt",
            "canister",
            "lobbed_bomb",
            "earth_pillar",
            "flask",
            "ricochet_saw",
        ] {
            let mut px = vec![0; usize::from(W) * usize::from(H) * 4];
            let m = cat.tables.modules.iter().find(|m| m.id == key).unwrap();
            shot(&mut px, 5, 5, Some(m), LIGHT);
            let mask = px
                .chunks_exact(4)
                .enumerate()
                .filter_map(|(i, p)| (p[3] != 0).then_some(i))
                .collect::<Vec<_>>();
            assert!(!mask.is_empty() && shapes.insert(mask), "{key}");
        }
    }
}

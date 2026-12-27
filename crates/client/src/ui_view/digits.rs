//! Keep Bevy's shaping, advances, line breaks and hit boxes. Only the ink
//! of small figures changes, after layout, for both UI and world text.
//! The three-by-five fuse and damage strip use their own sprites.
mod masks;

use super::{Bind, Theme};
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    text::{ComputedTextBlock, GlyphAtlasInfo, TextLayoutInfo},
};

const NARROW_ONE: usize = 13;
const COLUMNS: usize = 14;
const MIN: usize = 5;
const MAX: usize = 26;

/// Size in physical pixels. The last row covers a 20 px label at 2x.
fn cap(px: f32) -> usize {
    (px * 0.65 + 0.25) as usize
}

fn width(h: usize, bold: bool, index: usize) -> usize {
    if index == NARROW_ONE {
        return (h / 2).max(3);
    }
    let regular = h * 3 / 4 + usize::from(h >= 13);
    regular + usize::from(bold && h != 8)
}

fn top(h: usize) -> usize {
    (h - MIN) * (h + MIN - 1) / 2
}

fn cell(h: usize, bold: bool, index: usize) -> (usize, usize, usize) {
    let stride = width(h, true, 0);
    let column = usize::from(bold) * COLUMNS + index;
    (column * stride, top(h), width(h, bold, index))
}

pub(super) fn atlas() -> Image {
    use masks::*;
    let w = 2 * COLUMNS * width(MAX, true, 0);
    let height = top(MAX + 1);
    let mut bytes = vec![0; w * height * 4];
    for h in MIN..=MAX {
        for bold in [false, true] {
            for i in 0..COLUMNS {
                let (left, y0, ink) = cell(h, bold, i);
                let (mut source, rows): (usize, &[u8]) = match (bold, h) {
                    (_, 5..=6) => (3, &MINI[i]),
                    (false, 7..=8 | 13..=15) => (5, &A7[i]),
                    (false, _) => (6, &A9[i]),
                    (true, 5..=8) => (6, &B7[i]),
                    (true, _) => (7, &B9[i]),
                };
                if i == NARROW_ONE && h > 6 {
                    source = if !bold && rows.len() == 7 { 3 } else { 4 };
                }
                for y in 0..h {
                    let row = rows[(y * rows.len() + rows.len() / 2) / h];
                    for x in 0..ink {
                        let sx = (x * source + source / 2) / ink;
                        if row & (1 << (source - 1 - sx)) != 0 {
                            let offset = ((y0 + y) * w + left + x) * 4;
                            bytes[offset..offset + 4].fill(255);
                        }
                    }
                }
            }
        }
    }
    let mut sheet = Image::new(
        Extent3d {
            width: w as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    sheet.sampler = ImageSampler::nearest();
    sheet
}

/// The two readings a player looks up in a hurry. Room means the actual
/// reserved space, including the slim roster's fixed 20 px health slot.
fn bold(id: &str, room: f32) -> bool {
    room >= 20.
        && (id == "hud.timer.turn" || (id.starts_with("hud.artificer.") && id.ends_with(".hp")))
}

fn index(text: &[u8], at: usize) -> Option<usize> {
    let c = *text.get(at)?;
    match c {
        b'0'..=b'9' => Some((c - b'0') as usize),
        b'S' if text.get(at + 1).is_some_and(u8::is_ascii_digit) => Some(10),
        b'%' => Some(11),
        b'/' => Some(12),
        _ => None,
    }
}

// Bevy emits one PositionedGlyph per shaped glyph in visual cluster
// order. Use the original byte ranges, so accents, ligatures and RTL
// names cannot shift a digit onto a letter.
#[allow(clippy::type_complexity)]
pub(super) fn draw(
    theme: Res<Theme>,
    boxes: Query<&ComputedNode>,
    mut labels: Query<
        (
            &ComputedTextBlock,
            &mut TextLayoutInfo,
            Option<&Text>,
            Option<&Text2d>,
            Option<&Bind>,
            Option<&ChildOf>,
        ),
        Changed<TextLayoutInfo>,
    >,
) {
    for (block, mut layout, ui, world, bind, parent) in &mut labels {
        let Some(text) = ui
            .map(|s| s.0.as_bytes())
            .or_else(|| world.map(|s| s.0.as_bytes()))
        else {
            continue;
        };
        if !text
            .iter()
            .any(|b| b.is_ascii_digit() || matches!(b, b'%' | b'/'))
        {
            continue;
        }
        let scale = layout.scale_factor;
        let id = bind.map_or("", |b| b.id.as_str());
        let room = parent
            .and_then(|p| boxes.get(p.parent()).ok())
            .map_or(0., |b| b.size.x);
        let heavy = bold(id, room / scale);
        let mut next = 0;
        for line in block.buffer().lines() {
            for run in line.runs() {
                let h = cap(run.font_size());
                // Include compact room codes and captions in the heading
                // face. Preserve the original glyphs for large display type.
                let replace = run.font_size() <= 20. * scale && (MIN..=MAX).contains(&h);
                let step = width(h, heavy, 0) + 1;
                let fixed = heavy && id.ends_with(".hp") && (step * text.len()) as f32 - 1. <= room;
                for cluster in run.visual_clusters() {
                    let n = cluster.glyphs().count();
                    let k = next;
                    next += n;
                    if n != 1 || !replace {
                        continue;
                    }
                    let range = cluster.text_range();
                    if range.len() != 1 {
                        continue;
                    }
                    let Some(mut i) = index(text, range.start) else {
                        continue;
                    };
                    let Some(g) = layout.glyphs.get_mut(k) else {
                        continue;
                    };
                    let old = &g.atlas_info;
                    if old.texture == theme.figures.id() {
                        continue;
                    }
                    let origin = (g.position - old.rect.size() * 0.5 - old.offset).round();
                    // The full foot on 1 fits in the health slot. Elsewhere
                    // the typeface may reserve less space for it than for 8.
                    if i == 1 && !fixed {
                        i = NARROW_ONE;
                    }
                    let strong = heavy && (i < 10 || i == NARROW_ONE);
                    let (x, y, w) = cell(h, strong, i);
                    let left = if fixed {
                        (step * k) as f32
                    } else {
                        origin.x + ((cluster.advance() - w as f32) * 0.5).floor().max(0.)
                    };
                    let size = Vec2::new(w as f32, h as f32);
                    let start = Vec2::new(x as f32, y as f32);
                    let corner = Vec2::new(left, origin.y - size.y);
                    g.position = corner + size * 0.5;
                    g.atlas_info = GlyphAtlasInfo {
                        texture: theme.figures.id(),
                        rect: Rect::from_corners(start, start + size),
                        offset: corner - origin,
                        is_alpha_mask: true,
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn figures_keep_their_identity_at_every_raster_size() {
        let image = atlas();
        for h in MIN..=MAX {
            for heavy in [false, true] {
                let mut seen = Vec::new();
                for i in 0..13 {
                    let (x, y, w) = cell(h, heavy, i);
                    let mut ink = Vec::new();
                    for dy in 0..h {
                        for dx in 0..w {
                            ink.push(
                                image
                                    .pixel_bytes(UVec3::new((x + dx) as u32, (y + dy) as u32, 0))
                                    .unwrap()[3],
                            );
                        }
                    }
                    assert!(ink.contains(&255));
                    assert!(!seen.contains(&ink), "duplicate {i} at {h} bold={heavy}");
                    seen.push(ink);
                }
            }
        }
    }

    #[test]
    fn only_health_and_turn_time_in_a_wide_enough_slot_are_bold() {
        for id in [
            "hud.timer.turn",
            "hud.artificer.0.hp",
            "hud.artificer.11.hp",
        ] {
            assert!(bold(id, 20.));
            assert!(!bold(id, 19.));
        }
        for id in [
            "hud.phase",
            "hud.artificer.0.lives",
            "hud.round.counter",
            "readout.craft.spell_stats",
            "",
        ] {
            assert!(!bold(id, 40.));
        }
    }
}

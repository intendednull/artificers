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
    text::{
        ComputedTextBlock, FontAtlasSet, FontSmoothing, GlyphAtlasInfo, PositionedGlyph,
        TextLayoutInfo,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Face {
    Narrow,
    Bold,
    // Jacquard's figures can be barely half as wide as the body face.
    Condensed,
}
use Face::*;

const NARROW_ONE: usize = 13;
/// The same 1 without the left corner of its foot, where a decimal point stands against it.
const ONE_AFTER_POINT: usize = 14;
const COLUMNS: usize = 15;
const MIN: usize = 5;
const MAX: usize = 26;
/// Physical pixels from which the figures of the heading face read better than a drawing in their narrow
/// place: at 20 px a 5 three columns wide looked like two dots.
const HEADING_READS: f32 = 99.;

/// Size in physical pixels. The last row covers a 20 px label at 2x.
fn cap(px: f32) -> usize {
    (px * 0.65 + 0.25) as usize
}

fn width(h: usize, face: Face, index: usize) -> usize {
    let index = mask(index);
    if face == Condensed {
        return if index == NARROW_ONE {
            (h / 5).max(1)
        } else {
            (h / 3).max(3)
        };
    }
    if index == NARROW_ONE {
        return ((h - 1) / 2).max(3);
    }
    let regular = if h == 8 {
        5
    } else {
        h * 3 / 4 + usize::from(h >= 13)
    };
    regular + usize::from(face == Bold)
}

/// Which drawing a cell of the sheet uses.
fn mask(index: usize) -> usize {
    index.min(NARROW_ONE)
}

fn top(h: usize) -> usize {
    (h - MIN) * (h + MIN - 1) / 2
}

fn cell(h: usize, face: Face, index: usize) -> (usize, usize, usize) {
    let stride = width(h, Bold, 0);
    let left = match face {
        Narrow => index * stride,
        Bold => (COLUMNS + index) * stride,
        Condensed => 2 * COLUMNS * stride + index * width(h, Condensed, 0),
    };
    (left, top(h), width(h, face, index))
}

// One compact tile per font size. Put each weight on its own row so
// even the largest fits in a 512 px atlas. Leave a clear pixel at edges.
fn tile_cell(h: usize, face: Face, column: usize) -> (usize, usize) {
    (column * (width(h, Bold, 0) + 1), face as usize * (h + 1))
}

pub(super) fn atlas() -> Image {
    raster(None)
}

fn raster(tile: Option<usize>) -> Image {
    use masks::*;
    let (w, height, sizes) = match tile {
        Some(h) => (COLUMNS * (width(h, Bold, 0) + 1), 3 * (h + 1), h..=h),
        None => (
            COLUMNS * (2 * width(MAX, Bold, 0) + width(MAX, Condensed, 0)),
            top(MAX + 1),
            MIN..=MAX,
        ),
    };
    let mut bytes = vec![0; w * height * 4];
    for h in sizes {
        for face in [Narrow, Bold, Condensed] {
            for column in 0..COLUMNS {
                let i = mask(column);
                let (left, y0, ink) = cell(h, face, column);
                let (left, y0) = if tile.is_some() {
                    tile_cell(h, face, column)
                } else {
                    (left, y0)
                };
                let (mut source, rows): (usize, &[u8]) = match (face, h) {
                    (Condensed, _) | (_, 5..=6) => (3, &MINI[i]),
                    (Narrow, 7..=8 | 13..=15) => (5, &A7[i]),
                    (Narrow, _) => (6, &A9[i]),
                    (Bold, 7..=8) => (6, &B7[i]),
                    (Bold, _) => (7, &B9[i]),
                };
                if i == NARROW_ONE && rows.len() > 5 {
                    source = if face == Narrow && rows.len() == 7 {
                        3
                    } else {
                        4
                    };
                }
                for y in 0..h {
                    let line = (y * rows.len() + rows.len() / 2) / h;
                    let row = rows[line];
                    for x in 0..ink {
                        let sx = (x * source + source / 2) / ink;
                        let filled = if i == NARROW_ONE && face == Bold && ink == 3 && h >= 7 {
                            x > 0 || y == 1 || y + 1 == h
                        } else if i == NARROW_ONE && ink < 3 {
                            x + 1 == ink || y == 1
                        } else {
                            row & (1 << (source - 1 - sx)) != 0
                        };
                        // The stem is one column from the right end.
                        let corner = line + 1 == rows.len() && sx + 2 < source;
                        if filled && !(column == ONE_AFTER_POINT && corner) {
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

/// A texture switch splits a text draw, even with the same colour.
/// Reserve a tile with Bevy's allocator, without assigning fake glyph
/// IDs or changing where existing glyphs live. A full atlas gets one
/// failed attempt, then keeps using the separate nearest-sampled sheet.
#[derive(Resource, Default)]
pub(super) struct Pages(Vec<(AssetId<Image>, Option<Vec2>)>);

pub(super) fn share_pages(app: &mut App) {
    app.init_resource::<Pages>().add_systems(
        PostUpdate,
        pack.after(bevy::ui::widget::text_system)
            .after(bevy::sprite::update_text2d_layout)
            .before(bevy::asset::AssetEventSystems),
    );
}

fn pack(
    mut fonts: ResMut<FontAtlasSet>,
    mut images: ResMut<Assets<Image>>,
    mut pages: ResMut<Pages>,
) {
    if !fonts.is_changed() {
        return;
    }
    pages.0.retain(|(id, _)| images.contains(*id));
    for (key, atlases) in fonts.iter_mut() {
        let h = cap(f32::from_bits(key.font_size_bits));
        if key.font_smoothing != FontSmoothing::None || !(MIN..=MAX).contains(&h) {
            continue;
        }
        for atlas in atlases {
            let id = atlas.texture.id();
            if pages.0.iter().any(|&(known, _)| known == id) {
                continue;
            }
            let Some(mut image) = images.get_mut(id) else {
                continue;
            };
            let rect = atlas
                .dynamic_texture_atlas_builder
                .add_texture(&mut atlas.texture_atlas, &raster(Some(h)), &mut image)
                .ok()
                .map(|n| atlas.texture_atlas.textures[n].min.as_vec2());
            pages.0.push((id, rect));
        }
    }
}

/// A fixed slot needs 20 px for three bold figures. In an auto-sized
/// slot a shorter number shrinks its own box (99 HP or 9s). Keep its
/// weight if the ink fits, without widening the box.
fn bold(id: &str, room: f32, intrinsic: bool) -> bool {
    (intrinsic || room >= 20.)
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

fn baseline(g: &PositionedGlyph) -> Vec2 {
    (g.position - g.atlas_info.rect.size() * 0.5 - g.atlas_info.offset).round()
}

// The typeface pulls a 1 closer after 3 and 4. Fit the whole clock
// reading, so 31s and 41s don't switch weight midway through a number.
// Only the dedicated ASCII readouts have this single-line geometry.
fn bold_fits(text: &[u8], layout: &TextLayoutInfo, h: usize) -> bool {
    if !text.is_ascii() || text.len() != layout.glyphs.len() {
        return false;
    }
    let mut pen = 0f32;
    for (&ch, g) in text.iter().zip(&layout.glyphs) {
        let x = baseline(g).x;
        if ch.is_ascii_digit() {
            let i = if ch == b'1' { NARROW_ONE } else { 0 };
            pen = x.max(pen) + (width(h, Bold, i) + 1) as f32;
        } else if pen > x + 1. {
            return false;
        }
    }
    pen <= layout.size.x.ceil() + 1.
}

// Bevy emits one PositionedGlyph per shaped glyph in visual cluster
// order. Use the original byte ranges, so accents, ligatures and RTL
// names cannot shift a digit onto a letter.
#[allow(clippy::type_complexity)]
pub(super) fn draw(
    theme: Res<Theme>,
    pages: Option<Res<Pages>>,
    boxes: Query<(&ComputedNode, &Node)>,
    mut labels: Query<
        (
            &ComputedTextBlock,
            &mut TextLayoutInfo,
            &TextFont,
            Option<&Text>,
            Option<&Text2d>,
            Option<&Bind>,
            Option<&ChildOf>,
        ),
        Changed<TextLayoutInfo>,
    >,
) {
    for (block, mut layout, font, ui, world, bind, parent) in &mut labels {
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
        let slot = parent.and_then(|p| boxes.get(p.parent()).ok());
        let room = slot.map_or(0., |(b, _)| b.size.x);
        let intrinsic = slot.is_some_and(|(_, node)| node.width == Val::Auto);
        let heavy = bold(id, room / scale, intrinsic);
        let heading = matches!(&font.font, FontSource::Handle(f) if f.id() == theme.header.id());
        let mut next = 0;
        for line in block.buffer().lines() {
            for run in line.runs() {
                let h = cap(run.font_size());
                // Include compact room codes. Preserve the original glyphs for
                // large display type and wherever the heading face can be read.
                let replace = run.font_size() <= 20. * scale
                    && (MIN..=MAX).contains(&h)
                    && !(heading && run.font_size() >= HEADING_READS);
                let step = width(h, Bold, 0) + 1;
                // Only health has its own numeric slot. The full row has
                // padding and the slim row reserves exactly 20 px.
                let fixed = heavy
                    && id.ends_with(".hp")
                    && text.iter().all(u8::is_ascii_digit)
                    && (step * text.len()) as f32 - 1. <= room;
                let strong = fixed || (replace && heavy && bold_fits(text, &layout, h));
                let mut pen = 0f32;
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
                    let Some(g) = layout.glyphs.get(k) else {
                        continue;
                    };
                    if g.atlas_info.texture == theme.figures.id() {
                        continue;
                    }
                    let origin = baseline(g);
                    // The full foot on 1 fits in the health slot. Elsewhere
                    // the typeface may reserve less space for it than for 8.
                    if i == 1 && !fixed {
                        i = NARROW_ONE;
                    }
                    let face = if strong && (i < 10 || i == NARROW_ONE) {
                        Bold
                    } else {
                        // Leave one clear column before the next glyph, even
                        // when the next origin rounds down to a whole pixel.
                        let fits = |face| (width(h, face, i) + 1) as f32 <= cluster.advance();
                        if fits(Narrow) {
                            Narrow
                        } else if fits(Condensed) {
                            Condensed
                        } else {
                            // No room for a bitmap and a gap. Keep the font's own ink.
                            continue;
                        }
                    };
                    let w = width(h, face, i);
                    let left = if fixed {
                        let inset = slot.map_or(0., |(b, _)| b.padding.min_inset.x);
                        let extra = room + 1. - (step * text.len()) as f32;
                        (step * k) as f32 + (extra * 0.5 - inset).floor()
                    } else if face == Bold {
                        let x = origin.x.max(pen);
                        pen = x + w as f32 + 1.;
                        x
                    } else {
                        // Put the spare column before the figure.
                        let pad = ((cluster.advance() - w as f32) * 0.5).floor().max(1.);
                        let left = origin.x + pad;
                        // The font can snap a decimal point right against the
                        // foot of a 1, and 0.13 would read 0 13.
                        if i == NARROW_ONE
                            && face == Narrow
                            && k > 0
                            && range.start > 0
                            && text[range.start - 1] == b'.'
                        {
                            let point = &layout.glyphs[k - 1];
                            let end = point.position.x + point.atlas_info.rect.width() * 0.5;
                            if left - end < 1. {
                                i = ONE_AFTER_POINT;
                            }
                        }
                        left
                    };
                    let size = Vec2::new(w as f32, h as f32);
                    let original = g.atlas_info.texture;
                    let page = pages.as_ref().and_then(|p| {
                        p.0.iter()
                            .find(|(id, _)| *id == original)
                            .and_then(|(_, v)| *v)
                    });
                    let (texture, start) = if let Some(at) = page {
                        let (x, y) = tile_cell(h, face, i);
                        (original, at + Vec2::new(x as f32, y as f32))
                    } else {
                        let (x, y, _) = cell(h, face, i);
                        (theme.figures.id(), Vec2::new(x as f32, y as f32))
                    };
                    let corner = Vec2::new(left, origin.y - size.y);
                    let g = &mut layout.glyphs[k];
                    g.position = corner + size * 0.5;
                    g.atlas_info = GlyphAtlasInfo {
                        texture,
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
pub(super) fn bold_ink(rect: Rect) -> bool {
    let h = rect.height() as usize;
    (cell(h, Bold, 0).0..cell(h, Condensed, 0).0).contains(&(rect.min.x as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn figures_keep_their_identity_at_every_raster_size() {
        let image = atlas();
        for h in MIN..=MAX {
            for face in [Narrow, Bold, Condensed] {
                let mut seen = Vec::new();
                for i in 0..13 {
                    let (x, y, w) = cell(h, face, i);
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
                    assert!(!seen.contains(&ink), "duplicate {i} at {h} face={face:?}");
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
            assert!(bold(id, 20., false));
            assert!(bold(id, 12., true));
            assert!(!bold(id, 19., false));
        }
        for id in [
            "hud.phase",
            "hud.artificer.0.lives",
            "hud.round.counter",
            "readout.craft.spell_stats",
            "",
        ] {
            assert!(!bold(id, 40., true));
        }
    }
}

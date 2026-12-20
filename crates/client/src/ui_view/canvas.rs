//! Images for the editor canvas nodes: the World Canvas blueprint, the wardrobe pixel grid and
//! the Spellcraft practice cavern.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ui::docs::{SKIN_SIZES, SkinDoc};
use ui::{QaId, UiModel, UiSnapshot};

use super::theme::Theme;

/// The image can move inside its texture without uploading terrain or
/// rebuilding the UI while a pointer drags the map.
#[derive(Component)]
pub(super) struct BlueprintImage;

#[derive(Resource, Default)]
pub struct CanvasImages {
    pub(super) level_region: Option<Rect>,
    pub(super) arena: super::lobby_art::Preview,
    pub(super) shelf: super::lobby_art::Shelf,
    pub(super) choices: super::lobby_art::ArenaChoices,
    level: Option<Handle<Image>>,
    skin: Option<Handle<Image>>,
    pub(super) testbox: super::testbox::LiveTestbox,
    /// A document identity for blueprint edits, a tick for the live
    /// simulator and an independent key for rubber-band line previews.
    level_key: Option<ui::docs::LevelRevision>,
    physics_key: Option<(u64, Option<ui::model::LevelLinePreview>)>,
    spawn_hints: Vec<(u16, u16)>,
    skin_key: Option<(usize, SkinDoc)>,
    /// The assembled-Artificer preview frames (`canvas.wardrobe.preview`).
    preview: super::wardrobe_preview::PreviewImages,
}

impl CanvasImages {
    pub fn handle(&self, id: &QaId) -> Option<Handle<Image>> {
        match id.as_str() {
            "canvas.canvas.level" => self.level.clone(),
            "canvas.wardrobe.grid" => self.skin.clone(),
            "canvas.wardrobe.preview" => self.preview.frame(0),
            "canvas.craft.testbox" => self.testbox.image(),
            _ => None,
        }
    }

    /// Frame `i` of the assembled-Artificer preview loop.
    pub fn preview_frame(&self, i: usize) -> Option<Handle<Image>> {
        self.preview.frame(i)
    }

    /// Redraws images whose documents changed. Returns `true` when a handle was created (the
    /// tree must be rebuilt to show it).
    pub fn update(
        &mut self,
        model: &UiModel,
        sim: &crate::play::ClientSim,
        snap: &UiSnapshot,
        theme: &Theme,
        images: &mut Assets<Image>,
    ) -> bool {
        let mut created = self.shelf.update(model, snap, theme, images);
        let has = |id: &str| snap.nodes.keys().any(|k| k.as_str() == id);
        if has("canvas.canvas.level") {
            let doc = model.level_doc();
            let (x, y, w, h) = model.level_view();
            self.level_region = ((w, h) != (doc.w, doc.h)).then(|| {
                Rect::new(
                    f32::from(x),
                    f32::from(y),
                    f32::from(x + w),
                    f32::from(y + h),
                )
            });
            let physics =
                sim.with_level_physics(|generation, _, _| (generation, model.level_line_preview()));
            let hints = model.level_spawn_hints();
            let edited = !self.level_key.as_ref().is_some_and(|key| key.matches(doc));
            if edited || self.physics_key != physics || self.spawn_hints != hints {
                self.spawn_hints = hints;
                if edited {
                    self.level_key = Some(doc.revision());
                }
                self.physics_key = physics;
                let names: Vec<String> = model
                    .catalog()
                    .tables
                    .materials
                    .iter()
                    .map(|m| m.name.clone())
                    .collect();
                let lut: Vec<[u8; 4]> = names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| {
                        if i == 0 {
                            rgba(theme.void, 1.0)
                        } else {
                            rgba(theme.material(n), 1.0)
                        }
                    })
                    .collect();
                let (w, h, mut px) = sim
                    .with_level_physics(|_, (sw, sh), cells| {
                        let (w, h) = (u32::from(sw), u32::from(sh));
                        let mut px =
                            render_level_cells(w, h, cells.iter().map(|c| c.mat.0), &lut, theme);
                        if let Some((mat, preview_cells)) = model.level_line_preview_cells() {
                            let col = lut
                                .get(usize::from(mat))
                                .copied()
                                .unwrap_or([255, 0, 255, 255]);
                            for (x, y) in preview_cells {
                                let (x, y) = (u32::from(x), u32::from(y));
                                if x < w && y < h {
                                    let o = ((y * w + x) * 4) as usize;
                                    px[o..o + 4].copy_from_slice(&col);
                                }
                            }
                        }
                        (w, h, px)
                    })
                    .unwrap_or_else(|| {
                        let (w, h) = (u32::from(doc.w), u32::from(doc.h));
                        let px = render_level_cells(w, h, doc.cells.iter().copied(), &lut, theme);
                        (w, h, px)
                    });
                // Hollow cyan pedestals are suggestions. Only solid brass marks are saved.
                for (points, color, radius, height, hollow) in [
                    (&self.spawn_hints, theme.cyan, 4i32, 6, true),
                    (&doc.spawns, theme.brass_bright, 2, 3, false),
                ] {
                    let color = rgba(color, 1.0);
                    for &(sx, sy) in points {
                        for dx in -radius..=radius {
                            for dy in -height..=0 {
                                if hollow && dx.abs() < radius && dy != -height && dy != 0 {
                                    continue;
                                }
                                let (x, y) = (i32::from(sx) + dx, i32::from(sy) + dy);
                                if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                                    let o = ((y as u32 * w + x as u32) * 4) as usize;
                                    px[o..o + 4].copy_from_slice(&color);
                                }
                            }
                        }
                    }
                }
                created |= put(&mut self.level, images, w, h, px);
            }
        }
        if has("canvas.wardrobe.grid") {
            let layer = ["hat", "robe", "focus", "tombstone"]
                .iter()
                .position(|s| {
                    snap.nodes
                        .iter()
                        .any(|(k, n)| k.as_str() == format!("tab.wardrobe.slot.{s}") && n.selected)
                })
                .unwrap_or(1);
            let doc = model.skin_doc();
            // A hat change can hide or reveal repair marks on the robe and vice versa.
            if !self
                .skin_key
                .as_ref()
                .is_some_and(|(last, art)| *last == layer && art == doc)
            {
                self.skin_key = Some((layer, doc.clone()));
                let (w, h, px) = wardrobe_grid(doc, layer);
                created |= put(&mut self.skin, images, w, h, px);
            }
        }
        created |= self.preview.update(model, snap, theme, images);
        created
    }
}

// Five texels per editable cell allow a centre mark and leave the checker
// visible. The widget still receives clicks in the original layer coordinates.
const CELL_TEXELS: usize = 5;
const GUIDE: [u8; 4] = [255, 208, 89, 255];

fn wardrobe_grid(doc: &SkinDoc, layer: usize) -> (u32, u32, Vec<u8>) {
    let (w, h) = SKIN_SIZES[layer];
    let (width, height) = (usize::from(w) * CELL_TEXELS, usize::from(h) * CELL_TEXELS);
    let mut px = vec![0; width * height * 4];
    for (i, &index) in doc.layers[layer]
        .iter()
        .take(usize::from(w) * usize::from(h))
        .enumerate()
    {
        let (x, y) = (i % usize::from(w), i / usize::from(w));
        let colour = if !doc.opaque(index) {
            if (x + y).is_multiple_of(2) {
                [45, 53, 66, 255]
            } else {
                [31, 38, 49, 255]
            }
        } else {
            let [r, g, b] = content::resolve_pixel(index, &doc.custom).unwrap_or_default();
            [r, g, b, 255]
        };
        for row in 0..CELL_TEXELS {
            let offset = ((y * CELL_TEXELS + row) * width + x * CELL_TEXELS) * 4;
            for pixel in px[offset..offset + 4 * CELL_TEXELS].chunks_exact_mut(4) {
                pixel.copy_from_slice(&colour);
            }
        }
    }
    for i in doc.repair_cells(layer) {
        let x = i % usize::from(w) * CELL_TEXELS + CELL_TEXELS / 2;
        let y = i / usize::from(w) * CELL_TEXELS + CELL_TEXELS / 2;
        let p = (y * width + x) * 4;
        px[p..p + 4].copy_from_slice(&GUIDE);
    }
    (width as u32, height as u32, px)
}

#[cfg(test)]
#[test]
fn wardrobe_grid_marks_only_helpful_holes_and_hides_dots_on_repair() {
    let mut d = SkinDoc::preset(3);
    d.layers[1].fill(0);
    let guide_count = |d: &SkinDoc| {
        wardrobe_grid(d, 1)
            .2
            .chunks_exact(4)
            .filter(|&p| p == GUIDE)
            .count()
    };
    assert_eq!(guide_count(&d), d.repair_cells(1).len());
    assert!(guide_count(&d) > 0);
    d.layers[1].fill(1);
    assert_eq!(guide_count(&d), 0);
}

pub(super) fn put(
    slot: &mut Option<Handle<Image>>,
    images: &mut Assets<Image>,
    w: u32,
    h: u32,
    px: Vec<u8>,
) -> bool {
    if let Some(hd) = slot
        && let Some(mut img) = images.get_mut(hd.id())
        && img.width() == w
        && img.height() == h
    {
        img.data = Some(px);
        return false;
    }
    let mut img = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    *slot = Some(images.add(img));
    true
}

fn render_level_cells(
    w: u32,
    h: u32,
    cells: impl Iterator<Item = u8>,
    lut: &[[u8; 4]],
    theme: &Theme,
) -> Vec<u8> {
    let grid_col = rgba(theme.slate_bg, 1.0);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for (i, c) in cells.enumerate() {
        let mut col = lut
            .get(usize::from(c))
            .copied()
            .unwrap_or([255, 0, 255, 255]);
        if c == 0 {
            // A faint 16-px drafting grid on empty air.
            let (x, y) = (i as u32 % w, i as u32 / w);
            if x % 16 == 0 || y % 16 == 0 {
                col = grid_col;
            }
        }
        px.extend_from_slice(&col);
    }
    px
}

fn rgba(c: Color, alpha: f32) -> [u8; 4] {
    let mut s = c.to_srgba();
    s.alpha *= alpha;
    s.to_u8_array()
}

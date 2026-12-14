//! Images for the editor canvas nodes: the World Canvas blueprint, the wardrobe pixel grid and
//! the Spellforge testbox. Each is redrawn only when its document changes.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use ui::docs::SKIN_SIZES;
use ui::{QaId, UiModel, UiSnapshot};

use super::theme::Theme;

#[derive(Resource, Default)]
pub struct CanvasImages {
    level: Option<Handle<Image>>,
    skin: Option<Handle<Image>>,
    testbox: Option<Handle<Image>>,
    /// Fingerprints of what each image shows:
    /// `(live_physics, cells_ptr, hash_or_gen, spawns, live_line_preview)`.
    level_key: Option<(bool, usize, u64, usize, Option<ui::model::LevelLinePreview>)>,
    skin_key: Option<(usize, Vec<u8>, [u8; 4], bool)>,
    /// The assembled-Artificer preview frames (`canvas.wardrobe.preview`).
    preview: super::wardrobe_preview::PreviewImages,
}

impl CanvasImages {
    pub fn handle(&self, id: &QaId) -> Option<Handle<Image>> {
        match id.as_str() {
            "canvas.canvas.level" => self.level.clone(),
            "canvas.wardrobe.grid" => self.skin.clone(),
            "canvas.wardrobe.preview" => self.preview.frame(0),
            "canvas.craft.testbox" => self.testbox.clone(),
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
        let mut created = false;
        let has = |id: &str| snap.nodes.keys().any(|k| k.as_str() == id);
        if has("canvas.canvas.level") {
            let doc = model.level_doc();
            let spawns_key = doc.spawns.len() * 65536
                + doc
                    .spawns
                    .iter()
                    .map(|s| usize::from(s.0) + usize::from(s.1) * 512)
                    .sum::<usize>();
            let live_gen = sim.with_level_physics(|generation, _, _| generation);
            let line_preview = model.level_line_preview();
            let key = match live_gen {
                Some(generation) => (true, 0, generation, spawns_key, line_preview),
                None => (
                    false,
                    std::sync::Arc::as_ptr(&doc.cells) as usize,
                    fnv(&doc.cells),
                    spawns_key,
                    None,
                ),
            };
            if self.level_key != Some(key) {
                self.level_key = Some(key);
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
                let brass = rgba(theme.brass_bright, 1.0);
                for &(sx, sy) in &doc.spawns {
                    for dx in -2i32..=2 {
                        for dy in -3i32..=0 {
                            let (x, y) = (i32::from(sx) + dx, i32::from(sy) + dy);
                            if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                                let o = ((y as u32 * w + x as u32) * 4) as usize;
                                px[o..o + 4].copy_from_slice(&brass);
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
            let bright = snap
                .nodes
                .iter()
                .any(|(k, n)| k.as_str() == "toggle.wardrobe.preview_bg" && n.selected);
            let doc = model.skin_doc();
            let key = (layer, doc.layers[layer].clone(), doc.custom, bright);
            if self.skin_key.as_ref() != Some(&key) {
                self.skin_key = Some(key);
                let (w, h) = SKIN_SIZES[layer];
                let pal = theme.wardrobe_palette();
                let mut px = Vec::with_capacity(usize::from(w) * usize::from(h) * 4);
                for (i, &v) in doc.layers[layer].iter().enumerate() {
                    let (x, y) = (i % usize::from(w), i / usize::from(w));
                    let col = match v {
                        0 => {
                            // Transparent: checker over the preview background.
                            let base = if bright {
                                theme.amber
                            } else {
                                theme.slate_panel
                            };
                            rgba(base, if (x + y) % 2 == 0 { 1.0 } else { 0.8 })
                        }
                        25 => doc.custom,
                        v => rgba(pal[usize::from(v - 1) % 24], 1.0),
                    };
                    px.extend_from_slice(&col);
                }
                created |= put(&mut self.skin, images, u32::from(w), u32::from(h), px);
            }
        }
        created |= self.preview.update(model, snap, theme, images);
        if has("canvas.craft.testbox") && self.testbox.is_none() {
            created |= put(&mut self.testbox, images, 160, 120, testbox_cavern(theme));
        }
        created
    }
}

/// The testbox backdrop: a dummy cavern (stone shell, floor, a target dummy) until the real sim
/// testbox lands at integration.
fn testbox_cavern(theme: &Theme) -> Vec<u8> {
    let stone = rgba(theme.material("Stone"), 1.0);
    let bed = rgba(theme.material("Bedrock"), 1.0);
    let air = rgba(theme.void, 1.0);
    let dummy = rgba(theme.ash, 1.0);
    let mut px = Vec::with_capacity(160 * 120 * 4);
    for y in 0..120i32 {
        for x in 0..160i32 {
            let floor = 100 - ((x - 80).abs() / 12);
            let c = if !(3..=156).contains(&x) || y < 3 {
                bed
            } else if y >= floor {
                stone
            } else if (118..124).contains(&x) && (floor - 20..floor).contains(&y) {
                dummy
            } else {
                air
            };
            px.extend_from_slice(&c);
        }
    }
    px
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

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0100_0000_01b3)
    })
}

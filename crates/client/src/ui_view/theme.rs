//! The Runic Artifice theme (UA Part I §1.2 A, tech §11.1, `world-direction.md` §1.1):
//! `theme.ron` colour tokens and frames resolved to Bevy colours, the embedded OFL fonts,
//! cached 1-bit pixel icons & carved rune glyphs, and type sizes.

use super::glyph;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::text::{FontFeatureTag, FontFeatures, FontSmoothing, FontSource};
use std::collections::BTreeMap;
use ui::model::status::{Status, TABLE};

/// Disables OpenType ligatures (`liga`, `clig`, `dlig`, `calt`) so `PixelifySans` never
/// collapses `fi`/`ff`/`fl` into broken glyphs (e.g. `Artificer`, `Confirm`, `Effects`).
fn no_ligatures() -> FontFeatures {
    FontFeatures::builder()
        .set(FontFeatureTag::STANDARD_LIGATURES, 0)
        .set(FontFeatureTag::CONTEXTUAL_LIGATURES, 0)
        .set(FontFeatureTag::DISCRETIONARY_LIGATURES, 0)
        .set(FontFeatureTag::CONTEXTUAL_ALTERNATES, 0)
        .build()
}

/// Header sizes (px) at which Jacquard 12 is pixel-crisp.
pub const HEADER_SIZES: [f32; 3] = [24.0, 36.0, 48.0];
/// Secondary captions: the smallest text the view draws.
pub const CAPTION_PX: f32 = 12.0;

const FALLBACK_PLAYER_COLORS: [&str; 6] = [
    "#3EEAD8", "#F5AD3B", "#E85D75", "#8CE854", "#C084FC", "#F8FAFC",
];

/// Colour tokens by role, resolved from `theme.ron`.
#[derive(Resource, Clone, Debug)]
pub struct Theme {
    pub(super) metal: super::metalwork::Metalwork,
    pub(super) landmarks: [(Handle<Image>, Vec2); crate::hub::STATIONS.len()],
    /// Over the arch and over the anvil.
    pub(super) lab_signs: [Handle<Image>; 2],
    pub(super) workbench: Handle<Image>,
    pub(super) swift: Handle<Image>,
    pub(super) small_clock: Handle<Image>,
    damage_icons: [Handle<Image>; 5],
    status_icons: [Handle<Image>; TABLE.len()],
    pub void: Color,
    pub slate_bg: Color,
    pub slate_panel: Color,
    pub ink_border: Color,
    pub brass: Color,
    pub brass_bright: Color,
    pub parchment: Color,
    pub ash: Color,
    pub crimson: Color,
    pub cyan: Color,
    pub acid: Color,
    pub amber: Color,
    pub header: Handle<Font>,
    pub body: Handle<Font>,
    pub(super) figures: Handle<Image>,
    /// Crisp monospace font (Bevy's built-in FiraMono) for Room Codes, Share Codes,
    /// and small tooltip body copy where `0/O`, `1/I/L`, and `2/Z` must be unmistakable.
    pub mono: Handle<Font>,
    /// Base body size in logical px (`theme.ron` `fonts.size` × 2: the file's size is the pixel
    /// grid, the view draws at 2× so it reads at 1280×720).
    pub body_px: f32,
    /// Material id → swatch colour (mid tone of the `materials.ron` ramp), by name.
    pub materials: Vec<(String, Color)>,
    pub(super) liquids: Vec<Option<super::testbox::liquid::Liquid>>,
    /// Seat colours from `render.ron` `player_colors` (`seat % 6`).
    pub player_colors: Vec<Color>,
    /// Crisp 5×7 procedural right-pointing triangle (`▸`) for active roster rows and collapsed drawers.
    pub active_arrow: Handle<Image>,
    /// The shield of a teammate, as over the head in the arena (9×10).
    pub ally: Handle<Image>,
    /// A 9×9 picture for each status, for rows too narrow for its name. The last one is for the rest.
    stain_icons: Vec<(&'static str, Handle<Image>)>,
    /// Crisp 7×5 procedural downward triangle (`▾`) for expanded collapsible drawers.
    pub down_arrow: Handle<Image>,
    /// Crisp 7×5 procedural left-pointing wind arrow (`←`) for the match HUD pill.
    pub wind_left: Handle<Image>,
    /// Crisp 7×5 procedural right-pointing wind arrow (`→`) for the match HUD pill.
    pub wind_right: Handle<Image>,
    /// Crisp 7×9 procedural left arrow (`◀`) for the compact touch movement pad.
    pub touch_left: Handle<Image>,
    /// Crisp 7×9 procedural right arrow (`▶`) for the compact touch movement pad.
    pub touch_right: Handle<Image>,
    /// Crisp 9×7 procedural up arrow (`▲`) for the compact touch hover pad.
    pub touch_up: Handle<Image>,
    /// Carved 7×7 Delivery rune glyph (directional diamond-bolt, tinted `#3EEAD8`).
    pub rune_delivery: Handle<Image>,
    /// Carved 7×7 Trigger rune glyph (burst hourglass, tinted `#F5AD3B`).
    pub rune_trigger: Handle<Image>,
    /// The modifier mark on the category tab.
    pub rune_modifier: Handle<Image>,
    /// Carved 7×7 Apex / Ultimate rune glyph (crown starburst, tinted `#FFD059`).
    pub rune_apex: Handle<Image>,
    pub(super) wardrobe_icons: BTreeMap<String, Handle<Image>>,
    rune_icons: BTreeMap<&'static str, BTreeMap<&'static str, Handle<Image>>>,
    /// Humanized rune label (`"Spark Bolt"`) → raw module id (`"spark_bolt"`).
    rune_labels: BTreeMap<String, &'static str>,
}

/// Builds a crisp nearest-sampled white 1-bit pixel icon image, tinted via `ImageNode::with_color`.
fn pixel_icon<const W: usize, const H: usize>(rows: [[u8; W]; H]) -> Image {
    let on = [255u8, 255, 255, 255];
    let off = [0u8; 4];
    let mut px = Vec::with_capacity(W * H * 4);
    for row in rows {
        for cell in row {
            px.extend_from_slice(if cell != 0 { &on } else { &off });
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: W as u32,
            height: H as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Pictures of the statuses, `#` for a lit pixel.
#[rustfmt::skip]
const STAINS: [(&str, [&str; 9]); 6] = [
    ("Wet", [
        "....#....",
        "....#....",
        "...###...",
        "..#####..",
        "..#####..",
        ".#######.",
        ".#######.",
        "..#####..",
        "...###...",
    ]),
    ("Oiled", [
        "....#....",
        "...###...",
        "..##.##..",
        ".##...##.",
        ".#.....#.",
        ".#.....#.",
        ".##...##.",
        "..#####..",
        ".........",
    ]),
    ("Slimed", [
        "#########",
        "#########",
        ".###.###.",
        ".##...##.",
        ".##...#..",
        "..#...#..",
        "..#......",
        ".....#...",
        ".........",
    ]),
    ("Chilled", [
        "....#....",
        ".#..#..#.",
        "..#.#.#..",
        "...###...",
        "#########",
        "...###...",
        "..#.#.#..",
        ".#..#..#.",
        "....#....",
    ]),
    ("Polymorphed", [
        ".##...##.",
        "####.####",
        "#.##.##.#",
        "#########",
        "#########",
        "#.......#",
        "##.....##",
        ".#######.",
        "..#...#..",
    ]),
    ("", [
        "..#####..",
        ".##...##.",
        ".##...##.",
        "......##.",
        ".....##..",
        "....##...",
        "....##...",
        ".........",
        "....##...",
    ]),
];

fn stain_image(rows: [&str; 9]) -> Image {
    pixel_icon(rows.map(|r| {
        <[u8; 9]>::try_from(r.as_bytes()).map_or([0; 9], |r| r.map(|c| u8::from(c == b'#')))
    }))
}

// Original first-party pixel silhouettes, GPT-6.3 Astra, MIT OR Apache-2.0.
fn swift_icon() -> Image {
    pixel_icon([
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1],
        [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 0],
        [0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 0, 0, 0],
        [0, 0, 0, 1, 1, 1, 0, 0, 0, 1, 1, 1, 0],
        [0, 0, 1, 1, 1, 0, 1, 1, 1, 1, 1, 0, 0],
        [0, 1, 1, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0],
        [1, 1, 0, 1, 1, 1, 0, 0, 1, 1, 0, 0, 0],
        [0, 0, 1, 1, 0, 1, 1, 1, 1, 0, 0, 0, 0],
        [0, 1, 1, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0],
        [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ])
}
fn small_clock_icon() -> Image {
    pixel_icon([
        [1, 1, 1, 1, 1, 1, 1],
        [0, 1, 0, 0, 0, 1, 0],
        [0, 1, 1, 1, 1, 1, 0],
        [0, 0, 1, 1, 1, 0, 0],
        [0, 0, 0, 1, 0, 0, 0],
        [0, 0, 1, 0, 1, 0, 0],
        [0, 1, 0, 1, 0, 1, 0],
        [0, 1, 1, 1, 1, 1, 0],
        [1, 1, 1, 1, 1, 1, 1],
    ])
}

/// Builds a crisp 5×7 white right-pointing triangle (`▸`), tinted at draw time.
fn active_arrow_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 5]; 7] = [
        [1, 0, 0, 0, 0],
        [1, 1, 0, 0, 0],
        [1, 1, 1, 0, 0],
        [1, 1, 1, 1, 0],
        [1, 1, 1, 0, 0],
        [1, 1, 0, 0, 0],
        [1, 0, 0, 0, 0],
    ];
    pixel_icon(rows)
}

/// Builds a crisp 7×5 white downward triangle (`▾`), tinted at draw time.
fn down_arrow_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 5] = [
        [1, 1, 1, 1, 1, 1, 1],
        [0, 1, 1, 1, 1, 1, 0],
        [0, 0, 1, 1, 1, 0, 0],
        [0, 0, 0, 1, 0, 0, 0],
        [0, 0, 0, 0, 0, 0, 0],
    ];
    pixel_icon(rows)
}

/// Builds a crisp 7×5 white left-pointing arrow (`←`), tinted at draw time.
fn wind_left_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 5] = [
        [0, 0, 1, 0, 0, 0, 0],
        [0, 1, 1, 0, 0, 0, 0],
        [1, 1, 1, 1, 1, 1, 1],
        [0, 1, 1, 0, 0, 0, 0],
        [0, 0, 1, 0, 0, 0, 0],
    ];
    pixel_icon(rows)
}

/// Builds a crisp 7×5 white right-pointing arrow (`→`), tinted at draw time.
fn wind_right_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 5] = [
        [0, 0, 0, 0, 1, 0, 0],
        [0, 0, 0, 0, 1, 1, 0],
        [1, 1, 1, 1, 1, 1, 1],
        [0, 0, 0, 0, 1, 1, 0],
        [0, 0, 0, 0, 1, 0, 0],
    ];
    pixel_icon(rows)
}

/// Builds a crisp 7×9 white left triangle (`◀`) for the compact touch pad.
fn touch_left_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 9] = [
        [0, 0, 0, 0, 0, 1, 1],
        [0, 0, 0, 0, 1, 1, 1],
        [0, 0, 0, 1, 1, 1, 1],
        [0, 0, 1, 1, 1, 1, 1],
        [0, 1, 1, 1, 1, 1, 1],
        [0, 0, 1, 1, 1, 1, 1],
        [0, 0, 0, 1, 1, 1, 1],
        [0, 0, 0, 0, 1, 1, 1],
        [0, 0, 0, 0, 0, 1, 1],
    ];
    pixel_icon(rows)
}

/// Builds a crisp 7×9 white right triangle (`▶`) for the compact touch pad.
fn touch_right_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 9] = [
        [1, 1, 0, 0, 0, 0, 0],
        [1, 1, 1, 0, 0, 0, 0],
        [1, 1, 1, 1, 0, 0, 0],
        [1, 1, 1, 1, 1, 0, 0],
        [1, 1, 1, 1, 1, 1, 0],
        [1, 1, 1, 1, 1, 0, 0],
        [1, 1, 1, 1, 0, 0, 0],
        [1, 1, 1, 0, 0, 0, 0],
        [1, 1, 0, 0, 0, 0, 0],
    ];
    pixel_icon(rows)
}

/// Builds a crisp 9×7 white upward triangle (`▲`) for the compact touch hover pad.
fn touch_up_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 9]; 7] = [
        [0, 0, 0, 0, 1, 0, 0, 0, 0],
        [0, 0, 0, 1, 1, 1, 0, 0, 0],
        [0, 0, 1, 1, 1, 1, 1, 0, 0],
        [0, 1, 1, 1, 1, 1, 1, 1, 0],
        [1, 1, 1, 1, 1, 1, 1, 1, 1],
        [1, 1, 1, 1, 1, 1, 1, 1, 1],
        [0, 0, 0, 0, 0, 0, 0, 0, 0],
    ];
    pixel_icon(rows)
}

/// Carved 7×7 Delivery rune glyph (angular vessel/arrow sigil).
fn rune_delivery_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 7] = [
        [0, 0, 0, 1, 0, 0, 0],
        [0, 0, 1, 0, 1, 0, 0],
        [0, 1, 0, 1, 0, 1, 0],
        [1, 0, 1, 1, 1, 0, 1],
        [0, 1, 0, 1, 0, 1, 0],
        [0, 0, 1, 0, 1, 0, 0],
        [0, 0, 0, 1, 0, 0, 0],
    ];
    pixel_icon(rows)
}

/// Carved 7×7 Trigger rune glyph (hourglass chevron sigil).
fn rune_trigger_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 7] = [
        [1, 1, 1, 1, 1, 1, 1],
        [0, 1, 0, 0, 0, 1, 0],
        [0, 0, 1, 0, 1, 0, 0],
        [0, 0, 0, 1, 0, 0, 0],
        [0, 0, 1, 0, 1, 0, 0],
        [0, 1, 0, 0, 0, 1, 0],
        [1, 1, 1, 1, 1, 1, 1],
    ];
    pixel_icon(rows)
}

/// Same four open corners and centre as the full-size modifier glyphs.
fn rune_modifier_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 7] = [
        [1, 1, 0, 0, 0, 1, 1],
        [1, 0, 0, 0, 0, 0, 1],
        [0, 0, 0, 1, 0, 0, 0],
        [0, 0, 1, 1, 1, 0, 0],
        [0, 0, 0, 1, 0, 0, 0],
        [1, 0, 0, 0, 0, 0, 1],
        [1, 1, 0, 0, 0, 1, 1],
    ];
    pixel_icon(rows)
}

/// Carved 7×7 Apex / Ultimate rune glyph (5-point star).
fn rune_apex_image() -> Image {
    #[rustfmt::skip]
    let rows: [[u8; 7]; 7] = [
        [0, 0, 0, 1, 0, 0, 0],
        [0, 0, 1, 1, 1, 0, 0],
        [1, 1, 1, 1, 1, 1, 1],
        [0, 1, 1, 1, 1, 1, 0],
        [0, 0, 1, 1, 1, 0, 0],
        [0, 1, 1, 0, 1, 1, 0],
        [1, 1, 0, 0, 0, 1, 1],
    ];
    pixel_icon(rows)
}

/// Parses `#RRGGBB`.
pub fn hex(s: &str) -> Option<Color> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    let [_, r, g, b] = v.to_be_bytes();
    Some(Color::srgb_u8(r, g, b))
}

impl Theme {
    /// The small sign of what a friend is doing, white, 9 x 9.
    pub fn status_icon(&self, status: Status) -> &Handle<Image> {
        &self.status_icons[status as usize]
    }

    pub(super) fn damage_icon(
        &self,
        parent: &mut ChildSpawnerCommands,
        sign: crate::damage::Sign,
        size: f32,
    ) {
        let Some(index) = crate::damage::SIGNS
            .iter()
            .position(|s| s.kind == sign.kind)
        else {
            return;
        };
        parent.spawn((
            Node {
                width: Val::Px(size),
                height: Val::Px(size),
                flex_shrink: 0.,
                ..default()
            },
            ImageNode::new(self.damage_icons[index].clone()).with_color(sign.color()),
        ));
    }

    pub fn rune_icon(&self, id: &str, material: Option<&str>) -> Handle<Image> {
        let id = if id.starts_with("Carry · ") {
            "carry"
        } else {
            id
        };
        let key = self
            .rune_icons
            .get_key_value(id)
            .map(|(k, _)| *k)
            .or_else(|| self.rune_labels.get(id).copied());
        key.and_then(|key| self.rune_icons.get(key))
            .and_then(|variants| {
                variants
                    .get(material.unwrap_or(""))
                    .or_else(|| variants.get(""))
            })
            .unwrap_or(&self.rune_delivery)
            .clone()
    }

    pub fn spell_icon(
        &self,
        tables: &sim::Tables,
        book: &sim::Spellbook,
        slot: u8,
    ) -> Option<Handle<Image>> {
        let (spell, _) = book.slot(slot)?;
        for r in &spell.0 {
            let m = tables.modules.get(usize::from(r.module))?;
            if matches!(m.kind, sim::tables::ModuleKind::Delivery(_)) {
                let mat = r
                    .material
                    .and_then(|id| tables.mat(id))
                    .map(|p| p.name.as_str());
                return Some(self.rune_icon(&m.id, mat));
            }
        }
        None
    }

    pub fn load(fonts: &crate::fonts::Fonts, images: &mut Assets<Image>) -> Theme {
        let files = content::builtin::files();
        let set = content::load(&files).ok();
        let pres = set
            .as_ref()
            .and_then(|s| content::load_presentation(&files, s).ok());
        let t = pres.as_ref().map(|p| &p.theme);
        let tok = |name: &str, fallback: &str| {
            t.and_then(|t| t.color(name))
                .and_then(hex)
                .or_else(|| hex(fallback))
                .unwrap_or(Color::WHITE)
        };
        let materials = set
            .as_ref()
            .map(|s| {
                s.materials
                    .iter()
                    .map(|m| {
                        let mid = m
                            .render
                            .palette
                            .get(1)
                            .or_else(|| m.render.palette.first())
                            .and_then(|c| hex(c))
                            .unwrap_or(Color::NONE);
                        (m.name.clone(), mid)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let player_colors: Vec<Color> = pres
            .as_ref()
            .map(|p| {
                p.render
                    .player_colors
                    .iter()
                    .filter_map(|c| hex(c))
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                FALLBACK_PLAYER_COLORS
                    .iter()
                    .filter_map(|c| hex(c))
                    .collect()
            });
        let size = t.map_or(8, |t| t.fonts.size);
        // Bake only legal bindings once. A material stamp never changes the saved recipe.
        let cat = crate::play::real_catalog();
        let mut rune_icons = BTreeMap::new();
        let mut rune_labels = BTreeMap::new();
        for &(id, role, path) in glyph::SIGNS {
            let Some(module) = cat.tables.modules.iter().find(|m| m.id == id) else {
                continue;
            };
            let mut variants = BTreeMap::new();
            for mat in std::iter::once("").chain(glyph::STAMPS.iter().map(|s| s.0).filter(|name| {
                module
                    .materials
                    .iter()
                    .any(|m| cat.tables.mat(*m).is_some_and(|p| p.name == *name))
            })) {
                let px = glyph::pixels(role, path, Some(mat));
                let mut image = Image::new(
                    Extent3d {
                        width: 16,
                        height: 16,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    px,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::RENDER_WORLD,
                );
                image.sampler = ImageSampler::nearest();
                variants.insert(mat, images.add(image));
            }
            rune_icons.insert(id, variants);
            rune_labels.entry(ui::human_id(id)).or_insert(id);
            if let Some(alias) = match id {
                "straight" => Some("Flight"),
                "split" => Some("Fan"),
                "split_ring" => Some("Ring"),
                "short_fuse" => Some("Fuse"),
                "black_hole" => Some("Gravity Well"),
                _ => None,
            } {
                rune_labels.insert(alias.into(), id);
            }
            if matches!(
                id,
                "range_up" | "size_up" | "duration_up" | "cooldown_up" | "force_up" | "power_up"
            ) {
                rune_labels.insert(ui::human_id(id.trim_end_matches("_up")), id);
            } else if id == "explosive" {
                rune_labels.insert("Explode".to_owned(), id);
            }
        }
        let wardrobe_icons = cat
            .skins
            .iter()
            .map(|(name, doc)| (name.clone(), images.add(wardrobe_icon(doc))))
            .collect();
        let mut bench = Image::new(
            Extent3d {
                width: 640,
                height: 360,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            super::bench_art::backdrop(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        bench.sampler = ImageSampler::nearest();
        Theme {
            metal: super::metalwork::Metalwork::load(images),
            landmarks: crate::hub::STATIONS.map(|s| crate::hub::printed_station(s, images)),
            lab_signs: crate::hub::signs::icons(
                images,
                tok("noir.brass_bright", "#F2D086"),
                tok("noir.sigil_cyan", "#3EEAD8"),
            ),
            workbench: images.add(bench),
            swift: images.add(swift_icon()),
            small_clock: images.add(small_clock_icon()),
            status_icons: TABLE.map(|e| images.add(stain_image(e.sign))),
            damage_icons: crate::damage::SIGNS.map(|s| {
                images
                    .add(pixel_icon(s.rows.map(|bits| {
                        std::array::from_fn::<_, 7, _>(|x| bits & (64 >> x))
                    })))
            }),
            void: tok("noir.void", "#090A0F"),
            slate_bg: tok("noir.slate_bg", "#14181F"),
            slate_panel: tok("noir.slate_panel", "#1C232C"),
            ink_border: tok("noir.ink_border", "#303C47"),
            brass: tok("noir.brass", "#C49A54"),
            brass_bright: tok("noir.brass_bright", "#F2D086"),
            parchment: tok("noir.parchment", "#EDE5D2"),
            ash: tok("noir.ash_text", "#95A6B3"),
            crimson: tok("noir.crimson_wax", "#D9483B"),
            cyan: tok("noir.sigil_cyan", "#3EEAD8"),
            acid: tok("noir.acid_ok", "#8CE854"),
            amber: tok("noir.amber_warn", "#F5AD3B"),
            header: fonts.head.clone(),
            body: fonts.body.clone(),
            figures: images.add(super::digits::atlas()),
            mono: Handle::default(),
            body_px: f32::from(size) * 2.0,
            materials,
            liquids: set
                .as_ref()
                .map(super::testbox::liquid::ramps)
                .unwrap_or_default(),
            player_colors,
            active_arrow: images.add(active_arrow_image()),
            ally: images.add(crate::sprites::ally_shield_image()),
            stain_icons: STAINS
                .map(|(n, rows)| (n, images.add(stain_image(rows))))
                .to_vec(),
            down_arrow: images.add(down_arrow_image()),
            wind_left: images.add(wind_left_image()),
            wind_right: images.add(wind_right_image()),
            touch_left: images.add(touch_left_image()),
            touch_right: images.add(touch_right_image()),
            touch_up: images.add(touch_up_image()),
            rune_icons,
            rune_labels,
            wardrobe_icons,
            rune_delivery: images.add(rune_delivery_image()),
            rune_trigger: images.add(rune_trigger_image()),
            rune_modifier: images.add(rune_modifier_image()),
            rune_apex: images.add(rune_apex_image()),
        }
    }

    pub fn player_color(&self, seat: usize) -> Color {
        self.player_colors
            .get(seat % self.player_colors.len().max(1))
            .copied()
            .unwrap_or(self.cyan)
    }

    fn damage_stain(stain: &str) -> Option<usize> {
        let kind = match stain {
            "Burning" => sim::DamageKind::Burn,
            "Corroding" => sim::DamageKind::Corrode,
            "Choking" => sim::DamageKind::Choke,
            "Shocked" => sim::DamageKind::Shock,
            _ => return None,
        };
        crate::damage::SIGNS.iter().position(|s| s.kind == kind)
    }

    pub fn stain_icon(&self, stain: &str) -> Handle<Image> {
        if let Some(i) = Self::damage_stain(stain) {
            return self.damage_icons[i].clone();
        }
        let known = self.stain_icons.iter().find(|(n, _)| *n == stain);
        known
            .or(self.stain_icons.last())
            .map_or_else(Handle::default, |(_, h)| h.clone())
    }

    pub fn stain_color(&self, stain: &str) -> Color {
        if let Some(i) = Self::damage_stain(stain) {
            return crate::damage::SIGNS[i].color();
        }
        let code = match stain {
            "Wet" => "#5BA4CF",
            "Oiled" => "#A66BFF",
            "Slimed" => "#4AE3C6",
            "Chilled" => "#CFEFFA",
            "Polymorphed" => "#F542B3",
            _ => return self.amber,
        };
        hex(code).unwrap_or(self.amber)
    }

    pub fn material(&self, name: &str) -> Color {
        self.materials
            .iter()
            .find(|(n, _)| n == name || ui::keywords::material_display(n) == name)
            .map_or(self.ash, |(_, c)| *c)
    }

    /// Pixelify Sans for everything else: `scale` 1.0 is body (buttons, readouts, inputs:
    /// 16 px), anything smaller is a caption at the 12 px floor (Neon's guardrail).
    pub fn body_font(&self, scale: f32) -> TextFont {
        let px = if scale < 1.0 {
            CAPTION_PX
        } else {
            self.body_px
        };
        TextFont {
            font: FontSource::Handle(self.body.clone()),
            font_size: px.into(),
            font_smoothing: FontSmoothing::None,
            font_features: no_ligatures(),
            ..default()
        }
    }

    /// Pixelify Sans at an explicit logical pixel size (e.g. `20.0` for hero CTA labels,
    /// `10.0` for subtle HUD corner readouts).
    pub fn body_font_px(&self, px: f32) -> TextFont {
        TextFont {
            font: FontSource::Handle(self.body.clone()),
            font_size: px.into(),
            font_smoothing: FontSmoothing::None,
            font_features: no_ligatures(),
            ..default()
        }
    }

    /// Clean monospace font (Bevy's built-in FiraMono) for Room Codes, Share Codes,
    /// and small tooltip body copy where every character must be unmistakable.
    pub fn mono_font(&self, px: f32) -> TextFont {
        TextFont {
            font: FontSource::Handle(self.mono.clone()),
            font_size: px.into(),
            font_smoothing: FontSmoothing::AntiAliased,
            font_features: no_ligatures(),
            ..default()
        }
    }

    /// Jacquard 12 for display headers, screen/modal titles and big callouts only, snapped to
    /// the crisp sizes Neon approved (24/36/48 px). Never small labels or paragraphs.
    pub fn header_font(&self, px: f32) -> TextFont {
        let px = HEADER_SIZES
            .iter()
            .copied()
            .min_by(|a, b| (a - px).abs().total_cmp(&(b - px).abs()))
            .unwrap_or(36.0);
        self.header_font_px(px)
    }

    /// Jacquard 12 at an explicit logical pixel size (e.g. `32.0` for CompactTouch Title brand,
    /// `24.0` for CompactTouch headers, mobile spec §2.1).
    pub fn header_font_px(&self, px: f32) -> TextFont {
        TextFont {
            font: FontSource::Handle(self.header.clone()),
            font_size: px.into(),
            font_smoothing: FontSmoothing::None,
            font_features: no_ligatures(),
            ..default()
        }
    }

    /// Use the exact same palette for painting, previewing and wearing an outfit.
    pub fn wardrobe_palette(&self) -> [Color; 24] {
        content::CURATED_PALETTE.map(|[r, g, b]| Color::srgb_u8(r, g, b))
    }
}

/// Crop the actual idle frame to a 22×20 portrait, including the Focus.
fn wardrobe_icon(doc: &ui::docs::SkinDoc) -> Image {
    use ui::docs::{PREVIEW_ORIGIN, PREVIEW_W, PreviewFrame};
    let frame = doc.preview_frame(PreviewFrame::Idle0, false);
    let (ox, oy) = PREVIEW_ORIGIN;
    let mut pixels = Vec::with_capacity(22 * 20 * 4);
    for y in oy..oy + 20 {
        for x in ox..ox + 22 {
            let p = frame[(y * i32::from(PREVIEW_W) + x) as usize];
            let colour =
                content::resolve_pixel(p, &doc.custom).map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
            pixels.extend_from_slice(&colour);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: 22,
            height: 20,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parses() {
        assert_eq!(hex("#FF0000"), Some(Color::srgb_u8(255, 0, 0)));
        assert_eq!(hex("FF0000"), None);
        assert_eq!(hex("#FFF"), None);
    }

    #[test]
    fn theme_reads_shipped_tokens() {
        let mut fonts = Assets::<Font>::default();
        let mut images = Assets::<Image>::default();
        let t = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        assert_eq!(t.brass, Color::srgb_u8(0xC4, 0x9A, 0x54));
        assert_eq!(t.player_color(0), Color::srgb_u8(0x3E, 0xEA, 0xD8));
        assert_eq!(t.player_color(1), Color::srgb_u8(0xF5, 0xAD, 0x3B));
        assert!(t.materials.iter().any(|(n, _)| n == "Stone"));
        for (raw, spaced) in [
            ("BouncyShroom", "Bouncy Shroom"),
            ("ArcaneFlux", "Arcane Flux"),
            ("HexOoze", "Hex Ooze"),
            ("ToxicGas", "Toxic Gas"),
            ("OilVapor", "Oil Vapor"),
        ] {
            assert_eq!(
                t.material(spaced),
                t.material(raw),
                "spaced display name {spaced:?} must resolve to same swatch color as {raw:?}"
            );
        }
        assert_eq!(t.body_px, 16.0);
        assert_eq!(t.header_font(96.0).font_size, 48.0.into());
        assert_eq!(t.header_font(33.0).font_size, 36.0.into());
        assert_eq!(t.body_font(0.75).font_size, 12.0.into());
        assert_eq!(t.body_font(1.25).font_size, 16.0.into());
        assert_eq!(t.body_font(1.0).font_features, no_ligatures());
        assert_eq!(t.mono_font(13.0).font_size, 13.0.into());
        assert_eq!(t.mono_font(13.0).font_features, no_ligatures());
    }
}

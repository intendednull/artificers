//! Initial terrain and spawn positions in the lobby. The thumbnail is
//! presentation only. It reads an existing level document once per map
//! change, without cloning the sim or advancing the falling sand.

use super::theme::Theme;
use bevy::prelude::*;
use ui::docs::LevelDoc;

pub(super) const WIDTH: usize = 480;
pub(super) const HEIGHT: usize = 270;

#[derive(Default)]
pub(super) struct Preview {
    key: Option<(sim::BlobHash, bool)>,
    pub size: Option<(u16, u16)>,
    pub image: Option<Handle<Image>>,
    pub spawns: usize,
}

impl Preview {
    pub fn update(
        &mut self,
        model: &ui::UiModel,
        received: Option<(sim::BlobHash, &LevelDoc)>,
        theme: &Theme,
        images: &mut Assets<Image>,
    ) -> bool {
        if model.screen() != ui::model::Screen::LobbyRoom {
            // Release the room's image handle on the first non-lobby draw.
            let changed = self.key.is_some();
            *self = Self::default();
            return changed;
        }
        let hash = model.room().and_then(|r| r.lobby.level);
        let matching = received.filter(|(h, _)| Some(*h) == hash).map(|(_, d)| d);
        let key = hash.map(|h| (h, matching.is_some()));
        if self.key == key {
            return false;
        }
        self.key = key;
        self.size = None;
        let Some(doc) = matching.or_else(|| hash.and_then(|h| model.level_doc_by_hash(h))) else {
            // A remote map can have the same name as a local one. Never
            // display the last room's picture while a new map is syncing.
            self.image = None;
            self.spawns = 0;
            return true;
        };
        let palette: Vec<_> = model
            .catalog()
            .tables
            .materials
            .iter()
            .map(|m| theme.material(&m.name).to_srgba().to_u8_array())
            .collect();
        let Some(px) = terrain(doc, &palette) else {
            self.image = None;
            self.spawns = 0;
            return true;
        };
        self.size = Some((doc.w, doc.h));
        self.spawns = doc.spawns.len();
        super::canvas::put(&mut self.image, images, WIDTH as u32, HEIGHT as u32, px);
        true
    }
}

enum PreviewScale {
    Lobby,
    Card,
}

fn terrain(doc: &LevelDoc, palette: &[[u8; 4]]) -> Option<Vec<u8>> {
    raster(doc, palette, PreviewScale::Lobby)
}

/// Scale uniformly, centring wide and tall custom maps. A sliver of
/// background on all four sides keeps the edge flags visible. Render
/// the actual output grid so a one-cell shelf never falls between two
/// samples when a smaller picture is needed.
fn raster(doc: &LevelDoc, palette: &[[u8; 4]], scale: PreviewScale) -> Option<Vec<u8>> {
    let (w, h) = (usize::from(doc.w), usize::from(doc.h));
    if !(1..=1024).contains(&w) || !(1..=576).contains(&h) || doc.cells.len() != w.checked_mul(h)? {
        return None;
    }
    let biome = crate::biome::Biome::new(&doc.name, doc.theme);
    let divisor = match scale {
        PreviewScale::Lobby => 1,
        PreviewScale::Card => 2,
    };
    let (width, height) = (WIDTH / divisor, HEIGHT / divisor);
    let offset = |x: usize, y: usize| (y * width + x) * 4;
    let mut pixels = vec![0u8; width * height * 4];
    let (fit_w, fit_h) = (width - 12 / divisor, height - 12 / divisor);
    let (pw, ph) = if w * fit_h >= h * fit_w {
        (fit_w, (fit_w * h / w).max(1))
    } else {
        ((w * fit_h / h).max(1), fit_h)
    };
    let (left, top) = ((width - pw) / 2, (height - ph) / 2);
    for y in 0..height {
        for x in 0..width {
            let dst = offset(x, y);
            let in_map = (left..left + pw).contains(&x) && (top..top + ph).contains(&y);
            if !in_map {
                pixels[dst..dst + 4].copy_from_slice(&[10, 13, 19, 255]);
                continue;
            }
            let sx = ((x - left) * 2 + 1) * w / (2 * pw);
            let sy = ((y - top) * 2 + 1) * h / (2 * ph);
            let mut i = sy * w + sx;
            let mut mat = doc.cells[i];
            // When reducing a large map preserve one-pixel shelves, walls
            // and falling streams instead of sampling only their empty side.
            if mat == 0 && (w > pw || h > ph) {
                let x0 = (x - left) * w / pw;
                let y0 = (y - top) * h / ph;
                let x1 = ((x - left + 1) * w / pw).max(x0 + 1);
                let y1 = ((y - top + 1) * h / ph).max(y0 + 1);
                for row in y0..y1 {
                    if let Some(dx) = doc.cells[row * w + x0..row * w + x1]
                        .iter()
                        .position(|&m| m != 0)
                    {
                        i = row * w + x0 + dx;
                        mat = doc.cells[i];
                        break;
                    }
                }
            }
            if mat == 0 {
                let x = sx * crate::biome::WIDTH / w;
                let y = sy * crate::biome::HEIGHT / h;
                pixels[dst..dst + 4].copy_from_slice(&biome.sky_pixel(x, y));
                continue;
            }
            let base = palette
                .get(usize::from(mat))
                .copied()
                .unwrap_or([68, 75, 85, 255]);
            let (tx, ty) = (i % w, i / w);
            let depth = (0..5)
                .find(|&d| ty == d || doc.cells[i - (d + 1) * w] == 0)
                .unwrap_or(5);
            let color = biome.terrain(tx, ty, mat, depth, base);
            pixels[dst..dst + 4].copy_from_slice(&color);
        }
    }
    // Hollow diamonds mark potential spawn sites, never current seat
    // ownership. They have a dark outline even over snow and lava.
    let rise = 10 / divisor;
    let radius = 8 / divisor;
    let extent = radius as i32;
    for &(x, y) in &doc.spawns {
        if x >= doc.w || y >= doc.h {
            continue;
        }
        let cx = (left + usize::from(x) * pw / w).clamp(rise, width - rise - 1);
        let cy = (top + usize::from(y) * ph / h).clamp(rise + radius + 1, height - 2) - rise;
        for dy in -extent..=extent {
            for dx in -extent..=extent {
                let d = (dx.abs() + dy.abs()) * divisor as i32;
                let color = match d {
                    0..=2 => [255, 248, 195, 255],
                    3..=4 | 7..=8 => [9, 11, 17, 255],
                    5..=6 => [255, 198, 86, 255],
                    _ => continue,
                };
                let i = offset((cx as i32 + dx) as usize, (cy as i32 + dy) as usize);
                pixels[i..i + 4].copy_from_slice(&color);
            }
        }
    }
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_shelves_use_the_sampled_coordinate_and_custom_sky() {
        let mut doc = crate::play::real_catalog().arenas[0].1.clone();
        doc.name = "My arena".into();
        doc.spawns.clear();
        doc.w = 1024;
        doc.h = 576;
        let mut cells = vec![0; 1024 * 576];
        // First output footprint covers x,y 0..2. Its centre is Air.
        cells[0] = 3;
        cells[1] = 2; // The centre has Stone overhead, unlike the selected Dirt.
        doc.cells = std::sync::Arc::new(cells);
        doc.theme = 1;
        let image = terrain(&doc, &[]).unwrap();
        let i = (6 * WIDTH + 11) * 4;
        let expected = crate::biome::Biome::new(&doc.name, 1).terrain(0, 0, 3, 0, [0; 4]);
        assert_eq!(image[i..i + 4], expected);
        // The occupied column is odd at lobby resolution. Taking every
        // other pixel from that image used to discard it on the card.
        let card = raster(&doc, &[], PreviewScale::Card).unwrap();
        let c = (3 * WIDTH / 2 + 5) * 4;
        assert_eq!(card[c..c + 4], expected);
        doc.theme = 4;
        assert_ne!(terrain(&doc, &[]).unwrap(), image);
    }

    #[test]
    fn every_starter_has_a_distinct_thumbnail_and_marked_spawns() {
        let cat = crate::play::real_catalog();
        let palette: Vec<_> = (0..cat.tables.materials.len())
            .map(|i| [i as u8, 30, 40, 255])
            .collect();
        let mut unique = std::collections::BTreeSet::new();
        let mut cards = std::collections::BTreeSet::new();
        for (_, doc) in &cat.arenas {
            let bytes = doc.to_bytes();
            let image = terrain(doc, &palette).unwrap();
            assert_eq!(image.len(), WIDTH * HEIGHT * 4);
            assert_eq!(
                image
                    .chunks_exact(4)
                    .filter(|c| *c == [255, 248, 195, 255])
                    .count(),
                13 * doc.spawns.len()
            );
            assert!(unique.insert(sim::BlobHash::of(&image).0));
            let card = raster(doc, &palette, PreviewScale::Card).unwrap();
            assert_eq!(card.len(), WIDTH * HEIGHT);
            assert_eq!(
                card.chunks_exact(4)
                    .filter(|c| *c == [255, 248, 195, 255])
                    .count(),
                5 * doc.spawns.len()
            );
            assert!(cards.insert(sim::BlobHash::of(&card).0));
            assert_eq!(doc.to_bytes(), bytes);
        }
        assert_eq!(unique.len(), content::builtin::LEVELS.len());
    }

    #[test]
    fn every_real_arena_has_a_valid_editable_copy_with_a_fresh_destination() {
        use ui::{UiAction, ids, shell::HeadlessShell};
        let cat = crate::play::real_catalog();
        let mut sh = HeadlessShell::with_catalog(cat.clone());
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY.id()));
        let mut shelf = Shelf::default();
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        assert!(shelf.update(&sh.model, &sh.snapshot(), &theme, &mut images));
        assert!(!shelf.update(&sh.model, &sh.snapshot(), &theme, &mut images));
        assert_eq!(sh.model.canvas_shelf().len(), cat.arenas.len());
        for (i, (name, doc)) in cat.arenas.iter().enumerate() {
            assert!(shelf.get(i).is_some());
            let mut sh = HeadlessShell::with_catalog(cat.clone());
            sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
            sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY.id()));
            sh.act(UiAction::Click(
                ids::BTN_CANVAS_LIBRARY_ITEM.at(i as u16).unwrap(),
            ));
            sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_COPY.id()));
            sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
            let maps = sh.model.saved_maps();
            assert_eq!(
                maps.len(),
                1,
                "{name} {:?}",
                doc.validate_tables(&cat.tables)
            );
            assert_eq!(maps[0].cells, doc.cells);
            assert_eq!(maps[0].spawns, doc.spawns);
            assert!(maps[0].name.starts_with("Copy of "));
            assert_eq!(sh.reload().model.saved_maps(), maps);
        }
        sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_CANCEL.id()));
        shelf.update(&sh.model, &sh.snapshot(), &theme, &mut images);
        assert!(shelf.get(0).is_none());
    }

    #[test]
    fn a_map_switch_repaints_once_and_unknown_maps_clear_the_preview() {
        use ui::{UiAction, ids, shell::HeadlessShell};
        let cat = crate::play::real_catalog();
        let mut sh = HeadlessShell::with_catalog(cat.clone());
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        let mut preview = Preview::default();
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let before = images.len();
        // Optional review sheet. Capture the same RGBA pixels users see,
        // with the current theme. Never overwrite earlier measurements.
        let folder = std::env::var_os("LOBBY_MAP_PIXELS_DIR").map(std::path::PathBuf::from);
        for (index, (label, doc)) in cat.arenas.iter().enumerate() {
            sh.act(UiAction::Select {
                id: ids::SELECT_LOBBY_MAP.id(),
                option: label.clone(),
            });
            assert!(
                preview.update(&sh.model, None, &theme, &mut images),
                "{label}"
            );
            assert!(!preview.update(&sh.model, None, &theme, &mut images));
            assert_eq!(preview.spawns, doc.spawns.len(), "{label}");
            assert_eq!(images.len(), before + 1);
            if let Some(folder) = &folder {
                use std::io::Write;
                let img = images.get(preview.image.as_ref().unwrap()).unwrap();
                let mut raw =
                    std::fs::File::create_new(folder.join(format!("arena-{index}.rgba"))).unwrap();
                raw.write_all(img.data.as_ref().unwrap()).unwrap();
                eprintln!("arena {index} = {label} · {} spawn points", preview.spawns);
            }
        }
        let mut lobby = sh.model.room().unwrap().lobby.clone();
        lobby.level = Some(sim::BlobHash(8));
        sh.act(UiAction::LobbyChanged(Box::new(lobby)));
        assert!(preview.update(&sh.model, None, &theme, &mut images));
        assert!(preview.image.is_none());
        assert_eq!(preview.spawns, 0);
        assert_eq!(preview.size, None);
        let doc = &cat.arenas[1].1;
        assert!(!preview.update(
            &sh.model,
            Some((sim::BlobHash(9), doc)),
            &theme,
            &mut images
        ));
        assert!(preview.image.is_none());
        assert!(preview.update(
            &sh.model,
            Some((sim::BlobHash(8), doc)),
            &theme,
            &mut images
        ));
        assert_eq!(preview.size, Some((doc.w, doc.h)));
        assert!(preview.image.is_some());
        assert!(!preview.update(
            &sh.model,
            Some((sim::BlobHash(8), doc)),
            &theme,
            &mut images
        ));
    }

    #[test]
    fn lobby_preview_releases_terrain_and_title_when_leaving() {
        use ui::{UiAction, ids, shell::HeadlessShell};
        let cat = crate::play::real_catalog();
        let mut sh = HeadlessShell::with_catalog(cat.clone());
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        let mut lobby = sh.model.room().unwrap().lobby.clone();
        let hash = sim::BlobHash(746);
        lobby.level = Some(hash);
        sh.act(UiAction::LobbyChanged(Box::new(lobby.clone())));
        sh.act(UiAction::LevelName {
            hash,
            name: "Signal Hill".into(),
        });
        assert_eq!(sh.model.room().unwrap().map_name, "Signal Hill");
        let mut preview = Preview::default();
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let received = Some((hash, &cat.arenas[1].1));
        assert!(preview.update(&sh.model, received, &theme, &mut images));
        assert!(preview.image.is_some() && preview.size.is_some() && preview.spawns > 0);
        sh.act(UiAction::Click(ids::BTN_LOBBY_LEAVE.id()));
        assert!(preview.update(&sh.model, None, &theme, &mut images));
        assert!(preview.image.is_none() && preview.key.is_none() && preview.size.is_none());
        assert_eq!(preview.spawns, 0);
        assert!(!preview.update(&sh.model, None, &theme, &mut images));
        sh.act(UiAction::LevelName {
            hash,
            name: "Late title".into(),
        });
        sh.act(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: None,
        });
        assert_eq!(sh.model.room().unwrap().map_name, "Custom Map");
        assert!(preview.update(&sh.model, None, &theme, &mut images));
        assert!(preview.image.is_none());
    }

    #[test]
    fn duel_angles_require_the_shipped_layout_and_its_physics() {
        use ui::{UiAction, ids, shell::HeadlessShell};
        let cat = crate::play::real_catalog();
        let mut sh = HeadlessShell::with_catalog(cat);
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        for (map, book, expected) in [
            ("The Drowned Apothecary", "Ignis", "Aim straight at them"),
            ("Gallows Bridges", "Ignis", "Try 57° · 100%"),
            ("Skyforge Aqueducts", "Vial", "Try 24° · 100%"),
            ("Skyforge Aqueducts", "Geoclast", "Try 24° · 100%"),
            ("Mossfall Vale", "Geoclast", "Drain the pond"),
            ("Helix Laboratory", "Ignis", "Break a vessel"),
            ("Cinder Rail", "Ignis", "Ignite a wagon"),
            ("Sunken Orchard", "Ignis", "Burn a branch"),
            ("Frozen Reliquary", "Geoclast", "Try 18° · 100%"),
        ] {
            sh.act(UiAction::Select {
                id: ids::SELECT_LOBBY_MAP.id(),
                option: map.into(),
            });
            sh.act(UiAction::Select {
                id: ids::SELECT_LOBBY_SPELLBOOK.at(0).unwrap(),
                option: format!("{book} · ready-made"),
            });
            let tips = sh.model.lobby_openers().unwrap();
            assert_eq!(tips[0].tip, expected, "{map} {book}");
            assert!(
                sh.snapshot().nodes[&ids::READOUT_LOBBY_OPENING.id()]
                    .label
                    .contains(expected)
            );
        }
        // A tip for the seventh shortcut goes when the player has put another spell there.
        sh.act(UiAction::Select {
            id: ids::SELECT_LOBBY_MAP.id(),
            option: "Gallows Bridges".into(),
        });
        let tip = sh.model.lobby_openers().unwrap()[0];
        assert_eq!((tip.slot, tip.tip), (6, "Try 70° · 92%"));
        let mut changed = sh.model.room().unwrap().lobby.clone();
        let mut book = sh.model.lobby_book().unwrap().clone();
        book.ultimates.swap(0, 1);
        changed.seats[0].spellbook = Some(book);
        sh.act(UiAction::LobbyChanged(Box::new(changed)));
        let tip = sh.model.lobby_openers().unwrap()[0];
        assert_eq!((tip.slot, tip.tip), (2, "Bury a route"));
        sh.act(UiAction::Select {
            id: ids::SELECT_LOBBY_MAP.id(),
            option: "Frozen Reliquary".into(),
        });
        sh.act(UiAction::Select {
            id: ids::SELECT_LOBBY_SPELLBOOK.at(0).unwrap(),
            option: "Geoclast · ready-made".into(),
        });
        let room = sh.model.room().unwrap().lobby.clone();
        let mut alternate = room.clone();
        alternate.config.gravity = sim::GravityPreset::Heavy;
        sh.act(UiAction::LobbyChanged(Box::new(alternate)));
        assert!(
            sh.model
                .lobby_openers()
                .unwrap()
                .iter()
                .all(|hint| !hint.tip.contains('°'))
        );
        let mut other = room.clone();
        other.config.mode = sim::MatchMode::Squad;
        sh.act(UiAction::LobbyChanged(Box::new(other)));
        assert!(
            sh.model
                .lobby_openers()
                .unwrap()
                .iter()
                .all(|hint| !hint.tip.contains('°'))
        );
        let mut remote = room;
        let hash = sim::BlobHash(749);
        remote.level = Some(hash);
        sh.act(UiAction::LobbyChanged(Box::new(remote)));
        sh.act(UiAction::LevelName {
            hash,
            name: "Frozen Reliquary".into(),
        });
        assert!(
            sh.model
                .lobby_openers()
                .unwrap()
                .iter()
                .all(|hint| !hint.tip.contains('°'))
        );
    }

    #[test]
    fn starter_hints_all_refer_to_ready_real_shortcuts() {
        use ui::{UiAction, ids, shell::HeadlessShell};
        let cat = crate::play::real_catalog();
        let mut sh = HeadlessShell::with_catalog(cat.clone());
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        for (name, expected) in [
            ("Ignis", ["Ember Dart", "Stone Screen", "Fire Drill"]),
            ("Volta", ["Arc", "Ice Pen", "Wire Cutter"]),
            ("Vial", ["Acid Trail", "Springboard", "Solvent"]),
            ("Geoclast", ["Drill Bit", "Stone Brush", "Breach"]),
            ("Zephyr", ["Shock Fog", "Updraft", "Storm Dart"]),
        ] {
            if name == "Zephyr" {
                sh.act(UiAction::Select {
                    id: ids::SELECT_LOBBY_MAP.id(),
                    option: "Crystal Conduit".into(),
                });
            }
            sh.act(UiAction::Select {
                id: ids::SELECT_LOBBY_SPELLBOOK.at(0).unwrap(),
                option: format!("{name} · ready-made"),
            });
            let book = sh.model.lobby_book().unwrap();
            assert_eq!(book.name, name);
            let tips = sh.model.lobby_openers().unwrap();
            if name == "Zephyr" {
                assert_eq!(tips[2].role, "Bolt");
                assert_eq!(tips[2].tip, "Charge a pool");
            }
            for (hint, expected) in tips.iter().zip(expected) {
                let (spell, _) = book.slot(hint.slot).unwrap();
                assert_eq!(cat.spell_name_at(book, hint.slot), Some(expected));
                assert_eq!(
                    crate::replay::spell_name_and_chain(&cat.tables, book, hint.slot).0,
                    expected
                );
                assert!(!sim::legacy_ultimate(&cat.tables, &spell.0));
            }
            if name == "Zephyr" {
                sh.act(UiAction::Select {
                    id: ids::SELECT_LOBBY_MAP.id(),
                    option: "Cinder Rail".into(),
                });
                assert_eq!(
                    sh.model.lobby_openers().unwrap()[2].tip,
                    "Aim above the rival"
                );
                let mut live = sh.model.room().unwrap().lobby.clone();
                live.config.mode = sim::MatchMode::Live;
                sh.act(UiAction::LobbyChanged(Box::new(live)));
                assert_eq!(
                    sh.model.lobby_openers().unwrap()[2].tip,
                    "Fire into Shock Fog"
                );
            }
        }
    }

    #[test]
    fn tall_wide_sparse_and_malformed_maps() {
        let mut doc = LevelDoc::empty();
        for (w, h) in [(256, 576), (1024, 160), (1024, 576), (256, 160)] {
            doc.w = w;
            doc.h = h;
            let mut cells = vec![0; usize::from(w) * usize::from(h)];
            cells[usize::from(w) * 23 + 30] = 1;
            doc.cells = std::sync::Arc::new(cells);
            doc.spawns = vec![(0, 0), (w - 1, h - 1), (u16::MAX, u16::MAX)];
            let image = terrain(&doc, &[[0; 4], [80, 130, 180, 255]]).unwrap();
            assert!(image.chunks_exact(4).any(|p| p[2] > 160 && p[0] < 200));
            assert!(image.chunks_exact(4).all(|p| p[3] == 255));
            doc.h = 0;
            assert!(terrain(&doc, &[]).is_none());
        }
    }
}

/// Thumbnails of the open shelf only. Each image is 240×135.
/// The full-resolution cells stay shared with the model.
#[derive(Default)]
pub(super) struct Shelf {
    docs: Vec<LevelDoc>,
    images: Vec<Handle<Image>>,
}
impl Shelf {
    pub fn dimensions(&self, index: usize) -> Option<(u16, u16)> {
        self.docs.get(index).map(|doc| (doc.w, doc.h))
    }
    pub fn get(&self, i: usize) -> Option<&Handle<Image>> {
        self.images.get(i)
    }
    pub fn update(
        &mut self,
        model: &ui::UiModel,
        snap: &ui::UiSnapshot,
        theme: &Theme,
        images: &mut Assets<Image>,
    ) -> bool {
        if !snap.nodes.contains_key(&ui::ids::MODAL_CANVAS_REPLACE.id())
            && !snap.nodes.contains_key(&ui::ids::MODAL_CANVAS_LIBRARY.id())
            && !snap.nodes.contains_key(&ui::ids::MODAL_CANVAS_SIZE.id())
        {
            self.docs.clear();
            self.images.clear();
            return false;
        }
        self.populate(model, model.canvas_shelf(), theme, images)
    }

    fn populate(
        &mut self,
        model: &ui::UiModel,
        docs: Vec<&LevelDoc>,
        theme: &Theme,
        images: &mut Assets<Image>,
    ) -> bool {
        if self.docs.iter().eq(docs.iter().copied()) {
            return false;
        }
        let palette: Vec<_> = model
            .catalog()
            .tables
            .materials
            .iter()
            .map(|m| theme.material(&m.name).to_srgba().to_u8_array())
            .collect();
        self.docs.clear();
        self.images.clear();
        for doc in docs {
            let small = raster(doc, &palette, PreviewScale::Card)
                .unwrap_or_else(|| vec![0; WIDTH * HEIGHT]);
            let mut handle = None;
            super::canvas::put(
                &mut handle,
                images,
                WIDTH as u32 / 2,
                HEIGHT as u32 / 2,
                small,
            );
            self.docs.push(doc.clone());
            self.images.push(handle.expect("just assigned"));
        }
        true
    }
}

/// Only the chooser holds these handles. The committed room thumbnail
/// continues to represent the last acknowledged level while browsing.
#[derive(Default)]
pub(super) struct ArenaChoices {
    pub art: Shelf,
    pub starters: usize,
    pub selected: Option<usize>,
    last_level: Option<sim::BlobHash>,
}

impl ArenaChoices {
    pub fn doc(&self, index: usize) -> Option<&LevelDoc> {
        self.art.docs.get(index)
    }

    pub fn len(&self) -> usize {
        self.art.docs.len()
    }

    pub fn update(
        &mut self,
        open: bool,
        model: &ui::UiModel,
        theme: &Theme,
        images: &mut Assets<Image>,
    ) -> bool {
        if !open {
            // Reopening the menu in this room reuses the pictures. Do not
            // pay for new textures on every change of the selected level.
            if model.screen() != ui::model::Screen::LobbyRoom && !self.art.docs.is_empty() {
                *self = Self::default();
                return true;
            }
            return false;
        }
        // Match UiModel::map_options exactly, including duplicate custom
        // names. Neither sorting nor a lookup by display name is safe here.
        let starters = &model.catalog().arenas;
        let docs = starters
            .iter()
            .map(|(_, doc)| doc)
            .chain(model.saved_maps())
            .collect();
        let changed = self.art.populate(model, docs, theme, images);
        let level = model.room().and_then(|room| room.lobby.level);
        if changed || self.last_level != level {
            self.last_level = level;
            self.starters = starters.len();
            self.selected = level
                .and_then(|hash| model.level_doc_by_hash(hash))
                .and_then(|doc| self.art.docs.iter().position(|item| item == doc));
            return true;
        }
        false
    }
}

#[cfg(test)]
mod choice_tests {
    use super::*;
    use ui::{UiAction, ids, shell::HeadlessShell};

    #[test]
    fn chooser_follows_option_order_caches_art_and_never_changes_the_lobby() {
        let cat = crate::play::real_catalog();
        let mut sh = HeadlessShell::with_catalog(cat.clone());
        for id in [
            ids::STATION_HUB_WORLDS.id(),
            ids::BTN_CANVAS_LIBRARY.id(),
            ids::BTN_CANVAS_LIBRARY_ITEM.at(0).unwrap(),
            ids::BTN_CANVAS_LIBRARY_COPY.id(),
            ids::BTN_CANVAS_SAVE.id(),
            ids::BTN_CANVAS_EXIT.id(),
            ids::STATION_HUB_SIMULATOR.id(),
            ids::BTN_TITLE_QUICK_DUEL.id(),
        ] {
            sh.act(UiAction::Click(id));
        }
        let saved = sh.model.saved_maps();
        assert_eq!(saved.len(), 1);
        let choices = sh.model.options(&ids::SELECT_LOBBY_MAP.id());
        assert_eq!(choices.len(), cat.arenas.len() + saved.len());
        let mut shelf = ArenaChoices::default();
        let mut images = Assets::<Image>::default();
        let mut fonts = Assets::<Font>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let before = sh.model.room().unwrap().lobby.clone();
        let assets = images.len();
        assert!(shelf.update(true, &sh.model, &theme, &mut images));
        assert_eq!(shelf.len(), choices.len());
        assert_eq!(shelf.starters, cat.arenas.len());
        assert_eq!(shelf.selected, Some(shelf.starters));
        for (index, (name, _)) in choices.iter().enumerate() {
            let doc = shelf.doc(index).unwrap();
            if index < shelf.starters {
                assert_eq!(name, &cat.arenas[index].0);
                assert_eq!(doc, &cat.arenas[index].1);
            } else {
                assert_eq!(*name, format!("Custom 1: {}", doc.name));
                assert_eq!(doc, &saved[0]);
            }
            let tex = images.get(shelf.art.get(index).unwrap()).unwrap();
            assert_eq!(tex.size(), UVec2::new(240, 135));
            assert!(
                tex.data
                    .as_ref()
                    .unwrap()
                    .chunks_exact(4)
                    .any(|c| c[0] > 140)
            );
        }
        assert!(!shelf.update(true, &sh.model, &theme, &mut images));
        assert_eq!(images.len(), assets + choices.len());
        assert_eq!(sh.model.room().unwrap().lobby, before);
        assert!(!shelf.update(false, &sh.model, &theme, &mut images));
        let original = shelf.art.get(0).unwrap().clone();
        sh.act(UiAction::Select {
            id: ids::SELECT_LOBBY_MAP.id(),
            option: choices[0].0.clone(),
        });
        assert!(shelf.update(true, &sh.model, &theme, &mut images));
        assert_eq!(shelf.selected, Some(0));
        assert_eq!(shelf.art.get(0), Some(&original));
        assert_eq!(images.len(), assets + choices.len());
        sh.act(UiAction::Click(ids::BTN_LOBBY_LEAVE.id()));
        assert!(shelf.update(false, &sh.model, &theme, &mut images));
        assert_eq!(shelf.len(), 0);
        assert!(shelf.art.get(0).is_none());
        assert_eq!(shelf.selected, None);
    }
}

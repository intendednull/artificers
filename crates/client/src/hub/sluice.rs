//! Sleeping Sluice. Only the masonry is fixed. The floor profile follows the
//! dry artwork in 512 × 288 world cells, down to the lips of the basin.
//! Both local and shared Practice start from these exact same bytes.
use super::*;
use std::sync::OnceLock;

pub(crate) const TARGET: (u16, u16) = (218, 235);
pub(crate) const ENTRY: (u16, u16) = (59, 171);

/// The Lab's doorway, in Lab cells: left, right, top, bottom. The arch covers its corners.
pub(super) const DOORWAY: [usize; 4] = [448, 510, 163, 236];
/// How far off the view stands: Practice cells for each Lab cell.
const FAR: f32 = 2.1;
/// Practice cells at the middle of the view, by the broken waterwheel, and at the sill. The
/// wheel is what tells Practice from the Lab. Both have the same sky, so keep that out of it.
const WHEEL_X: f32 = 405.;
const SILL_Y: f32 = 200.;

/// The part of Practice's picture seen through the doorway, in cells. It shifts a little
/// against the arch as you walk past.
fn beyond_cells(feet: Option<i32>) -> Rect {
    let [left, right, top, bottom] = DOORWAY.map(|v| v as f32);
    let size = Vec2::new(right - left, bottom - top) * FAR;
    let lean = feet.map_or(0., |x| ((x as f32 - 479.) * 0.02).clamp(-5., 5.));
    let x = WHEEL_X + lean - size.x / 2.;
    Rect::new(x, SILL_Y - size.y, x + size.x, SILL_Y)
}

/// The same part in pixels of the loaded picture.
pub(super) fn beyond(feet: Option<i32>, picture: Vec2) -> Rect {
    let cells = beyond_cells(feet);
    let scale = picture / Vec2::new(WIDTH, HEIGHT);
    let min = (cells.min * scale).round();
    Rect::from_corners(min, min + (cells.size() * scale).round())
}

/// The view is drawn at about seven picture pixels to one on screen. One sample each looks
/// grainy, so four copies are blended evenly, each a quarter step off. In picture pixels, with
/// the opacity that gives every copy the same weight.
pub(super) const BLEND: [(Vec2, f32); 4] = [
    (Vec2::new(-1.7, -1.7), 1.),
    (Vec2::new(1.7, -1.7), 1. / 2.),
    (Vec2::new(-1.7, 1.7), 1. / 3.),
    (Vec2::new(1.7, 1.7), 1. / 4.),
];

/// Middle and size of the doorway on screen, in world units.
pub(super) fn doorway() -> (Vec2, Vec2) {
    let [left, right, top, bottom] = DOORWAY.map(|v| v as f32);
    let mid = Vec2::new((left + right - WIDTH) / 2., (HEIGHT - top - bottom) / 2.);
    (mid, Vec2::new(right - left, bottom - top))
}

fn floor(x: u16) -> u16 {
    match x {
        0 | 511 => 0,
        1..=104 => 172,
        105..=115 => 218 + (x - 105),
        116..=122 => 245 + (x - 116),
        123..=312 => 252,
        313..=321 => 252 - (x - 313),
        322..=336 => 235 - (x - 322),
        337..=341 => 198 - (x - 337),
        342..=349 => 193,
        350..=369 => 157,
        370..=490 => 193,
        _ => 146,
    }
}

pub(crate) fn level() -> &'static content::LevelData {
    static MAP: OnceLock<content::LevelData> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut d = ui::docs::LevelDoc::empty();
        d.name = "The Sleeping Sluice".into();
        d.theme = 1;
        d.wind = 0;
        d.spawns = vec![ENTRY, TARGET, (89, 171), (143, 235), (285, 235), (360, 156)];
        // Frozen material IDs (content/materials.ron), covered by the map test.
        for x in 0..d.w {
            for y in floor(x)..d.h {
                d.set(x, y, 1);
            }
        }
        for x in 116..322 {
            for y in 236..floor(x) {
                d.set(x, y, 9);
            }
        }
        for x in 370..491 {
            for y in 165..193 {
                d.set(x, y, 15);
            }
        }
        // A finite first pour. Each drop can freeze, evaporate or move.
        // Reset restores the supply. No per-frame writes to the shared world.
        for x in 450..455 {
            for y in 80..165 {
                d.set(x, y, 15);
            }
        }
        d.to_level_data()
    })
}

#[cfg(target_arch = "wasm32")]
pub(super) fn plate(assets: &AssetServer, _images: &mut Assets<Image>) -> Handle<Image> {
    assets
        .load_builder()
        .with_settings(|settings: &mut bevy::image::ImageLoaderSettings| {
            settings.sampler = ImageSampler::nearest();
        })
        .load("sluice-ccdffde559ca4db4.png")
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn plate(_assets: &AssetServer, images: &mut Assets<Image>) -> Handle<Image> {
    use bevy::image::{CompressedImageFormats, ImageType};
    images.add(
        Image::from_buffer(
            include_bytes!("../../../../web/assets/sluice-ccdffde559ca4db4.png"),
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::nearest(),
            RenderAssetUsages::RENDER_WORLD,
        )
        .expect("bundled dry sluice artwork"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plate_for_test() -> Image {
        use bevy::image::{CompressedImageFormats, ImageType};
        Image::from_buffer(
            include_bytes!("../../../../web/assets/sluice-ccdffde559ca4db4.png"),
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::nearest(),
            RenderAssetUsages::default(),
        )
        .unwrap()
    }

    #[test]
    fn the_inlet_drains_and_paint_cannot_breach_the_sill() {
        let data = GameData::load().unwrap();
        let new = || {
            let WorldSource::Sim { sim, .. } =
                sandbox(&data, level(), data.tables.default_spellbook.clone()).unwrap()
            else {
                unreachable!()
            };
            sim
        };
        let mut sim = new();
        let original = sim.state_hash();
        let water = data.mat("Water");
        let count = |s: &Sim| s.cells().iter().filter(|c| c.mat == water).count();
        let volume = count(&sim);
        let mut events = Vec::new();
        for _ in 0..120 {
            sim.tick(TickInput::default(), &mut events);
        }
        assert_ne!(sim.cells()[115 * 512 + 452].mat, water);
        assert_eq!(volume, count(&sim));
        let paint = |x, y| TickInput {
            act: Some(sim::Act::Sandbox(sim::SandboxOp::Paint {
                x,
                y,
                mat: sim::MatId::AIR,
                radius: 5,
            })),
            ..default()
        };
        sim.tick(paint(405, 180), &mut events);
        assert!(count(&sim) < volume);
        sim.tick(paint(360, 171), &mut events);
        assert_eq!(sim.cells()[171 * 512 + 360].mat, data.mat("Bedrock"));
        sim.tick(paint(260, 243), &mut events);
        assert!(
            sim.cells()
                .iter()
                .filter(|c| c.mat == data.mat("Sand"))
                .count()
                < level()
                    .cells
                    .iter()
                    .filter(|m| **m == data.mat("Sand"))
                    .count()
        );
        assert_eq!(new().state_hash(), original);
    }

    /// The door shows Practice's wheel from anywhere in the Lab, and not one more window onto
    /// the sky both rooms share (#ec767e08).
    #[test]
    fn the_doorway_shows_practice_and_not_the_labs_sky() {
        for feet in [None, Some(4), Some(232), Some(474), Some(508)] {
            let r = beyond_cells(feet);
            assert!(r.min.cmpge(Vec2::ZERO).all() && r.max.x < WIDTH && r.max.y < HEIGHT);
            assert!(
                r.contains(Vec2::new(413., 90.)),
                "wheel is out of view: {r:?}"
            );
            let p = beyond(feet, Vec2::new(1672., 941.));
            assert!(p.max.x <= 1672. && p.max.y <= 941.);
        }
        assert_ne!(beyond_cells(Some(232)), beyond_cells(Some(474)));

        let plate = plate_for_test();
        let rect = beyond(Some(232), plate.size_f32());
        let (mut sky, mut all) = (0u32, 0u32);
        for y in rect.min.y as u32..rect.max.y as u32 {
            for x in rect.min.x as u32..rect.max.x as u32 {
                let c = plate.get_color_at(x, y).unwrap().to_srgba();
                // The dusk behind both rooms runs from violet to pink. Stone, wood and leaves
                // are darker or greener.
                let dusk = c.blue > c.green + 0.086 && c.red + c.green + c.blue > 0.784;
                sky += u32::from(dusk);
                all += 1;
            }
        }
        // A sixth here. The old view, and Practice's own west arch, are over half sky.
        assert!(sky * 4 < all, "{sky} of {all} are sky");
    }

    #[test]
    fn sluice_bed_and_water_are_real_cells() {
        let data = GameData::load().unwrap();
        let room = level();
        assert_eq!((room.w, room.h), (512, 288));
        assert!(room.fits_open_session());
        assert!(
            room.validate(&data.tables).ok(),
            "{:?}",
            room.validate(&data.tables)
        );
        assert_eq!(room.meta.spawns.len(), usize::from(proto::MAX_SEATS));
        let at = |x: usize, y: usize| room.cells[y * 512 + x];
        assert_eq!(at(452, 115), data.mat("Water"));
        assert_eq!(at(385, 190), data.mat("Water"));
        assert_eq!(at(385, 193), data.mat("Bedrock"));
        assert_eq!(at(369, 171), data.mat("Bedrock"));
        assert_eq!(at(218, 236), data.mat("Sand"));
        assert_eq!(at(218, 252), data.mat("Bedrock"));
        assert_eq!(at(59, 171), data.mat("Air"));
        assert_eq!(at(59, 172), data.mat("Bedrock"));
        assert_eq!(
            &content::LevelData::from_blob(&room.to_blob().unwrap()).unwrap(),
            room
        );
    }
}

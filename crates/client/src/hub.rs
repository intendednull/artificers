//! A local, walkable workshop on the regular Sandbox simulation. Interactions
//! live in the UI, so a shortcut still works if a device loses the world pass.
mod art;
mod names;
pub(crate) use names::short as short_name;
#[cfg(target_arch = "wasm32")]
mod picture;
mod presence;
pub(crate) mod shared;
pub(crate) mod signs;
pub(crate) mod sluice;

use crate::game::{Actors, GameSet, SimClock};
use crate::scene::{GameData, Scene, WorldSource};
use crate::ui_view::core;
use crate::world_render::CellMaterial;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use sim::{
    MatchConfig, MatchInit, MatchMode, SeatId, SeatInit, Sim, Spellbook, TeamId, TickInput,
    TombstoneMask,
};
use ui::model::Screen;

pub const WIDTH: f32 = art::W as f32;
pub const HEIGHT: f32 = art::H as f32;
#[cfg(test)]
const DUMMY: (u16, u16) = (458, 235);
const SPAWN: u16 = 232;
/// The doorway to Practice, in cells: where walking right leaves the Lab, and where walking
/// back out of Practice puts you.
pub(crate) const DOOR: i32 = 490;
pub(crate) const INSIDE_DOOR: (u16, u16) = (474, 235);
const REACH: i32 = 32;
const STAGE: f32 = 236.;

#[derive(Clone, Copy, Debug)]
pub struct Station {
    pub id: &'static str,
    pub x: i32,
    pub art_height: u32,
    pub qa: ui::ids::FixedId,
}
pub const STATIONS: [Station; 4] = [
    Station {
        id: "customize",
        x: 64,
        art_height: 68,
        qa: ui::ids::STATION_HUB_CUSTOMIZE,
    },
    Station {
        id: "crafting",
        x: 140,
        art_height: 58,
        qa: ui::ids::STATION_HUB_CRAFTING,
    },
    Station {
        id: "simulator",
        x: 256,
        art_height: 86,
        qa: ui::ids::STATION_HUB_SIMULATOR,
    },
    Station {
        id: "worlds",
        x: 372,
        art_height: 66,
        qa: ui::ids::STATION_HUB_WORLDS,
    },
];

pub fn fit(view: Vec2) -> f32 {
    (view.x / WIDTH).min(view.y / HEIGHT).max(0.01)
}

fn nearest(x: i32, y: i32) -> Option<Station> {
    STATIONS
        .into_iter()
        .min_by_key(|s| (x - s.x).abs())
        .filter(|s| (x - s.x).abs() <= REACH && (y - 229).abs() <= REACH)
}

/// Shared and local sessions use exactly the same geometry. Keep all six
/// initial feet positions valid for a full epoch restart. Station artwork is
/// non-colliding and the floor survives every spell.
pub fn map(data: &GameData) -> content::LevelData {
    let mut doc = ui::docs::LevelDoc::empty();
    doc.name = "Artificer Lab".into();
    doc.theme = 1;
    doc.wind = 0;
    doc.spawns = [SPAWN, 280, 187, 320, 104, 389]
        .into_iter()
        .map(|x| (x, 235))
        .collect();
    let bed = data.mat("Bedrock").0;
    for y in 0..doc.h {
        for x in 0..doc.w {
            if y >= 236 || x < 2 || x >= doc.w - 2 {
                doc.set(x, y, bed);
            }
        }
    }
    doc.to_level_data()
}

fn sandbox(
    data: &GameData,
    level: &content::LevelData,
    book: Spellbook,
) -> Result<WorldSource, String> {
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Sandbox;
    let init = MatchInit {
        seed: 0xA171_F1CE,
        config,
        level: level.to_sim(),
        seats: vec![SeatInit {
            team: TeamId(0),
            artificers: 1,
            spellbook: book.clone(),
            tombstone: TombstoneMask::SOLID,
        }],
    };
    // The open Sandbox rules handle instant local respawns and reclaim
    // knocked-out dummies, even before a second player arrives.
    let sim = Sim::new_lab(data.tables.clone(), &init).map_err(|e| format!("Workshop: {e:?}"))?;
    Ok(WorldSource::Sim {
        sim: Box::new(sim),
        spawns: init.level.spawns,
        books: vec![book],
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Status {
    pub connection: crate::workshop::State,
    pub active: bool,
    pub lab_loaded: bool,
    pub nearest: Option<&'static str>,
    pub feet: Option<(i32, i32)>,
    pub player: Option<sim::ArtificerId>,
    pub moved: bool,
    pub dummy: bool,
    pub sluice_drawn: bool,
    pub resets: u64,
    pub casts: u64,
}

impl Status {
    pub fn station(self) -> Option<ui::QaId> {
        STATIONS
            .iter()
            .find(|s| Some(s.id) == self.nearest)
            .map(|s| s.qa.id())
    }

    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({
            "shared":shared::report(),
            "active":self.active,"lab_loaded":self.lab_loaded,
            "nearest_station":self.nearest,"player_pos":self.feet,
            "facing_left": self.player.and_then(crate::play::rendered_facing_left),
            "moved_from_spawn":self.moved,"dummy_alive":self.dummy,"sluice_drawn":self.sluice_drawn,
            "resets":self.resets,"casts":self.casts,
        })
    }
}

/// The solo room with its first seat moved to the doorway.
fn by_the_door(level: &content::LevelData) -> content::LevelData {
    let mut level = level.clone();
    if let Some(first) = level.meta.spawns.first_mut() {
        *first = [INSIDE_DOOR.0, INSIDE_DOOR.1];
    }
    level
}

/// Keeps a player who just came out of Practice from walking straight back in. The doorway
/// opens again once Right has been up for a few frames. A few, because joining a room or
/// starting the solo one blanks the held keys for a frame.
#[derive(Default)]
struct Door {
    shut: bool,
    released: u8,
}

impl Door {
    const RELEASED_FRAMES: u8 = 4;

    fn shut(&mut self) {
        *self = Self {
            shut: true,
            released: 0,
        };
    }

    /// Does this frame's input walk through? `feet` is `None` until the player has a body.
    fn passes(&mut self, feet: Option<i32>, right: bool) -> bool {
        let Some(x) = feet else {
            return false;
        };
        if self.shut {
            self.released = if right { 0 } else { self.released + 1 };
            self.shut = self.released < Self::RELEASED_FRAMES;
        }
        !self.shut && right && x >= DOOR
    }
}

#[derive(Resource)]
pub struct Lab {
    pub state: Status,
    pub(super) practice_target: [Handle<Image>; 8],
    sand: sim::MatId,
    level: content::LevelData,
    last_request: u64,
    pub skin: Option<content::Skin>,
    pub shared: bool,
    pub shared_skins: Vec<Option<content::Skin>>,
    pub art_revision: u64,
    skin_doc: Option<ui::docs::SkinDoc>,
    pub practice: bool,
    arrived: bool,
    /// Set on walking out of Practice, until the Lab has placed the player by the door.
    through_door: bool,
    door: Door,
    frozen: bool,
    ui_only: bool,
    pub visible: bool,
}

impl Lab {
    pub fn active(&self) -> bool {
        self.state.active && self.state.lab_loaded
    }

    /// Use the committed appearance on return from an editor. Do not
    /// capture or simulate an editor draft.
    pub fn prepare(
        &mut self,
        data: &GameData,
        source: &mut WorldSource,
        input: &mut crate::input::LocalInput,
    ) {
        self.state.active = false;
        self.frozen = true;
        core::with(|core| {
            let model = &core.shell.model;
            self.visible = self.state.lab_loaded
                && matches!(source, WorldSource::Sim { .. })
                && matches!(
                    model.screen(),
                    Screen::Title
                        | Screen::Spellcraft
                        | Screen::WorldCanvas
                        | Screen::PixelWardrobe
                        | Screen::LobbyRoom
                );
            if model.screen() != Screen::Title {
                core.hub.active = false;
                return;
            }
            self.state.active = true;
            if self.ui_only {
                return;
            }
            self.frozen =
                model.feedback_active() || !model.modals().is_empty() || model.pending().is_some();
            let skin = model.saved_skin_doc();
            let book = model.lab_book();
            let reset = model.lab_reset_generation();
            if !self.state.lab_loaded
                || reset != self.last_request
                || !matches!(source, WorldSource::Sim { .. })
                || source.books().first() != Some(book)
                || self.skin_doc.as_ref() != Some(skin)
            {
                self.last_request = reset;
                let level = if std::mem::take(&mut self.through_door) {
                    std::borrow::Cow::Owned(by_the_door(&self.level))
                } else {
                    std::borrow::Cow::Borrowed(&self.level)
                };
                match sandbox(data, &level, book.clone()) {
                    Ok(next) => {
                        *source = next;
                        self.skin = skin.match_skin();
                        self.art_revision = self.art_revision.wrapping_add(1);
                        self.skin_doc = Some(skin.clone());
                        self.state.lab_loaded = true;
                        self.visible = true;
                        self.state.resets = self.state.resets.wrapping_add(1);
                        self.state.moved = false;
                        *input = default();
                    }
                    Err(e) => {
                        self.state.lab_loaded = false;
                        warn!("{e}");
                    }
                }
            }
        });
        // Outside the Lab this resource must not consume input owned by
        // Practice or a duel. A desktop charge can span many frames.
        if self.frozen() {
            input.buttons = 0;
            input.charging = None;
            input.slingshot_power = None;
            input.pending_take();
        }
    }

    pub fn frozen(&self) -> bool {
        self.active() && self.frozen
    }

    // Enforce this at both simulation boundaries, even when switching
    // screens between press and release.
    pub fn walking(input: TickInput) -> TickInput {
        TickInput {
            buttons: input.buttons
                & (sim::buttons::LEFT
                    | sim::buttons::RIGHT
                    | sim::buttons::HOVER
                    | sim::buttons::DOWN),
            ..default()
        }
    }
}

#[derive(Component)]
enum Part {
    Sluice,
    /// Practice, seen through the Lab's east doorway. The offset is in pixels of its picture.
    Beyond(Vec2),
    Sky,
    Frame,
    Station(Vec<Handle<Image>>),
}

pub struct LabPlugin;
impl Plugin for LabPlugin {
    fn build(&self, app: &mut App) {
        let cfg = app.world().resource::<crate::config::Config>();
        if cfg.headless || cfg.bench || cfg.scene != Scene::Starter(0) {
            return;
        }
        let data = app.world().resource::<GameData>();
        let level = map(data);
        app.insert_resource(Lab {
            level,
            state: default(),
            practice_target: default(),
            sand: data.mat("Sand"),
            skin: None,
            shared: false,
            shared_skins: Vec::new(),
            art_revision: 0,
            skin_doc: None,
            last_request: 0,
            practice: false,
            arrived: false,
            through_door: false,
            door: Door::default(),
            frozen: false,
            visible: false,
            ui_only: cfg.lab_ui_only,
        })
        .init_resource::<names::Tags>()
        .add_systems(Startup, (decorate, presence::spawn, names::spawn))
        .add_systems(
            Update,
            (presence::animate, names::draw).chain().after(present),
        )
        .add_systems(Update, signs::keep.after(present))
        .add_systems(
            Update,
            present.after(GameSet::Actors).before(GameSet::Sprites),
        );
        #[cfg(target_arch = "wasm32")]
        picture::build(app);
    }
}

fn texture(w: u32, h: u32, bytes: Vec<u8>, images: &mut Assets<Image>) -> Handle<Image> {
    let mut image = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    images.add(image)
}

pub(super) fn printed_station(s: Station, images: &mut Assets<Image>) -> (Handle<Image>, Vec2) {
    let (w, h, pixels) = art::station(s.id, 0);
    (texture(w, h, pixels, images), Vec2::new(w as f32, h as f32))
}

fn decorate(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut lab: ResMut<Lab>) {
    #[cfg(target_arch = "wasm32")]
    use picture::plate;
    #[cfg(not(target_arch = "wasm32"))]
    use sluice::plate;
    let plate = plate(&mut images, &mut commands);
    let (mid, size) = sluice::doorway();
    for (i, (offset, alpha)) in sluice::BLEND.into_iter().enumerate() {
        let mut view = Sprite::from_image(plate.clone());
        view.custom_size = Some(size);
        view.color = Color::WHITE.with_alpha(alpha);
        commands.spawn((
            view,
            Transform::from_translation(mid.extend(-4.5 + i as f32 * 0.01)),
            Visibility::Hidden,
            Part::Beyond(offset),
        ));
    }
    let mut scenery = Sprite::from_image(plate);
    scenery.custom_size = Some(Vec2::new(WIDTH, HEIGHT));
    commands.spawn((
        scenery,
        Transform::from_xyz(0., 0., -4.),
        Visibility::Hidden,
        Part::Sluice,
    ));
    lab.practice_target = std::array::from_fn(|frame| {
        let (w, h, pixels) = art::station("dummy", frame as u8);
        texture(w, h, pixels, &mut images)
    });
    for (part, z, rgba) in [
        (Part::Sky, -5., art::backdrop()),
        (Part::Frame, -4., art::architecture()),
        (Part::Frame, 1., art::foundation()),
    ] {
        let image = texture(art::W as u32, art::H as u32, rgba, &mut images);
        commands.spawn((
            Sprite::from_image(image),
            Transform::from_xyz(0., 0., z),
            Visibility::Hidden,
            part,
        ));
    }
    for (id, x, foot) in STATIONS.iter().map(|s| (s.id, s.x as f32, STAGE)) {
        let mut height = 0.;
        let frames: Vec<_> = (0..8)
            .map(|frame| {
                let (w, h, rgba) = art::station(id, frame);
                height = h as f32;
                texture(w, h, rgba, &mut images)
            })
            .collect();
        let at = Vec3::new(x - WIDTH / 2., HEIGHT / 2. - foot + height * 0.5, 2.);
        commands.spawn((
            Sprite::from_image(frames[0].clone()),
            Transform::from_translation(at),
            Visibility::Hidden,
            Part::Station(frames),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn present(
    cfg: Res<crate::config::Config>,
    time: Res<Time<Real>>,
    actors: Res<Actors>,
    input: Res<crate::input::LocalInput>,
    images: Res<Assets<Image>>,
    clock: Res<SimClock>,
    mut lab: ResMut<Lab>,
    mut parts: Query<(&Part, &mut Visibility, &mut Sprite, &mut Transform)>,
    board: Query<&MeshMaterial2d<CellMaterial>>,
    mut materials: ResMut<Assets<CellMaterial>>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let on = lab.visible;
    lab.practice = !on && actors.match_generation != 0 && crate::play::in_practice();
    // Fallback to the normal material renderer until the external texture
    // has arrived. A failed download must leave solid ground visible.
    let drawn = lab.practice
        && parts.iter().any(|(part, _, sprite, _)| {
            matches!(part, Part::Sluice) && images.contains(&sprite.image)
        });
    lab.state.sluice_drawn = drawn;
    let layer = if on {
        f32::from(lab.sand.0)
    } else if drawn {
        -1.
    } else {
        0.
    };
    if let Ok(handle) = board.single()
        && let Some(m) = materials.get(&handle.0)
    {
        let bit = crate::palette::WorldParams::REDUCED_FLASH;
        let features = (m.params.misc.z as u32 & !bit) | (u32::from(cfg.fx.reduced_flash) * bit);
        if (m.params.misc.w != layer || m.params.misc.z != features as f32)
            && let Some(mut m) = materials.get_mut(&handle.0)
        {
            m.params.misc.z = features as f32;
            m.params.misc.w = layer;
        }
    }
    for (part, mut visibility, mut sprite, mut tf) in &mut parts {
        let show = match part {
            Part::Sluice => drawn,
            // Until the picture has loaded, the doorway shows the sky.
            Part::Beyond(_) => on && images.contains(&sprite.image),
            _ => on,
        };
        if !show {
            if *visibility != Visibility::Hidden {
                *visibility = Visibility::Hidden;
            }
            continue;
        }
        if *visibility != Visibility::Visible {
            *visibility = Visibility::Visible;
        }
        match part {
            Part::Station(frames) => {
                let index = (time.elapsed_secs() * 7.) as usize % frames.len();
                // Light the nearby instrument itself, leaving the sky free of signs.
                let in_range = lab.state.nearest.is_some_and(|id| {
                    STATIONS.iter().any(|s| {
                        s.id == id && (tf.translation.x + WIDTH / 2. - s.x as f32).abs() < 0.5
                    })
                });
                let tint = if in_range {
                    Color::linear_rgb(1.15, 1.15, 1.15)
                } else {
                    Color::WHITE
                };
                if sprite.color != tint {
                    sprite.color = tint;
                }
                if sprite.image != frames[index] {
                    sprite.image = frames[index].clone();
                }
            }
            Part::Sky => {
                let offset = lab.state.feet.map_or(0., |(x, _)| {
                    ((f32::from(SPAWN) - x as f32) * 0.025)
                        .round()
                        .clamp(-5., 5.)
                });
                // Clip what slides out past the walls. A phone has empty screen beside the Lab.
                let left = (-offset).max(0.);
                let rect = Rect::new(left, 0., left + WIDTH - offset.abs(), HEIGHT);
                if sprite.rect != Some(rect) {
                    sprite.rect = Some(rect);
                    tf.translation.x = offset * 0.5;
                }
            }
            Part::Beyond(offset) => {
                let Some(image) = images.get(&sprite.image) else {
                    continue;
                };
                let mut rect = sluice::beyond(lab.state.feet.map(|(x, _)| x), image.size_f32());
                rect.min += *offset;
                rect.max += *offset;
                if sprite.rect != Some(rect) {
                    sprite.rect = Some(rect);
                }
            }
            Part::Frame | Part::Sluice => {}
        }
    }
    if lab.active() && lab.visible {
        let me = if lab.shared {
            actors.local_seat
        } else {
            Some(SeatId(0))
        };
        let player = me.and_then(|seat| actors.artificers.iter().find(|w| w.seat == Some(seat)));
        lab.state.player = player.map(|w| w.id);
        lab.state.feet = player.map(|w| (w.pos.x, w.pos.y + 6));
        lab.state.nearest = player.and_then(|w| nearest(w.pos.x, w.pos.y)).map(|s| s.id);
        lab.state.dummy = actors
            .artificers
            .iter()
            .any(|w| w.seat.is_none() && w.hp > 0);
        lab.state.moved |= player.is_some_and(|w| (w.pos.x - i32::from(SPAWN)).abs() > 8);
        let casts = clock
            .frame_events
            .iter()
            .filter(|e| matches!(e, sim::SimEvent::Cast { .. }))
            .count();
        lab.state.casts = lab.state.casts.wrapping_add(casts as u64);
    }
    let right = lab.active() && !lab.frozen() && {
        let feet = lab.state.feet.map(|(x, _)| x);
        lab.door
            .passes(feet, input.buttons & sim::buttons::RIGHT != 0)
    };
    let left = lab.practice
        && actors.local_seat.is_some()
        && actors.artificers.iter().any(|a| {
            a.seat == actors.local_seat && a.alive && a.pos.x <= 17 && (a.pos.y - 165).abs() < 24
        })
        && input.buttons & sim::buttons::LEFT != 0;
    if !right && !left {
        lab.arrived = false;
    }
    core::with(|c| {
        c.hub = lab.state;
        let m = &c.shell.model;
        if lab.arrived || !m.modals().is_empty() || m.pending().is_some() || m.feedback_active() {
            return;
        }
        // Walking uses the existing direct Practice shortcut. A click on
        // the Practice button is only valid when the Simulator is open.
        let action = match m.screen() {
            Screen::Title if right => ui::UiAction::Key("KeyL".into()),
            Screen::Match { sandbox: true } if left => {
                ui::UiAction::Click(ui::ids::BTN_PRACTICE_RETURN_LAB.id())
            }
            _ => return,
        };
        lab.arrived = true;
        if left {
            // A shared room is asked for this spot too (`spawn_at`).
            lab.state.feet = Some((INSIDE_DOOR.0.into(), INSIDE_DOOR.1.into()));
            lab.through_door = true;
            lab.door.shut();
        }
        c.act(action);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{Act, SandboxOp};
    #[test]
    fn lab_keeps_movement_but_swallows_casts_and_swift() {
        for act in [Act::Swift { power: 100 }, Act::Cast { slot: 0, power: 99 }] {
            let walked = Lab::walking(TickInput {
                buttons: sim::buttons::RIGHT | sim::buttons::CHARGE,
                act: Some(act),
                ..default()
            });
            assert_eq!(walked.buttons, sim::buttons::RIGHT);
            assert!(walked.act.is_none());
        }
    }
    #[test]
    fn a_solo_fall_respawns_and_repeated_dummy_kos_reclaim_their_slot() {
        let data = GameData::load().unwrap();
        let mut room = map(&data);
        // Open two temporary holes under the real starting positions.
        for row in room.cells.chunks_exact_mut(art::W) {
            for x in [SPAWN, DUMMY.0] {
                let x = usize::from(x);
                row[x - 16..=x + 16].fill(sim::MatId::AIR);
            }
        }
        let WorldSource::Sim { mut sim, .. } =
            sandbox(&data, &room, data.tables.default_spellbook.clone()).unwrap()
        else {
            unreachable!()
        };
        assert!(sim.is_open_sandbox());
        assert_eq!(sim.needs(), sim::Needs::All);
        let mut events = Vec::new();
        for _ in 0..18 {
            {
                sim.tick(
                    TickInput {
                        act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                            x: DUMMY.0,
                            y: DUMMY.1,
                        })),
                        ..default()
                    },
                    &mut events,
                );
            }
            assert_eq!(sim.artificers().len(), 2);
            for _ in 0..90 {
                sim.tick(TickInput::default(), &mut events);
                if sim.artificers().len() == 1 {
                    break;
                }
            }
            assert_eq!(sim.artificers().len(), 1);
        }
        assert!(events.iter().any(|e| matches!(
            e,
            sim::SimEvent::RingOut {
                artificer: sim::ArtificerId(0),
                ..
            }
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            sim::SimEvent::Respawned {
                artificer: sim::ArtificerId(0),
                ..
            }
        )));
        let me = sim.artificers()[0];
        assert!(me.alive && me.hp > 0 && me.seat == Some(SeatId(0)));
        sim.tick(
            TickInput {
                act: Some(Act::Cast { slot: 0, power: 60 }),
                ..default()
            },
            &mut events,
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, sim::SimEvent::Cast { .. }))
        );
    }

    /// Out of Practice you stand inside the door you went in by, with room to walk off. A held
    /// Right only takes you back in after you let go of it.
    #[test]
    fn walking_out_of_practice_lands_inside_the_door_and_stays_there() {
        let data = GameData::load().unwrap();
        let room = map(&data);
        let book = data.tables.default_spellbook.clone();
        let start = |level: &content::LevelData| {
            let WorldSource::Sim { sim, .. } = sandbox(&data, level, book.clone()).unwrap() else {
                unreachable!()
            };
            sim
        };
        let feet = |s: &Sim| (s.artificers()[0].pos.x, s.artificers()[0].pos.y + 6);
        assert_eq!(feet(&start(&room)).0, i32::from(SPAWN), "the usual start");

        let mut sim = start(&by_the_door(&room));
        assert_eq!(feet(&sim), (474, 235));
        assert!(feet(&sim).0 < DOOR);
        let mut door = Door::default();
        door.shut();
        let mut events = Vec::new();
        let mut walk = |sim: &mut Sim, door: &mut Door, buttons: u8, frames: u32| {
            let mut through = false;
            for _ in 0..frames {
                sim.tick(
                    TickInput {
                        buttons,
                        ..default()
                    },
                    &mut events,
                );
                through |= door.passes(Some(feet(sim).0), buttons & sim::buttons::RIGHT != 0);
            }
            through
        };
        // Joining a room blanks the held keys for a frame or two.
        assert!(!walk(&mut sim, &mut door, 0, 2));
        assert!(!walk(&mut sim, &mut door, sim::buttons::RIGHT, 120));
        assert!(
            feet(&sim).0 >= DOOR,
            "still held, and standing in the doorway"
        );
        assert!(!walk(&mut sim, &mut door, sim::buttons::LEFT, 30));
        assert!(feet(&sim).0 < DOOR);
        assert!(walk(&mut sim, &mut door, sim::buttons::RIGHT, 120));
        // Nobody walks through before they have a body in the room.
        assert!(!Door::default().passes(None, true));
    }

    #[test]
    fn floor_and_six_spawns_are_valid_in_a_shared_epoch() {
        let data = GameData::load().unwrap();
        let room = map(&data);
        assert_eq!(room.meta.spawns.len(), 6);
        assert!(room.validate(&data.tables).ok());
        assert!(room.fits_open_session());
        assert_eq!(
            content::LevelData::from_blob(&room.to_blob().unwrap()).unwrap(),
            room
        );
        for x in 0..art::W {
            assert_eq!(room.cells[236 * art::W + x], data.mat("Bedrock"));
        }
        let source = sandbox(&data, &room, data.tables.default_spellbook.clone()).unwrap();
        let actors = source.artificers();
        assert!(!actors.iter().any(|w| w.seat.is_none()));
        let me = actors.iter().find(|w| w.seat == Some(SeatId(0))).unwrap();
        assert_eq!(nearest(me.pos.x, me.pos.y).unwrap().id, "simulator");
        assert!(nearest(232, 160).is_none());
    }

    fn check_sky_geometry(
        r: Rect,
        tf: Vec2,
        off: i32,
        open: (f32, f32),
    ) -> Result<(), &'static str> {
        let e = 1e-3;
        if tf.y.abs() > e || r.min.y.abs() > e || (r.max.y - HEIGHT).abs() > e {
            return Err("vertical drift");
        }
        let half = r.width() * 0.5;
        let (l, ri) = (tf.x - half + WIDTH * 0.5, tf.x + half + WIDTH * 0.5);
        if l < -e || ri > WIDTH + e {
            return Err("sky protrudes outside Lab");
        }
        if l > open.0 + e || ri < open.1 - e {
            return Err("open window or doorway column uncovered");
        }
        let f = off as f32;
        if (l - r.min.x - f).abs() > e || (ri - r.max.x - f).abs() > e {
            return Err("crop and position disagree");
        }
        Ok(())
    }

    #[test]
    fn lab_parallax_geometry_holds_across_walk_reversals_and_rejects_2px_shift() {
        let (arch, floor) = (art::architecture(), art::foundation());
        let (mut lo, mut hi) = (art::W, 0);
        for i in 0..art::W * art::H {
            if arch[i * 4 + 3] < 255 && floor[i * 4 + 3] < 255 {
                lo = lo.min(i % art::W);
                hi = hi.max(i % art::W + 1);
            }
        }
        assert!(lo < hi);
        let open_x = (lo as f32, hi as f32);

        let lab = Lab {
            level: ui::docs::LevelDoc::empty().to_level_data(),
            sand: sim::MatId(0),
            state: Status {
                active: true,
                lab_loaded: true,
                ..default()
            },
            practice_target: default(),
            skin: None,
            shared: false,
            shared_skins: Vec::new(),
            art_revision: 0,
            skin_doc: None,
            last_request: 0,
            practice: false,
            arrived: false,
            through_door: false,
            door: Door::default(),
            frozen: false,
            visible: true,
            ui_only: false,
        };
        let mut app = App::new();
        app.insert_resource(crate::config::Config::defaults())
            .insert_resource(Time::<Real>::default())
            .insert_resource(Actors::default())
            .insert_resource(crate::input::LocalInput::default())
            .insert_resource(SimClock::default())
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<CellMaterial>>()
            .insert_resource(lab)
            .add_systems(Startup, decorate)
            .add_systems(Update, present);
        app.update();

        // Walk left to west wall (+5), reverse right to east doorway (-5), reverse left (+2),
        // and reverse back to spawn (0).
        let (mut seen, mut rev, mut last_off, mut last_dir) = (0u16, 0usize, 0i32, 0i32);
        let mut x = i32::from(SPAWN);
        for (step, stop) in [(-2, 12), (2, 470), (-2, 145), (2, i32::from(SPAWN))] {
            while (step < 0 && x >= stop) || (step > 0 && x <= stop) {
                let off = ((f32::from(SPAWN) - x as f32) * 0.025)
                    .round()
                    .clamp(-5., 5.) as i32;
                app.world_mut().resource_mut::<Lab>().state.feet = Some((x, 235));
                app.update();

                let (mut saw_sky, mut frames) = (false, 0usize);
                let mut q = app
                    .world_mut()
                    .query::<(&Part, &Visibility, &Sprite, &Transform)>();
                for (part, vis, sp, tf) in q.iter(app.world()) {
                    let pos = tf.translation.truncate();
                    if matches!(part, Part::Sky) {
                        assert_eq!(*vis, Visibility::Visible);
                        check_sky_geometry(sp.rect.unwrap(), pos, off, open_x)
                            .unwrap_or_else(|e| panic!("x={x} offset={off}: {e}"));
                        saw_sky = true;
                    } else if matches!(part, Part::Frame) {
                        assert_eq!(
                            (*vis, sp.rect, pos),
                            (Visibility::Visible, None, Vec2::ZERO)
                        );
                        frames += 1;
                    }
                }
                assert!(saw_sky && frames == 2);
                let dir = (off - last_off).signum();
                if dir != 0 {
                    rev += usize::from(last_dir != 0 && dir != last_dir);
                    last_dir = dir;
                }
                last_off = off;
                seen |= 1 << (off + 5);
                x += step;
            }
        }
        assert!(
            seen == (1 << 11) - 1 && rev >= 2,
            "seen={seen:#b} rev={rev}"
        );

        // Counter-check: a ±2 px shift in transform or crop fails check_sky_geometry.
        for off in [-5i32, 0, 5] {
            let f = off as f32;
            let l = (-f).max(0.);
            let rect = Rect::new(l, 0., l + WIDTH - f.abs(), HEIGHT);
            let tf = Vec2::new(f * 0.5, 0.);
            check_sky_geometry(rect, tf, off, open_x).expect("unshifted passes");
            for s in [-2.0f32, 2.0] {
                assert!(check_sky_geometry(rect, tf + Vec2::X * s, off, open_x).is_err());
                let lo_r = (rect.min.x + s).clamp(0., WIDTH - 1.);
                let bad = Rect::new(lo_r, 0., (rect.max.x + s).clamp(1., WIDTH), HEIGHT);
                assert!(bad == rect || check_sky_geometry(bad, tf, off, open_x).is_err());
            }
        }
    }
}

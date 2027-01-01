//! A local, walkable workshop on the regular Sandbox simulation. Interactions
//! live in the UI, so a shortcut still works if a device loses the world pass.
mod art;
mod names;
pub(crate) use names::short as short_name;
#[cfg(target_arch = "wasm32")]
mod picture;
mod presence;
pub(crate) mod shared;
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
                    tf.translation.x = offset * 0.5 + 2.0;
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

    /// Sentinel clear colour used to detect any sky spill outside the Lab or bare clip gaps inside
    /// windows / doorway openings.
    const SENTINEL_BG: [u8; 4] = [0xFE, 0x01, 0xFE, 0xFF];

    #[derive(Clone, Copy, Debug)]
    struct SkyPlacement {
        rect: Rect,
        tx: f32,
        ty: f32,
    }

    struct LabArt {
        sky: Vec<u8>,
        arch: Vec<u8>,
        floor: Vec<u8>,
        /// True for every Lab cell inside one of the four animated station sprite bounding boxes.
        station_mask: Vec<bool>,
    }

    impl LabArt {
        fn build() -> Self {
            let mut station_mask = vec![false; art::W * art::H];
            for s in STATIONS {
                let (w, h, _) = art::station(s.id, 0);
                let x0 = (s.x - (w as i32) / 2).max(0) as usize;
                let x1 = (s.x + (w as i32 + 1) / 2).min(art::W as i32) as usize;
                let y0 = (STAGE as i32 - h as i32).max(0) as usize;
                let y1 = (STAGE as i32).min(art::H as i32) as usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        station_mask[y * art::W + x] = true;
                    }
                }
            }
            Self {
                sky: art::backdrop(),
                arch: art::architecture(),
                floor: art::foundation(),
                station_mask,
            }
        }
    }

    fn blend_over(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
        let a = u32::from(src[3]);
        if a == 0 {
            return dst;
        }
        if a == 255 {
            return src;
        }
        let inv = 255 - a;
        [
            ((u32::from(src[0]) * a + u32::from(dst[0]) * inv + 127) / 255) as u8,
            ((u32::from(src[1]) * a + u32::from(dst[1]) * inv + 127) / 255) as u8,
            ((u32::from(src[2]) * a + u32::from(dst[2]) * inv + 127) / 255) as u8,
            255,
        ]
    }

    /// Cell-resolution framebuffer size produced by `camera::place_world` for the Lab at `view`.
    fn lab_world_target_size(view: Vec2) -> UVec2 {
        let ppc = fit(view).max(0.01);
        let even = |v: f32| ((v.ceil() as u32 + 2).div_ceil(2) * 2).max(2);
        UVec2::new(even(view.x / ppc), even(view.y / ppc))
    }

    /// Software composite of the Lab's static + sky layers into the `WorldCamera` cell target
    /// (`cam` at `Vec2::ZERO`, `target` even × even), returning RGBA8 pixels (top row first).
    fn composite_lab_target(art: &LabArt, sky: SkyPlacement, target: UVec2) -> Vec<u8> {
        let tw = target.x as usize;
        let th = target.y as usize;
        let mut out = vec![0u8; tw * th * 4];
        for px in out.chunks_exact_mut(4) {
            px.copy_from_slice(&SENTINEL_BG);
        }

        // Bevy `Sprite` centered at `(sky.tx, sky.ty)` with size `sky.rect.size()`.
        let sky_w = sky.rect.width();
        let sky_h = sky.rect.height();
        let sky_min_x = sky.tx - sky_w * 0.5;
        let sky_max_x = sky.tx + sky_w * 0.5;
        let sky_min_y = sky.ty - sky_h * 0.5;
        let sky_max_y = sky.ty + sky_h * 0.5;

        let half_tw = tw as f32 * 0.5;
        let half_th = th as f32 * 0.5;

        for row in 0..th {
            // World Y runs upward: top row (`row = 0`) has center `half_th - 0.5`.
            let wy = half_th - (row as f32 + 0.5);
            for col in 0..tw {
                let wx = (col as f32 + 0.5) - half_tw;
                let mut dst = SENTINEL_BG;

                // Layer 1: `Part::Sky` (z = -5).
                if wx >= sky_min_x && wx < sky_max_x && wy >= sky_min_y && wy < sky_max_y {
                    let u = (sky.rect.min.x + (wx - sky_min_x)).floor() as i32;
                    let v = (sky.rect.min.y + (sky_max_y - wy)).floor() as i32;
                    if (0..art::W as i32).contains(&u) && (0..art::H as i32).contains(&v) {
                        let i = (v as usize * art::W + u as usize) * 4;
                        dst = [art.sky[i], art.sky[i + 1], art.sky[i + 2], art.sky[i + 3]];
                    }
                }

                // Layers 2 & 3: stationary `Part::Frame` (`architecture` z = -4, `foundation` z = 1).
                let lx = (wx + WIDTH * 0.5).floor() as i32;
                let ly = (HEIGHT * 0.5 - wy).floor() as i32;
                if (0..art::W as i32).contains(&lx) && (0..art::H as i32).contains(&ly) {
                    let i = (ly as usize * art::W + lx as usize) * 4;
                    let arch = [
                        art.arch[i],
                        art.arch[i + 1],
                        art.arch[i + 2],
                        art.arch[i + 3],
                    ];
                    let floor = [
                        art.floor[i],
                        art.floor[i + 1],
                        art.floor[i + 2],
                        art.floor[i + 3],
                    ];
                    dst = blend_over(dst, arch);
                    dst = blend_over(dst, floor);
                }

                let o = (row * tw + col) * 4;
                out[o..o + 4].copy_from_slice(&dst);
            }
        }
        out
    }

    /// Validates one rendered Lab frame against the idle (`offset = 0`) reference across one
    /// viewport: sky stays inside the Lab, covers every window opening, shifts by the expected
    /// integer cell offset, and leaves every stationary non-station pixel aligned.
    fn validate_lab_parallax_frame(
        art: &LabArt,
        sky: SkyPlacement,
        expected_offset: i32,
        idle_fb: &[u8],
        view: Vec2,
        safe_area: crate::shell::SafeAreaInsets,
    ) -> Result<usize, String> {
        let target = lab_world_target_size(view);
        let tw = target.x as usize;
        let th = target.y as usize;
        let ppc = fit(view);

        // Screen-space projection of the Lab and the sky sprite (with insets verified separately).
        let lab_screen_left = view.x * 0.5 - WIDTH * 0.5 * ppc;
        let lab_screen_right = view.x * 0.5 + WIDTH * 0.5 * ppc;
        let sky_world_left = sky.tx - sky.rect.width() * 0.5;
        let sky_world_right = sky.tx + sky.rect.width() * 0.5;
        let sky_screen_left = view.x * 0.5 + sky_world_left * ppc;
        let sky_screen_right = view.x * 0.5 + sky_world_right * ppc;
        if sky_screen_left < lab_screen_left - 1e-3 || sky_screen_right > lab_screen_right + 1e-3 {
            return Err(format!(
                "sky protrudes outside Lab at {}x{} (insets {:?}): sky_x=[{:.2}, {:.2}] lab_x=[{:.2}, {:.2}]",
                view.x,
                view.y,
                safe_area,
                sky_screen_left,
                sky_screen_right,
                lab_screen_left,
                lab_screen_right
            ));
        }
        // On phone viewports with side insets, confirm the Lab stays centered and insets don't
        // clip the Lab or shift its margins asymmetrically.
        if safe_area.left > 0.0 || safe_area.right > 0.0 {
            let margin_left = lab_screen_left;
            let margin_right = view.x - lab_screen_right;
            if (margin_left - margin_right).abs() > 1e-3 {
                return Err(format!(
                    "asymmetric Lab margins at {}x{}: left={margin_left:.2} right={margin_right:.2}",
                    view.x, view.y
                ));
            }
        }

        let fb = composite_lab_target(art, sky, target);
        let half_tw = tw as i32 / 2;
        let half_th = th as i32 / 2;
        let lab_col0 = half_tw - (art::W as i32 / 2);
        let lab_row0 = half_th - (art::H as i32 / 2);

        let mut window_changed = 0usize;
        for row in 0..th {
            for col in 0..tw {
                let o = (row * tw + col) * 4;
                let got = [fb[o], fb[o + 1], fb[o + 2], fb[o + 3]];
                let idle = [idle_fb[o], idle_fb[o + 1], idle_fb[o + 2], idle_fb[o + 3]];

                let lx = col as i32 - lab_col0;
                let ly = row as i32 - lab_row0;
                let in_lab = (0..art::W as i32).contains(&lx) && (0..art::H as i32).contains(&ly);

                if !in_lab {
                    // Outside the Lab: moving sky must never spill into letterbox margins.
                    if got != SENTINEL_BG {
                        return Err(format!(
                            "moving layer spilled outside Lab at {}x{} target ({col},{row}) lab ({lx},{ly}): got={got:?}",
                            view.x, view.y
                        ));
                    }
                    continue;
                }

                let lx_u = lx as usize;
                let ly_u = ly as usize;
                if art.station_mask[ly_u * art::W + lx_u] {
                    // Exclude animated station pixels.
                    continue;
                }

                let i = (ly_u * art::W + lx_u) * 4;
                let arch_a = art.arch[i + 3];
                let floor_a = art.floor[i + 3];
                let opaque_static = arch_a == 255 || floor_a == 255;

                if opaque_static {
                    // Stationary masonry, arches, and edges must match the idle frame pixel-for-pixel.
                    if got != idle {
                        return Err(format!(
                            "stationary edge moved at ({lx},{ly}) offset={expected_offset}: got={got:?} idle={idle:?}"
                        ));
                    }
                } else {
                    // Open window / doorway pixel: sky must cover it completely (never sentinel).
                    if got == SENTINEL_BG {
                        return Err(format!(
                            "uncovered window pixel at ({lx},{ly}) offset={expected_offset} (sky rect={:?} tx={})",
                            sky.rect, sky.tx
                        ));
                    }
                    // Verify the exact expected shifted backdrop pixel under architecture alpha.
                    let src_x = lx - expected_offset;
                    if !(0..art::W as i32).contains(&src_x) {
                        return Err(format!(
                            "window pixel ({lx},{ly}) maps outside backdrop at offset={expected_offset}"
                        ));
                    }
                    let si = (ly_u * art::W + src_x as usize) * 4;
                    let expected_sky = [
                        art.sky[si],
                        art.sky[si + 1],
                        art.sky[si + 2],
                        art.sky[si + 3],
                    ];
                    let arch = [art.arch[i], art.arch[i + 1], art.arch[i + 2], arch_a];
                    let floor = [art.floor[i], art.floor[i + 1], art.floor[i + 2], floor_a];
                    let expected = blend_over(blend_over(expected_sky, arch), floor);
                    if got != expected {
                        return Err(format!(
                            "sky pixel mismatch at ({lx},{ly}) offset={expected_offset}: got={got:?} expected={expected:?}"
                        ));
                    }
                    if got != idle {
                        window_changed += 1;
                    }
                }
            }
        }
        Ok(window_changed)
    }

    fn parallax_test_app(data: &GameData) -> App {
        let mut app = App::new();
        let level = map(data);
        let mut lab = Lab {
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
            visible: true,
            ui_only: false,
        };
        lab.state.active = true;
        lab.state.lab_loaded = true;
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
        app
    }

    #[test]
    fn lab_parallax_covers_windows_stays_inside_lab_and_keeps_edges_across_viewports() {
        let data = GameData::load().unwrap();
        let art = LabArt::build();
        let room = map(&data);
        let mut source = sandbox(&data, &room, data.tables.default_spellbook.clone()).unwrap();
        let mut app = parallax_test_app(&data);

        let viewports = [
            (
                Vec2::new(1280., 720.),
                crate::shell::SafeAreaInsets::default(),
            ),
            (
                Vec2::new(844., 390.),
                crate::shell::SafeAreaInsets::default(),
            ),
            (
                Vec2::new(800., 360.),
                crate::shell::SafeAreaInsets {
                    top: 0.,
                    right: 44.,
                    bottom: 16.,
                    left: 44.,
                },
            ),
        ];

        // Idle reference frames (offset = 0) for each viewport.
        let idle_sky = SkyPlacement {
            rect: Rect::new(0., 0., WIDTH, HEIGHT),
            tx: 0.,
            ty: 0.,
        };
        let idle_fbs: Vec<Vec<u8>> = viewports
            .iter()
            .map(|(v, _)| composite_lab_target(&art, idle_sky, lab_world_target_size(*v)))
            .collect();

        // Prime initial frame at spawn (offset = 0).
        app.world_mut().resource_mut::<Actors>().artificers = source.artificers();
        app.update();
        app.update();

        let mut seen_offsets = std::collections::BTreeSet::new();
        let mut reversals = 0usize;
        let mut last_offset = 0i32;
        let mut last_dir = 0i32;
        let mut frames_checked = 0usize;
        let mut events = Vec::new();

        // Walk script: left to west wall (offset +5) -> reverse right to east doorway (offset -5)
        // -> reverse left back across spawn (offset +2) -> reverse right back to spawn (offset 0).
        let legs: [(u8, Box<dyn Fn(i32) -> bool>); 4] = [
            (sim::buttons::LEFT, Box::new(|x| x <= 14)),
            (sim::buttons::RIGHT, Box::new(|x| x >= 470)),
            (sim::buttons::LEFT, Box::new(|x| x <= 145)),
            (sim::buttons::RIGHT, Box::new(|x| x >= i32::from(SPAWN))),
        ];

        for (buttons, done) in legs {
            for _ in 0..240 {
                let prev_feet = app.world().resource::<Lab>().state.feet;
                let expected_offset = prev_feet.map_or(0, |(x, _)| {
                    ((f32::from(SPAWN) - x as f32) * 0.025)
                        .round()
                        .clamp(-5., 5.) as i32
                });

                {
                    let WorldSource::Sim { sim, .. } = &mut source else {
                        unreachable!()
                    };
                    sim.tick(
                        TickInput {
                            buttons,
                            ..default()
                        },
                        &mut events,
                    );
                }
                app.world_mut().resource_mut::<Actors>().artificers = source.artificers();
                app.update();

                // Inspect the live `Part::Sky`, `Part::Frame`, and `Part::Beyond` components
                // written by `present`.
                let mut sky_state = None;
                let mut q = app
                    .world_mut()
                    .query::<(&Part, &Visibility, &Sprite, &Transform)>();
                for (part, vis, sprite, tf) in q.iter(app.world()) {
                    match part {
                        Part::Sky => {
                            assert_eq!(*vis, Visibility::Visible);
                            sky_state = Some(SkyPlacement {
                                rect: sprite.rect.expect("Part::Sky sets sprite.rect"),
                                tx: tf.translation.x,
                                ty: tf.translation.y,
                            });
                        }
                        Part::Frame => {
                            assert_eq!(*vis, Visibility::Visible);
                            assert_eq!(sprite.rect, None, "stationary frame must never crop");
                            assert_eq!(
                                tf.translation.truncate(),
                                Vec2::ZERO,
                                "stationary frame must never translate"
                            );
                        }
                        Part::Beyond(_) => {
                            let [left, right, top, bottom] = sluice::DOORWAY.map(|v| v as f32);
                            let size = sprite.custom_size.expect("Beyond custom_size");
                            let min_x = tf.translation.x - size.x * 0.5 + WIDTH * 0.5;
                            let max_x = tf.translation.x + size.x * 0.5 + WIDTH * 0.5;
                            let min_y = HEIGHT * 0.5 - (tf.translation.y + size.y * 0.5);
                            let max_y = HEIGHT * 0.5 - (tf.translation.y - size.y * 0.5);
                            assert!(
                                (min_x - left).abs() < 1e-3
                                    && (max_x - right).abs() < 1e-3
                                    && (min_y - top).abs() < 1e-3
                                    && (max_y - bottom).abs() < 1e-3,
                                "doorway view shifted outside DOORWAY"
                            );
                        }
                        _ => {}
                    }
                }
                let sky = sky_state.expect("Part::Sky spawned");
                assert_eq!(sky.ty, 0.0, "sky must never drift vertically");

                let dir = (expected_offset - last_offset).signum();
                if dir != 0 && last_dir != 0 && dir != last_dir {
                    reversals += 1;
                }
                if dir != 0 {
                    last_dir = dir;
                }
                last_offset = expected_offset;
                let first_time = seen_offsets.insert(expected_offset);
                frames_checked += 1;

                // Validate every frame on desktop (`1280×720`) and every newly-reached or extreme
                // offset across all three viewports (`1280×720`, `844×390`, `800×360` with insets).
                let check_all = first_time || expected_offset.abs() == 5 || expected_offset == 0;
                for (idx, &(view, safe)) in viewports.iter().enumerate() {
                    if idx > 0 && !check_all {
                        continue;
                    }
                    let changed = validate_lab_parallax_frame(
                        &art,
                        sky,
                        expected_offset,
                        &idle_fbs[idx],
                        view,
                        safe,
                    )
                    .unwrap_or_else(|e| panic!("frame {frames_checked}: {e}"));
                    if expected_offset == 0 {
                        assert_eq!(
                            changed, 0,
                            "returning to offset 0 must match idle frame bit-for-bit"
                        );
                    } else {
                        assert!(
                            changed > 1_000,
                            "expected visible sky motion inside windows at offset {expected_offset}, got {changed} changed pixels"
                        );
                    }
                }

                let cur_x = app
                    .world()
                    .resource::<Lab>()
                    .state
                    .feet
                    .expect("player feet")
                    .0;
                if done(cur_x) {
                    break;
                }
            }
        }

        // Must have traversed the entire [-5, +5] range in both directions with multiple reversals.
        for o in -5..=5 {
            assert!(
                seen_offsets.contains(&o),
                "walk never reached parallax offset {o}: saw {seen_offsets:?}"
            );
        }
        assert!(
            reversals >= 2,
            "walk must test direction reversals, saw {reversals}"
        );
    }

    #[test]
    fn lab_parallax_validator_fails_on_a_two_pixel_layer_shift() {
        let art = LabArt::build();
        let view = Vec2::new(800., 360.);
        let safe = crate::shell::SafeAreaInsets {
            top: 0.,
            right: 44.,
            bottom: 16.,
            left: 44.,
        };
        let idle_sky = SkyPlacement {
            rect: Rect::new(0., 0., WIDTH, HEIGHT),
            tx: 0.,
            ty: 0.,
        };
        let idle_fb = composite_lab_target(&art, idle_sky, lab_world_target_size(view));

        for offset in [-5i32, 0, 5] {
            let f = offset as f32;
            let left = (-f).max(0.);
            let rect = Rect::new(left, 0., left + WIDTH - f.abs(), HEIGHT);
            let good = SkyPlacement {
                rect,
                tx: f * 0.5,
                ty: 0.,
            };
            validate_lab_parallax_frame(&art, good, offset, &idle_fb, view, safe)
                .expect("unshifted sky passes");

            // Shifting the sky layer by ±2 pixels in transform OR crop rect must fail.
            for shift in [-2.0f32, 2.0] {
                let shifted_tx = SkyPlacement {
                    tx: good.tx + shift,
                    ..good
                };
                assert!(
                    validate_lab_parallax_frame(&art, shifted_tx, offset, &idle_fb, view, safe)
                        .is_err(),
                    "validator missed {shift}px transform shift at offset {offset}"
                );
                let shifted_rect = SkyPlacement {
                    rect: Rect::new(
                        (good.rect.min.x + shift).clamp(0., WIDTH - 1.),
                        0.,
                        (good.rect.max.x + shift).clamp(1., WIDTH),
                        HEIGHT,
                    ),
                    ..good
                };
                if shifted_rect.rect != good.rect {
                    assert!(
                        validate_lab_parallax_frame(
                            &art,
                            shifted_rect,
                            offset,
                            &idle_fb,
                            view,
                            safe
                        )
                        .is_err(),
                        "validator missed {shift}px crop shift at offset {offset}"
                    );
                }
            }
        }
    }
}

//! A local, walkable workshop on the regular Sandbox simulation. Interactions
//! live in the UI, so a shortcut still works if a device loses the world pass.
mod art;
mod presence;
pub(crate) mod shared;

use crate::game::{Actors, GameSet, SimClock};
use crate::scene::{GameData, Scene, WorldSource};
use crate::ui_view::core;
use crate::world_render::CellMaterial;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use sim::{
    Act, MatchConfig, MatchInit, MatchMode, SandboxOp, SeatId, SeatInit, Sim, Spellbook, TeamId,
    TickInput, TombstoneMask,
};
use ui::model::Screen;

pub const WIDTH: f32 = art::W as f32;
pub const HEIGHT: f32 = art::H as f32;
const DUMMY: (u16, u16) = (458, 240);
const SPAWN: u16 = 232;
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
    let sand = data.mat("Sand").0;
    let rock = data.mat("Stone").0;
    let crystal = data.mat("Crystal").0;
    for y in 0..doc.h {
        for x in 0..doc.w {
            let base = if x < 420 { 236 } else { 254 };
            let mat = if y >= base || x < 2 || x >= doc.w - 2 {
                bed
            } else if x >= 420 && y >= 242 {
                sand
            } else if (425..=433).contains(&x) || (490..=496).contains(&x) {
                if y == 227 {
                    crystal
                } else if y > 227 {
                    rock
                } else {
                    0
                }
            } else {
                0
            };
            if mat != 0 {
                doc.set(x, y, mat);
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
    let mut sim = Sim::new_open_sandbox(data.tables.clone(), &init)
        .map_err(|e| format!("Workshop: {e:?}"))?;
    let mut records = Vec::new();
    for op in [
        SandboxOp::NoCooldowns(true),
        SandboxOp::SpawnDummy {
            x: DUMMY.0,
            y: DUMMY.1,
        },
    ] {
        sim.tick(
            TickInput {
                act: Some(Act::Sandbox(op)),
                ..default()
            },
            &mut records,
        );
    }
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
    pub moved: bool,
    pub dummy: bool,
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
            "moved_from_spawn":self.moved,"dummy_alive":self.dummy,
            "resets":self.resets,"casts":self.casts,
        })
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
    dummy_wait: u32,
    shared_dummy_at: Option<u32>,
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
                match sandbox(data, &self.level, book.clone()) {
                    Ok(next) => {
                        *source = next;
                        self.skin = skin.match_skin();
                        self.art_revision = self.art_revision.wrapping_add(1);
                        self.skin_doc = Some(skin.clone());
                        self.state.lab_loaded = true;
                        self.visible = true;
                        self.state.resets = self.state.resets.wrapping_add(1);
                        self.state.moved = false;
                        self.dummy_wait = 0;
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

    pub fn tick(&mut self, input: &mut TickInput) {
        if !self.state.dummy {
            self.dummy_wait = self.dummy_wait.saturating_add(1);
            if self.dummy_wait >= 90 && input.act.is_none() {
                input.act = Some(Act::Sandbox(SandboxOp::SpawnDummy {
                    x: DUMMY.0,
                    y: DUMMY.1,
                }));
                self.dummy_wait = 0;
            }
        } else {
            self.dummy_wait = 0;
        }
    }
}

#[derive(Component)]
enum Part {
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
            dummy_wait: 0,
            shared_dummy_at: None,
            frozen: false,
            visible: false,
            ui_only: cfg.lab_ui_only,
        })
        .add_systems(Startup, (decorate, presence::spawn))
        .add_systems(Update, presence::animate.after(present))
        .add_systems(
            Update,
            present.after(GameSet::Actors).before(GameSet::Sprites),
        );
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
    time: Res<Time<Real>>,
    actors: Res<Actors>,
    clock: Res<SimClock>,
    mut lab: ResMut<Lab>,
    mut parts: Query<(&Part, &mut Visibility, &mut Sprite, &mut Transform)>,
    board: Query<&MeshMaterial2d<CellMaterial>>,
    mut materials: ResMut<Assets<CellMaterial>>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let on = lab.visible;
    if let Ok(handle) = board.single()
        && let Some(m) = materials.get(&handle.0)
        && (m.params.misc.w > 0.) != on
        && let Some(mut m) = materials.get_mut(&handle.0)
    {
        m.params.misc.w = if on { f32::from(lab.sand.0) } else { 0. };
    }
    for (part, mut visibility, mut sprite, mut tf) in &mut parts {
        if !on {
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
                if tf.translation.x != offset {
                    tf.translation.x = offset;
                }
            }
            Part::Frame => {}
        }
    }
    if lab.active() && lab.visible {
        let me = if lab.shared {
            actors.local_seat
        } else {
            Some(SeatId(0))
        };
        let player = me.and_then(|seat| actors.artificers.iter().find(|w| w.seat == Some(seat)));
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
    core::with(|c| c.hub = lab.state);
}

#[cfg(test)]
mod tests {
    use super::*;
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
        for cycle in 0..18 {
            if cycle > 0 {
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
        for x in 0..420 {
            assert_eq!(room.cells[236 * art::W + x], data.mat("Bedrock"));
        }
        let source = sandbox(&data, &room, data.tables.default_spellbook.clone()).unwrap();
        let actors = source.artificers();
        assert!(actors.iter().any(|w| w.seat.is_none()));
        let me = actors.iter().find(|w| w.seat == Some(SeatId(0))).unwrap();
        assert_eq!(nearest(me.pos.x, me.pos.y).unwrap().id, "simulator");
        assert!(nearest(232, 160).is_none());
    }
}

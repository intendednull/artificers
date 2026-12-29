//! The client app shell around the world: content, the world source, the 60 Hz sim clock and
//! the per-frame actor views that sprites, camera and input read (tech §2.8).
//!
//! Frame order in `Update` ([`GameSet`]): input → tick → actors → camera → sprites.
//!
//! **Stand-in artificers.** Until A2 fills `Sim::artificers()`, a sim scene with no artificers shows
//! client-only stand-ins on the level's spawn pedestals (Tab cycles the active one) so camera,
//! aim and sprites have something to follow. They never reach the sim; delete
//! [`stand_ins`] once A2 lands.

use std::collections::BTreeMap;

use bevy::platform::time::Instant;
use bevy::prelude::*;
use sim::view::{BodyKind, Facing};
use sim::{
    ArtificerId, ArtificerView, BodyId, BodyView, Needs, Px, SeatId, SimEvent, Spellbook, Tables,
    TeamId, TurnView,
};

use crate::config::Config;
use crate::elements::{self, ElementColors, ProjectileShape};
use crate::input::LocalInput;
use crate::palette::{WorldParams, hex_color};
use crate::scene::{GameData, WorldSource};
use crate::world_render::{CellFeed, CellMaterial, CellTexture};

/// Sim rate (tech §2.6).
pub const TICK_HZ: f32 = 60.0;
/// Catch-up cap per frame and its time slice (tech §2.8).
const MAX_TICKS_PER_FRAME: u32 = 8;
/// Hard per-frame tick ceiling when local `?timescale=` fast-forward is enabled.
const MAX_FAST_FORWARD_TICKS_PER_FRAME: u32 = 64;
const TICK_SLICE_MS: u128 = 10;

/// Effective sim timescale: always `1` for online rooms (relay or P2P), otherwise clamped
/// to `1..=MAX_TIMESCALE`.
pub(crate) fn effective_timescale(online: bool, requested: u32) -> u32 {
    if online {
        1
    } else {
        requested.clamp(1, crate::config::MAX_TIMESCALE)
    }
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameSet {
    Input,
    Tick,
    Actors,
    Camera,
    Sprites,
}

/// Fixed-step accounting; also read by the benchmark.
#[derive(Resource, Default, Debug)]
pub struct SimClock {
    /// Unspent real time, seconds.
    acc: f32,
    pub ticks_last_frame: u32,
    pub sim_ns_last_frame: u64,
    events: Vec<SimEvent>,
    /// Every event of this frame's ticks, in order (C3 juice reads it; cosmetic only).
    pub frame_events: Vec<SimEvent>,
    /// Render-side hitstop (C3), seconds: while positive the picture holds still (actor views
    /// and cell uploads freeze, juice pauses) while the sim keeps ticking on schedule; the
    /// held changes land on the first frame after. Never touches the sim or its clock.
    pub hold: f32,
    /// Every sim tick applied this frame, in order: its stats and events (audio director,
    /// cosmetics). Cleared at the start of each frame's tick loop.
    pub frame_ticks: Vec<(sim::TickStats, Vec<SimEvent>)>,
}

/// What the world shows this frame: views copied once per frame from the source.
#[derive(Resource, Debug)]
pub struct Actors {
    pub size: (u16, u16),
    pub artificers: Vec<ArtificerView>,
    /// Who wears the crown of a Live Trial ([`sim::Sim::live_leads`]).
    pub leaders: Vec<ArtificerId>,
    pub bodies: Vec<BodyView>,
    pub turn: Option<TurnView>,
    /// Resolved seat spellbooks (indexed by `SeatId`).
    pub books: Vec<Spellbook>,
    /// Local human seat for the running match (`None` for spectators or the title attract scene).
    pub local_seat: Option<SeatId>,
    /// Running match generation (`0` outside a match; increments on each new match).
    pub match_generation: u64,
    /// The artificers are client stand-ins (no artificers in the sim yet).
    pub stand_in: bool,
    /// Index into `artificers` of the active one.
    pub active: Option<usize>,
    /// Where the local player's own shots leave from, when that is ahead of the room's body and
    /// maybe of the drawn one: aiming starts here ([`Actors::launch`]).
    pub own_pose: Option<(ArtificerId, Px)>,
    /// Stand-in turn order cursor (Tab).
    stand_in_active: usize,
    /// Last cast spell per artificer id (`id.0 % 64`).
    pub cast_spell: [u8; 64],
    /// Monotonic tick counter for staging multi-stage projectile spawns.
    tick_seq: u64,
    /// Per-artificer `(module, last_spawn_tick, stage_occurrence)` since the last `Cast`.
    spawn_stages: Vec<Vec<(u8, u64, usize)>>,
    /// Resolved element colours & silhouette per live projectile body.
    pub body_styles: BTreeMap<BodyId, (ElementColors, ProjectileShape)>,
}

impl Default for Actors {
    fn default() -> Self {
        Self {
            size: (0, 0),
            artificers: Vec::new(),
            leaders: Vec::new(),
            bodies: Vec::new(),
            turn: None,
            books: Vec::new(),
            local_seat: None,
            match_generation: 0,
            stand_in: false,
            active: None,
            own_pose: None,
            stand_in_active: 0,
            cast_spell: [0; 64],
            tick_seq: 0,
            spawn_stages: vec![Vec::new(); 64],
            body_styles: BTreeMap::new(),
        }
    }
}

impl Actors {
    pub fn active(&self) -> Option<&ArtificerView> {
        self.active.and_then(|i| self.artificers.get(i))
    }

    /// Where `w` casts from: its place on screen, or for the local player drawn ahead of the
    /// room, its predicted place, so that a shot passes through the cursor.
    pub fn launch(&self, w: &ArtificerView) -> Px {
        self.own_pose
            .filter(|(id, _)| *id == w.id)
            .map_or(w.pos, |(_, at)| at)
    }

    pub fn book_for<'a>(&'a self, w: &ArtificerView, default: &'a Spellbook) -> &'a Spellbook {
        w.seat
            .and_then(|s| self.books.get(usize::from(s.0)))
            .unwrap_or(default)
    }

    pub fn ultimate_cast(&self, id: sim::ArtificerId, slot: u8, tables: &Tables) -> bool {
        self.artificers
            .iter()
            .find(|a| a.id == id)
            .and_then(|a| self.book_for(a, &tables.default_spellbook).slot(slot))
            .is_some_and(|(spell, _)| sim::legacy_ultimate(tables, &spell.0))
    }

    pub fn spell_element(&self, w: &ArtificerView, wand: u8, tables: &Tables) -> ElementColors {
        let book = self.book_for(w, &tables.default_spellbook);
        elements::spell_element(tables, book, wand)
    }

    pub fn body_style(&self, b: &BodyView, tables: &Tables) -> (ElementColors, ProjectileShape) {
        if let Some(&style) = self.body_styles.get(&b.id) {
            return style;
        }
        let BodyKind::Projectile { module } = b.kind;
        let shape = elements::shape_for_module(tables, module);
        let wand = self.cast_spell[usize::from(b.owner.0 % 64)];
        let book = self
            .artificers
            .iter()
            .find(|w| w.id == b.owner)
            .map_or(&tables.default_spellbook, |w| {
                self.book_for(w, &tables.default_spellbook)
            });
        (elements::body_element(tables, book, wand, module, 0), shape)
    }
}

/// Cell coordinates (x right, y down, may be fractional) → world (y up, arena centred, 1 unit
/// per cell). `p` is a cell-space point, e.g. a artificer's pixel position.
pub fn cell_to_world(p: Vec2, size: (u16, u16)) -> Vec2 {
    Vec2::new(p.x - f32::from(size.0) / 2.0, f32::from(size.1) / 2.0 - p.y)
}

/// Inverse of [`cell_to_world`].
pub fn world_to_cell(w: Vec2, size: (u16, u16)) -> Vec2 {
    Vec2::new(w.x + f32::from(size.0) / 2.0, f32::from(size.1) / 2.0 - w.y)
}

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        let data = GameData::load().unwrap_or_else(|e| panic!("built-in content is broken: {e}"));
        let clear = data.present.theme.color("noir.void").unwrap_or("#090A0F");
        app.insert_resource(ClearColor(hex_color(clear)))
            .insert_resource(data)
            .init_resource::<crate::fonts::Fonts>()
            .init_resource::<SimClock>()
            .init_resource::<Actors>()
            .configure_sets(
                Update,
                (
                    GameSet::Input,
                    GameSet::Tick,
                    GameSet::Actors,
                    GameSet::Camera,
                    GameSet::Sprites,
                )
                    .chain(),
            )
            .add_plugins((
                crate::world_render::WorldRenderPlugin,
                crate::quad_batch::QuadBatchPlugin,
                crate::input::InputPlugin,
                crate::camera::CameraPlugin,
                crate::sprites::SpritePlugin,
                crate::bench::BenchPlugin,
                crate::post::PostPlugin,
                crate::juice::JuicePlugin,
            ))
            .add_systems(Startup, setup_world)
            .add_systems(
                Update,
                (
                    crate::fonts::prewarm_glyph_atlases,
                    crate::fonts::note_drawn_glyphs,
                ),
            )
            .add_systems(
                Update,
                (tick_world, resize_world).chain().in_set(GameSet::Tick),
            )
            .add_systems(Update, refresh_actors.in_set(GameSet::Actors));
    }
}

#[derive(Resource)]
struct StarterBiome(Option<crate::biome::Biome>);

fn starter_biome(scene: crate::scene::Scene) -> Option<crate::biome::Biome> {
    let crate::scene::Scene::Starter(i) = scene else {
        return None;
    };
    let catalog = crate::play::real_catalog();
    let (_, doc) = catalog.arenas.get(i as usize)?;
    Some(crate::biome::Biome::new(&doc.name, doc.theme))
}

fn setup_world(
    mut commands: Commands,
    cfg: Res<Config>,
    data: Res<GameData>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<CellMaterial>>,
) {
    let mut source = WorldSource::build(cfg.scene, cfg.seed, &data)
        .unwrap_or_else(|e| panic!("scene {}: {e}", cfg.scene.name()));
    if cfg.gas_demo
        && let WorldSource::Sim { sim, .. } = &mut source
    {
        sim.set_gas_demo(true);
    }
    let (w, h) = source.size();
    let cell_tex = images.add(crate::world_render::cell_image(w, h, source.cells()));
    // The texture starts with the whole grid; discard the matching first full drain.
    let mut initial = Vec::new();
    source.drain_render_dirty(&mut initial);
    commands.insert_resource(CellFeed {
        w,
        h,
        chunks: usize::from(w.div_ceil(32)) * usize::from(h.div_ceil(32)),
        dirty: Vec::new(),
        hold: false,
    });
    commands.insert_resource(source);
    commands.insert_resource(cfg.upload);
    commands.insert_resource(CellTexture(cell_tex.clone()));

    let border = data
        .present
        .theme
        .color("noir.ink_border")
        .unwrap_or("#2B3042");
    let mut features = 0;
    if cfg.shading {
        features |= WorldParams::SHADING;
    }
    if cfg.backdrop {
        features |= WorldParams::BACKDROP;
    }
    if cfg.fx.reduced_flash {
        features |= WorldParams::REDUCED_FLASH;
    }
    let lut_tex = images.add(crate::palette::lut_image(&data.set, &data.present.render));
    commands.insert_resource(crate::gas_render::GasWorldRefs {
        cells: cell_tex.clone(),
        lut: lut_tex.clone(),
    });
    let mut material = CellMaterial {
        biome: None,
        sky: default(),
        cells: cell_tex,
        lut: lut_tex,
        params: WorldParams::new(&data.present.render, border, features),
    };
    let starter = StarterBiome(starter_biome(cfg.scene));
    material.set_biome(starter.0, &mut images);
    commands.insert_resource(starter);
    let material = materials.add(material);
    // One cell larger on each side: the 1 px arena border.
    commands.spawn((
        Mesh2d(meshes.add(Rectangle::new(f32::from(w) + 2.0, f32::from(h) + 2.0))),
        MeshMaterial2d(material),
        Transform::default(),
    ));
}

/// A room, local recording or return to the title can change the dimensions
/// of the cell array. Switch the mesh and GPU handle together. A newly loaded
/// image contains the whole board, including any changes accumulated during
/// hitstop. Retire queued rectangles that belonged to the old stride.
#[allow(clippy::too_many_arguments)]
fn resize_world(
    starter: Res<StarterBiome>,
    source: Res<WorldSource>,
    mut feed: ResMut<CellFeed>,
    mut texture: ResMut<CellTexture>,
    mut gas_refs: Option<ResMut<crate::gas_render::GasWorldRefs>>,
    mut clock: ResMut<SimClock>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<CellMaterial>>,
    mut board: Query<(&mut Mesh2d, &MeshMaterial2d<CellMaterial>)>,
    data: Option<Res<GameData>>,
    // Frames since the world stands, and whether something burned when last looked.
    mut waiting: Local<(u32, bool)>,
) {
    let (w, h) = source.size();
    // A rematch can switch scenery without resizing the cell texture.
    let biome = match &*source {
        WorldSource::Match(view) => view.biome,
        WorldSource::Sim { .. } => starter.0,
        WorldSource::Synthetic { .. } => None,
    };
    // The heat overlay is a single feature bit. Never reupload the
    // terrain or rebuild the sky just because the last lava row filled.
    let hot = source.full_tide();
    // So are flames that wait. Nothing new catches fire meanwhile, so one look in a while is enough.
    let (looked, fire) = &mut *waiting;
    if !source.world_stands() {
        (*looked, *fire) = (0, false);
    } else {
        if looked.is_multiple_of(64) {
            *fire = data.as_ref().is_some_and(|d| {
                let lit = |m: sim::MatId| {
                    let m = d.tables.mat(m);
                    m.is_some_and(|m| m.tags.contains(sim::tables::MatTags::IGNITER))
                };
                source.cells().iter().any(|c| lit(c.mat))
            });
        }
        *looked += 1;
    }
    let bits =
        u32::from(hot) * WorldParams::FULL_TIDE + u32::from(*fire) * WorldParams::WAITING_FIRE;
    for (_, handle) in &board {
        let Some(current) = materials.get(&handle.0) else {
            continue;
        };
        let flags = current.params.misc.z as u32;
        let next = (flags & !(WorldParams::FULL_TIDE | WorldParams::WAITING_FIRE)) | bits;
        if (current.biome != biome || flags != next)
            && let Some(mut m) = materials.get_mut(&handle.0)
        {
            m.params.misc.z = next as f32;
            if m.biome != biome {
                m.set_biome(biome, &mut images);
            }
        }
    }
    if (feed.w, feed.h) == (w, h) {
        return;
    }
    let image = images.add(crate::world_render::cell_image(w, h, source.cells()));
    for (mut mesh, material) in &mut board {
        mesh.0 = meshes.add(Rectangle::new(f32::from(w) + 2., f32::from(h) + 2.));
        if let Some(mut m) = materials.get_mut(&material.0) {
            m.cells = image.clone();
        }
    }
    if let Some(refs) = gas_refs.as_deref_mut() {
        refs.cells = image.clone();
    }
    texture.0 = image;
    feed.w = w;
    feed.h = h;
    feed.chunks = usize::from(w.div_ceil(32)) * usize::from(h.div_ceil(32));
    feed.dirty.clear();
    feed.hold = false;
    clock.hold = 0.;
}

/// Runs the sim at 60 Hz from real time (0 ticks when starved, up to 8 to catch up within a
/// 10 ms slice), or steps the synthetic grid once per frame. Then queues the dirty rects.
#[allow(clippy::too_many_arguments)]
fn tick_world(
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    data: Res<GameData>,
    mut clock: ResMut<SimClock>,
    mut source: ResMut<WorldSource>,
    mut lab: Option<ResMut<crate::hub::Lab>>,
    mut input: ResMut<LocalInput>,
    mut feed: ResMut<CellFeed>,
    mut cues: MessageWriter<crate::audio::AudioCue>,
    // A local match lives in `crate::play`'s thread-local.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let t0 = Instant::now();
    let clock = &mut *clock;
    clock.ticks_last_frame = 0;
    clock.frame_events.clear();
    let dt = time.delta_secs();
    clock.hold = (clock.hold - dt).max(0.0);
    clock.frame_ticks.clear();
    let shared = lab.as_deref_mut().is_some_and(|lab| {
        if lab.shared_frame(&data, &mut source, &mut input, clock) {
            true
        } else {
            lab.prepare(&data, &mut source, &mut input);
            false
        }
    });
    if shared
        || follow_match(&cfg, &data, clock, &mut source, &mut cues)
        || lab.as_deref().is_some_and(crate::hub::Lab::frozen)
        || (lab.as_deref().is_some_and(|l| !l.active())
            && matches!(&*source, WorldSource::Sim { .. }))
    {
        source.drain_render_dirty(&mut feed.dirty);
        feed.hold = clock.hold > 0.0;
        crate::world_render::coalesce_dirty_if_held(&mut feed);
        clock.sim_ns_last_frame = t0.elapsed().as_nanos() as u64;
        return;
    }
    match &mut *source {
        WorldSource::Sim { sim, .. } => {
            let online = crate::play::with_net(|n| n.is_remote()).unwrap_or(false);
            let timescale = effective_timescale(online, cfg.timescale);
            let max_ticks = MAX_TICKS_PER_FRAME
                .saturating_mul(timescale)
                .min(MAX_FAST_FORWARD_TICKS_PER_FRAME);
            clock.acc = (clock.acc + dt * timescale as f32).min(max_ticks as f32 / TICK_HZ);
            while clock.acc >= 1.0 / TICK_HZ
                && clock.ticks_last_frame < max_ticks
                && t0.elapsed().as_millis() < TICK_SLICE_MS
            {
                let mut tick_input = match sim.needs() {
                    Needs::Input(_) if cfg.local_input => input.take_tick_input(),
                    // A local open Lab still samples seat zero. Sim::tick
                    // forwards that input to the multi-seat tick path.
                    Needs::All
                        if cfg.local_input
                            && lab.as_deref().is_some_and(crate::hub::Lab::active) =>
                    {
                        input.take_tick_input()
                    }
                    Needs::Finished(_) => break,
                    _ => default(),
                };
                if lab.as_deref().is_some_and(crate::hub::Lab::active) {
                    tick_input = crate::hub::Lab::walking(tick_input);
                }
                clock.events.clear();
                sim.tick(tick_input, &mut clock.events);
                let mut tick_explosions = 0u32;
                for e in &clock.events {
                    match e {
                        SimEvent::Explosion { .. } => tick_explosions += 1,
                        SimEvent::InputRejected { .. }
                        | SimEvent::PhaseChanged { .. }
                        | SimEvent::Cast { .. }
                        | SimEvent::Knockout { .. } => {
                            info!("sim t{}: {e:?}", sim.tick_count());
                        }
                        _ => {}
                    }
                }
                if tick_explosions > 0 {
                    debug!("sim t{}: {tick_explosions} explosions", sim.tick_count());
                }
                clock.frame_events.extend_from_slice(&clock.events);
                clock.frame_ticks.push((*sim.stats(), clock.events.clone()));
                clock.acc -= 1.0 / TICK_HZ;
                clock.ticks_last_frame += 1;
            }
        }
        WorldSource::Synthetic { grid, cells, churn } => {
            grid.step(cells, *churn);
            clock.ticks_last_frame = 1;
        }
        WorldSource::Match(_) => {}
    }
    source.drain_render_dirty(&mut feed.dirty);
    feed.hold = clock.hold > 0.0;
    crate::world_render::coalesce_dirty_if_held(&mut feed);
    clock.sim_ns_last_frame = t0.elapsed().as_nanos() as u64;
}

/// Shows the local match while one exists (the UI's services tick it); back on the title the
/// attract scene returns. Returns `true` while the match is the world.
fn follow_match(
    cfg: &Config,
    data: &GameData,
    clock: &mut SimClock,
    source: &mut WorldSource,
    cues: &mut MessageWriter<crate::audio::AudioCue>,
) -> bool {
    if let Some(records) = crate::replay::with_active_world(
        |generation, sim, books, records, seeking, first_frame, arena| {
            if seeking {
                return Vec::new();
            }
            match source {
                WorldSource::Match(v) if v.generation == generation => v.sync(sim, None, false),
                _ => {
                    let mut view =
                        crate::scene::MatchView::new(generation, sim, books.to_vec(), None);
                    view.biome = arena.biome;
                    *source = WorldSource::Match(Box::new(view));
                    clock.hold = 0.0;
                    if first_frame {
                        cues.write(crate::audio::AudioCue(audio::Cue::MatchStarted {
                            local_team: None,
                            retreat_ticks: sim::PhaseTicks::default().retreat,
                            map: arena.map.map(str::to_owned),
                        }));
                    }
                }
            }
            records
        },
    ) {
        clock.ticks_last_frame = records.len() as u32;
        for (stats, events) in records {
            clock.frame_events.extend_from_slice(&events);
            clock.frame_ticks.push((stats, events));
        }
        return true;
    }
    let live = crate::play::with_net(|n| {
        let generation = n.generation;
        let records = std::mem::take(&mut n.records);
        let local_team = n.local_team();
        let local_seat = n.local_human_seat();
        let catching_up = n.catching_up();
        n.m.as_ref()?;
        match source {
            // While fast-forwarding queued catch-up ticks, skip expensive intermediate world cell
            // diffing & WebGL chunk uploads; the final caught-up frame syncs the whole board once.
            WorldSource::Match(v) if v.generation == generation => {
                if !catching_up {
                    n.sync_view(v, local_seat)?;
                }
            }
            _ => {
                let mut view =
                    crate::scene::MatchView::new(generation, n.sim()?, n.books(), local_seat);
                let arena = n.arena();
                view.biome = arena.biome;
                *source = WorldSource::Match(Box::new(view));
                cues.write(crate::audio::AudioCue(audio::Cue::MatchStarted {
                    local_team,
                    retreat_ticks: sim::PhaseTicks::default().retreat,
                    map: arena.map.map(str::to_owned),
                }));
            }
        }
        Some(records)
    })
    .flatten();
    match live {
        Some(records) => {
            clock.ticks_last_frame = records.len() as u32; // ≤ play::MAX_RECORDS
            for (stats, events) in records {
                clock.frame_events.extend_from_slice(&events);
                clock.frame_ticks.push((stats, events));
            }
            true
        }
        None if matches!(source, WorldSource::Match(_)) => {
            // The room is gone (left to the title): the attract scene again, wholly dirty.
            match WorldSource::build(cfg.scene, cfg.seed, data) {
                Ok(s) => *source = s,
                Err(e) => warn!("attract scene: {e}"),
            }
            false
        }
        None => false,
    }
}

fn refresh_actors(
    clock: Res<SimClock>,
    data: Res<GameData>,
    source: Res<WorldSource>,
    keys: Res<ButtonInput<KeyCode>>,
    gate: Res<crate::input::InputGate>,
    mut actors: ResMut<Actors>,
) {
    let generation = source.match_generation();
    let new_match = generation != actors.match_generation;
    if new_match {
        actors.body_styles.clear();
        actors.cast_spell.fill(0);
        for stages in &mut actors.spawn_stages {
            stages.clear();
        }
    }
    // Track cast spells and body spawn ticks even during render-side hitstop so element styles
    // never miss an event.
    let mut spawn_ticks: BTreeMap<BodyId, u64> = BTreeMap::new();
    for (_, events) in &clock.frame_ticks {
        actors.tick_seq = actors.tick_seq.wrapping_add(1);
        let tick = actors.tick_seq;
        for e in events {
            match *e {
                SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    let wi = usize::from(artificer.0 % 64);
                    actors.cast_spell[wi] = slot;
                    actors.spawn_stages[wi].clear();
                }
                SimEvent::BodySpawned { body, .. } => {
                    spawn_ticks.insert(body, tick);
                }
                _ => {}
            }
        }
    }
    if !new_match && clock.hold > 0.0 && !actors.artificers.is_empty() {
        return; // C3 hitstop: hold the views still.
    }
    actors.size = source.size();
    actors.artificers = source.artificers();
    source.leaders(&mut actors.leaders);
    // Only the running match has a player to draw ahead of the room; a replay has its own ids.
    if matches!(*source, WorldSource::Match(_)) && !crate::replay::is_active() {
        actors.own_pose = crate::play::with_net(|n| {
            n.draw_own(&mut actors.artificers);
            let (id, _) = n.own_walk()?;
            Some((id, n.own_pose(id)?))
        })
        .flatten();
    } else {
        actors.own_pose = None;
    }
    actors.bodies = source.bodies();
    actors.turn = source.turn();
    // Most frames have identical equipment. Avoid reallocating up to
    // seven nested rune lists per seat. Compare also inside a generation
    // because Trial Lab lets the player replace the active book.
    let books = source.books();
    if actors.books.as_slice() != books {
        actors.books.clear();
        actors.books.extend_from_slice(books);
    }
    actors.local_seat = source.local_seat();
    actors.match_generation = generation;
    // Resolve and cache styles for newly seen projectiles; prune despawned ones.
    let mut new_bodies: Vec<(u64, BodyView)> = actors
        .bodies
        .iter()
        .filter(|b| !actors.body_styles.contains_key(&b.id))
        .map(|b| {
            (
                spawn_ticks.get(&b.id).copied().unwrap_or(actors.tick_seq),
                *b,
            )
        })
        .collect();
    new_bodies.sort_by_key(|(t, b)| (*t, b.id.0));
    // The rays of a release have the same colours. Reading them from a spell of a hundred runes for
    // each ray cost more than moving the rays.
    let mut known: Vec<((ArtificerId, u8, usize), ElementColors)> = Vec::new();
    for (tick, b) in new_bodies {
        let BodyKind::Projectile { module } = b.kind;
        let wi = usize::from(b.owner.0 % 64);
        let wand = actors.cast_spell[wi];
        let occ = if let Some(entry) = actors.spawn_stages[wi].iter_mut().find(|e| e.0 == module) {
            if tick > entry.1 {
                entry.1 = tick;
                entry.2 += 1;
            }
            entry.2
        } else {
            actors.spawn_stages[wi].push((module, tick, 0));
            0
        };
        let book = actors
            .artificers
            .iter()
            .find(|w| w.id == b.owner)
            .map_or(&data.tables.default_spellbook, |w| {
                actors.book_for(w, &data.tables.default_spellbook)
            });
        let colors = source
            .emitter(b.id)
            .and_then(|tip| elements::gas_tip(tip, &data.tables))
            .unwrap_or_else(|| {
                source
                    .body_material(b.id)
                    .and_then(|mat| data.tables.mat(mat))
                    .map_or_else(
                        || {
                            let key = (b.owner, module, occ);
                            if let Some((_, colors)) = known.iter().find(|(k, _)| *k == key) {
                                return *colors;
                            }
                            let colors =
                                elements::body_element(&data.tables, book, wand, module, occ);
                            known.push((key, colors));
                            colors
                        },
                        |mat| elements::material_colors(&mat.name),
                    )
            });
        let shape = elements::shape_for_module(&data.tables, module);
        actors.body_styles.insert(b.id, (colors, shape));
    }
    // Every live body now has an entry. Only a departure can leave extra
    // IDs. Stable volleys need no pruning scan or scratch allocation.
    if actors.bodies.is_empty() {
        actors.body_styles.clear();
    } else if actors.body_styles.len() > actors.bodies.len() {
        let mut ids: Vec<_> = actors.bodies.iter().map(|b| b.id).collect();
        ids.sort_unstable();
        actors
            .body_styles
            .retain(|id, _| ids.binary_search(id).is_ok());
    }

    actors.stand_in = false;
    if actors.artificers.is_empty() && !source.spawns().is_empty() {
        actors.artificers = stand_ins(source.spawns());
        actors.stand_in = true;
        if !gate.keys_captured && keys.just_pressed(KeyCode::Tab) {
            actors.stand_in_active = (actors.stand_in_active + 1) % actors.artificers.len();
        }
        actors.active = Some(actors.stand_in_active % actors.artificers.len());
        return;
    }
    let active = actors.turn.and_then(|t| t.active_artificer);
    actors.active = active.and_then(|id| actors.artificers.iter().position(|w| w.id == id));
}

/// Client-only artificers standing on the spawn pedestals (see the module docs).
pub(crate) fn stand_ins(spawns: &[(u16, u16)]) -> Vec<ArtificerView> {
    spawns
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| ArtificerView {
            id: ArtificerId(i as u8),
            seat: Some(SeatId(i as u8)),
            team: TeamId(i as u8),
            // Feet on the pedestal: the 8×14 hitbox centre is 6 rows above the spawn cell.
            pos: Px {
                x: i32::from(x),
                y: i32::from(y) - 6,
            },
            vx: 0,
            vy: 0,
            facing: if i % 2 == 0 {
                Facing::Right
            } else {
                Facing::Left
            },
            hp: 120,
            max_hp: 120,
            hover: 100,
            stains: [0; sim::view::STATUS_KINDS],
            grounded: true,
            hovering: false,
            jumping: false,
            alive: true,
            standing_on: None,
            cooldowns: [0; sim::SLOTS],
            swift_cooldown: 0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_player_drawn_ahead_casts_from_its_predicted_place() {
        let artificers = stand_ins(&[(100, 80), (300, 80)]);
        let at = Px { x: 109, y: 134 };
        let mut actors = Actors {
            own_pose: Some((artificers[0].id, at)),
            ..Actors::default()
        };
        assert_eq!(actors.launch(&artificers[0]), at);
        assert_eq!(actors.launch(&artificers[1]), artificers[1].pos);
        actors.own_pose = None;
        assert_eq!(actors.launch(&artificers[0]), artificers[0].pos);
    }

    #[test]
    fn map_resize_rebinds_board_and_discards_held_uploads() {
        let mut app = App::new();
        app.insert_resource(Config::defaults())
            .insert_resource(GameData::load().unwrap())
            .init_resource::<SimClock>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<CellMaterial>>()
            .add_systems(Startup, setup_world)
            .add_systems(Update, resize_world);
        app.update();
        for (w, h) in [(1024, 576), (256, 160), (768, 432), (512, 288)] {
            let old = app.world().resource::<CellTexture>().0.clone();
            let sim = crate::scene::match_upload::level(app.world().resource::<GameData>(), w, h);
            app.insert_resource(WorldSource::Sim {
                sim: Box::new(sim),
                spawns: vec![],
                books: vec![],
            });
            let mut feed = app.world_mut().resource_mut::<CellFeed>();
            feed.dirty.push(sim::DirtyRect {
                x: 992,
                y: 544,
                w: 32,
                h: 32,
            });
            feed.hold = true;
            app.world_mut().resource_mut::<SimClock>().hold = 0.05;
            app.update();
            let world = app.world_mut();
            let feed = world.resource::<CellFeed>();
            assert_eq!((feed.w, feed.h), (w, h));
            assert_eq!(
                feed.chunks,
                usize::from(w.div_ceil(32)) * usize::from(h.div_ceil(32))
            );
            assert!(feed.dirty.is_empty() && !feed.hold);
            assert_eq!(world.resource::<SimClock>().hold, 0.);
            let image = world.resource::<CellTexture>().0.clone();
            assert_ne!(image, old);
            assert_eq!(
                world.resource::<crate::gas_render::GasWorldRefs>().cells,
                image,
                "GasWorldRefs.cells must rebind alongside CellTexture on map resize"
            );
            let tex = world.resource::<Assets<Image>>().get(&image).unwrap();
            assert_eq!(tex.size(), UVec2::new(u32::from(w), u32::from(h)));
            let mut q = world.query::<&MeshMaterial2d<CellMaterial>>();
            let mat = q.single(world).unwrap();
            assert_eq!(
                world
                    .resource::<Assets<CellMaterial>>()
                    .get(&mat.0)
                    .unwrap()
                    .cells,
                image
            );
            app.update();
            assert_eq!(app.world().resource::<CellTexture>().0, image);
        }
    }

    #[test]
    fn same_size_arena_switch_rebinds_only_scenery() {
        let mut app = App::new();
        app.insert_resource(Config::defaults())
            .insert_resource(GameData::load().unwrap())
            .init_resource::<SimClock>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<CellMaterial>>()
            .add_systems(Startup, setup_world)
            .add_systems(Update, resize_world);
        app.update();
        let cells = app.world().resource::<CellTexture>().0.clone();
        let sky = |app: &App| {
            app.world()
                .resource::<Assets<CellMaterial>>()
                .iter()
                .next()
                .unwrap()
                .1
                .sky
                .clone()
        };
        let mut old = sky(&app);
        for i in [11, 12] {
            let (_, blob) = &crate::play::level_table()[i];
            let biome = crate::replay::arena_biome(sim::BlobHash::of(blob), &[]).unwrap();
            assert_eq!(
                Some(biome),
                starter_biome(crate::scene::Scene::Starter(i as u8))
            );
            let sim =
                crate::scene::match_upload::level(app.world().resource::<GameData>(), 512, 288);
            let mut view = crate::scene::MatchView::new(i as u64, &sim, vec![], None);
            view.biome = Some(biome);
            app.insert_resource(WorldSource::Match(Box::new(view)));
            app.update();
            assert_ne!(old, sky(&app));
            old = sky(&app);
            app.update();
            assert_eq!(old, sky(&app));
            assert_eq!(cells, app.world().resource::<CellTexture>().0);
        }
    }

    #[test]
    fn stable_books_reuse_storage_and_body_styles_do_not_cross_matches() {
        use crate::scene::MatchView;
        let data = GameData::load().unwrap();
        let sim = crate::scene::match_upload::level(&data, 512, 288);
        let module = |s| data.tables.modules.iter().position(|m| m.id == s).unwrap() as u8;
        let body = |module| BodyView {
            id: BodyId(73),
            kind: BodyKind::Projectile { module },
            owner: ArtificerId(0),
            pos: Px { x: 20, y: 20 },
            vx: 0,
            vy: 0,
            burrowing: false,
        };
        let bolt = body(module("spark_bolt"));
        let mine = body(module("rune_mine"));
        let mut m = MatchView::new(1, &sim, vec![data.tables.default_spellbook.clone()], None);
        m.bodies = vec![bolt];
        let mut app = App::new();
        app.insert_resource(data)
            .insert_resource(WorldSource::Match(Box::new(m)))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::input::InputGate>()
            .init_resource::<Actors>()
            .init_resource::<SimClock>()
            .add_systems(Update, refresh_actors);
        app.update();
        let first = app.world().resource::<Actors>();
        assert_eq!(first.body_styles[&bolt.id].1, ProjectileShape::Bolt);
        let address = first.books[0].spells[0].0.as_ptr();
        app.update();
        assert_eq!(
            app.world().resource::<Actors>().books[0].spells[0]
                .0
                .as_ptr(),
            address
        );
        if let WorldSource::Match(view) = &mut *app.world_mut().resource_mut::<WorldSource>() {
            view.books[0].name = "Second draft".into();
            view.bodies.clear();
        }
        app.update();
        assert_eq!(
            app.world().resource::<Actors>().books[0].name,
            "Second draft"
        );
        assert!(app.world().resource::<Actors>().body_styles.is_empty());
        if let WorldSource::Match(view) = &mut *app.world_mut().resource_mut::<WorldSource>() {
            view.bodies.push(bolt);
        }
        app.update();
        app.world_mut().resource_mut::<Actors>().cast_spell[0] = 3;
        app.world_mut().resource_mut::<SimClock>().hold = 0.05;
        if let WorldSource::Match(view) = &mut *app.world_mut().resource_mut::<WorldSource>() {
            view.generation = 2;
            view.bodies[0] = mine;
        }
        app.update();
        let fresh = app.world().resource::<Actors>();
        assert_eq!(fresh.cast_spell[0], 0);
        assert_eq!(fresh.body_styles[&mine.id].1, ProjectileShape::Mine);
    }

    #[test]
    fn cell_world_round_trip() {
        let size = (512, 288);
        assert_eq!(
            cell_to_world(Vec2::new(0.0, 0.0), size),
            Vec2::new(-256.0, 144.0)
        );
        assert_eq!(
            cell_to_world(Vec2::new(512.0, 288.0), size),
            Vec2::new(256.0, -144.0)
        );
        let p = Vec2::new(123.5, 77.25);
        assert_eq!(world_to_cell(cell_to_world(p, size), size), p);
    }

    #[test]
    fn effective_timescale_is_always_one_online() {
        assert_eq!(effective_timescale(true, 1), 1);
        assert_eq!(effective_timescale(true, 16), 1);
        assert_eq!(effective_timescale(false, 0), 1);
        assert_eq!(effective_timescale(false, 4), 4);
        assert_eq!(effective_timescale(false, 99), crate::config::MAX_TIMESCALE);
    }
}

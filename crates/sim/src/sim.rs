//! [`Sim`]: the state, its hash and snapshots, and the tick pipeline of tech §2.6.
//!
//! A1: the grid, the cellular automaton (`ca`), the reaction-driven effects (`Explode`,
//! `Conduct`) and the scenario-fixture runner (`fixture`). A2: artificers and projectile bodies
//! (`actors`) and the turn machine (`turn`). A3: the spell compiler and runtime (`spell`),
//! statuses (`status`) and swift utilities (`swift`).

/// Timings nest inside the existing phase counters. No callback is
/// linked into ordinary builds and none of this enters State.
#[cfg(feature = "profile")]
#[derive(Clone, Copy, Debug, Default)]
pub struct SpellProfile {
    pub gas_ns: u64,
    pub phenomena_ns: u64,
    pub jet_ns: u64,
    pub plume_ns: u64,
    /// Rays asked for since the profiler was reset: casts, trigger releases and split rebounds.
    /// Counted without a clock too, like the two below.
    pub launches: u64,
    /// Rays not launched because a cast's or a tick's allowance was used up.
    pub over_allowance: u64,
    /// Rays not launched because the arena or their player had no room for another body.
    pub over_bodies: u64,
}

macro_rules! spell_profile {
    ($sim:ident, $field:ident, $op:expr) => {{
        #[cfg(feature = "profile")]
        let start = $sim.prof_clock.map(|f| (f, f()));
        let result = $op;
        #[cfg(feature = "profile")]
        if let Some((clock, at)) = start {
            let counter = &mut $sim.spell_profile.$field;
            *counter = counter.saturating_add(clock().saturating_sub(at));
        }
        result
    }};
}

mod actors;
mod ca;
#[cfg(test)]
mod final_tide_tests;
pub mod fixture;
mod gas;
mod live;
mod lives;
mod predict;
mod respawn;
mod restore;
mod rig;
mod spell;
mod stamp;
mod status;
mod storm;
mod stroke;
mod swift;
mod travel;
mod turn;

use std::collections::VecDeque;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::spellbook::validate_spellbook;
use crate::{
    ArtificerId, ArtificerView, BodyId, BodyKind, BodyView, Cell, Facing, InitError, MatchConfig,
    MatchInit, MatchMode, Needs, RejectReason, RestoreError, SIM_VERSION, SeatId, SeatStart,
    SimEvent, Spellbook, Tables, TeamId, TickInput, TickStats, TurnPhase, TurnView,
};

use gas::GasField;
pub use gas::{CHARGED_MIST, CLOUD_DAMAGE, FOG_LIGHTNING, GAS_DENS_MAX, GAS_H, GAS_W, GasSnapshot};
pub use live::{LIVE_CELL_BUDGET, live_spell_cd_ticks, live_swift_cd as live_swift_cd_ticks};
pub use lives::{
    DOWN_TICKS, DOWN_TOTAL_TICKS, KNOCKOUT_CREDIT_TICKS, LEADER_SEATS, LIVE_TRIAL_LIVES, LiveLife,
    RESPAWN_PICK_TICKS, SPAWN_SHIELD_TICKS,
};
pub use predict::{MAX_PREDICT_TICKS, PredictedWalk};
pub use respawn::RespawnSpot;
pub(crate) use spell::enhancement_grows;
pub use spell::{
    CastExtent, CastStats, PLAIN_THROW, PowerShare, Throw, WALK_SPEED, blast_share, brush_spec,
    cast_stats, emitter_kind, emitter_stats, fuse_ticks, keep_different_casts, lasting_turns,
    near_radius, opening_shot, power_shares, power_values, spell_blast_radius, spell_share,
    spell_shot_counts, throw,
};
pub use stroke::{PlannedStroke, plan_stroke};

use actors::{Artificer, NO_SEAT};
use ca::{Effect, MatInfo, Span};
use live::LiveState;
use spell::Body;
use stroke::LiveStroke;
use turn::{NONE, TurnState};

/// Chunk edge in cells (tech §2.3). Edge chunks are clipped.
const CHUNK: u16 = 32;
/// [`Sim::chunk_dirty`] bit: the chunk's cached hash is stale.
const DIRTY_HASH: u8 = 1;
/// [`Sim::chunk_dirty`] bit: the chunk's cells changed since the last gas mask sync.
const DIRTY_GAS: u8 = 2;
/// Both [`Sim::chunk_dirty`] bits, set by every cell write.
const DIRTY_ALL: u8 = DIRTY_HASH | DIRTY_GAS;
pub(crate) const MAX_W: u16 = 1024;
pub(crate) const MAX_H: u16 = 576;
const MAX_SEATS: usize = 6;

/// Phase indices for the optional `profile` feature tick breakdown
/// `(input, artificers, bodies, effects, ca, contact, turn, other)`.
#[cfg(feature = "profile")]
pub const PROFILE_PHASES: usize = 8;

/// The whole simulation: plain data, `Clone`; a clone is a snapshot (tech §2.3).
#[derive(Clone, Debug)]
pub struct Sim {
    state: State,
    tables: Arc<Tables>,
    /// Per-material properties decoded for the automaton, 256 entries. Not state.
    mats: Arc<[MatInfo; 256]>,
    /// Chunks per row. Not state.
    cw: u16,
    /// Cached per-chunk hashes, row-major over chunks. Not state.
    chunk_hash: Vec<u64>,
    /// Per chunk, what changed since it was last consumed: [`DIRTY_HASH`] (the cached chunk hash
    /// is stale) and [`DIRTY_GAS`] (cells changed since the gas obstacle mask was last synced).
    /// Every cell write sets both in one store. Not state.
    chunk_dirty: Vec<u8>,
    /// Chunks changed since the last [`Sim::drain_render_dirty`]. Not state.
    render_dirty: Vec<bool>,
    /// The dirty rectangles being scanned this tick (taken from `awake`). Scratch.
    cur: Vec<Span>,
    /// Per chunk, the box round its cells in `state.woken`. Derived, not state.
    awake: Vec<Span>,
    /// The woken cells of the chunks being scanned this tick, and where each chunk's are. Scratch.
    cur_woken: Vec<ca::WokenRows>,
    cur_slot: Vec<u16>,
    /// The scan visits whole rectangles, not only woken cells: for tables with a [`ca::restless`]
    /// material. Follows from the tables.
    whole_rects: bool,
    /// Counts wakes, for the check of the visits left out. Not state.
    #[cfg(debug_assertions)]
    wakes: u64,
    /// Whether to make that check: not in a restored sim.
    #[cfg(debug_assertions)]
    check_unwoken: bool,
    /// Scan position while the automaton runs; `None` outside the scan. Scratch.
    scan: Option<ca::ScanPos>,
    /// The last liquid cell that moved down in each column. Scratch.
    liquid_falls: Vec<ca::LiquidFall>,
    /// Flood-fill queue. Scratch.
    flood: Vec<(u16, u16)>,
    /// One bit per cell for a search that has to know what it found. All zero between uses. Scratch.
    flood_seen: Vec<u64>,
    /// Continuous activity of the last tick. Not state.
    stats: TickStats,
    /// Recent Line styles keyed by the matching BodySpawned event. Like
    /// render_dirty this is bounded presentation scratch, outside State.
    line_flashes: VecDeque<(u32, crate::view::LineFlash)>,
    /// Same isolation rules as the render-dirty rectangles.
    ball_traces: VecDeque<(u32, crate::view::BallTrace)>,
    warps: VecDeque<(u32, crate::Px, crate::view::WarpLanding)>,
    /// For drawing only, like the ones above.
    discharges: VecDeque<crate::view::Discharge>,
    /// [`Sim::world_stands`] for this tick. Not state.
    stands: bool,
    /// Tick-local work budget shared by all trigger chains.
    emissions_left: u16,
    /// Optional non-state phase profiler clock (nanoseconds from the harness).
    #[cfg(feature = "profile")]
    prof_clock: Option<fn() -> u64>,
    #[cfg(feature = "profile")]
    prof_totals: [u64; PROFILE_PHASES],
    #[cfg(feature = "profile")]
    spell_profile: SpellProfile,
    #[cfg(feature = "profile")]
    prof_last: u64,
    #[cfg(feature = "profile")]
    prof_ticks: u32,
}

/// A rectangle of cells, in cell coordinates, whose contents changed (tech §2.8). The client
/// uploads exactly these rectangles of the cell texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

/// Everything that is state: serialised by snapshots, covered by the hash.
/// Field order is the canonical serialisation order (tech §2.2 rule 8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    tick: u32,
    seed: u64,
    w: u16,
    h: u16,
    cells: Vec<Cell>,
    seats: u8,
    /// Wind in signed percent of the preset's maximum (`-100..=100`). The turn machine (A2)
    /// draws it per turn; until then it stays 0 outside fixtures.
    wind: i8,
    /// The cells to look at in the next scans (tech §2.3).
    woken: ca::Woken,
    /// Pending effects, first-in first-out (tech §2.6 step 4).
    effects: VecDeque<Effect>,
    /// The lobby's choices (mode, HP, phase lengths, gravity, wind, sudden death).
    config: MatchConfig,
    /// Spellbooks by seat.
    books: Vec<Spellbook>,
    /// Ascending id.
    artificers: Vec<Artificer>,
    /// Ascending id.
    bodies: Vec<Body>,
    /// Active painted strokes (`Mode::Pen` side table, INV-8: at most 32; `terrain-flux-spec.md` §5.3).
    strokes: Vec<LiveStroke>,
    watches: spell::persistent::Watches,
    next_body: u32,
    turn: TurnState,
    /// Real-time / open-Sandbox machine state (`Live-1`, `Lab-1`). Always `None` in Turn-Based
    /// and solo Sandbox so Turn-Based `state_hash` stays bit-for-bit identical.
    live: Option<LiveState>,
    /// Optional coarse-grid integer gas/fluid simulation (`None` when idle -> 0 bytes / 0 us).
    gas: Option<GasField>,
    rig: Option<rig::Rig>,
}

/// Snapshot envelope.
#[cfg(test)]
#[derive(Serialize, Deserialize)]
struct Snapshot {
    sim_version: u32,
    content_hash: u64,
    state: State,
}

/// Borrowed serialisation envelope: identical postcard bytes to [`Snapshot`] without cloning
/// the grid and non-grid state just to serialize it.
#[derive(Serialize)]
struct SnapshotRef<'a> {
    sim_version: u32,
    content_hash: u64,
    state: &'a State,
}

/// Streaming `postcard` flavor that feeds bytes straight into an `Xxh3` hasher via a tiny stack
/// buffer (zero heap allocation, bit-identical to hashing the contiguous byte buffer).
struct Xxh3Flavor<'a> {
    hasher: &'a mut xxhash_rust::xxh3::Xxh3,
    buf: [u8; 256],
    len: usize,
}

impl<'a> Xxh3Flavor<'a> {
    #[inline]
    fn new(hasher: &'a mut xxhash_rust::xxh3::Xxh3) -> Self {
        Self {
            hasher,
            buf: [0u8; 256],
            len: 0,
        }
    }

    #[inline]
    fn flush(&mut self) {
        if self.len > 0 {
            self.hasher.update(&self.buf[..self.len]);
            self.len = 0;
        }
    }
}

impl postcard::ser_flavors::Flavor for Xxh3Flavor<'_> {
    type Output = ();

    #[inline]
    fn try_push(&mut self, data: u8) -> postcard::Result<()> {
        if self.len == self.buf.len() {
            self.flush();
        }
        self.buf[self.len] = data;
        self.len += 1;
        Ok(())
    }

    #[inline]
    fn try_extend(&mut self, data: &[u8]) -> postcard::Result<()> {
        if self.len + data.len() <= self.buf.len() {
            self.buf[self.len..self.len + data.len()].copy_from_slice(data);
            self.len += data.len();
        } else {
            self.flush();
            if data.len() >= self.buf.len() {
                self.hasher.update(data);
            } else {
                self.buf[..data.len()].copy_from_slice(data);
                self.len = data.len();
            }
        }
        Ok(())
    }

    #[inline]
    fn finalize(mut self) -> postcard::Result<()> {
        self.flush();
        Ok(())
    }
}

/// `postcard` flavor backed by a pre-sized `Vec<u8>` using bulk `extend_from_slice`.
struct VecFlavor(Vec<u8>);

impl postcard::ser_flavors::Flavor for VecFlavor {
    type Output = Vec<u8>;

    #[inline]
    fn try_push(&mut self, data: u8) -> postcard::Result<()> {
        self.0.push(data);
        Ok(())
    }

    #[inline]
    fn try_extend(&mut self, data: &[u8]) -> postcard::Result<()> {
        self.0.extend_from_slice(data);
        Ok(())
    }

    #[inline]
    fn finalize(self) -> postcard::Result<Vec<u8>> {
        Ok(self.0)
    }
}

impl Sim {
    /// Most artificers in one match (all seats together).
    pub const MAX_ARTIFICERS: u16 = 6;

    /// Builds the initial state. Validates the `MatchInit` against `tables`; never panics.
    pub fn new(tables: Arc<Tables>, init: &MatchInit) -> Result<Sim, InitError> {
        let level = &init.level;
        let (w, h) = (level.w, level.h);
        let n_cells = usize::from(w) * usize::from(h);
        if w == 0 || h == 0 || w > MAX_W || h > MAX_H || level.cells.len() != n_cells {
            return Err(InitError::BadLevelSize {
                w,
                h,
                cells: u32::try_from(level.cells.len()).unwrap_or(u32::MAX),
            });
        }
        if let Some(&mat) = level.cells.iter().find(|m| tables.mat(**m).is_none()) {
            return Err(InitError::UnknownMaterial { mat });
        }
        let seats = init.seats.len();
        if seats == 0 || seats > MAX_SEATS {
            return Err(InitError::BadSeats {
                seats: u8::try_from(seats).unwrap_or(u8::MAX),
            });
        }
        let artificers: u16 = init.seats.iter().map(|s| u16::from(s.artificers)).sum();
        if init.seats.iter().any(|s| s.artificers == 0) || artificers > Sim::MAX_ARTIFICERS {
            return Err(InitError::BadArtificers { total: artificers });
        }
        if level.spawns.iter().any(|&(x, y)| x >= w || y >= h)
            || !crate::spawns_hold(usize::from(artificers), level.spawns.len())
        {
            return Err(InitError::BadSpawns);
        }
        for (i, seat) in init.seats.iter().enumerate() {
            if validate_spellbook(&tables, &seat.spellbook).is_err() {
                return Err(InitError::BadSpellbook {
                    seat: SeatId(i as u8), // i < MAX_SEATS
                });
            }
        }
        let mut sim = Sim::from_grid(
            tables,
            init.seed,
            w,
            h,
            &level.cells,
            seats as u8, // checked <= MAX_SEATS above
        );
        sim.state.config = init.config.clone();
        sim.install_pieces(level)?;
        sim.state.books = init.seats.iter().map(|s| s.spellbook.for_sim()).collect();
        let mut id = 0u8;
        for (si, seat) in init.seats.iter().enumerate() {
            for _ in 0..seat.artificers {
                let spawn = level.spawns[usize::from(id)];
                sim.state.artificers.push(Artificer::new(
                    id,
                    si as u8, // < MAX_SEATS
                    seat.team.0,
                    spawn,
                    init.config.hp,
                ));
                id += 1; // ≤ MAX_ARTIFICERS
            }
        }
        sim.start_turns();
        Ok(sim)
    }

    /// Builds a deterministic falling-sand preview over a raw material grid with no artificers
    /// (World Canvas live physics, MM-3). Validates dimensions and material ids; never panics.
    pub fn preview_grid(
        tables: Arc<Tables>,
        seed: u64,
        w: u16,
        h: u16,
        mats: &[crate::MatId],
        gravity: crate::GravityPreset,
        wind: crate::WindPreset,
    ) -> Result<Sim, InitError> {
        let n_cells = usize::from(w) * usize::from(h);
        if w == 0 || h == 0 || w > MAX_W || h > MAX_H || mats.len() != n_cells {
            return Err(InitError::BadLevelSize {
                w,
                h,
                cells: u32::try_from(mats.len()).unwrap_or(u32::MAX),
            });
        }
        if let Some(&mat) = mats.iter().find(|m| tables.mat(**m).is_none()) {
            return Err(InitError::UnknownMaterial { mat });
        }
        let mut sim = Sim::from_grid(tables, seed, w, h, mats, 1);
        sim.set_preview_env(gravity, wind);
        Ok(sim)
    }

    /// Updates gravity and wind presets for a running preview grid (`Sim::preview_grid`).
    pub fn set_preview_env(&mut self, gravity: crate::GravityPreset, wind: crate::WindPreset) {
        self.state.config.gravity = gravity;
        self.state.config.wind = wind;
        self.state.wind = match wind {
            crate::WindPreset::Calm => 0,
            crate::WindPreset::Gusty => 25,
            crate::WindPreset::Gale => 70,
        };
    }

    /// Paints a single cell between ticks (ephemeral World Canvas strokes while live physics runs).
    /// Out-of-bounds coordinates or unknown materials are ignored; never panics.
    pub fn paint_cell(&mut self, x: u16, y: u16, mat: crate::MatId) {
        if x >= self.state.w || y >= self.state.h || self.tables.mat(mat).is_none() {
            return;
        }
        let key = ca::tick_key(self.state.seed, self.state.tick, 0x0050_4149_4E54);
        let fresh = self.new_cell(mat, ca::cell_rng(key, x, y));
        self.put(x, y, fresh);
    }

    /// Home Lab only. This movement rule travels through shared snapshots
    /// with the rest of the world's live state.
    pub fn new_lab(tables: Arc<Tables>, init: &MatchInit) -> Result<Sim, InitError> {
        let mut sim = Self::new_open_sandbox(tables, init)?;
        if let Some(live) = &mut sim.state.live {
            live.lab_walk = true;
        }
        Ok(sim)
    }

    /// Builds an open multi-seat Sandbox session (`Lab-1`, `hub-spec.md` §5.1–§5.4).
    /// Allows `0..=6` initial seats; more seats may be added and removed dynamically with
    /// [`Sim::add_seat`] and [`Sim::remove_seat`].
    pub fn new_open_sandbox(tables: Arc<Tables>, init: &MatchInit) -> Result<Sim, InitError> {
        let level = &init.level;
        let (w, h) = (level.w, level.h);
        let n_cells = usize::from(w) * usize::from(h);
        if w == 0 || h == 0 || w > MAX_W || h > MAX_H || level.cells.len() != n_cells {
            return Err(InitError::BadLevelSize {
                w,
                h,
                cells: u32::try_from(level.cells.len()).unwrap_or(u32::MAX),
            });
        }
        if let Some(&mat) = level.cells.iter().find(|m| tables.mat(**m).is_none()) {
            return Err(InitError::UnknownMaterial { mat });
        }
        let seats = init.seats.len();
        if seats > MAX_SEATS {
            return Err(InitError::BadSeats {
                seats: u8::try_from(seats).unwrap_or(u8::MAX),
            });
        }
        let artificers: u16 = init.seats.iter().map(|s| u16::from(s.artificers)).sum();
        if init.seats.iter().any(|s| s.artificers == 0) || artificers > Sim::MAX_ARTIFICERS {
            return Err(InitError::BadArtificers { total: artificers });
        }
        if level.spawns.iter().any(|&(x, y)| x >= w || y >= h)
            || !crate::spawns_hold(usize::from(artificers), level.spawns.len())
        {
            return Err(InitError::BadSpawns);
        }
        for (i, seat) in init.seats.iter().enumerate() {
            if validate_spellbook(&tables, &seat.spellbook).is_err() {
                return Err(InitError::BadSpellbook {
                    seat: SeatId(i as u8),
                });
            }
        }
        let mut sim = Sim::from_grid(tables, init.seed, w, h, &level.cells, seats as u8);
        sim.state.config = MatchConfig {
            mode: MatchMode::Sandbox,
            ..init.config.clone()
        };
        sim.install_pieces(level)?;
        sim.state.books = init.seats.iter().map(|s| s.spellbook.for_sim()).collect();
        let mut id = 0u8;
        for (si, seat) in init.seats.iter().enumerate() {
            for _ in 0..seat.artificers {
                let spawn = level.spawns[usize::from(id)];
                sim.state.artificers.push(Artificer::new(
                    id,
                    si as u8,
                    seat.team.0,
                    spawn,
                    init.config.hp.max(1),
                ));
                id += 1;
            }
        }
        sim.start_live(live::LiveKind::OpenSandbox);
        Ok(sim)
    }
    /// A fresh state over a validated grid of materials: every cell initialised by its material
    /// (`aux` by role, shade by rng), every chunk awake.
    fn from_grid(
        tables: Arc<Tables>,
        seed: u64,
        w: u16,
        h: u16,
        mats: &[crate::MatId],
        seats: u8,
    ) -> Sim {
        let chunks = usize::from(w.div_ceil(CHUNK)) * usize::from(h.div_ceil(CHUNK));
        let state = State {
            tick: 0,
            seed,
            w,
            h,
            cells: vec![Cell::AIR; usize::from(w) * usize::from(h)],
            seats,
            wind: 0,
            woken: ca::Woken(vec![[0; CHUNK as usize]; chunks]),
            effects: VecDeque::new(),
            config: MatchConfig {
                mode: crate::MatchMode::Sandbox,
                ..MatchConfig::duel()
            },
            books: Vec::new(),
            artificers: Vec::new(),
            bodies: Vec::new(),
            strokes: Vec::new(),
            watches: Default::default(),
            next_body: 0,
            turn: TurnState::sandbox(),
            live: None,
            gas: None,
            rig: None,
        };
        let mut sim = Sim::from_state(tables, state);
        let key = ca::tick_key(seed, u32::MAX, ca::SALT_INIT);
        for y in 0..h {
            for x in 0..w {
                let i = usize::from(y) * usize::from(w) + usize::from(x);
                let r = ca::cell_rng(key, x, y);
                sim.state.cells[i] = sim.new_cell(mats[i], r);
            }
        }
        sim.wake_all();
        sim
    }

    fn from_state(tables: Arc<Tables>, state: State) -> Sim {
        let cw = state.w.div_ceil(CHUNK);
        let chunks = usize::from(cw) * usize::from(state.h.div_ceil(CHUNK));
        let mats = ca::mat_infos(&tables);
        Sim {
            whole_rects: ca::restless(&mats),
            mats,
            awake: state.woken.spans(),
            cur_woken: Vec::new(),
            cur_slot: Vec::new(),
            #[cfg(debug_assertions)]
            wakes: 0,
            #[cfg(debug_assertions)]
            check_unwoken: true,
            liquid_falls: vec![ca::LiquidFall::default(); usize::from(state.w)],
            state,
            tables,
            cw,
            chunk_hash: vec![0; chunks],
            chunk_dirty: vec![DIRTY_HASH | DIRTY_GAS; chunks],
            // Everything is new to the renderer.
            render_dirty: vec![true; chunks],
            cur: Vec::with_capacity(chunks),
            scan: None,
            flood: Vec::new(),
            flood_seen: Vec::new(),
            stats: TickStats::default(),
            line_flashes: VecDeque::new(),
            ball_traces: VecDeque::new(),
            warps: VecDeque::new(),
            discharges: VecDeque::new(),
            stands: false,
            emissions_left: 256,
            #[cfg(feature = "profile")]
            prof_clock: None,
            #[cfg(feature = "profile")]
            prof_totals: [0; PROFILE_PHASES],
            #[cfg(feature = "profile")]
            spell_profile: SpellProfile::default(),
            #[cfg(feature = "profile")]
            prof_last: 0,
            #[cfg(feature = "profile")]
            prof_ticks: 0,
        }
    }

    /// Enables/disables non-state phase timing (only with the `profile` feature).
    #[cfg(feature = "profile")]
    pub fn set_profiler(&mut self, clock: Option<fn() -> u64>) {
        self.prof_clock = clock;
        self.prof_totals = [0; PROFILE_PHASES];
        self.spell_profile = SpellProfile::default();
        self.prof_last = 0;
        self.prof_ticks = 0;
    }

    /// Accumulated nanoseconds per phase since `set_profiler` / last reset.
    #[cfg(feature = "profile")]
    pub fn profile_totals(&self) -> [u64; PROFILE_PHASES] {
        self.prof_totals
    }

    /// Decompose the body and gas portions of profile_totals().
    #[cfg(feature = "profile")]
    pub fn spell_profile(&self) -> SpellProfile {
        self.spell_profile
    }

    /// Number of timed ticks since `set_profiler` / last reset.
    #[cfg(feature = "profile")]
    pub fn profile_ticks(&self) -> u32 {
        self.prof_ticks
    }

    #[cfg(feature = "profile")]
    #[inline]
    pub(super) fn prof_start(&mut self) {
        if let Some(f) = self.prof_clock {
            self.prof_last = f();
        }
    }

    #[cfg(feature = "profile")]
    #[inline]
    pub(super) fn prof_mark(&mut self, phase: usize) {
        if let Some(f) = self.prof_clock {
            let now = f();
            self.prof_totals[phase] =
                self.prof_totals[phase].saturating_add(now.saturating_sub(self.prof_last));
            self.prof_last = now;
        }
    }

    #[cfg(feature = "profile")]
    #[inline]
    pub(super) fn prof_end(&mut self) {
        self.prof_ticks = self.prof_ticks.saturating_add(1);
    }

    /// What the next tick needs (tech §4.2): the active seat's input in `Action`, `Retreat`
    /// and `Sandbox`; nothing in the timed non-interactive phases, or when the active seat was
    /// removed (the machine then ends the phase itself); `Finished` once the match is over.
    pub fn needs(&self) -> Needs {
        self.needs_now()
    }

    /// Advances exactly one tick (tech §2.6). Pass `TickInput::default()` when
    /// [`Sim::needs`] is `Nothing`. Discrete happenings are appended to `out`. Once the match
    /// is finished, ticks are no-ops.
    pub fn tick(&mut self, input: TickInput, out: &mut Vec<SimEvent>) {
        if self.state.live.is_some() {
            self.tick_multi(&[input], out);
            return;
        }
        let needs = self.needs();
        if let Needs::Finished(_) = needs {
            return;
        }
        self.stats = TickStats::default();
        self.emissions_left = 256;
        #[cfg(feature = "profile")]
        self.prof_start();
        self.announce(out);
        self.stands = self.world_stands();
        self.start_damage_tick();
        let walk = self.stands.then(|| self.take_dealt());

        // 1. Input: applied only on interactive ticks.
        let intent = match needs {
            Needs::Input(_) => self.apply_input(&input, out),
            _ => 0,
        };
        #[cfg(feature = "profile")]
        self.prof_mark(0);
        let active = match self.state.turn.phase {
            TurnPhase::Action | TurnPhase::Retreat | TurnPhase::Sandbox => {
                Some(self.state.turn.active_artificer).filter(|&w| w != NONE)
            }
            _ => None,
        };
        let panic = self.state.turn.phase == TurnPhase::Retreat;
        // A cast sets the world going at once, with its first damage tick.
        self.stands = self.world_stands();
        if let Some(walk) = walk {
            if self.stands {
                self.put_dealt(&walk);
            } else {
                self.stats.damage_tick = true;
            }
        }
        let before = active.and_then(|id| self.artificer_index(id)).map(|i| {
            let w = &self.state.artificers[i];
            (i, (w.x, w.y))
        });

        // 2. Artificers; 3. bodies; 4. effects, up to budget; 5. the automaton (its reactions queue
        // effects for next tick); 6. artificer–world contact; 7. the turn machine.
        self.step_artificers(active, intent, panic, out);
        #[cfg(feature = "profile")]
        self.prof_mark(1);
        if self.state.config.mode == MatchMode::Sandbox {
            self.step_solo_sandbox_hover(active, intent);
        }
        self.step_bodies(out);
        #[cfg(feature = "profile")]
        self.prof_mark(2);
        self.run_effects(out);
        self.step_pieces(out);
        #[cfg(feature = "profile")]
        self.prof_mark(3);
        self.ca_step();
        #[cfg(feature = "profile")]
        self.prof_mark(4);
        let mover = before.and_then(|(i, at)| {
            let w = &self.state.artificers[i];
            ((w.x, w.y) != at).then_some(w.id)
        });
        self.contact_artificers(mover, out);
        self.burn_final_tide(out);
        self.step_storm(out);
        #[cfg(feature = "profile")]
        self.prof_mark(5);
        self.step_turn(out);
        spell_profile!(self, gas_ns, self.step_gas(out));
        self.detach_lost_hosts();
        #[cfg(feature = "profile")]
        self.prof_mark(6);

        self.state.tick = self.state.tick.wrapping_add(1);
        #[cfg(feature = "profile")]
        self.prof_end();
    }

    /// Advances one multi-seat tick (`live-and-wego-spec.md` §1): one input per seat (indexed by
    /// `SeatId.0`), applied in a seat order that rotates every 60 ticks in Live Trial and open
    /// Sandbox. Falls back cleanly to [`Sim::tick`] in Turn-Based / solo Sandbox.
    pub fn tick_multi(&mut self, inputs: &[TickInput], out: &mut Vec<SimEvent>) {
        self.tick_multi_impl(inputs, out);
    }

    /// Dynamically adds a seat to an open Sandbox session (`hub-spec.md` §5.3–§5.4).
    /// Promotes a solo `MatchMode::Sandbox` sim to open Sandbox automatically. `at` is snapped
    /// through [`Sim::respawn_snap`] and falls back deterministically if invalid or omitted.
    pub fn add_seat(
        &mut self,
        seat: SeatId,
        start: SeatStart,
        at: Option<(u16, u16)>,
        out: &mut Vec<SimEvent>,
    ) -> Result<ArtificerId, RejectReason> {
        self.add_seat_impl(seat, start, at, out)
    }

    /// A late peer must not substitute its own recipes into a snapshot.
    /// Restore already validated book structure and checked module indices.
    pub fn workshop_books_only(&self) -> bool {
        self.state
            .books
            .iter()
            .all(|b| crate::workshop_book(&self.tables, b))
    }

    /// `xxh3_64` over chunk hashes (row-major), then the serialised non-grid state, then the
    /// tick (tech §2.7). Only hash-dirty chunks are recomputed; hence `&mut self`.
    pub fn state_hash(&mut self) -> u64 {
        let s = &self.state;
        let cw = s.w.div_ceil(CHUNK);
        let ch = s.h.div_ceil(CHUNK);
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        let mut row_bytes = [0u8; (CHUNK as usize) * 4];
        for cy in 0..ch {
            for cx in 0..cw {
                let ci = usize::from(cy) * usize::from(cw) + usize::from(cx);
                if self.chunk_dirty[ci] & DIRTY_HASH != 0 {
                    let mut ch_hasher = xxhash_rust::xxh3::Xxh3::new();
                    let x0 = cx * CHUNK;
                    let x1 = (x0 + CHUNK).min(s.w);
                    for y in (cy * CHUNK)..((cy * CHUNK + CHUNK).min(s.h)) {
                        let row = usize::from(y) * usize::from(s.w);
                        let mut n = 0usize;
                        for c in &s.cells[row + usize::from(x0)..row + usize::from(x1)] {
                            row_bytes[n..n + 4].copy_from_slice(&c.to_bytes());
                            n += 4;
                        }
                        ch_hasher.update(&row_bytes[..n]);
                    }
                    self.chunk_hash[ci] = ch_hasher.digest();
                    self.chunk_dirty[ci] &= !DIRTY_HASH;
                }
                hasher.update(&self.chunk_hash[ci].to_le_bytes());
            }
        }
        // Non-grid state, in canonical order: bodies, artificers, effects, turn state, tick.
        hasher.update(&s.seed.to_le_bytes());
        hasher.update(&[s.seats, s.wind as u8]);
        // Serialising plain owned data directly into the hasher cannot fail.
        let _ = postcard::serialize_with_flavor(
            &(
                &s.woken,
                &s.bodies,
                &s.strokes,
                &s.watches,
                s.next_body,
                &s.artificers,
                &s.effects,
                &s.turn,
                &s.config,
                &s.books,
            ),
            Xxh3Flavor::new(&mut hasher),
        );
        if let Some(live) = &s.live {
            let _ = postcard::serialize_with_flavor(live, Xxh3Flavor::new(&mut hasher));
        }
        if let Some(rig) = &s.rig {
            let _ = postcard::serialize_with_flavor(rig, Xxh3Flavor::new(&mut hasher));
        }
        if let Some(gas) = &s.gas {
            gas.hash_into(&mut hasher);
        }
        hasher.update(&s.tick.to_le_bytes());
        hasher.digest()
    }

    /// Canonical `postcard` snapshot (tech §2.2 rule 8). Tables are identified by hash only.
    pub fn snapshot(&self) -> Vec<u8> {
        let s = &self.state;
        // Exact size for the 4-byte cells plus bounded headroom for non-grid state so Large
        // snapshots allocate once instead of doubling from 2 MiB to 4 MiB.
        let stroke_bytes: usize = s.strokes.iter().map(|st| st.pts.len() * 4 + 32).sum();
        let cap = 32
            + s.cells.len() * 4
            + s.woken.0.len() * 130
            + s.effects.len() * 24
            + s.books.len() * 512
            + s.artificers.len() * 128
            + s.bodies.len() * 128
            + stroke_bytes
            + s.watches.snapshot_reserve()
            + if s.live.is_some() { 1024 } else { 0 }
            + if s.gas.is_some() { 100 * 1024 } else { 0 }
            + 1024;
        let snap = SnapshotRef {
            sim_version: SIM_VERSION,
            content_hash: self.tables.content_hash,
            state: s,
        };
        // Serialising plain borrowed data into a Vec cannot fail.
        postcard::serialize_with_flavor(&snap, VecFlavor(Vec::with_capacity(cap)))
            .unwrap_or_default()
    }

    /// Inverse of [`Sim::snapshot`]: `restore(snapshot(s))` hashes identically to `s` (INV-3).
    /// Fully validates untrusted bytes against `tables` (`hub-spec.md` §5.4).
    pub fn restore(tables: Arc<Tables>, bytes: &[u8]) -> Result<Sim, RestoreError> {
        Sim::restore_validated(tables, bytes)
    }

    /// Continuous activity of the last tick: per-audio-class counters and centroids (tech §2.6).
    /// Not state; reset at the start of every tick.
    pub fn stats(&self) -> &TickStats {
        &self.stats
    }

    /// Appends the cell rectangles changed since the last drain (row-major, chunk-aligned and
    /// clipped to the grid) and clears them (tech §2.8). After `new` or `restore` the first drain
    /// covers the whole grid.
    pub fn drain_render_dirty(&mut self, out: &mut Vec<DirtyRect>) {
        let (w, h) = (self.state.w, self.state.h);
        let cw = w.div_ceil(CHUNK);
        for (i, dirty) in self.render_dirty.iter_mut().enumerate() {
            if !core::mem::take(dirty) {
                continue;
            }
            let i = i as u16; // at most 32 × 18 chunks
            let (x, y) = ((i % cw) * CHUNK, (i / cw) * CHUNK);
            out.push(DirtyRect {
                x,
                y,
                w: CHUNK.min(w - x),
                h: CHUNK.min(h - y),
            });
        }
    }

    /// Every artificer in ascending id, dead ones included.
    pub fn artificers(&self) -> Vec<ArtificerView> {
        self.state
            .artificers
            .iter()
            .map(|w| {
                let (px, py) = w.px();
                ArtificerView {
                    id: ArtificerId(w.id),
                    seat: (w.seat != NO_SEAT).then_some(SeatId(w.seat)),
                    team: TeamId(w.team),
                    pos: w.centre(),
                    vx: w.vx,
                    vy: w.vy,
                    facing: if w.facing_left {
                        Facing::Left
                    } else {
                        Facing::Right
                    },
                    hp: w.hp,
                    max_hp: w.max_hp,
                    hover: u8::try_from(w.hover / 100).unwrap_or(100),
                    stains: w.stains,
                    grounded: w.grounded,
                    hovering: w.hovering,
                    jumping: w.jump.airborne,
                    alive: w.alive,
                    standing_on: if w.grounded {
                        self.support_mat(px, py)
                    } else {
                        None
                    },
                    cooldowns: w.cooldowns,
                    swift_cooldown: w.swift_cd,
                }
            })
            .collect()
    }

    /// Resolve a replay marker from its actual recipe, independent of key number.
    pub fn ultimate_at(&self, seat: SeatId, slot: u8) -> bool {
        self.state
            .books
            .get(usize::from(seat.0))
            .and_then(|book| book.slot(slot))
            .is_some_and(|(spell, _)| crate::legacy_ultimate(&self.tables, &spell.0))
    }

    /// Keep a short history for frames that span multiple simulation ticks.
    /// No event is replayed here. A flash only draws on a matching body ID.
    pub fn recent_lines(&self) -> impl Iterator<Item = crate::view::LineFlash> + '_ {
        self.line_flashes
            .iter()
            .rev()
            .take_while(|(tick, _)| self.state.tick.wrapping_sub(*tick) <= 16)
            .map(|(_, line)| *line)
    }

    /// Lightning that ran through a cloud in the last [`crate::view::Discharge::TICKS`] ticks, oldest first. The
    /// pulse at the end of a charged plume is not in it. Never part of a snapshot, replay or state hash.
    pub fn recent_discharges(&self) -> impl Iterator<Item = &crate::view::Discharge> + '_ {
        let recent = |tick| self.state.tick.wrapping_sub(tick) < crate::view::Discharge::TICKS;
        self.discharges.iter().filter(move |d| recent(d.tick))
    }

    /// Newest first. Never part of a snapshot, replay or state hash.
    pub fn recent_ball_traces(&self) -> impl Iterator<Item = crate::view::BallTrace> + '_ {
        self.ball_traces.iter().rev().map_while(|(tick, trace)| {
            let age = self.state.tick.wrapping_sub(*tick).saturating_sub(1);
            (age < crate::view::BallTrace::TICKS).then_some(crate::view::BallTrace {
                age: age as u8,
                ..*trace
            })
        })
    }

    /// Renderer-only material bindings, in the same ascending id order as bodies().
    /// Two simultaneous flasks can use the same delivery module with different materials.
    pub fn body_materials(&self) -> impl Iterator<Item = (BodyId, crate::MatId)> + '_ {
        self.state.bodies.iter().filter_map(|b| {
            b.node
                .mat
                .or(b.node.element)
                .or(b.node.trail)
                .or(b.node.deposit)
                .map(|mat| (BodyId(b.id), mat))
        })
    }

    /// Every live body in ascending id.
    pub fn bodies(&self) -> Vec<BodyView> {
        self.state
            .bodies
            .iter()
            .map(|b| BodyView {
                id: BodyId(b.id),
                kind: BodyKind::Projectile {
                    module: b.node.module,
                },
                owner: ArtificerId(b.owner),
                pos: crate::Px {
                    x: b.x >> 8,
                    y: b.y >> 8,
                },
                vx: b.vx,
                vy: b.vy,
                burrowing: b.burrowing,
            })
            .collect()
    }

    /// The aim preview (Fable's ruling, tech §2.3, §5.3): where `artificer`'s `wand` would fly at
    /// `aim` and `power` if cast now. Pure: no state change, no events. `out` is cleared and
    /// reused. Frozen world (no automaton, no effects). Includes companion paths. Trigger payloads are not
    /// followed. `max_ticks` is clamped to 600.
    ///
    /// Errors: `BadTarget` for an unknown artificer, `BadSpell`, `BadPower`, `CannotCast` (a artificer
    /// that cannot act). Cooldown never blocks a preview.
    pub fn preview_shot(
        &self,
        artificer: ArtificerId,
        slot: u8,
        aim: crate::Angle,
        power: u8,
        max_ticks: u16,
        out: &mut crate::ShotPreview,
    ) -> Result<(), crate::RejectReason> {
        self.preview::<false, false, false>(artificer, slot, aim, power, max_ticks, None, out)
            .map(drop)
    }

    /// The same frozen-world lead path as preview_shot, plus every other ray
    /// of the opening volley for rendering. Delayed payloads are not traced.
    /// Bots keep the cheaper preview_shot path and its original result.
    pub fn preview_volley(
        &self,
        artificer: ArtificerId,
        slot: u8,
        aim: crate::Angle,
        power: u8,
        max_ticks: u16,
        out: &mut crate::ShotPreview,
    ) -> Result<(), crate::RejectReason> {
        self.preview::<true, false, false>(artificer, slot, aim, power, max_ticks, None, out)
            .map(drop)
    }

    /// The aim guide a player sees. Fills large gaps along the actual sweeps, starting at each
    /// ray's muzzle (including Blink), and adds the fall of each Volcano to the ground. Bot
    /// previews keep per-tick timing.
    pub fn preview_guide(
        &self,
        artificer: ArtificerId,
        slot: u8,
        aim: crate::Angle,
        power: u8,
        max_ticks: u16,
        out: &mut crate::ShotPreview,
    ) -> Result<(), crate::RejectReason> {
        self.preview_guide_from(artificer, slot, aim, power, max_ticks, None, out)
    }

    /// [`Sim::preview_guide`] for a caster in the pose `from`: the shot starts
    /// there. `None` uses the caster as the sim has it.
    #[allow(clippy::too_many_arguments)] // one aim, a starting pose and the path to fill
    pub fn preview_guide_from(
        &self,
        artificer: ArtificerId,
        slot: u8,
        aim: crate::Angle,
        power: u8,
        max_ticks: u16,
        from: Option<crate::Pose>,
        out: &mut crate::ShotPreview,
    ) -> Result<(), crate::RejectReason> {
        self.preview::<true, true, false>(artificer, slot, aim, power, max_ticks, from, out)
            .map(drop)
    }

    /// Fill the same guide and return the positions of risky contacts in
    /// its opening volley. Includes Split companions. A warning is purely
    /// advisory and never changes the shot, its preview or its legality.
    /// Only the league's guided scripts use it. Players see no warning.
    pub fn guide_warnings(
        &self,
        artificer: ArtificerId,
        slot: u8,
        aim: crate::Angle,
        power: u8,
        max_ticks: u16,
        out: &mut crate::ShotPreview,
    ) -> Result<Vec<crate::Px>, crate::RejectReason> {
        self.guide_warnings_from(artificer, slot, aim, power, max_ticks, None, out)
    }

    /// [`Sim::guide_warnings`] for a caster in the pose `from`: the shot starts
    /// there, and that is the body it could hurt. `None` uses the caster as the sim has it.
    #[allow(clippy::too_many_arguments)] // one aim, a starting pose and the path to fill
    pub fn guide_warnings_from(
        &self,
        artificer: ArtificerId,
        slot: u8,
        aim: crate::Angle,
        power: u8,
        max_ticks: u16,
        from: Option<crate::Pose>,
        out: &mut crate::ShotPreview,
    ) -> Result<Vec<crate::Px>, crate::RejectReason> {
        self.preview::<true, true, true>(artificer, slot, aim, power, max_ticks, from, out)
    }

    /// The shared Practice switch, including after a snapshot join.
    pub fn walking_dummies(&self) -> bool {
        self.state.turn.walk_dummies
    }

    /// The turn machine's state.
    pub fn turn(&self) -> TurnView {
        let t = &self.state.turn;
        let sandbox = t.phase == TurnPhase::Sandbox;
        TurnView {
            phase: t.phase,
            turn: t.turn,
            round: t.round,
            active_seat: (!sandbox || !self.state.artificers.is_empty())
                .then_some(SeatId(t.active_seat)),
            active_artificer: (t.active_artificer != NONE)
                .then_some(ArtificerId(t.active_artificer)),
            ticks_left: self.ticks_left(),
            ticks_in_phase: t.ticks_in_phase,
            wind: self.state.wind,
            cast_this_turn: t.cast,
            swift_used: t.swift_used,
            sudden_death: t.sudden_death,
            outcome: t.outcome,
        }
    }

    /// INV-5, INV-6, INV-8 and INV-12 (tech §5.5): HP, hover, stain gauges and spell cooldowns
    /// within bounds; no living artificer inside terrain for over 30 ticks; at most `MAX_BODIES` bodies;
    /// in `Action`, the active artificer has at least one spell with cooldown 0 unless a status
    /// forbids casting. Returns the first violation.
    pub fn check_actors(&self) -> Result<(), &'static str> {
        self.check_actors_inner(true)
    }

    /// Actor invariant check used by [`Sim::restore`]: enforces INV-5, INV-8, and Turn-Based
    /// INV-12 without rejecting a saturating `stuck > 30` counter (R2).
    pub(super) fn check_actors_for_restore(&self) -> Result<(), &'static str> {
        self.check_actors_inner(false)
    }

    fn check_actors_inner(&self, check_stuck: bool) -> Result<(), &'static str> {
        for w in &self.state.artificers {
            if w.hp > w.max_hp {
                return Err("hp above max");
            }
            if w.hover > actors::HOVER_FULL {
                return Err("hover above full");
            }
            if w.stains.iter().any(|&g| g > 100) {
                return Err("stain gauge above 100");
            }
            if w.cooldowns.iter().any(|&c| c > crate::MAX_COOLDOWN) {
                return Err("INV-5: spell cooldown above MAX_COOLDOWN");
            }
            if !w.alive && w.hp > 0 {
                return Err("dead artificer with hp");
            }
            if check_stuck && w.alive && w.stuck > 30 {
                return Err("INV-6: artificer inside terrain for over 30 ticks");
            }
        }
        if self.state.bodies.len() > actors::MAX_BODIES {
            return Err("too many bodies");
        }
        if self.state.strokes.len() > crate::MAX_LIVE_STROKES {
            return Err("INV-8: too many live strokes");
        }
        if self.state.turn.phase == TurnPhase::Action
            && let Some(w) = self
                .state
                .artificers
                .iter()
                .find(|w| w.id == self.state.turn.active_artificer && w.standing())
            && !status::active(&self.tables, w, crate::tables::StatusKind::Polymorphed)
            && !w.cooldowns.contains(&0)
        {
            return Err("INV-12: active artificer in Action has no ready spell");
        }
        Ok(())
    }

    /// The current tick (ticks applied since `new`).
    pub fn tick_count(&self) -> u32 {
        self.state.tick
    }

    /// Grid size `(w, h)` in cells.
    pub fn size(&self) -> (u16, u16) {
        (self.state.w, self.state.h)
    }

    /// The flat row-major cell array; also the GPU texture's bytes (tech §2.8).
    pub fn cells(&self) -> &[Cell] {
        &self.state.cells
    }

    /// The tables this sim runs on.
    pub fn tables(&self) -> &Arc<Tables> {
        &self.tables
    }

    /// Number of grid effects currently queued (tech §2.6 step 4).
    pub fn effects_queued(&self) -> u32 {
        u32::try_from(self.state.effects.len()).unwrap_or(u32::MAX)
    }

    /// Takes `seat` out of the match (tech §4.3 `Ctl::SeatLeft` / `Ctl::Concede`). This is the
    /// whole instruction: `proto::Lockstep` must not also feed `EndTurn`.
    ///
    /// The seat stops counting for the win check at once and is never active again; its
    /// artificers stay in the world, inert, until the next `TurnResolve` removes them. If the seat
    /// is active in `Action` or `Retreat`, [`Sim::needs`] turns to `Nothing` and the machine
    /// ends the phase on the next tick (`Action` → `TurnResolve`, `Retreat` → `Chaos`). If the
    /// removal leaves at most one team in play, any `Action` phase ends the same way, whoever's
    /// turn it is.
    ///
    /// Legal at any tick; `proto::Lockstep` calls it at a point fixed by the log, at most once
    /// per seat. An out-of-range seat is ignored; never panics.
    pub fn remove_seat(&mut self, seat: SeatId) {
        self.remove_seat_now(seat);
    }

    /// INV-4 (tech §5.5): every cell has a valid material, an `aux` in range for its role and
    /// flags legal for its material, and no `MOVED` flag (checked between ticks). Returns the
    /// first offending cell.
    pub fn check_cells(&self) -> Result<(), CellViolation> {
        let w = self.state.w;
        for (i, c) in self.state.cells.iter().enumerate() {
            if let Some(why) = self.cell_violation(*c) {
                let i = i as u32; // at most 1024 × 576 cells
                return Err(CellViolation {
                    x: (i % u32::from(w)) as u16,
                    y: (i / u32::from(w)) as u16,
                    cell: *c,
                    why,
                });
            }
        }
        Ok(())
    }
}

/// An INV-4 failure: where, what, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellViolation {
    pub x: u16,
    pub y: u16,
    pub cell: Cell,
    pub why: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Act;

    fn init(seed: u64) -> MatchInit {
        MatchInit::duel(seed, &Tables::minimal())
    }

    fn input_for(tick: u32) -> TickInput {
        TickInput {
            buttons: (tick % 7) as u8,
            aim: (tick.wrapping_mul(977) & 0xFFFF) as u16,
            act: if tick % 50 == 49 {
                Some(Act::Cast { slot: 1, power: 60 })
            } else {
                None
            },
        }
    }

    fn run(seed: u64, ticks: u32) -> Vec<u64> {
        let mut sim = Sim::new(Arc::new(Tables::minimal()), &init(seed)).unwrap();
        let mut out = Vec::new();
        (0..ticks)
            .map(|t| {
                sim.tick(input_for(t), &mut out);
                sim.state_hash()
            })
            .collect()
    }

    /// INV-1: same inputs, same build → identical hashes.
    #[test]
    fn inv1_replay_is_reproducible() {
        assert_eq!(run(7, 200), run(7, 200));
        assert_ne!(run(7, 200), run(8, 200), "the seed must matter");
    }

    /// The hash depends on the input log, not just the seed.
    #[test]
    fn inputs_change_the_hash() {
        let tables = Arc::new(Tables::minimal());
        let mut a = Sim::new(tables.clone(), &init(1)).unwrap();
        let mut out = Vec::new();
        while a.needs() == Needs::Nothing {
            a.tick(TickInput::default(), &mut out);
        }
        let mut b = a.clone();
        a.tick(TickInput::default(), &mut out);
        b.tick(
            TickInput {
                buttons: crate::buttons::LEFT,
                ..TickInput::default()
            },
            &mut out,
        );
        assert_ne!(a.state_hash(), b.state_hash());
    }

    /// The incremental hash equals a from-scratch hash.
    #[test]
    fn incremental_hash_matches_fresh_hash() {
        let tables = Arc::new(Tables::minimal());
        let mut sim = Sim::new(tables.clone(), &init(3)).unwrap();
        let mut out = Vec::new();
        for t in 0..100 {
            sim.tick(input_for(t), &mut out);
            let _ = sim.state_hash();
        }
        let mut fresh = Sim::from_state(tables, sim.state.clone());
        assert_eq!(sim.state_hash(), fresh.state_hash());
    }

    /// INV-3: `restore(snapshot(s))` hashes equal to `s`, and continues identically.
    #[test]
    fn snapshot_ref_bytes_match_owned_snapshot() {
        let tables = Arc::new(Tables::phase1_stub());
        let init = MatchInit::duel(1, &tables);
        let sim = Sim::new(tables, &init).unwrap();
        let borrowed = sim.snapshot();
        let owned = postcard::to_allocvec(&Snapshot {
            sim_version: SIM_VERSION,
            content_hash: sim.tables.content_hash,
            state: sim.state.clone(),
        })
        .unwrap();
        assert_eq!(borrowed, owned);
    }

    #[test]
    fn streaming_state_hash_matches_contiguous_reference() {
        let tables = Arc::new(Tables::minimal());
        let mut sim = Sim::new(tables.clone(), &init(7)).unwrap();
        let mut out = Vec::new();
        for t in 0..30 {
            sim.tick(input_for(t), &mut out);
        }
        // Enable active gas state so both `Xxh3Flavor` and `GasField::hash_into` are exercised.
        let mut gas = GasField::new();
        gas.demo = true;
        gas.demo_tick = 11;
        gas.vx[5] = -321;
        gas.vy[6] = 654;
        gas.press[7] = -12;
        gas.miasma[8] = 2048;
        gas.neutral[77] = 1400;
        gas.flam_x[9] = 42;
        gas.flam_y[10] = 21;
        sim.state.gas = Some(gas);
        let streamed = sim.state_hash();

        let s = &sim.state;
        let cw = s.w.div_ceil(CHUNK);
        let ch = s.h.div_ceil(CHUNK);
        let mut buf = Vec::new();
        let mut row_bytes = Vec::new();
        for cy in 0..ch {
            for cx in 0..cw {
                row_bytes.clear();
                let x0 = cx * CHUNK;
                let x1 = (x0 + CHUNK).min(s.w);
                for y in (cy * CHUNK)..((cy * CHUNK + CHUNK).min(s.h)) {
                    let row = usize::from(y) * usize::from(s.w);
                    for c in &s.cells[row + usize::from(x0)..row + usize::from(x1)] {
                        row_bytes.extend_from_slice(&c.to_bytes());
                    }
                }
                buf.extend_from_slice(&xxhash_rust::xxh3::xxh3_64(&row_bytes).to_le_bytes());
            }
        }
        buf.extend_from_slice(&s.seed.to_le_bytes());
        buf.push(s.seats);
        buf.push(s.wind as u8);
        buf.extend_from_slice(
            &postcard::to_allocvec(&(
                &s.woken,
                &s.bodies,
                &s.strokes,
                &s.watches,
                s.next_body,
                &s.artificers,
                &s.effects,
                &s.turn,
                &s.config,
                &s.books,
            ))
            .unwrap(),
        );
        if let Some(live) = &s.live {
            buf.extend_from_slice(&postcard::to_allocvec(live).unwrap());
        }
        if let Some(gas) = &s.gas {
            buf.push(u8::from(gas.demo));
            buf.extend_from_slice(&gas.demo_tick.to_le_bytes());
            buf.push(u8::from(gas.mask_dirty));
            buf.extend_from_slice(&gas.last_world_w.to_le_bytes());
            buf.extend_from_slice(&gas.last_world_h.to_le_bytes());
            buf.extend_from_slice(&gas.solid);
            for v in &gas.vx {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            for v in &gas.vy {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            for p in &gas.press {
                buf.extend_from_slice(&p.to_le_bytes());
            }
            for d in &gas.neutral {
                buf.extend_from_slice(&d.to_le_bytes());
            }
            for d in &gas.miasma {
                buf.extend_from_slice(&d.to_le_bytes());
            }
            for d in &gas.brine {
                buf.extend_from_slice(&d.to_le_bytes());
            }
            for d in &gas.ether {
                buf.extend_from_slice(&d.to_le_bytes());
            }
            for d in &gas.steam {
                buf.extend_from_slice(&d.to_le_bytes());
            }
            for d in &gas.flame {
                buf.extend_from_slice(&d.to_le_bytes());
            }
            for d in &gas.gust {
                buf.extend_from_slice(&d.to_le_bytes());
            }
            buf.extend_from_slice(&gas.owner);
            buf.extend_from_slice(&gas.hot);
            for fx in &gas.flam_x {
                buf.extend_from_slice(&fx.to_le_bytes());
            }
            for fy in &gas.flam_y {
                buf.extend_from_slice(&fy.to_le_bytes());
            }
            buf.extend_from_slice(&postcard::to_allocvec(&gas.effects).unwrap());
        }
        buf.extend_from_slice(&s.tick.to_le_bytes());
        assert_eq!(streamed, xxhash_rust::xxh3::xxh3_64(&buf));
    }

    #[test]
    fn snapshot_and_restore_presize_large_map_without_doubling() {
        let tables = Arc::new(Tables::minimal());
        let mut init = init(11);
        init.level = crate::Level {
            piece_set: None,
            w: MAX_W,
            h: MAX_H,
            cells: vec![crate::MatId::AIR; usize::from(MAX_W) * usize::from(MAX_H)],
            spawns: vec![(64, 64), (128, 64)],
        };
        let mut sim = Sim::new(tables.clone(), &init).unwrap();
        let snap = sim.snapshot();
        // Large map raw cells are 2.25 MiB; pre-sized buffer must stay well below 4 MiB doubling.
        assert!(
            snap.capacity() < 3 * 1024 * 1024,
            "unexpected snapshot capacity {}",
            snap.capacity()
        );
        let mut restored = Sim::restore(tables, &snap).unwrap();
        assert_eq!(
            restored.state.cells.capacity(),
            usize::from(MAX_W) * usize::from(MAX_H)
        );
        assert_eq!(restored.state_hash(), sim.state_hash());
    }

    #[test]
    fn inv3_snapshot_round_trip() {
        let tables = Arc::new(Tables::minimal());
        let mut sim = Sim::new(tables.clone(), &init(5)).unwrap();
        let mut out = Vec::new();
        for t in 0..60 {
            sim.tick(input_for(t), &mut out);
        }
        let mut restored = Sim::restore(tables, &sim.snapshot()).unwrap();
        assert_eq!(restored.state_hash(), sim.state_hash());
        for t in 60..120 {
            sim.tick(input_for(t), &mut out);
            restored.tick(input_for(t), &mut out);
        }
        assert_eq!(restored.state_hash(), sim.state_hash());
    }

    #[test]
    fn restore_rejects_garbage_and_other_content() {
        let tables = Arc::new(Tables::minimal());
        assert_eq!(
            Sim::restore(tables.clone(), &[1, 2, 3]).unwrap_err(),
            RestoreError::Malformed
        );
        let snap = Sim::new(tables, &init(1)).unwrap().snapshot();
        let other = Arc::new(Tables {
            content_hash: 99,
            ..Tables::minimal()
        });
        assert_eq!(
            Sim::restore(other, &snap).unwrap_err(),
            RestoreError::ContentHash { found: 0 }
        );
    }

    #[test]
    fn new_rejects_bad_init_without_panicking() {
        let tables = Arc::new(Tables::minimal());
        let mut bad = init(1);
        bad.level.cells.pop();
        assert!(matches!(
            Sim::new(tables.clone(), &bad),
            Err(InitError::BadLevelSize { .. })
        ));
        let mut bad = init(1);
        bad.level.cells[0] = crate::MatId(63);
        assert!(matches!(
            Sim::new(tables.clone(), &bad),
            Err(InitError::UnknownMaterial { .. })
        ));
        let mut bad = init(1);
        bad.seats.clear();
        assert!(matches!(
            Sim::new(tables.clone(), &bad),
            Err(InitError::BadSeats { .. })
        ));
        let mut bad = init(1);
        bad.seats[1].artificers = 0;
        assert!(matches!(
            Sim::new(tables.clone(), &bad),
            Err(InitError::BadArtificers { .. })
        ));
        let mut bad = init(1);
        bad.level.spawns.truncate(1);
        assert!(matches!(
            Sim::new(tables.clone(), &bad),
            Err(InitError::BadSpawns)
        ));
        let mut bad = init(1);
        bad.seats[1].spellbook.spells[2].0.clear();
        assert_eq!(
            Sim::new(tables, &bad).unwrap_err(),
            InitError::BadSpellbook { seat: SeatId(1) }
        );
    }

    #[test]
    fn render_dirty_covers_the_grid_then_only_changes() {
        let tables = Arc::new(Tables::minimal());
        let mut sim = Sim::new(tables, &init(2)).unwrap();
        let mut rects = Vec::new();
        sim.drain_render_dirty(&mut rects);
        assert_eq!(rects.len(), 16 * 9);
        let cells: u32 = rects.iter().map(|r| u32::from(r.w) * u32::from(r.h)).sum();
        assert_eq!(cells, 512 * 288);
        rects.clear();
        sim.drain_render_dirty(&mut rects);
        assert!(rects.is_empty(), "drain clears");
        // A settled world: the first tick scans everything and changes nothing; then it sleeps.
        sim.tick(TickInput::default(), &mut Vec::new());
        assert_eq!(sim.stats().awake_chunks, 16 * 9);
        sim.drain_render_dirty(&mut rects);
        assert!(rects.is_empty(), "nothing moved");
        sim.tick(TickInput::default(), &mut Vec::new());
        assert_eq!(sim.stats().awake_chunks, 0);
    }

    /// Regression test (SB-1 flood stress): when solid terrain forms across `y = 0..ARTIFICER_H`
    /// while an artificer is against the top edge, `unstick` falls back downward instead of
    /// pinning the artificer at `py = 0` and tripping INV-6.
    #[test]
    fn unstick_escapes_downward_when_pinned_at_top_edge() {
        use crate::{Level, MatId, MatchMode, SeatInit, TombstoneMask};
        let tables = Arc::new(Tables::phase1_stub());
        let stone = MatId(
            tables
                .materials
                .iter()
                .position(|m| m.name == "Stone")
                .expect("Stone") as u8,
        );
        let mut lv = Level::flat(128, 96);
        lv.spawns = vec![(64, 15)];
        // A solid Stone bar at y = 6..12 across the whole width leaves no room above y = 0.
        for y in 6..=12usize {
            for x in 0..128usize {
                lv.cells[y * 128 + x] = stone;
            }
        }
        let mut init = MatchInit {
            seed: 1,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                ..MatchConfig::duel()
            },
            level: lv,
            seats: vec![SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: tables.default_spellbook.clone(),
                tombstone: TombstoneMask::SOLID,
            }],
        };
        // Spawn top-left at y = 0 overlapping the Stone bar at y = 6..12.
        init.level.spawns = vec![(64, 13)];
        let mut sim = Sim::new(tables, &init).unwrap();
        let mut ev = Vec::new();
        for _ in 0..40 {
            ev.clear();
            sim.tick(TickInput::default(), &mut ev);
            sim.check_actors().expect("INV-6 must hold");
        }
        assert!(
            sim.artificers()[0].pos.y > 12,
            "artificer escaped below the top-edge Stone bar: {:?}",
            sim.artificers()[0].pos
        );
    }

    #[test]
    fn preview_grid_runs_ca_and_paint_cell_preserves_inv4() {
        let tables = Arc::new(Tables::phase1_stub());
        let powder = crate::MatId(
            tables
                .materials
                .iter()
                .position(|m| m.name == "Gunpowder")
                .unwrap() as u8,
        );
        let (w, h) = (32u16, 32u16);
        let mut mats = vec![crate::MatId::AIR; usize::from(w) * usize::from(h)];
        mats[usize::from(4u16) * usize::from(w) + 16] = powder;

        let mut sim = Sim::preview_grid(
            tables.clone(),
            42,
            w,
            h,
            &mats,
            crate::GravityPreset::Low,
            crate::WindPreset::Gale,
        )
        .unwrap();
        assert_eq!(sim.turn().wind, 70);
        let mut ev = Vec::new();
        for _ in 0..20 {
            ev.clear();
            sim.tick(TickInput::default(), &mut ev);
        }
        sim.check_cells().expect("INV-4 after preview ticks");
        // Powder fell down from y=4.
        assert_eq!(
            sim.cells()[usize::from(4u16) * usize::from(w) + 16].mat,
            crate::MatId::AIR
        );
        assert!(
            (5..h).any(|y| sim.cells()[usize::from(y) * usize::from(w) + 16].mat == powder),
            "powder should fall downward under preview_grid CA"
        );
        // Live painting between ticks wakes the neighbourhood and keeps INV-4 intact.
        sim.paint_cell(10, 2, powder);
        sim.check_cells().expect("INV-4 after paint_cell");
        sim.tick(TickInput::default(), &mut ev);
        sim.check_cells().expect("INV-4 after tick post-paint");
        assert_eq!(
            sim.cells()[usize::from(2u16) * usize::from(w) + 10].mat,
            crate::MatId::AIR
        );
        assert_eq!(
            sim.cells()[usize::from(3u16) * usize::from(w) + 10].mat,
            powder
        );
    }
}

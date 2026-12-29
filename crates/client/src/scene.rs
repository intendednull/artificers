//! What the client shows: content loading, the scene picker and the world source.
//!
//! [`WorldSource`] is either the real [`Sim`] (ticked at 60 Hz by [`crate::game`]) or the C1
//! synthetic churn grid. Both expose the same flat `&[Cell]` array and `drain_render_dirty`
//! contract, which is all the uploader ([`crate::world_render`]) sees.
//!
//! Starter maps come from `play::built_in_maps` through the real match-start path
//! (`content::local_start` → `content::resolve`), exactly as a local match will. The other sim
//! scenes build a [`MatchInit`] here from a handmade cavern.

use std::sync::Arc;

use bevy::prelude::*;
use content::present::Presentation;
use content::schema::ContentSet;
use sim::{
    ArtificerView, BodyView, Cell, DirtyRect, Level, MatId, MatchConfig, MatchInit, SeatId,
    SeatInit, Sim, Spellbook, Tables, TeamId, TombstoneMask, TurnView,
};

use crate::churn::{self, Churn};

/// Content compiled once at start-up from the embedded `content/` files.
#[derive(Resource)]
pub struct GameData {
    pub tables: Arc<Tables>,
    pub set: ContentSet,
    pub present: Presentation,
}

impl GameData {
    pub fn load() -> Result<GameData, String> {
        let files = content::builtin::files();
        let set = content::load(&files).map_err(|e| format!("content load: {e:?}"))?;
        let tables = content::compile(&set).map_err(|e| format!("content compile: {e:?}"))?;
        let present =
            content::load_presentation(&files, &set).map_err(|e| format!("presentation: {e:?}"))?;
        Ok(GameData {
            tables: Arc::new(tables),
            set,
            present,
        })
    }

    /// Material id by name; `Air` if absent (never panics on other content).
    pub fn mat(&self, name: &str) -> MatId {
        self.set
            .materials
            .iter()
            .find(|m| m.name == name)
            .map_or(MatId::AIR, |m| MatId(m.id))
    }
}

/// Which world to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// A shipped starter map by index into `content::builtin::LEVELS`, as a 1v1 duel.
    Starter(u8),
    /// Handmade cavern arena on the real sim: terrain, pool, lava, acid, a wooden bridge.
    Cavern,
    /// The cavern with a thick band of sand, water, oil and snow falling in: the CA busy.
    Storm,
    /// `MatchInit::duel`: the flat test arena.
    Flat,
    /// The C1 synthetic churn grid (no sim).
    Synthetic(Churn),
}

impl Scene {
    pub fn parse(s: &str) -> Option<Scene> {
        if let Some(i) = content::builtin::LEVELS.iter().position(|(id, _)| *id == s) {
            return Some(Scene::Starter(i as u8));
        }
        Some(match s {
            "cavern" => Scene::Cavern,
            "storm" => Scene::Storm,
            "flat" => Scene::Flat,
            "synthetic" | "synthetic-low" => Scene::Synthetic(Churn::Low),
            "synthetic-high" => Scene::Synthetic(Churn::High),
            "synthetic-max" => Scene::Synthetic(Churn::Max),
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Scene::Starter(i) => content::builtin::LEVELS
                .get(usize::from(i))
                .map_or("starter?", |(id, _)| id),
            Scene::Cavern => "cavern",
            Scene::Storm => "storm",
            Scene::Flat => "flat",
            Scene::Synthetic(Churn::Low) => "synthetic-low",
            Scene::Synthetic(Churn::High) => "synthetic-high",
            Scene::Synthetic(Churn::Max) => "synthetic-max",
        }
    }
}

/// The cells being shown and whatever drives them.
#[derive(Resource)]
pub enum WorldSource {
    Sim {
        sim: Box<Sim>,
        /// Level spawn pedestals, for the stand-in artificers until A2 fills `Sim::artificers`.
        spawns: Vec<(u16, u16)>,
        /// Resolved seat spellbooks (for element colours).
        books: Vec<Spellbook>,
    },
    Synthetic {
        grid: churn::Grid,
        cells: Vec<Cell>,
        churn: Churn,
    },
    /// A local match's lockstep sim (lives in [`crate::play`]): a per-frame copy of what changed.
    Match(Box<MatchView>),
}

/// The renderer's copy of a running match (the sim itself lives in the lockstep).
#[derive(Default)]
pub struct MatchView {
    pub biome: Option<crate::biome::Biome>,
    pub generation: u64,
    pub size: (u16, u16),
    pub shadow: Vec<Cell>,
    pub dirty: Vec<DirtyRect>,
    pub artificers: Vec<ArtificerView>,
    pub bodies: Vec<BodyView>,
    body_materials: Vec<(sim::BodyId, MatId)>,
    adornments: Vec<sim::view::BodyAdornments>,
    lines: Vec<sim::view::LineFlash>,
    traces: Vec<sim::view::BallTrace>,
    pub(crate) tick: u32,
    piece_set: Option<sim::BlobHash>,
    /// How often another world has taken this one's place.
    restores: u32,
    pub(crate) discharges: Vec<sim::view::Discharge>,
    leaders: Vec<sim::ArtificerId>,
    warps: Vec<(sim::Px, sim::view::WarpLanding, u8)>,
    grapples: Vec<(sim::Px, sim::Px)>,
    // Replace on each sync, including rollback, reconnect and replay seeks.
    fuses: Vec<(sim::Px, u16, u16)>,
    /// Somebody aims, so fuses at rest wait ([`sim::Sim::world_stands`]).
    world_stands: bool,
    phenomena: Vec<sim::view::Phenomenon>,
    triggers: Vec<crate::phenomena::Signal>,
    pub turn: Option<TurnView>,
    pub full_tide: bool,
    storm: Option<StormFrame>,
    pub books: Vec<Spellbook>,
    pub local_seat: Option<SeatId>,
    /// Active coarse-grid gas fluid snapshot, if any (`None` when idle).
    pub gas: Option<sim::GasSnapshot>,
}

fn find_leaders(sim: &Sim, all: &[ArtificerView], out: &mut Vec<sim::ArtificerId>) {
    out.clear();
    out.extend(all.iter().map(|w| w.id).filter(|id| sim.live_leads(*id)));
}

impl MatchView {
    /// A fresh copy of `sim`, wholly dirty.
    pub fn new(
        generation: u64,
        sim: &Sim,
        books: Vec<Spellbook>,
        local_seat: Option<SeatId>,
    ) -> MatchView {
        let size = sim.size();
        let mut v = MatchView {
            generation,
            size,
            shadow: sim.cells().to_vec(),
            books,
            local_seat,
            piece_set: sim.piece_set(),
            ..MatchView::default()
        };
        v.dirty.push(DirtyRect {
            x: 0,
            y: 0,
            w: size.0,
            h: size.1,
        });
        v.refresh_actors(sim);
        v
    }

    pub fn refresh_actors(&mut self, sim: &Sim) {
        self.artificers = sim.artificers();
        find_leaders(sim, &self.artificers, &mut self.leaders);
        self.bodies = sim.bodies();
        self.body_materials.clear();
        self.body_materials.extend(sim.body_materials());
        self.adornments.clear();
        self.adornments.extend(sim.body_adornments());
        self.lines.clear();
        self.lines.extend(sim.recent_lines());
        self.traces.clear();
        self.traces.extend(sim.recent_ball_traces());
        self.tick = sim.tick_count();
        self.discharges.clear();
        self.discharges.extend(sim.recent_discharges().cloned());
        self.warps.clear();
        self.warps.extend(sim.recent_warps());
        self.grapples.clear();
        self.grapples.extend(sim.carry_links());
        self.fuses.clear();
        self.fuses.extend(sim.pending_fuses());
        self.world_stands = sim.world_stands();
        self.phenomena.clear();
        self.phenomena.extend(sim.active_phenomena());
        self.triggers.clear();
        self.triggers.extend(crate::phenomena::pending(sim));
        self.turn = Some(sim.turn());
        self.full_tide = sim.full_lava_tide();
        self.storm = storm_frame(sim);
        self.gas = sim.gas_snapshot();
    }

    /// Drain the simulator's renderer-only rectangles. Repaint an entire
    /// restored snapshot even when it has the same dimensions and tick number.
    pub fn sync(&mut self, sim: &mut Sim, local_seat: Option<SeatId>, replaced: bool) {
        self.local_seat = local_seat;
        if sim.size() != self.size || sim.cells().len() != self.shadow.len() {
            let biome = self.biome;
            *self = MatchView::new(
                self.generation,
                sim,
                std::mem::take(&mut self.books),
                local_seat,
            );
            self.biome = biome;
            return;
        }
        let start = self.dirty.len();
        sim.drain_render_dirty(&mut self.dirty);
        let (w, h) = self.size;
        let stride = usize::from(w);
        let cells = sim.cells();
        let chunks = usize::from(w.div_ceil(32)) * usize::from(h.div_ceil(32));
        if replaced || (self.dirty.len() - start) * 2 > chunks {
            // One contiguous copy is cheaper than hundreds of strided copies. The rects stay, so
            // the upload still knows what changed, unless the cells are another world's.
            self.shadow.copy_from_slice(cells);
            if replaced {
                self.restores = self.restores.wrapping_add(1);
                self.piece_set = sim.piece_set();
                self.dirty.clear();
                self.dirty.push(DirtyRect { x: 0, y: 0, w, h });
            }
        } else {
            for r in &self.dirty[start..] {
                for y in r.y..r.y + r.h {
                    let x = usize::from(y) * stride + usize::from(r.x);
                    let row = x..x + usize::from(r.w);
                    self.shadow[row.clone()].copy_from_slice(&cells[row]);
                }
            }
        }
        self.artificers = sim.artificers();
        find_leaders(sim, &self.artificers, &mut self.leaders);
        self.bodies = sim.bodies();
        self.body_materials.clear();
        self.body_materials.extend(sim.body_materials());
        self.adornments.clear();
        self.adornments.extend(sim.body_adornments());
        self.lines.clear();
        self.lines.extend(sim.recent_lines());
        self.traces.clear();
        self.traces.extend(sim.recent_ball_traces());
        self.tick = sim.tick_count();
        self.discharges.clear();
        self.discharges.extend(sim.recent_discharges().cloned());
        self.warps.clear();
        self.warps.extend(sim.recent_warps());
        self.grapples.clear();
        self.grapples.extend(sim.carry_links());
        self.fuses.clear();
        self.fuses.extend(sim.pending_fuses());
        self.world_stands = sim.world_stands();
        self.phenomena.clear();
        self.phenomena.extend(sim.active_phenomena());
        self.triggers.clear();
        self.triggers.extend(crate::phenomena::pending(sim));
        self.turn = Some(sim.turn());
        self.full_tide = sim.full_lava_tide();
        self.storm = storm_frame(sim);
        // Skip cloning the ~37 KB GasSnapshot when the sim tick hasn't advanced.
        if replaced
            || !self
                .gas
                .as_ref()
                .is_some_and(|g| g.tick == sim.tick_count())
        {
            self.gas = sim.gas_snapshot();
        }
    }
}

impl WorldSource {
    pub fn build(scene: Scene, seed: u64, data: &GameData) -> Result<WorldSource, String> {
        let init = match scene {
            Scene::Synthetic(churn) => {
                let (grid, cells) = churn::Grid::new(seed);
                return Ok(WorldSource::Synthetic { grid, cells, churn });
            }
            Scene::Flat => MatchInit::duel(seed, &data.tables),
            Scene::Starter(i) => starter(usize::from(i), seed, &data.tables)?,
            Scene::Cavern => duel_on(cavern(data, seed, false), seed, &data.tables),
            Scene::Storm => duel_on(cavern(data, seed, true), seed, &data.tables),
        };
        let spawns = init.level.spawns.clone();
        let books = init.seats.iter().map(|s| s.spellbook.clone()).collect();
        let sim = Sim::new(data.tables.clone(), &init).map_err(|e| format!("Sim::new: {e:?}"))?;
        Ok(WorldSource::Sim {
            sim: Box::new(sim),
            spawns,
            books,
        })
    }

    pub fn cells(&self) -> &[Cell] {
        match self {
            WorldSource::Sim { sim, .. } => sim.cells(),
            WorldSource::Synthetic { cells, .. } => cells,
            WorldSource::Match(m) => &m.shadow,
        }
    }

    pub fn size(&self) -> (u16, u16) {
        match self {
            WorldSource::Sim { sim, .. } => sim.size(),
            WorldSource::Synthetic { .. } => (churn::W, churn::H),
            WorldSource::Match(m) => m.size,
        }
    }

    /// The shipped map's hanging pieces, if it has any.
    pub fn piece_set(&self) -> Option<sim::BlobHash> {
        match self {
            WorldSource::Sim { sim, .. } => sim.piece_set(),
            WorldSource::Synthetic { .. } => None,
            WorldSource::Match(m) => m.piece_set,
        }
    }

    /// The tick that [`WorldSource::cells`] shows.
    pub fn tick(&self) -> u32 {
        match self {
            WorldSource::Sim { sim, .. } => sim.tick_count(),
            WorldSource::Synthetic { .. } => 0,
            WorldSource::Match(m) => m.tick,
        }
    }

    /// Goes up whenever a corrected or restored world takes the place of the one shown.
    pub fn restores(&self) -> u32 {
        match self {
            WorldSource::Match(m) => m.restores,
            _ => 0,
        }
    }

    pub fn drain_render_dirty(&mut self, out: &mut Vec<DirtyRect>) {
        match self {
            WorldSource::Sim { sim, .. } => sim.drain_render_dirty(out),
            WorldSource::Synthetic { grid, .. } => grid.drain_render_dirty(out),
            WorldSource::Match(m) => out.append(&mut m.dirty),
        }
    }

    pub fn artificers(&self) -> Vec<ArtificerView> {
        match self {
            WorldSource::Sim { sim, .. } => sim.artificers(),
            WorldSource::Match(m) => m.artificers.clone(),
            WorldSource::Synthetic { .. } => Vec::new(),
        }
    }

    pub fn for_each_emitter(&self, draw: impl FnMut(sim::view::BodyAdornments)) {
        match self {
            Self::Sim { sim, .. } => sim.body_adornments().for_each(draw),
            Self::Match(m) => m.adornments.iter().copied().for_each(draw),
            Self::Synthetic { .. } => {}
        }
    }

    pub fn emitter(&self, id: sim::BodyId) -> Option<sim::view::BodyAdornments> {
        match self {
            Self::Sim { sim, .. } => sim.body_adornments().find(|tip| tip.id == id.0),
            Self::Match(m) => m
                .adornments
                .binary_search_by_key(&id.0, |tip| tip.id)
                .ok()
                .map(|i| m.adornments[i]),
            Self::Synthetic { .. } => None,
        }
    }

    pub fn draw_storm(&self, quiet: bool, rect: &mut crate::spell_fx::Rect<'_>) {
        let frame = match self {
            Self::Match(m) => m.storm,
            Self::Sim { sim, .. } => storm_frame(sim),
            _ => None,
        };
        let Some(StormFrame {
            age,
            lane,
            floor,
            radius,
            turns,
        }) = frame
        else {
            return;
        };
        let (w, h) = self.size();
        let (w, h) = (i32::from(w), i32::from(h));
        if age >= Sim::STORM_HEAT {
            let x = i32::from(lane);
            let y = i32::from(floor);
            if y > 0 && (!turns || age <= Sim::STORM_HEAT + 90) {
                let head = if turns {
                    i32::from((age - Sim::STORM_HEAT).min(90)) * y / 90
                } else {
                    i32::from(age % 60) * y / 60
                };
                warning_edges(rect, x, y, 12, true);
                rect(x - 2, 0, 5, y, [255, 73, 20, 90]);
                rect(x - 4, head - 11, 9, 12, [255, 114, 21, 220]);
                rect(x - 2, head - 4, 5, 7, [255, 238, 161, 255]);
                for i in 0..5 {
                    rect(x - 5 + i, y - 19 + i, 11 - 2 * i, 1, [255, 212, 102, 255]);
                }
            }
            for i in 0..6 {
                let color = [255, 73, 20, 104 - 16 * i as u8];
                rect(0, i * 3, w, 3, color);
                rect(0, h - 3 - i * 3, w, 3, color);
            }
            return;
        }
        let elapsed = age.saturating_sub(Sim::STORM_WARNING);
        let phase = elapsed / Sim::STORM_BAND % 3;
        let [r, g, b] = match phase {
            0 => [173, 255, 65],
            1 => [125, 208, 255],
            _ => [255, 108, 37],
        };
        let t = i32::from(age);
        // A broken cloud edge and sparse streaks, all in the existing effects batch.
        for i in 0..32 {
            let x = i * w / 32;
            let depth = 4 + (i * 73 + i * i * 11) % 14;
            rect(x, 0, w / 32 + 1, depth, [r, g, b, 60]);
            rect(x, depth, w / 32, 1, [r, g, b, 180]);
            if age > Sim::STORM_WARNING {
                let y = (i * 41 + t * 3) % (h / 3).max(1);
                rect(
                    x + (i * 137) % (w / 32).max(1),
                    y,
                    1,
                    5 + i % 6,
                    [r, g, b, 174],
                );
            }
        }
        if phase == 0 {
            return;
        }
        if turns && elapsed % Sim::STORM_BAND >= 210 {
            return;
        }
        let x = i32::from(lane);
        let h = i32::from(floor);
        let beat = i32::from(elapsed % 105);
        if beat <= 90 {
            warning_edges(rect, x, h, i32::from(radius), phase == 2);
            let y = if phase == 2 {
                beat * beat * h / 8100
            } else {
                14
            };
            for i in 0..7 {
                rect(x - 7 + i, y + i, 15 - i * 2, 1, [r, g, b, 255]);
            }
            if phase == 2 {
                rect(x - 3, y - 16, 7, 17, [255, 112, 23, 168]);
                rect(x - 2, y - 4, 5, 7, [255, 239, 151, 255]);
            }
        } else if phase == 1 {
            for i in 0..32 {
                let k = (i * 53 + i * i * 13) % 11 - 5;
                rect(x + k - 5, i * h / 32, 11, h / 32 + 1, [r, g, b, 85]);
                rect(
                    x + k - 1,
                    i * h / 32,
                    3,
                    h / 32 + 1,
                    [210, 244, 255, if quiet { 125 } else { 240 }],
                );
            }
        }
    }

    pub fn draw_travel(&self, quiet: bool, rect: &mut crate::spell_fx::Rect<'_>) {
        use crate::spell_fx::travel::{arrival, tether};
        let size = self.size();
        match self {
            Self::Sim { sim, .. } => {
                for (a, b) in sim.carry_links() {
                    tether(a, b, rect);
                }
                for (a, b, age) in sim.recent_warps() {
                    arrival(a, b, age, size, quiet, rect);
                }
            }
            Self::Match(m) => {
                for &(a, b) in &m.grapples {
                    tether(a, b, rect);
                }
                for &(a, b, age) in &m.warps {
                    arrival(a, b, age, size, quiet, rect);
                }
            }
            Self::Synthetic { .. } => {}
        }
    }

    pub fn for_each_trace(&self, draw: impl FnMut(sim::view::BallTrace)) {
        match self {
            Self::Sim { sim, .. } => sim.recent_ball_traces().for_each(draw),
            Self::Match(m) => m.traces.iter().copied().for_each(draw),
            Self::Synthetic { .. } => {}
        }
    }

    pub fn line_flash(&self, id: sim::BodyId) -> Option<sim::view::LineFlash> {
        match self {
            Self::Sim { sim, .. } => sim.recent_lines().find(|l| l.body == id),
            Self::Match(m) => m.lines.iter().copied().find(|l| l.body == id),
            Self::Synthetic { .. } => None,
        }
    }

    pub fn body_material(&self, id: sim::BodyId) -> Option<MatId> {
        match self {
            WorldSource::Sim { sim, .. } => {
                sim.body_materials().find(|(b, _)| *b == id).map(|(_, m)| m)
            }
            WorldSource::Match(m) => m
                .body_materials
                .binary_search_by_key(&id, |&(b, _)| b)
                .ok()
                .map(|i| m.body_materials[i].1),
            WorldSource::Synthetic { .. } => None,
        }
    }

    pub fn for_each_phenomenon(&self, draw: impl FnMut(sim::view::Phenomenon)) {
        match self {
            Self::Sim { sim, .. } => sim.active_phenomena().for_each(draw),
            Self::Match(m) => m.phenomena.iter().copied().for_each(draw),
            Self::Synthetic { .. } => {}
        }
    }

    pub(crate) fn for_each_trigger(&self, mut draw: impl FnMut(&crate::phenomena::Signal)) {
        match self {
            Self::Sim { sim, .. } => crate::phenomena::pending(sim).for_each(|t| draw(&t)),
            Self::Match(m) => m.triggers.iter().for_each(draw),
            Self::Synthetic { .. } => {}
        }
    }

    /// Position, ticks left and in total, and whether it waits.
    pub fn for_each_fuse(&self, mut draw: impl FnMut(sim::Px, u16, u16, bool)) {
        match self {
            Self::Sim { sim, .. } => {
                for (at, left, total) in sim.pending_fuses() {
                    draw(at, left, total, sim.world_stands());
                }
            }
            Self::Match(m) => {
                for &(at, left, total) in &m.fuses {
                    draw(at, left, total, m.world_stands);
                }
            }
            Self::Synthetic { .. } => {}
        }
    }

    pub fn bodies(&self) -> Vec<BodyView> {
        match self {
            WorldSource::Sim { sim, .. } => sim.bodies(),
            WorldSource::Match(m) => m.bodies.clone(),
            WorldSource::Synthetic { .. } => Vec::new(),
        }
    }

    /// Somebody aims, so fire and gas wait ([`sim::Sim::world_stands`]).
    pub fn world_stands(&self) -> bool {
        match self {
            WorldSource::Sim { sim, .. } => sim.world_stands(),
            WorldSource::Match(m) => m.world_stands,
            WorldSource::Synthetic { .. } => false,
        }
    }

    /// Read from the same live or replay snapshot as the rendered terrain.
    pub fn full_tide(&self) -> bool {
        match self {
            WorldSource::Sim { sim, .. } => sim.full_lava_tide(),
            WorldSource::Match(m) => m.full_tide,
            WorldSource::Synthetic { .. } => false,
        }
    }

    pub fn leaders(&self, out: &mut Vec<sim::ArtificerId>) {
        match self {
            WorldSource::Sim { sim, .. } => find_leaders(sim, &sim.artificers(), out),
            WorldSource::Match(m) => out.clone_from(&m.leaders),
            WorldSource::Synthetic { .. } => out.clear(),
        }
    }

    pub fn turn(&self) -> Option<TurnView> {
        match self {
            WorldSource::Sim { sim, .. } => Some(sim.turn()),
            WorldSource::Match(m) => m.turn,
            WorldSource::Synthetic { .. } => None,
        }
    }

    pub fn spawns(&self) -> &[(u16, u16)] {
        match self {
            WorldSource::Sim { spawns, .. } => spawns,
            WorldSource::Match(_) | WorldSource::Synthetic { .. } => &[],
        }
    }

    pub fn books(&self) -> &[Spellbook] {
        match self {
            WorldSource::Sim { books, .. } => books,
            WorldSource::Match(m) => &m.books,
            WorldSource::Synthetic { .. } => &[],
        }
    }

    pub fn local_seat(&self) -> Option<SeatId> {
        match self {
            WorldSource::Match(m) => m.local_seat,
            WorldSource::Sim { .. } | WorldSource::Synthetic { .. } => None,
        }
    }

    pub fn match_generation(&self) -> u64 {
        match self {
            WorldSource::Match(m) => m.generation,
            WorldSource::Sim { .. } | WorldSource::Synthetic { .. } => 0,
        }
    }
}

/// A starter level as a local 1v1 duel, through the real start path.
fn starter(i: usize, seed: u64, tables: &Tables) -> Result<MatchInit, String> {
    let (_, level) = crate::play::built_in_maps()
        .get(i)
        .ok_or("no such starter level")?;
    let seat = |team| content::LocalSeat {
        team: TeamId(team),
        spellbook: tables.default_spellbook.clone(),
        skin: None,
    };
    let (start, blobs) =
        content::local_start(seed, MatchConfig::duel(), level, &[seat(0), seat(1)])
            .map_err(|e| format!("local_start: {e:?}"))?;
    content::resolve(&start, &blobs, tables).map_err(|e| format!("resolve: {e:?}"))
}

fn duel_on(level: Level, seed: u64, tables: &Tables) -> MatchInit {
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: tables.default_spellbook.clone(),
        tombstone: TombstoneMask::SOLID,
    };
    MatchInit {
        seed,
        config: MatchConfig::duel(),
        level,
        seats: vec![seat(0), seat(1)],
    }
}

/// The handmade 512×288 cavern (C1's arena, now on real materials). `storm` adds a band of
/// loose matter above the terrain.
fn cavern(data: &GameData, seed: u64, storm: bool) -> Level {
    const W: usize = 512;
    const H: usize = 288;
    let m = |n: &str| data.mat(n);
    let (air, bedrock, stone, dirt, snow) =
        (m("Air"), m("Bedrock"), m("Stone"), m("Dirt"), m("Snow"));
    let mut cells = vec![air; W * H];
    let tri = |x: i32, period: i32, amp: i32| {
        let p = x.rem_euclid(period);
        let half = period / 2;
        (if p < half { p } else { period - p }) * amp * 2 / period - amp / 2
    };
    let mut ground = [0usize; W];
    for (x, g) in ground.iter_mut().enumerate() {
        let xi = x as i32;
        *g = (196 + tri(xi, 170, 44) + tri(xi + 13, 37, 8)) as usize;
        for y in *g..H {
            let depth = y - *g;
            cells[y * W + x] = if y >= H - 4 {
                bedrock
            } else if depth < 2 && !(40..170).contains(&x) {
                snow
            } else if depth < 9 {
                dirt
            } else {
                stone
            };
        }
    }
    let blob =
        |cells: &mut Vec<MatId>, c: (i32, i32), r: (i32, i32), mat: MatId, only: Option<MatId>| {
            let ((cx, cy), (rx, ry)) = (c, r);
            for y in (cy - ry).max(0)..(cy + ry).min(H as i32) {
                for x in (cx - rx).max(0)..(cx + rx).min(W as i32) {
                    let (dx, dy) = (x - cx, y - cy);
                    if dx * dx * ry * ry + dy * dy * rx * rx <= rx * rx * ry * ry {
                        let cell = &mut cells[y as usize * W + x as usize];
                        if only.is_none_or(|o| *cell == o) {
                            *cell = mat;
                        }
                    }
                }
            }
        };
    blob(&mut cells, (300, 238), (48, 20), air, None); // cavern
    blob(&mut cells, (105, 236), (70, 22), air, None); // pool basin
    blob(&mut cells, (470, 214), (18, 10), air, None); // acid pit
    blob(&mut cells, (190, 255), (14, 6), m("Crystal"), Some(stone));
    blob(&mut cells, (450, 262), (22, 5), m("Brimstone"), Some(stone));
    blob(&mut cells, (380, 250), (12, 5), m("Ice"), Some(stone));
    blob(&mut cells, (40, 262), (14, 6), m("Metal"), Some(stone));
    // Tunnels: carved bores show inner occlusion and both rims.
    for x in 160..250 {
        let y = 250 + (x as i32 - 205).unsigned_abs() as usize / 8;
        for dy in 0..6 {
            cells[(y + dy) * W + x] = air;
        }
    }
    let fill = |cells: &mut Vec<MatId>, x0: usize, x1: usize, surface: usize, mat: MatId| {
        for y in surface..H {
            for x in x0..x1 {
                if cells[y * W + x] == air {
                    cells[y * W + x] = mat;
                }
            }
        }
    };
    fill(&mut cells, 30, 180, 238, m("Water"));
    fill(&mut cells, 30, 180, 232, m("Oil")); // an oil slick floating on the pool
    fill(&mut cells, 250, 350, 250, m("Lava"));
    fill(&mut cells, 450, 490, 216, m("Acid"));
    // A wooden bridge on metal posts, with a shroom on the far post.
    for y in 120..124 {
        for x in 360..450 {
            cells[y * W + x] = m("Wood");
        }
    }
    for x in [364usize, 444] {
        for y in 124..ground[x] {
            for dx in 0..3 {
                if cells[y * W + x + dx] == air {
                    cells[y * W + x + dx] = m("Metal");
                }
            }
        }
    }
    blob(&mut cells, (405, 117), (5, 3), m("BouncyShroom"), Some(air));
    if storm {
        let loose = [
            m("Sand"),
            m("Water"),
            m("Oil"),
            m("Snow"),
            m("Sand"),
            m("Gunpowder"),
        ];
        let mut s = seed | 1;
        for y in 8..110 {
            for x in 0..W {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                if s % 100 < 45 && cells[y * W + x] == air {
                    cells[y * W + x] = loose[((s >> 32) % loose.len() as u64) as usize];
                }
            }
        }
    }
    // Spawns: standing on the terrain at a quarter and three quarters of the width.
    let spawns = [128usize, 384]
        .iter()
        .map(|&x| (x as u16, ground[x].saturating_sub(1) as u16))
        .collect();
    Level {
        piece_set: None,
        w: W as u16,
        h: H as u16,
        cells,
        spawns,
    }
}

#[derive(Clone, Copy, Debug)]
struct StormFrame {
    age: u16,
    lane: u16,
    floor: u16,
    radius: u16,
    turns: bool,
}

// Alternating light and dark brackets survive both bright liquid and dark rock.
// Parallel rails denote lightning. A blunt nose and a ground line mark a meteor.
fn warning_edges(rect: &mut crate::spell_fx::Rect<'_>, x: i32, h: i32, r: i32, meteor: bool) {
    let shadow = [20, 12, 27, 218];
    let light = [255, 243, 186, 235];
    rect(x - r, 0, 2 * r, h, [255, 225, 153, 26]);
    for y in (0..h).step_by(22) {
        for edge in [x - r, x + r] {
            rect(edge - 2, y, 5, 14, shadow);
            rect(edge - 1, y + 1, 3, 11, light);
        }
        if !meteor {
            rect(x - 1, y, 2, 10, light);
        }
    }
    if meteor {
        rect(x - r - 1, h - 4, 2 * r + 2, 6, shadow);
        rect(x - r, h - 3, 2 * r, 3, light);
    }
    for i in 0..4 {
        rect(x - 10 + 2 * i, h - 13 + 2 * i, 20 - 4 * i, 3, shadow);
        rect(x - 8 + 2 * i, h - 13 + 2 * i, 16 - 4 * i, 2, light);
    }
}

fn storm_frame(sim: &Sim) -> Option<StormFrame> {
    let age = sim.storm_ticks()?;
    let props = sim.storm_props()?;
    let turns = sim.turn().phase != sim::TurnPhase::Sandbox;
    let elapsed = age.saturating_sub(Sim::STORM_WARNING);
    let lane = sim.storm_lane(elapsed / 105);
    let mut f = StormFrame {
        age,
        lane,
        floor: 0,
        radius: props.bolt_radius,
        turns,
    };
    if age >= Sim::STORM_HEAT {
        if let Some(p) = sim.storm_target() {
            f.lane = p.x.max(0) as u16;
            f.floor = p.y.max(0) as u16;
        }
    } else if !(elapsed / Sim::STORM_BAND).is_multiple_of(3) {
        f.floor = sim.storm_surface(lane);
        if elapsed / Sim::STORM_BAND % 3 == 2 {
            f.radius = sim.storm_meteor_reach()?;
        }
    }
    Some(f)
}

pub(crate) const ROUND_FORECASTS: [&str; 3] = [
    "Next round: acid rain",
    "Next round: oil and lightning",
    "Next round: ember meteors",
];
pub(crate) const LIVE_FORECASTS: [&str; 3] = [
    "Next: acid rain",
    "Next: oil and lightning",
    "Next: ember meteors",
];

pub(crate) fn forecast(sim: &Sim) -> Option<&'static str> {
    let age = sim.storm_ticks()?;
    let t = sim.turn();
    let turns = t.phase != sim::TurnPhase::Sandbox;
    if turns
        && t.phase != sim::TurnPhase::TurnIntro
        && !(t.phase == sim::TurnPhase::Action && t.ticks_in_phase < 80)
    {
        return None;
    }
    let next = if turns {
        ROUND_FORECASTS
    } else {
        LIVE_FORECASTS
    };
    if age < Sim::STORM_WARNING {
        return Some(next[0]);
    }
    if age >= Sim::STORM_HEAT {
        return (turns || age < Sim::STORM_HEAT + 180).then_some("The sky picks the highest");
    }
    let elapsed = age - Sim::STORM_WARNING;
    if !turns && elapsed % Sim::STORM_BAND < Sim::STORM_BAND - 150 {
        return None;
    }
    Some(match elapsed / Sim::STORM_BAND {
        0 | 3 => next[1],
        1 | 4 => next[2],
        2 => next[0],
        _ => "The sky picks the highest",
    })
}

#[cfg(test)]
pub(crate) mod match_upload {
    use super::*;

    pub(crate) fn level(data: &GameData, w: u16, h: u16) -> Sim {
        let mut cells = vec![data.mat("Air"); usize::from(w) * usize::from(h)];
        let floor = h * 3 / 4;
        cells[usize::from(w) * usize::from(floor)..].fill(data.mat("Stone"));
        let init = duel_on(
            Level {
                piece_set: None,
                w,
                h,
                cells,
                spawns: vec![(w / 4, floor - 1), (w * 3 / 4, floor - 1)],
            },
            42,
            &data.tables,
        );
        Sim::new(data.tables.clone(), &init).unwrap()
    }

    #[test]
    fn match_sync_tracks_idle_single_cell_and_clipped_arena_edges() {
        let data = GameData::load().unwrap();
        for (w, h) in [(256, 160), (512, 288), (768, 432), (1024, 576)] {
            let mut world = level(&data, w, h);
            let mut view = MatchView::new(1, &world, vec![], None);
            view.sync(&mut world, None, false);
            view.dirty.clear();
            let before = world.state_hash();
            view.sync(&mut world, Some(SeatId(0)), false);
            assert!(view.dirty.is_empty());
            assert_eq!(view.local_seat, Some(SeatId(0)));
            assert_eq!(world.state_hash(), before);
            world.paint_cell(w - 1, h - 1, data.mat("Water"));
            let hash = world.state_hash();
            view.sync(&mut world, None, false);
            assert_eq!(world.state_hash(), hash);
            assert_eq!(view.dirty.len(), 1);
            let r = view.dirty[0];
            assert_eq!((r.x + r.w, r.y + r.h), (w, h));
            assert!(r.w <= 32 && r.h <= 32);
            assert!(view.shadow == world.cells());
        }
    }

    #[test]
    fn match_sync_after_skipped_frames_matches_all_new_cells() {
        let data = GameData::load().unwrap();
        let init = duel_on(cavern(&data, 7, true), 7, &data.tables);
        let mut world = Sim::new(data.tables.clone(), &init).unwrap();
        let mut view = MatchView::new(3, &world, vec![], None);
        let mut control = world.clone();
        let mut ev = Vec::new();
        for frame in 0..130 {
            let input = sim::TickInput {
                aim: 0,
                act: (frame == 65).then_some(sim::Act::Cast { slot: 0, power: 87 }),
                ..Default::default()
            };
            ev.clear();
            world.tick(input, &mut ev);
            ev.clear();
            control.tick(input, &mut ev);
            if frame % 7 == 0 || frame == 129 {
                view.dirty.clear();
                view.sync(&mut world, None, false);
                assert!(view.shadow == control.cells(), "missed a change at {frame}");
                assert_eq!(view.turn, Some(control.turn()));
                assert_eq!(world.state_hash(), control.state_hash());
            }
        }
    }

    /// Median per frame of seven batches of 200 frames. No graphics context.
    #[test]
    #[ignore = "manual native render-copy comparison"]
    fn time_match_sync() {
        use std::hint::black_box;
        use std::time::Instant;
        let data = GameData::load().unwrap();
        for (w, h) in [(512, 288), (768, 432), (1024, 576)] {
            for edited in [false, true] {
                let mut world = level(&data, w, h);
                let mut view = MatchView::new(1, &world, vec![], None);
                let paints = [data.mat("Fire"), data.mat("Sand")];
                view.sync(&mut world, None, false);
                let mut elapsed = Vec::new();
                for _ in 0..7 {
                    let t = Instant::now();
                    for n in 0..200 {
                        if edited {
                            world.paint_cell(w / 4, h / 3, paints[n % 2]);
                        }
                        view.dirty.clear();
                        view.sync(black_box(&mut world), None, false);
                        black_box(&view);
                    }
                    elapsed.push(t.elapsed().as_nanos() / 200);
                }
                elapsed.sort_unstable();
                println!("sync {w}x{h} edited={edited} median {} ns", elapsed[3]);
                assert_eq!(view.shadow, world.cells());
            }
        }
    }
}

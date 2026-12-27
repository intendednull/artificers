//! The cellular automaton (tech §2.4) and the grid effects it queues (tech §2.6 step 4).
//!
//! # Scan
//!
//! Only chunks with a non-empty dirty rectangle ([`Span`]) are scanned: rows bottom to top over
//! the whole grid, chunk columns and cells left-to-right on even ticks and right-to-left on odd
//! ones. Every write marks its 3×3 neighbourhood dirty for the **next** tick; the rectangles
//! scanned this tick are fixed when the tick starts. A cell written into a position the scan has
//! not reached yet (inside this tick's rectangles, above the current row or ahead in it) gets
//! `MOVED`; the scan clears that flag on arrival instead of updating the cell a second time. No
//! other write sets it, so `MOVED` is clear on every cell between ticks (INV-4).
//!
//! The scan walks a row segment through a bit mask of the cells that need an update
//! (`needs_update`): `Air` and inert solids without `MOVED`, `BURNING` or `CHARGED` would return
//! at once, so they are skipped without a per-cell branch. A write the scan meets later in the
//! same row always goes through [`Sim::ahead`], which sets `MOVED` and flags the row, and the
//! scan then rebuilds the rest of the mask. The visiting order is exactly the order above.
//!
//! # One cell update
//!
//! 1. Timers: `Lifetime` counts down and `Decay` rolls; a `BURNING` cell counts its burn timer,
//!    emits flame and smoke, and becomes [`crate::Burn::becomes`] at 0; a `CHARGED` cell counts
//!    its charge down. Any running timer keeps the cell awake.
//! 2. Reaction: sample one rng-chosen 4-neighbour, look the pair up with the flag stand-ins of
//!    [`crate::FlagRules`], roll, apply. If the cell's material changed, stop.
//! 3. Movement by phase. `Powder` falls, then slides diagonally. `Liquid` falls, slides
//!    diagonally, then spreads up to `flow` cells sideways (wind-biased if `wind > 0`). Both
//!    displace lighter liquid, gas and energy cells by swapping. `Gas` rises and drifts into `Air`
//!    only, spreading sideways under a ceiling. `Energy` with `density > 0` (Fire) flickers
//!    straight or diagonally upward into `Air` one tick in four on average; `density == 0`
//!    (Electricity) stays put.
//! 4. Keep-awake: a cell that did not move stays dirty if a timer runs or if any 4-neighbour
//!    pair (with stand-ins) has a reaction rule.
//!
//! Leaving the left, right or bottom edge deletes the cell (the abyss); the top is a ceiling.
//!
//! # Randomness
//!
//! One 64-bit draw per updated cell, `mix64(tick_key ^ (x, y))` with a per-tick key derived from
//! the seed: the same counter-based scheme as [`crate::rng::rng`] at one mix per cell. Bit
//! fields: `0..2` neighbour, `2..18` reaction roll, `18..34` decay roll, `34..50` wind roll,
//! `50`, `51` direction choices. Further draws (`new_cell`, spawns, burning) re-mix with salts.

use serde::{Deserialize, Serialize};

use super::stamp::{StampRule, StampShape};
use super::{CHUNK, DIRTY_ALL, Sim};
use crate::rng::mix64;
use crate::tables::{
    AuxRole, BlastProps, FlagOp, MatTags, ReactionEffect, ReactionProduct, ReactionRule, SpawnAt,
};
use crate::{Burn, Cell, CellFlags, MatId, Phase, Px, SimEvent, StampKind, Tables};

/// Effects resolved per tick; the rest stay queued (tech §2.9: explosions ≤ 16 per tick).
pub(super) const EFFECTS_PER_TICK: u32 = 16;
/// Effects queued beyond this are dropped (deterministically), so the queue drains in bounded
/// time (INV-8: well under 600 ticks at 16 per tick).
pub(super) const EFFECT_QUEUE_CAP: usize = 4096;
/// `Conduct` flood radius, in cells (C4: 120 px, raised from CD §2.2's 90 px).
pub(super) const CONDUCT_RADIUS: i32 = 120;
/// Cells visited per flood-fill effect (tech §2.9).
pub(super) const FLOOD_CAP: usize = 4096;
/// A radius beyond the diagonal cannot reach another arena cell.
pub(super) const BLAST_RADIUS_CAP: u16 = crate::enhancement::WORLD_SPAN;
/// The two archived expanding waves keep their own queue budget.
/// Workshop Shatter applies a stamp directly at its enhanced radius.
pub(super) const SHATTER_RADIUS_CAP: u16 = 88;
/// Ring radius expansion per tick for shatter wave blasts (`terrain-flux-spec.md` §4.4).
const SHATTER_WAVE_STEP: u16 = 8;

pub(super) const SALT_INIT: u64 = 0x494E_4954;
const SALT_TICK: u64 = 0x4341_5354_4550;
const SALT_NEW: u64 = 0x4E45_5743_454C_4C00;
const SALT_SPAWN: u64 = 0x5350_4157_4E00_0000;
const SALT_BURN: u64 = 0x4255_524E_0000_0000;
const SALT_PUSHED: u64 = 0x5055_5348_4544_0000;
const SALT_BLAST: u64 = 0x424C_4153_5400_0000;
const SALT_STAMP: u64 = 0x5354_414D_5000_0000;

/// A queued grid effect (tech §2.6 step 4). `Warp` and `Polymorph` act on artificers (A3) and are
/// not queued by the automaton; `FlashFill` is queued as an `Explode` until its gas materials
/// land (Phase 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Effect {
    /// `impulse_pct` scales the knockback to artificers and bodies (a cast's `ImpulsePct`),
    /// `crater_pct` the crater radius (`CraterPct`).
    Explode {
        x: u16,
        y: u16,
        blast: u8,
        impulse_pct: u16,
        power_pct: u16,
        crater_pct: u16,
        /// Which ray of a Split this is, of how many that share the blast. (0, 1) for any other.
        share: (u16, u16),
        /// The seat that set it off (damage attribution), `actors::NO_SEAT` for none.
        by: u8,
        /// Set off by a reaction, not by a shot: its damage belongs to the [`crate::DAMAGE_TICK`].
        chain: bool,
    },
    /// Next 8 px expanding ring of a shatter blast (`terrain-flux-spec.md` §4.4).
    ShatterWave {
        x: u16,
        y: u16,
        blast: u8,
        target_radius: u16,
        r_prev: u16,
        key_tick: u32,
    },
    /// Queued terrain stamp (e.g., Boulder Fill disc after impact blast, Dome ring, Fault fissure).
    Stamp {
        shape: StampShape,
        rule: StampRule,
        salt: u32,
    },
    Conduct {
        x: u16,
        y: u16,
    },
}

/// The box round a chunk's woken cells, chunk-local and inclusive. Empty when `x0 > x1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub x0: u8,
    pub y0: u8,
    pub x1: u8,
    pub y1: u8,
}

impl Span {
    pub const EMPTY: Span = Span {
        x0: u8::MAX,
        y0: u8::MAX,
        x1: 0,
        y1: 0,
    };

    #[inline]
    pub fn is_empty(self) -> bool {
        self.x0 > self.x1
    }

    #[inline]
    fn include(&mut self, x0: u8, y0: u8, x1: u8, y1: u8) {
        // No "already covered" early exit: min/max leave a covering span unchanged, and four
        // data-dependent compares per wake cost more than they save.
        if self.is_empty() {
            *self = Span { x0, y0, x1, y1 };
        } else {
            self.x0 = self.x0.min(x0);
            self.y0 = self.y0.min(y0);
            self.x1 = self.x1.max(x1);
            self.y1 = self.y1.max(y1);
        }
    }

    #[inline]
    fn contains(self, lx: u8, ly: u8) -> bool {
        lx >= self.x0 && lx <= self.x1 && ly >= self.y0 && ly <= self.y1
    }

    /// Every cell of the rectangle, which is empty or inside a chunk.
    pub fn rows(self) -> WokenRows {
        let mut rows = [0; CHUNK as usize];
        if !self.is_empty() {
            let n = self.y1 + 1 - self.y0;
            wake_rows(&mut rows, self.y0, n, row_bits(self.x0, self.x1));
        }
        rows
    }
}

/// The cells of a chunk that something woke: bit `lx` of row `ly`.
pub(super) type WokenRows = [u32; CHUNK as usize];

/// The woken cells of every chunk, row-major: what the next scans look at. State, because which cells
/// are updated, and how many a tick, is behaviour. Each chunk's [`Span`] is derived from it.
///
/// Written as bytes: for each chunk the number of its rows from the first to the last with a woken cell,
/// and unless that is 0 the first row's index and the rows, 4 bytes each. There is one way to write it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Woken(pub Vec<WokenRows>);

impl Woken {
    /// The box round each chunk's cells.
    pub fn spans(&self) -> Vec<Span> {
        self.0.iter().map(span_of).collect()
    }

    /// Whether every woken cell lies on a `w` × `h` grid, `cw` chunks wide.
    pub fn on_grid(&self, w: u16, h: u16, cw: u16) -> bool {
        self.spans().into_iter().enumerate().all(|(ci, sp)| {
            let ci = ci as u16; // at most 32 × 18 chunks
            let (bx, by) = ((ci % cw) * CHUNK, (ci / cw) * CHUNK);
            sp.is_empty() || (bx + u16::from(sp.x1) < w && by + u16::from(sp.y1) < h)
        })
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.0.len() * 16);
        for rows in &self.0 {
            let sp = span_of(rows);
            if sp.is_empty() {
                out.push(0);
                continue;
            }
            out.extend_from_slice(&[sp.y1 + 1 - sp.y0, sp.y0]);
            for row in &rows[usize::from(sp.y0)..=usize::from(sp.y1)] {
                out.extend_from_slice(&row.to_le_bytes());
            }
        }
        out
    }

    /// The bytes may come from anyone: no more chunks than the largest grid has.
    fn decode(mut bytes: &[u8]) -> Option<Woken> {
        const MOST: usize = (super::MAX_W.div_ceil(CHUNK) * super::MAX_H.div_ceil(CHUNK)) as usize;
        let mut chunks = Vec::new();
        while let Some((&n, rest)) = bytes.split_first() {
            if chunks.len() == MOST {
                return None;
            }
            let mut rows = [0; CHUNK as usize];
            bytes = rest;
            if n > 0 {
                let (&y0, rest) = rest.split_first()?;
                let (from, n) = (usize::from(y0), usize::from(n));
                let (written, rest) = rest.split_at_checked(n * 4)?;
                for (row, b) in rows
                    .get_mut(from..from + n)?
                    .iter_mut()
                    .zip(written.chunks_exact(4))
                {
                    *row = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                }
                if rows[from] == 0 || rows[from + n - 1] == 0 {
                    return None;
                }
                bytes = rest;
            }
            chunks.push(rows);
        }
        Some(Woken(chunks))
    }
}

impl Serialize for Woken {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&self.encode())
    }
}

impl<'de> Deserialize<'de> for Woken {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Woken, D::Error> {
        let bytes = Vec::<u8>::deserialize(d)?;
        Woken::decode(&bytes).ok_or_else(|| serde::de::Error::custom("woken cells"))
    }
}

/// The box round the woken cells of a chunk.
fn span_of(rows: &WokenRows) -> Span {
    let mut span = Span::EMPTY;
    for (y, &row) in (0u8..).zip(rows) {
        if row != 0 {
            span.include(
                row.trailing_zeros() as u8,
                y,
                31 - row.leading_zeros() as u8,
                y,
            );
        }
    }
    span
}

/// The bits `x0..=x1` of a row, both < `CHUNK`.
#[inline(always)]
fn row_bits(x0: u8, x1: u8) -> u32 {
    (u32::MAX >> (31 - (x1 - x0))) << x0
}

/// Adds `bits` to `n` rows from `y0`.
#[inline(always)]
fn wake_rows(rows: &mut WokenRows, y0: u8, n: u8, bits: u32) {
    for k in 0..n {
        rows[usize::from((y0 + k) % CHUNK as u8)] |= bits;
    }
}

/// Whether a cell can stay where it is by chance and go to sleep, although it could move: a gas or a
/// flame picks its way at random, and without a timer nothing keeps it awake. The scan must then
/// visit the whole rectangle. No shipped material is like that; tables are open to others.
pub(super) fn restless(m: &[MatInfo; 256]) -> bool {
    m.iter().any(|i| {
        i.valid
            && !i.quiet
            && matches!(i.phase, Phase::Gas | Phase::Energy)
            && matches!(i.aux, AuxRole::None | AuxRole::Budget(_))
    })
}

/// The liquid of a column that moved down in the last scan. This is for the landing report only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct LiquidFall {
    /// The cells that moved in one tick without a gap: the tick (32 bits), the new row of the top
    /// cell (16 bits) and the new row of the bottom cell (16 bits). One value keeps the scan fast.
    run: u64,
    /// The ticks when the surface started to fall, and when it fell last.
    start: u32,
    surface: u32,
    /// The tick when the last run landed.
    landed: u32,
}

/// Ticks without a movement that end the fall of a surface. A cell that moves can rest for a tick.
const FALL_PAUSE: u32 = 2;
/// A surface that falls for less than this number of ticks does not land. It only sinks, for
/// example because acid removes the floor and the air rises through the liquid.
const MIN_FALL: u32 = 3;

/// The landing report uses one of this number of columns, and multiplies the count. This keeps the
/// scan fast.
const LANDING_COLUMNS: u16 = 2;

/// Where the scan is: the cell being updated and the row direction.
#[derive(Clone, Copy, Debug)]
pub(super) struct ScanPos {
    x: u16,
    y: u16,
    ltr: bool,
    /// Set by [`Sim::ahead`] when this update wrote a cell the scan reaches later in the same
    /// row, so the scan rebuilds its skip mask for the rest of the row segment.
    row_hit: bool,
}

/// A material's properties as the automaton reads them. 256 entries; ids without a material
/// are inert solids (cells never hold them: `new` and `restore` validate).
#[derive(Clone, Copy, Debug)]
pub(super) struct MatInfo {
    pub valid: bool,
    pub phase: Phase,
    pub density: u8,
    pub flow: u8,
    pub wind: u8,
    pub hardness: u8,
    pub conductive: bool,
    pub explosive: bool,
    pub aux: AuxRole,
    pub burn: Option<Burn>,
    /// Powder this solid shatters into (`terrain-flux-spec.md` §3.1).
    pub rubble: Option<MatId>,
    /// Extra `Fill` keep-out margin in px round rival teams (`terrain-flux-spec.md` §3.3).
    pub keep_out: u8,
    /// Bit `b` set when the table has a rule `(this, b)`.
    pub row: u64,
    /// A solid with no reactions, timers or flags to run: nothing to do when updated.
    pub inert: bool,
    /// [`GAS_BLOCKED`] | [`GAS_FLAMMABLE`] | [`GAS_HOT`]: how the gas field's obstacle mask classifies a pixel
    /// of this material (`GasField::sync_mask`).
    pub gas_class: u8,
    /// Displacement key: a powder or liquid of density `d` may swap into this cell iff
    /// `disp <= d`. `Air` is 0 (always), other liquids, gases and energy `density + 1`, everything
    /// else above any density.
    pub disp: u16,
    /// `Air` or [`MatInfo::inert`]: unless the cell carries `MOVED`, `BURNING` or `CHARGED`,
    /// [`Sim::update`] would return at once, so the scan skips it.
    pub quiet: bool,
}

pub(super) fn mat_infos(t: &Tables) -> std::sync::Arc<[MatInfo; 256]> {
    std::sync::Arc::new(core::array::from_fn(|i| {
        let Some(m) = t.materials.get(i) else {
            return MatInfo {
                valid: false,
                phase: Phase::Solid,
                density: 255,
                flow: 0,
                wind: 0,
                hardness: 255,
                conductive: false,
                explosive: false,
                aux: AuxRole::None,
                burn: None,
                rubble: None,
                keep_out: 0,
                row: 0,
                inert: true,
                gas_class: GAS_BLOCKED, // phase Solid, neither explosive nor burning
                disp: DISP_NEVER,
                quiet: true,
            };
        };
        let a = MatId(i as u8); // i < 256
        let mut row = 0u64;
        for b in 0..t.reactions.n {
            if t.reactions.get(a, MatId(b)).is_some() {
                row |= bit(MatId(b));
            }
        }
        MatInfo {
            valid: true,
            phase: m.phase,
            density: m.density,
            flow: m.flow,
            wind: m.wind,
            hardness: m.hardness,
            conductive: m.tags.contains(MatTags::CONDUCTIVE),
            explosive: m.tags.contains(MatTags::EXPLOSIVE),
            aux: m.aux,
            burn: m.burn,
            rubble: m.rubble,
            keep_out: m.keep_out,
            row,
            inert: m.phase == Phase::Solid && row == 0 && matches!(m.aux, AuxRole::None),
            gas_class: if matches!(m.phase, Phase::Solid | Phase::Powder | Phase::Liquid) {
                GAS_BLOCKED
            } else {
                0
            } | if t.reactions.field.ignitable & bit(a) != 0 {
                GAS_FLAMMABLE
            } else {
                0
            } | if t.reactions.field.hot & bit(a) != 0 {
                GAS_HOT
            } else {
                0
            },
            disp: if a == MatId::AIR {
                0
            } else if matches!(m.phase, Phase::Liquid | Phase::Gas | Phase::Energy) {
                u16::from(m.density) + 1
            } else {
                DISP_NEVER
            },
            quiet: a == MatId::AIR
                || (m.phase == Phase::Solid && row == 0 && matches!(m.aux, AuxRole::None)),
        }
    }))
}

#[inline]
const fn bit(m: MatId) -> u64 {
    if m.0 < 64 { 1u64 << m.0 } else { 0 }
}

pub(super) fn tick_key(seed: u64, tick: u32, salt: u64) -> u64 {
    mix64(seed ^ mix64(u64::from(tick) ^ salt))
}

#[inline]
pub(super) fn cell_rng(key: u64, x: u16, y: u16) -> u64 {
    mix64(key ^ (u64::from(x) << 16 | u64::from(y)))
}

/// `(dx, dy)` of neighbour directions 0 up, 1 right, 2 down, 3 left (as [`neighbour`]).
const DIRS: [(i16, i16); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

/// [`MatInfo::gas_class`]: the material's phase is `Solid`, `Powder` or `Liquid`.
pub(super) const GAS_BLOCKED: u8 = 1;
/// [`MatInfo::gas_class`]: the material is explosive or burns.
pub(super) const GAS_FLAMMABLE: u8 = 2;
/// A persistent source of heat for neighboring vapor.
pub(super) const GAS_HOT: u8 = 4;

/// [`MatInfo::disp`] of cells nothing displaces.
const DISP_NEVER: u16 = 0x1FF;

/// The `MOVED` flag inside [`word`].
const MOVED_WORD: u32 = (CellFlags::MOVED.bits() as u32) << 16;

/// A cell's four bytes as one word, so copies and compares are single 32-bit operations
/// (`Cell` is four `u8` fields with alignment 1). Equal words are equal cells.
#[inline(always)]
fn word(c: Cell) -> u32 {
    u32::from_le_bytes(c.to_bytes())
}

/// Inverse of [`word`] for words built from valid cells.
#[inline(always)]
fn from_word(w: u32) -> Cell {
    Cell::from_bytes(w.to_le_bytes())
}

#[inline]
fn roll(p: u16, r16: u64) -> bool {
    p == u16::MAX || (r16 & 0xFFFF) < u64::from(p)
}

/// Value in `lo..=hi` (either order) from `r`.
/// A blast radius scaled by a cast's `CraterPct`, capped at [`BLAST_RADIUS_CAP`].
pub(super) fn scaled_radius(radius: u16, crater_pct: u16) -> u16 {
    let r = u32::from(radius).saturating_mul(u32::from(crater_pct)) / 100;
    u16::try_from(r).unwrap_or(u16::MAX).min(BLAST_RADIUS_CAP)
}

/// Share the geometric radius between effects, previews and the workshop.
pub(super) fn scaled_blast_radius(b: &BlastProps, crater_pct: u16) -> u16 {
    let cap = if b.shatter {
        SHATTER_RADIUS_CAP
    } else {
        BLAST_RADIUS_CAP
    };
    let r = u32::from(b.radius).saturating_mul(u32::from(crater_pct)) / 100;
    u16::try_from(r).unwrap_or(u16::MAX).min(cap)
}

/// Graded blast carving / shattering check (`terrain-flux-spec.md` §3.2):
/// - `power == 0` or `hardness == 255`: never breaks terrain.
/// - `hardness <= power`: breaks across full blast radius.
/// - `1 <= hardness - power < band`: breaks within `radius * (band - shortfall) / band` (squared
///   integer test).
/// - `hardness - power >= band`: untouched.
#[inline]
pub(super) fn blast_breaks(hardness: u8, power: u8, d2: i64, r2: i64, band: u8) -> bool {
    if power == 0 || hardness == u8::MAX {
        return false;
    }
    if hardness <= power {
        return true;
    }
    if band == 0 {
        return false;
    }
    let shortfall = i64::from(hardness) - i64::from(power);
    let b = i64::from(band);
    if shortfall >= b {
        return false;
    }
    let keep = b - shortfall;
    d2 * (b * b) <= r2 * (keep * keep)
}

pub(super) fn in_range(lo: u8, hi: u8, r: u64) -> u8 {
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let span = u64::from(hi - lo) + 1;
    lo + (r % span) as u8 // < span <= 256
}

/// The neighbour of `(x, y)` in direction `d` (0 up, 1 right, 2 down, 3 left), if on the grid.
#[inline]
fn neighbour(x: u16, y: u16, d: u64, w: u16, h: u16) -> Option<(u16, u16)> {
    match d & 3 {
        0 => y.checked_sub(1).map(|y| (x, y)),
        1 => (x + 1 < w).then_some((x + 1, y)),
        2 => (y + 1 < h).then_some((x, y + 1)),
        _ => x.checked_sub(1).map(|x| (x, y)),
    }
}

/// What a flagged cell stands in for in reaction lookups.
#[inline]
fn stand_in(c: Cell, t: &Tables) -> Option<(MatId, CellFlags)> {
    if !c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED) {
        return None;
    }
    if c.flags.contains(CellFlags::BURNING) && t.flags.burning_as != MatId::AIR {
        Some((t.flags.burning_as, CellFlags::BURNING))
    } else if c.flags.contains(CellFlags::CHARGED) && t.flags.charged_as != MatId::AIR {
        Some((t.flags.charged_as, CellFlags::CHARGED))
    } else {
        None
    }
}

type Via = Option<(MatId, CellFlags)>;

/// The reaction-row bitmask of a cell including its flag stand-in (if any).
#[inline]
fn cell_bits(c: Cell, t: &Tables) -> u64 {
    let mut bits = bit(c.mat);
    if c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED)
        && let Some((s, _)) = stand_in(c, t)
    {
        bits |= bit(s);
    }
    bits
}

fn via_charged(v: Via) -> bool {
    v.is_some_and(|(_, f)| f == CellFlags::CHARGED)
}

/// The rule for the pair, trying stand-ins first (tech §2.3, [`crate::FlagRules`]).
fn lookup(t: &Tables, a: Cell, b: Cell) -> Option<(&ReactionRule, Via, Via)> {
    let (sa, sb) = (stand_in(a, t), stand_in(b, t));
    let r = &t.reactions;
    if let (Some(x), Some(y)) = (sa, sb)
        && let Some(rule) = r.get(x.0, y.0)
    {
        return Some((rule, sa, sb));
    }
    if let Some(x) = sa
        && let Some(rule) = r.get(x.0, b.mat)
    {
        return Some((rule, sa, None));
    }
    if let Some(y) = sb
        && let Some(rule) = r.get(a.mat, y.0)
    {
        return Some((rule, None, sb));
    }
    r.get(a.mat, b.mat).map(|rule| (rule, None, None))
}

impl Sim {
    #[inline]
    pub(super) fn idx(&self, x: u16, y: u16) -> usize {
        usize::from(y) * usize::from(self.state.w) + usize::from(x)
    }

    #[inline]
    fn chunk_of(&self, x: u16, y: u16) -> usize {
        usize::from(y / CHUNK) * usize::from(self.cw) + usize::from(x / CHUNK)
    }

    #[inline]
    pub(super) fn info(&self, m: MatId) -> MatInfo {
        self.mats[usize::from(m.0)]
    }

    /// A fresh cell of `mat`: `aux` initialised by its role, shade from `r`.
    pub(super) fn new_cell(&self, mat: MatId, r: u64) -> Cell {
        let r = mix64(r ^ SALT_NEW);
        let aux = match self.info(mat).aux {
            AuxRole::Lifetime { min, max, .. } => in_range(min, max, r >> 8).max(1),
            AuxRole::Budget(n) => n,
            AuxRole::None | AuxRole::Decay { .. } => 0,
        };
        Cell {
            mat,
            aux,
            flags: CellFlags::empty(),
            shade: (r & 3) as u8,
        }
    }

    /// Marks every cell dirty for the next tick (after `new`).
    pub(super) fn wake_all(&mut self) {
        let (w, h) = (self.state.w, self.state.h);
        for (ci, sp) in self.awake.iter_mut().enumerate() {
            let ci = ci as u16; // at most 32 × 18 chunks
            let (bx, by) = ((ci % self.cw) * CHUNK, (ci / self.cw) * CHUNK);
            let x1 = (w - bx).min(CHUNK) - 1;
            let y1 = (h - by).min(CHUNK) - 1;
            *sp = Span {
                x0: 0,
                y0: 0,
                x1: x1 as u8,
                y1: y1 as u8,
            };
            self.state.woken.0[usize::from(ci)] = sp.rows();
        }
    }

    /// Marks the cells `x0..=x1 × y0..=y1` (on the grid) dirty for the next tick.
    #[inline(always)]
    fn wake_rect(&mut self, x0: u16, y0: u16, x1: u16, y1: u16) {
        let (cx0, cy0, cx1, cy1) = (x0 / CHUNK, y0 / CHUNK, x1 / CHUNK, y1 / CHUNK);
        if cx0 == cx1 && cy0 == cy1 {
            let bx = cx0 * CHUNK;
            let by = cy0 * CHUNK;
            let ci = usize::from(cy0) * usize::from(self.cw) + usize::from(cx0);
            self.wake_local(
                ci,
                (x0 - bx) as u8,
                (y0 - by) as u8,
                (x1 - bx) as u8,
                (y1 - by) as u8,
            );
            return;
        }
        self.wake_rect_multi(x0, y0, x1, y1, cx0, cy0, cx1, cy1);
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn wake_rect_multi(
        &mut self,
        x0: u16,
        y0: u16,
        x1: u16,
        y1: u16,
        cx0: u16,
        cy0: u16,
        cx1: u16,
        cy1: u16,
    ) {
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let (bx, by) = (cx * CHUNK, cy * CHUNK);
                let ci = usize::from(cy) * usize::from(self.cw) + usize::from(cx);
                self.wake_local(
                    ci,
                    (x0.max(bx) - bx) as u8,
                    (y0.max(by) - by) as u8,
                    (x1.min(bx + CHUNK - 1) - bx) as u8,
                    (y1.min(by + CHUNK - 1) - by) as u8,
                );
            }
        }
    }

    /// Marks `(x, y)` and its 8 neighbours dirty for the next tick.
    #[inline]
    pub(super) fn wake(&mut self, x: u16, y: u16) {
        let (lx, ly) = (x % CHUNK, y % CHUNK);
        if (1..CHUNK - 1).contains(&lx)
            && (1..CHUNK - 1).contains(&ly)
            && x + 1 < self.state.w
            && y + 1 < self.state.h
        {
            // Interior of one chunk and of the grid: one rectangle, no clipping.
            let ci = self.chunk_of(x, y);
            let (lx, ly) = (lx as u8, ly as u8);
            self.wake_sized(ci, lx - 1, ly - 1, lx + 1, ly + 1, 3);
            return;
        }
        let (w, h) = (self.state.w, self.state.h);
        self.wake_rect(
            x.saturating_sub(1),
            y.saturating_sub(1),
            (x + 1).min(w - 1),
            (y + 1).min(h - 1),
        );
    }

    /// Marks cells of chunk `ci` (chunk-local, inclusive) dirty for the next tick. Every wake ends here.
    #[inline(always)]
    fn wake_local(&mut self, ci: usize, x0: u8, y0: u8, x1: u8, y1: u8) {
        self.wake_sized(ci, x0, y0, x1, y1, y1 + 1 - y0);
    }

    /// [`Sim::wake_local`] with the number of rows, which most callers know when compiled: the loop
    /// over the rows then unrolls.
    #[inline(always)]
    fn wake_sized(&mut self, ci: usize, x0: u8, y0: u8, x1: u8, y1: u8, n: u8) {
        self.awake[ci].include(x0, y0, x1, y1);
        wake_rows(&mut self.state.woken.0[ci], y0, n, row_bits(x0, x1));
        #[cfg(debug_assertions)]
        {
            self.wakes += 1;
        }
    }

    #[inline]
    fn keep_awake(&mut self, ci: usize, x: u16, y: u16) {
        let lx = (x % CHUNK) as u8;
        let ly = (y % CHUNK) as u8;
        self.wake_sized(ci, lx, ly, lx, ly, 1);
    }

    /// Whether the scan still reaches `(x, y)` this tick.
    #[inline]
    fn ahead(&mut self, x: u16, y: u16) -> bool {
        let Some(p) = self.scan else {
            return false;
        };
        let later = y < p.y || (y == p.y && if p.ltr { x > p.x } else { x < p.x });
        if !later {
            return false;
        }
        let ahead = self.cur[self.chunk_of(x, y)].contains((x % CHUNK) as u8, (y % CHUNK) as u8);
        if ahead
            && y == p.y
            && let Some(p) = &mut self.scan
        {
            p.row_hit = true;
        }
        ahead
    }

    #[inline]
    fn mark_changed(&mut self, x: u16, y: u16) {
        let ci = self.chunk_of(x, y);
        self.chunk_dirty[ci] = DIRTY_ALL;
        self.render_dirty[ci] = true;
    }

    /// Writes `cell` at `(x, y)`, sets or clears `MOVED` by [`Sim::ahead`], and wakes the 3×3
    /// neighbourhood.
    pub(super) fn put(&mut self, x: u16, y: u16, cell: Cell) {
        self.put_quiet(x, y, cell);
        self.wake(x, y);
    }

    /// Writes `cell` in place at the scan position (a timer tick, chunk `ci`): keeps only this
    /// cell awake.
    fn set_here(&mut self, i: usize, ci: usize, x: u16, y: u16, cell: Cell) {
        let old = self.state.cells[i];
        if word(old) != word(cell) {
            if old.mat != cell.mat {
                self.state.watches.forget_liquid(i);
            }
            self.state.cells[i] = cell;
            self.chunk_dirty[ci] = DIRTY_ALL;
            self.render_dirty[ci] = true;
        }
        let lx = (x % CHUNK) as u8;
        let ly = (y % CHUNK) as u8;
        self.wake_sized(ci, lx, ly, lx, ly, 1);
    }

    /// Writes without waking; the caller wakes.
    #[inline(always)]
    fn put_quiet(&mut self, x: u16, y: u16, mut cell: Cell) {
        let i = self.idx(x, y);
        cell.flags.set(CellFlags::MOVED, self.ahead(x, y));
        let old = self.state.cells[i];
        if word(old) != word(cell) {
            if old.mat != cell.mat {
                self.state.watches.forget_liquid(i);
            }
            self.state.cells[i] = cell;
            self.mark_changed(x, y);
        }
    }

    /// Writes the two cells of a swap and marks the affected chunks dirty. `moved_target` is
    /// the MOVED bit for the cell moved to the target position; the current scan cell never
    /// gets MOVED (`ahead` is strict). A chunk is marked only when one of its cells changed.
    #[inline(always)]
    fn swap_write(&mut self, i: usize, j: usize, ci0: usize, ci1: usize, moved_target: bool) {
        self.state.watches.swap_liquid(i, j);
        let wa = word(self.state.cells[i]);
        let wb = word(self.state.cells[j]);
        let to_j = (wa & !MOVED_WORD) | if moved_target { MOVED_WORD } else { 0 };
        let to_i = wb & !MOVED_WORD;
        // Rewriting an unchanged cell is a no-op on state; only the dirty marks depend on it.
        self.state.cells[j] = from_word(to_j);
        self.state.cells[i] = from_word(to_i);
        let (changed_i, changed_j) = (to_i != wa, to_j != wb);
        // With `ci0 == ci1` this marks the chunk when either cell changed.
        self.chunk_dirty[ci0] |= DIRTY_ALL * u8::from(changed_i);
        self.render_dirty[ci0] |= changed_i;
        self.chunk_dirty[ci1] |= DIRTY_ALL * u8::from(changed_j);
        self.render_dirty[ci1] |= changed_j;
    }

    /// Exchanges two cells at most `flow` apart in a row, or neighbours; wakes the union of
    /// their neighbourhoods once.
    #[inline(always)]
    fn swap(&mut self, x: u16, y: u16, nx: u16, ny: u16) {
        let wu = usize::from(self.state.w);
        let i = usize::from(y) * wu + usize::from(x);
        let j = usize::from(ny) * wu + usize::from(nx);
        let ci0 = self.chunk_of(x, y);
        let ci1 = self.chunk_of(nx, ny);
        let moved = self.ahead(nx, ny);
        self.swap_write(i, j, ci0, ci1, moved);
        let (w, h) = (self.state.w, self.state.h);
        self.wake_rect(
            x.min(nx).saturating_sub(1),
            y.min(ny).saturating_sub(1),
            (x.max(nx) + 1).min(w - 1),
            (y.max(ny) + 1).min(h - 1),
        );
    }

    /// Vertical fall by one cell: both cells are behind the bottom-to-top scan (no MOVED).
    #[inline(always)]
    fn swap_down(&mut self, i: usize, ci0: usize, x: u16, y: u16) {
        let j = i + usize::from(self.state.w);
        let ci1 = if y % CHUNK == CHUNK - 1 {
            ci0 + usize::from(self.cw)
        } else {
            ci0
        };
        self.swap_write(i, j, ci0, ci1, false);
        self.wake_around(ci0, x, y, [1, 1, 1, 2]);
    }

    /// Moves the scan cell `(x, y)` (flat index `i`) to `(x + dx, y + dy)`, `|dx| <= 1`,
    /// `-1 <= dy <= 0`, on the grid; the same writes and wake rectangle as [`Sim::swap`].
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn swap_near(&mut self, i: usize, ci0: usize, x: u16, y: u16, dx: i16, dy: i16) {
        let wu = usize::from(self.state.w);
        let (nx, ny) = (x.wrapping_add_signed(dx), y.wrapping_add_signed(dy));
        let j = i
            .wrapping_add_signed(isize::from(dx))
            .wrapping_sub(if dy < 0 { wu } else { 0 });
        let ci1 = self.chunk_of(nx, ny);
        let moved = self.ahead(nx, ny);
        self.swap_write(i, j, ci0, ci1, moved);
        let l = 1 + u16::from(dx < 0);
        let r = 1 + u16::from(dx > 0);
        let u = 1 + u16::from(dy < 0);
        self.wake_around(ci0, x, y, [l, u, r, 1]);
    }

    /// Diagonal fall by one cell to column `nx = x ± 1`: both cells are behind the bottom-to-top
    /// scan.
    #[inline(always)]
    fn swap_diag_down(&mut self, i: usize, ci0: usize, x: u16, y: u16, nx: u16) {
        let j = usize::from(y + 1) * usize::from(self.state.w) + usize::from(nx);
        let ci1 = self.chunk_of(nx, y + 1);
        self.swap_write(i, j, ci0, ci1, false);
        let left = if nx < x { [2, 1, 1, 2] } else { [1, 1, 2, 2] };
        self.wake_around(ci0, x, y, left);
    }

    /// [`Sim::wake_rect`] of `x - l ..= x + r` × `y - u ..= y + d` (`[l, u, r, d]`, clipped to the
    /// grid) for the cell `(x, y)` in chunk `ci`. When the rectangle lies inside that chunk and
    /// the grid (the common case) this is one [`Span::include`] with no clipping.
    #[inline(always)]
    fn wake_around(&mut self, ci: usize, x: u16, y: u16, [l, u, r, d]: [u16; 4]) {
        let (w, h) = (self.state.w, self.state.h);
        let (lx, ly) = (x % CHUNK, y % CHUNK);
        if lx >= l && lx + r < CHUNK && ly >= u && ly + d < CHUNK && x + r < w && y + d < h {
            // All four < CHUNK = 32.
            self.wake_sized(
                ci,
                (lx - l) as u8,
                (ly - u) as u8,
                (lx + r) as u8,
                (ly + d) as u8,
                (u + 1 + d) as u8,
            );
        } else {
            self.wake_rect(
                x.saturating_sub(l),
                y.saturating_sub(u),
                (x + r).min(w - 1),
                (y + d).min(h - 1),
            );
        }
    }

    // ---------------------------------------------------------------- automaton

    /// Tech §2.6 step 5.
    pub(super) fn ca_step(&mut self) {
        let tables = self.tables.clone();
        let mats = self.mats.clone();
        let t = &*tables;
        let m = &*mats;
        self.select_none();
        for ci in 0..self.awake.len() {
            if !self.awake[ci].is_empty() {
                self.select(ci);
            }
        }
        self.stats.awake_chunks = self.cur_woken.len() as u16; // at most 32 × 18 chunks
        self.ca_scan(t, m);
    }

    /// Starts the choice of the chunks to scan this tick.
    fn select_none(&mut self) {
        self.cur.clear();
        self.cur.resize(self.awake.len(), Span::EMPTY);
        self.cur_slot.resize(self.awake.len(), 0);
        self.cur_woken.clear();
    }

    /// Takes chunk `ci` with its rectangle and its woken cells into this tick's scan.
    fn select(&mut self, ci: usize) {
        let sp = core::mem::replace(&mut self.awake[ci], Span::EMPTY);
        self.cur[ci] = sp;
        self.cur_slot[ci] = self.cur_woken.len() as u16; // at most 32 × 18 chunks
        let woken = core::mem::replace(&mut self.state.woken.0[ci], [0; CHUNK as usize]);
        self.cur_woken
            .push(if self.whole_rects { sp.rows() } else { woken });
    }

    /// Budgeted automaton step for Live Trial / open Sandbox (`live-and-wego-spec.md` §2.3):
    /// selects awake chunks in deterministic rotating order from `cursor` until at most `budget`
    /// woken cells are scheduled, leaves the other chunks for later ticks,
    /// and scans only the selected chunks so `MOVED` is never left set (INV-4).
    pub(super) fn ca_step_budgeted(&mut self, cursor: u16, budget: u32) -> u16 {
        let tables = self.tables.clone();
        let mats = self.mats.clone();
        let t = &*tables;
        let m = &*mats;
        let total_chunks = self.awake.len();
        if total_chunks == 0 {
            return 0;
        }
        self.select_none();

        let start = usize::from(cursor) % total_chunks;
        let mut selected_cells = 0u32;
        let mut selected_chunks = 0u16;
        let mut next_cursor = start;

        for offset in 0..total_chunks {
            let ci = (start + offset) % total_chunks;
            let sp = self.awake[ci];
            if sp.is_empty() {
                continue;
            }
            let cells = if self.whole_rects {
                u32::from(sp.x1 - sp.x0 + 1) * u32::from(sp.y1 - sp.y0 + 1)
            } else {
                self.state.woken.0[ci]
                    .iter()
                    .map(|row| row.count_ones())
                    .sum()
            };
            if selected_cells > 0 && selected_cells.saturating_add(cells) > budget {
                next_cursor = ci;
                break;
            }
            self.select(ci);
            selected_cells = selected_cells.saturating_add(cells);
            selected_chunks = selected_chunks.saturating_add(1);
            next_cursor = (ci + 1) % total_chunks;
        }
        self.stats.awake_chunks = selected_chunks;

        if selected_chunks > 0 {
            self.ca_scan(t, m);
        }
        next_cursor as u16 // total_chunks <= 32 * 18 = 576
    }

    /// Scans the chosen rectangles from the bottom to the top.
    ///
    /// Cells of a rectangle that nothing woke are left out, because their update changes nothing:
    ///
    /// - A cell sleeps only after an update in which it neither moved nor ran a timer and had no
    ///   neighbour to react with; otherwise it woke itself.
    /// - What an update does depends on the cell and its 8 neighbours. Every write to one of them that
    ///   can give the cell something to do wakes it (a timer step wakes only its own cell; it adds
    ///   no reaction and opens no way).
    /// - Whether a powder or liquid can move is no matter of chance, only where it goes. [`restless`]
    ///   covers gases and flames.
    /// - Random bits come from the seed, the tick and the position ([`cell_rng`]), not from a stream,
    ///   so an update left out shifts no other one's.
    ///
    /// Debug builds run the updates left out and check that nothing changed, except in a restored sim: a
    /// snapshot can hold anything, also a cell that sleeps although it could fall. All who restore it
    /// have the same woken cells, so they still agree.
    fn ca_scan(&mut self, t: &Tables, m: &[MatInfo; 256]) {
        let (h, cw) = (self.state.h, self.cw);
        let ltr = self.state.tick & 1 == 0;
        let key = tick_key(self.state.seed, self.state.tick, SALT_TICK);
        let wu = usize::from(self.state.w);
        for y in (0..h).rev() {
            let (cy, ly) = (y / CHUNK, (y % CHUNK) as u8);
            let row_base = usize::from(y) * wu;
            for k in 0..cw {
                let cx = if ltr { k } else { cw - 1 - k };
                let sp = self.cur[usize::from(cy) * usize::from(cw) + usize::from(cx)];
                if sp.is_empty() || ly < sp.y0 || ly > sp.y1 {
                    continue;
                }
                let bx = cx * CHUNK;
                let base = row_base + usize::from(bx);
                let ci = usize::from(cy) * usize::from(cw) + usize::from(cx);
                let (slot, row) = (usize::from(self.cur_slot[ci]), usize::from(ly));
                let before = self.cur_woken[slot][row];
                // Bit `lx` stands for the cell at `bx + lx`. `rest`: still to pass, in scan order;
                // `seen`: looked at; `todo`: needs an update (see `needs_update`; air and inert
                // solids are skipped without a data-dependent branch per cell).
                let mut rest = row_bits(sp.x0, sp.x1);
                let (mut seen, mut todo) = (0u32, 0u32);
                loop {
                    // Woken before this scan, or by it so far.
                    let woken = (before | self.state.woken.0[ci][row]) & rest;
                    let new = woken & !seen;
                    if new != 0 {
                        let (x0, x1) = (new.trailing_zeros() as u8, 31 - new.leading_zeros() as u8);
                        seen |= row_bits(x0, x1);
                        todo |= self.needs_update(m, base, x0, x1) & rest;
                    }
                    let now = todo & woken;
                    let next = if ltr {
                        now.trailing_zeros()
                    } else {
                        31u32.wrapping_sub(now.leading_zeros())
                    };
                    #[cfg(debug_assertions)]
                    if self.check_unwoken {
                        self.check_left_out(
                            t,
                            m,
                            key,
                            ltr,
                            (bx, y),
                            ci,
                            self.needs_update(m, base, sp.x0, sp.x1) & rest,
                            now,
                        );
                    }
                    if now == 0 {
                        break;
                    }
                    let lx = next as u8; // < CHUNK
                    // The cells after `lx` in scan order.
                    rest &= if ltr {
                        !((2u64 << lx) - 1) as u32
                    } else {
                        ((1u64 << lx) - 1) as u32
                    };
                    todo &= rest;
                    let x = bx + u16::from(lx);
                    let i = base + usize::from(lx);
                    let c = self.state.cells[i];
                    self.scan = Some(ScanPos {
                        x,
                        y,
                        ltr,
                        row_hit: false,
                    });
                    self.update(t, m, key, x, y, i, ci, c);
                    // A write the scan meets later in this segment set MOVED on that cell (and
                    // `row_hit`): rebuild the rest of the mask so the scan visits it.
                    if self.scan.is_some_and(|p| p.row_hit) {
                        todo = self.needs_update(m, base, sp.x0, sp.x1) & rest;
                        seen = u32::MAX;
                    }
                }
            }
        }
        self.scan = None;
        self.cur_woken.clear(); // a clone need not carry it
    }

    #[cfg(test)]
    fn check_unwoken_off(&mut self) {
        #[cfg(debug_assertions)]
        {
            self.check_unwoken = false;
        }
    }

    /// Runs the updates of the cells in `todo` that the scan passes on the way to the first one in
    /// `now`, and checks that they change and wake nothing.
    #[cfg(debug_assertions)]
    #[allow(clippy::too_many_arguments)]
    fn check_left_out(
        &mut self,
        t: &Tables,
        m: &[MatInfo; 256],
        key: u64,
        ltr: bool,
        (bx, y): (u16, u16),
        ci: usize,
        todo: u32,
        now: u32,
    ) {
        for k in 0..CHUNK {
            let lx = if ltr { k } else { CHUNK - 1 - k };
            if now >> lx & 1 != 0 {
                return;
            }
            if todo >> lx & 1 == 0 {
                continue;
            }
            let x = bx + lx;
            let i = self.idx(x, y);
            let c = self.state.cells[i];
            let before = (self.wakes, self.state.effects.len());
            self.scan = Some(ScanPos {
                x,
                y,
                ltr,
                row_hit: false,
            });
            self.update(t, m, key, x, y, i, ci, c);
            assert!(
                self.state.cells[i] == c && (self.wakes, self.state.effects.len()) == before,
                "tick {}: nothing woke {c:?} at ({x}, {y}), but its update did something",
                self.state.tick
            );
        }
    }

    /// Bit `lx` (for `x0 <= lx <= x1`) set when the cell at flat index `base + lx` needs
    /// [`Sim::update`]: anything but `Air` or an inert solid, or any cell carrying `MOVED`,
    /// `BURNING` or `CHARGED`. Skipping a clear bit is exactly the early return of `update`.
    #[inline(always)]
    fn needs_update(&self, m: &[MatInfo; 256], base: usize, x0: u8, x1: u8) -> u32 {
        let run = &self.state.cells[base + usize::from(x0)..=base + usize::from(x1)];
        let flags = (CellFlags::MOVED | CellFlags::BURNING | CellFlags::CHARGED).bits();
        let mut todo = 0u32;
        for (k, c) in run.iter().enumerate() {
            let need = !m[usize::from(c.mat.0)].quiet | (c.flags.bits() & flags != 0);
            todo |= u32::from(need) << k;
        }
        todo << x0
    }

    /// Updates the cell `c` at `(x, y)`, flat index `i`, chunk `ci` (`c == cells[i]`).
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn update(
        &mut self,
        t: &Tables,
        m: &[MatInfo; 256],
        key: u64,
        x: u16,
        y: u16,
        i: usize,
        ci: usize,
        c: Cell,
    ) {
        if c.flags.contains(CellFlags::MOVED) {
            self.state.cells[i].flags.remove(CellFlags::MOVED);
            self.chunk_dirty[ci] = DIRTY_ALL;
            self.render_dirty[ci] = true;
            return;
        }
        let info = &m[usize::from(c.mat.0)];
        let flagged = c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED);
        if c.mat == MatId::AIR || (info.inert && !flagged) {
            return;
        }
        let r = cell_rng(key, x, y);
        if self.stands {
            // Only falling and flowing go on. Everything else waits awake for the world's next time.
            let falls = matches!(info.phase, Phase::Powder | Phase::Liquid);
            let moved = falls && self.fall_or_flow(m, info, i, ci, x, y, r);
            if !moved
                && (flagged
                    || !falls && info.phase != Phase::Solid
                    || matches!(info.aux, AuxRole::Lifetime { .. } | AuxRole::Decay { .. })
                    || (info.row != 0 && self.reactive_neighbour(t, m, i, x, y, info.row, c)))
            {
                self.keep_awake(ci, x, y);
            }
            return;
        }
        let mut timer = false;
        let mut c = c;

        // 1. Timers.
        match info.aux {
            AuxRole::Lifetime { on_expire, .. } => {
                if c.aux <= 1 {
                    let fresh = self.new_cell(on_expire, r);
                    self.put(x, y, fresh);
                    return;
                }
                c.aux -= 1;
                self.set_here(i, ci, x, y, c);
                timer = true;
            }
            AuxRole::Decay { p, on_expire } => {
                if roll(p, r >> 18) {
                    let fresh = self.new_cell(on_expire, r);
                    self.put(x, y, fresh);
                    return;
                }
                timer = true;
            }
            AuxRole::None | AuxRole::Budget(_) => {}
        }
        if c.flags.contains(CellFlags::BURNING) {
            match info.burn {
                Some(b) => {
                    if c.aux <= 1 {
                        let fresh = self.new_cell(b.becomes, r);
                        self.put(x, y, fresh);
                        return;
                    }
                    c.aux -= 1;
                    self.set_here(i, ci, x, y, c);
                    self.burn_emit(t, b, x, y, r);
                    timer = true;
                }
                None => {
                    c.flags.remove(CellFlags::BURNING);
                    self.set_here(i, ci, x, y, c);
                }
            }
        }
        if c.flags.contains(CellFlags::CHARGED) {
            if c.aux <= 1 || !info.conductive {
                c.flags.remove(CellFlags::CHARGED);
                c.aux = 0;
            } else {
                c.aux -= 1;
            }
            self.set_here(i, ci, x, y, c);
            timer = true;
        }

        // 2. Reaction. 0 = untouched, 1 = cell rewritten, 2 = material changed.
        if info.row != 0 || flagged {
            match self.react(t, m, x, y, r, info.row, i, c) {
                2 => return,
                1 => c = self.state.cells[i],
                _ => {}
            }
        }

        // 3. Movement.
        let moved = match info.phase {
            Phase::Solid => false,
            Phase::Powder | Phase::Liquid => self.fall_or_flow(m, info, i, ci, x, y, r),
            Phase::Gas => self.rise(info, i, ci, x, y, r),
            Phase::Energy => {
                info.density > 0 && (r >> 51) & 3 == 0 && self.rise(info, i, ci, x, y, r)
            }
        };

        // 4. Keep-awake.
        if !moved
            && (timer
                || ((info.row != 0 || flagged)
                    && self.reactive_neighbour(t, m, i, x, y, info.row, c)))
        {
            self.keep_awake(ci, x, y);
        }
    }

    /// One step of a powder or liquid. Returns whether it moved.
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn fall_or_flow(
        &mut self,
        m: &[MatInfo; 256],
        info: &MatInfo,
        i: usize,
        ci: usize,
        x: u16,
        y: u16,
        r: u64,
    ) -> bool {
        // The common case inline: a straight fall into a cell this one displaces.
        if y + 1 < self.state.h && self.displaces_at(m, info.density, i + usize::from(self.state.w))
        {
            self.swap_down(i, ci, x, y);
            if info.phase == Phase::Liquid {
                self.record_fall(m, x, y + 1);
            }
            true
        } else {
            self.fall(m, info, i, ci, x, y, r, info.phase == Phase::Liquid)
        }
    }

    /// A burning cell's flame and smoke.
    fn burn_emit(&mut self, t: &Tables, b: Burn, x: u16, y: u16, r: u64) {
        let r2 = mix64(r ^ SALT_BURN);
        let (w, h) = (self.state.w, self.state.h);
        if t.flags.burning_as != MatId::AIR && roll(b.flame_p, r2) {
            let side = if (r2 >> 32) & 1 == 0 { 1 } else { 3 };
            for d in [0, side, (side + 2) & 3] {
                if let Some((nx, ny)) = neighbour(x, y, d, w, h)
                    && self.state.cells[self.idx(nx, ny)].mat == MatId::AIR
                {
                    let fresh = self.new_cell(t.flags.burning_as, r2);
                    self.put(nx, ny, fresh);
                    break;
                }
            }
        }
        if let Some(smoke) = b.smoke
            && roll(b.smoke_p, r2 >> 16)
            && y > 0
            && self.state.cells[self.idx(x, y - 1)].mat == MatId::AIR
        {
            let fresh = self.new_cell(smoke, r2 >> 8);
            let fresh = self.reaction_product(x, y - 1, fresh);
            self.put(x, y - 1, fresh);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn reactive_neighbour(
        &self,
        t: &Tables,
        m: &[MatInfo; 256],
        i: usize,
        x: u16,
        y: u16,
        row: u64,
        c: Cell,
    ) -> bool {
        let mut mask = row;
        if c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED)
            && let Some((s, _)) = stand_in(c, t)
        {
            mask |= m[usize::from(s.0)].row;
        }
        if mask == 0 {
            return false;
        }
        let (w, h) = (self.state.w, self.state.h);
        let cells = &self.state.cells;
        let wu = usize::from(w);
        if y > 0 && mask & cell_bits(cells[i - wu], t) != 0 {
            return true;
        }
        if x + 1 < w && mask & cell_bits(cells[i + 1], t) != 0 {
            return true;
        }
        if y + 1 < h && mask & cell_bits(cells[i + wu], t) != 0 {
            return true;
        }
        if x > 0 && mask & cell_bits(cells[i - 1], t) != 0 {
            return true;
        }
        false
    }

    /// Samples one neighbour and applies its reaction. Returns 0 when the current cell was
    /// untouched, 1 when it was rewritten with the same material, 2 when its material changed
    /// (then the update stops).
    #[allow(clippy::too_many_arguments)]
    fn react(
        &mut self,
        t: &Tables,
        m: &[MatInfo; 256],
        x: u16,
        y: u16,
        r: u64,
        row_a: u64,
        i: usize,
        a: Cell,
    ) -> u8 {
        let (w, h) = (self.state.w, self.state.h);
        let wu = usize::from(w);
        // Direction `r & 3` (0 up, 1 right, 2 down, 3 left), chosen by table rather than a
        // four-way branch on random bits; off-grid directions sample nothing.
        let d = (r & 3) as u32;
        let on_grid = u8::from(y > 0)
            | u8::from(x + 1 < w) << 1
            | u8::from(y + 1 < h) << 2
            | u8::from(x > 0) << 3;
        if (on_grid >> d) & 1 == 0 {
            return 0;
        }
        let (dx, dy) = DIRS[d as usize];
        let nx = x.wrapping_add_signed(dx);
        let ny = y.wrapping_add_signed(dy);
        let ni = i
            .wrapping_add_signed(isize::from(dy) * wu as isize) // wu <= 1024
            .wrapping_add_signed(isize::from(dx));
        debug_assert_eq!(a, self.state.cells[i]);
        let b = self.state.cells[ni];
        // Fast path: no rule for any combination of the pair and its stand-ins.
        let sa = if a.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED) {
            stand_in(a, t).map_or(0, |(s, _)| m[usize::from(s.0)].row)
        } else {
            0
        };
        let sb = if b.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED) {
            stand_in(b, t).map_or(0, |(s, _)| bit(s))
        } else {
            0
        };
        if (row_a | sa) & (bit(b.mat) | sb) == 0 {
            return 0;
        }
        let Some((rule, av, bv)) = lookup(t, a, b) else {
            return 0;
        };
        if !roll(rule.p, r >> 2) {
            return 0;
        }
        let ra = mix64(r ^ 0xA);
        let rb = mix64(r ^ 0xB);
        let na = self.react_side(
            t,
            (x, y),
            a,
            av,
            rule.a_becomes,
            rule.a_flag,
            rule.a_aux,
            ra,
        );
        let nb = self.react_side(
            t,
            (nx, ny),
            b,
            bv,
            rule.b_becomes,
            rule.b_flag,
            rule.b_aux,
            rb,
        );
        if nb != b {
            self.put(nx, ny, nb);
        }
        if na != a {
            self.put(x, y, na);
        }
        self.spawn_products(rule, (x, y), r);
        match rule.effect {
            Some(ReactionEffect::Explode { blast } | ReactionEffect::FlashFill { blast }) => {
                self.enqueue_chain_explode(x, y, blast, super::actors::NO_SEAT);
            }
            // A charge never re-seeds a flood: only a real current source (an Electricity cell)
            // conducts, or a charged pool would recharge itself forever.
            Some(ReactionEffect::Conduct) if !via_charged(av) && !via_charged(bv) => {
                let ok =
                    |c: Cell| self.info(c.mat).conductive && !c.flags.contains(CellFlags::CHARGED);
                if ok(na) {
                    self.enqueue(Effect::Conduct { x, y });
                } else if ok(nb) {
                    self.enqueue(Effect::Conduct { x: nx, y: ny });
                }
            }
            // Artificer effects (A3).
            Some(ReactionEffect::Conduct | ReactionEffect::Warp | ReactionEffect::Polymorph)
            | None => {}
        }
        if let Some(class) = rule.sfx {
            self.stats.record(class, x);
            // Water does not douse burning oil: a rule that changes no cell is not a contact.
            let becomes = rule.a_becomes.is_some() || rule.b_becomes.is_some();
            if !becomes || na != a || nb != b {
                // The stand-in material: a burning wood cell reports `Fire`.
                let ma = av.map_or(a.mat, |(m, _)| m);
                let mb = bv.map_or(b.mat, |(m, _)| m);
                self.stats
                    .record_contact(class, rule.verbs, (ma, mb), (x, y));
            }
        }
        if na.mat != a.mat {
            2
        } else if na != a {
            1
        } else {
            0
        }
    }

    /// The by-products of a fired reaction, round the cell that sampled.
    #[inline(always)]
    fn spawn_products(&mut self, rule: &ReactionRule, (x, y): (u16, u16), r: u64) {
        let (w, h) = (self.state.w, self.state.h);
        for (k, s) in rule.spawn.iter().enumerate() {
            let rs = mix64(r ^ SALT_SPAWN ^ k as u64);
            if !roll(s.p, rs) {
                continue;
            }
            let at = match s.at {
                SpawnAt::Above => neighbour(x, y, 0, w, h),
                SpawnAt::Below => neighbour(x, y, 2, w, h),
                SpawnAt::Adjacent => (0..4)
                    .filter_map(|d| neighbour(x, y, d, w, h))
                    .find(|&(sx, sy)| self.state.cells[self.idx(sx, sy)].mat == MatId::AIR),
            };
            if let Some((sx, sy)) = at
                && self.state.cells[self.idx(sx, sy)].mat == MatId::AIR
            {
                let fresh = self.product_cell(sx, sy, s.product, rs >> 16);
                self.put(sx, sy, fresh);
            }
        }
    }

    /// A cell of `touch` that isn't there touches the cell at `at`, once. The cell takes its side of the
    /// reaction. Of the other side only vapor appears, because nothing of the toucher is used up.
    /// Returns whether an explosion or a discharge followed.
    pub(super) fn touch_cell(
        &mut self,
        t: &Tables,
        at: (u16, u16),
        touch: MatId,
        by: u8,
        r: u64,
    ) -> bool {
        let (x, y) = at;
        let c = self.state.cells[self.idx(x, y)];
        let e = self.new_cell(touch, r);
        // Either side may have the rule. `via` is the cell's own stand-in, such as burning oil as Fire.
        let (rule, via, first) = match (lookup(t, e, c), lookup(t, c, e)) {
            (Some((rule, _, via)), _) => (rule, via, false),
            (None, Some((rule, via, _))) => (rule, via, true),
            (None, None) => return false,
        };
        if !roll(rule.p, r >> 2) {
            return false;
        }
        let a = (rule.a_becomes, rule.a_flag, rule.a_aux);
        let b = (rule.b_becomes, rule.b_flag, rule.b_aux);
        let ((becomes, flag, aux), other) = if first { (a, b.0) } else { (b, a.0) };
        let vent = self.vent(at);
        let new = self.react_side(t, vent, c, via, becomes, flag, aux, mix64(r ^ 0xA));
        if new != c {
            self.put(x, y, new);
        }
        if let Some(form) = other.and_then(|p| super::spell::crossing::vapor(t, p)) {
            // A hiss, too thin to scald.
            self.release_vapor(vent.0, vent.1, form, Some(super::gas::WISP));
        }
        self.spawn_products(rule, at, r);
        if let Some(class) = rule.sfx {
            self.stats.record(class, x);
            self.stats
                .record_contact(class, rule.verbs, (touch, c.mat), at);
        }
        match rule.effect {
            Some(ReactionEffect::Explode { blast } | ReactionEffect::FlashFill { blast }) => {
                self.enqueue_chain_explode(x, y, blast, by);
                true
            }
            Some(ReactionEffect::Conduct)
                if !via_charged(via)
                    && self.info(new.mat).conductive
                    && !new.flags.contains(CellFlags::CHARGED) =>
            {
                self.enqueue(Effect::Conduct { x, y });
                true
            }
            _ => false,
        }
    }

    /// One side of a fired reaction: the cell it leaves behind.
    #[allow(clippy::too_many_arguments)]
    fn react_side(
        &mut self,
        t: &Tables,
        at: (u16, u16),
        c: Cell,
        via: Via,
        becomes: Option<ReactionProduct>,
        flag: Option<FlagOp>,
        aux: i8,
        r: u64,
    ) -> Cell {
        let mut c = c;
        match (becomes, via) {
            (Some(m), Some((stand, fl))) => {
                let doused =
                    fl != CellFlags::BURNING || self.info(c.mat).burn.is_some_and(|b| b.dousable);
                if m.pixel() != stand && doused {
                    c.flags.remove(fl);
                    c.aux = 0;
                }
            }
            (Some(ReactionProduct::Pixel(m)), None) if m == c.mat => c = self.new_cell(m, r),
            (Some(m), None) => c = self.product_cell(at.0, at.1, m, r),
            (None, _) => {}
        }
        if let Some(op) = flag {
            self.apply_flag(t, &mut c, op, r);
        }
        if via.is_none() && aux != 0 {
            c.aux = (i16::from(c.aux) + i16::from(aux)).clamp(0, 255) as u8;
            if let AuxRole::Budget(_) = self.info(c.mat).aux
                && c.aux == 0
            {
                c = self.new_cell(MatId::AIR, r);
            }
        }
        c
    }

    pub(super) fn apply_flag(&self, t: &Tables, c: &mut Cell, op: FlagOp, r: u64) {
        let info = self.info(c.mat);
        match op {
            FlagOp::Set(f) => {
                if f.contains(CellFlags::BURNING)
                    && !c.flags.contains(CellFlags::BURNING)
                    && let Some(b) = info.burn
                {
                    c.flags.insert(CellFlags::BURNING);
                    c.aux = in_range(b.ticks_min, b.ticks_max, r >> 24).max(2);
                }
                if f.contains(CellFlags::CHARGED) && info.conductive {
                    c.flags.insert(CellFlags::CHARGED);
                    c.aux = t.flags.charge_ticks.max(1);
                }
                c.flags.insert(f & CellFlags::DECAL);
            }
            FlagOp::Clear(f) => {
                if c.flags
                    .intersects(f & (CellFlags::BURNING | CellFlags::CHARGED))
                {
                    c.aux = 0;
                }
                c.flags
                    .remove(f & (CellFlags::BURNING | CellFlags::CHARGED | CellFlags::DECAL));
            }
        }
    }

    /// Whether a powder or liquid `mover` may swap into the cell at flat index `i`.
    #[inline]
    fn displaces_at(&self, m: &[MatInfo; 256], mover_density: u8, i: usize) -> bool {
        m[usize::from(self.state.cells[i].mat.0)].disp <= u16::from(mover_density)
    }

    /// Adds the liquid cell that moved down to `(x, y)` to the run of its column. The scan goes from
    /// the bottom to the top, thus the surface is the last cell of a run.
    #[inline(always)]
    fn record_fall(&mut self, m: &[MatInfo; 256], x: u16, y: u16) {
        if !x.is_multiple_of(LANDING_COLUMNS) {
            return;
        }
        let tick = u64::from(self.state.tick) << 32;
        let fall = &mut self.liquid_falls[usize::from(x)];
        let continues = fall.run >> 16 == (tick >> 16) + u64::from(y) + 1;
        let bottom = if continues {
            fall.run & 0xFFFF
        } else {
            u64::from(y)
        };
        fall.run = tick | u64::from(y) << 16 | bottom;
        let above = self.idx(x, y).wrapping_sub(2 * usize::from(self.state.w));
        let above = self.state.cells.get(above);
        if !above.is_some_and(|c| m[usize::from(c.mat.0)].phase == Phase::Liquid) {
            self.record_surface(m, x, y, bottom as u16);
        }
    }

    /// The surface of a column moved down to `(x, y)`. Records the run from there to `bottom`. The
    /// run landed if it cannot continue to fall.
    #[inline(never)]
    fn record_surface(&mut self, m: &[MatInfo; 256], x: u16, y: u16, bottom: u16) {
        if bottom + 1 >= self.state.h {
            return;
        }
        let i = self.idx(x, bottom);
        let density = m[usize::from(self.state.cells[i].mat.0)].density;
        let landed = !self.displaces_at(m, density, i + usize::from(self.state.w));
        let mat = self.state.cells[self.idx(x, y)].mat;
        let tick = self.state.tick;
        let fall = &mut self.liquid_falls[usize::from(x)];
        if tick.wrapping_sub(fall.surface) > FALL_PAUSE {
            fall.start = tick;
        }
        fall.surface = tick;
        // A column that drains into a pool lands again in each tick, but only its lowest cell is
        // new. The other cells continue to fall.
        let drains = landed && tick.wrapping_sub(fall.landed) <= FALL_PAUSE;
        if landed {
            fall.landed = tick;
        }
        if tick.wrapping_sub(fall.start) < MIN_FALL {
            return;
        }
        let count = u32::from(bottom - y) + 1;
        let new = match (landed, drains) {
            (false, _) => 0,
            (true, true) => 1,
            (true, false) => count,
        };
        for (landed, n) in [(true, new), (false, count - new)] {
            if n > 0 {
                let n = n * u32::from(LANDING_COLUMNS);
                self.stats.record_liquid(mat, landed, n, (x, y));
            }
        }
    }

    fn delete(&mut self, x: u16, y: u16, r: u64) {
        let air = self.new_cell(MatId::AIR, r);
        self.put(x, y, air);
    }

    /// Powders and liquids: down, then diagonally down, then (liquids) sideways. The scan tries
    /// the straight fall inline first; calling this again for it is harmless (a pure check).
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn fall(
        &mut self,
        m: &[MatInfo; 256],
        info: &MatInfo,
        i: usize,
        ci: usize,
        x: u16,
        y: u16,
        r: u64,
        liquid: bool,
    ) -> bool {
        let (w, h) = (self.state.w, self.state.h);
        if y + 1 == h {
            self.delete(x, y, r);
            return true;
        }
        let wu = usize::from(w);
        let wi = i32::from(w);
        let density = info.density;
        if self.displaces_at(m, density, i + wu) {
            self.swap_down(i, ci, x, y);
            return true;
        }
        let first: i32 = if (r >> 50) & 1 == 0 { -1 } else { 1 };
        for s in [first, -first] {
            let nx = i32::from(x) + s;
            if nx < 0 || nx >= wi {
                continue;
            }
            let nx = nx as u16;
            let di = (i as isize + wu as isize + s as isize) as usize;
            let si = (i as isize + s as isize) as usize;
            if self.displaces_at(m, density, di) && self.displaces_at(m, density, si) {
                self.swap_diag_down(i, ci, x, y, nx);
                if liquid {
                    self.record_fall(m, nx, y + 1);
                }
                return true;
            }
        }
        if !liquid {
            return false;
        }
        let first = self.drift(info, first, r);
        for s in [first, -first] {
            let mut best: Option<u16> = None;
            for k in 1..=i32::from(info.flow) {
                let nx = i32::from(x) + s * k;
                if nx < 0 || nx >= wi {
                    // Flowed over the side edge into the abyss.
                    if best.is_none() && k == 1 {
                        self.delete(x, y, r);
                        return true;
                    }
                    break;
                }
                let nx = nx as u16;
                let ni = (i as isize + (s * k) as isize) as usize;
                if !self.displaces_at(m, density, ni) {
                    break;
                }
                best = Some(nx);
                if self.displaces_at(m, density, ni + wu) {
                    break;
                }
            }
            if let Some(nx) = best {
                let ni = i - usize::from(x) + usize::from(nx);
                if self.state.cells[ni].flags.contains(CellFlags::BURNING) {
                    self.burn_pushed(m, nx, y, r);
                }
                self.swap(x, y, nx, y);
                return true;
            }
        }
        false
    }

    /// A liquid is about to push the burning cell at `(x, y)` aside, to where the scan has been. If
    /// the scan had yet to reach it, this is its turn to burn. Without it, oil between moving water
    /// lost its turn nearly every tick and burned for minutes.
    #[cold]
    #[inline(never)]
    fn burn_pushed(&mut self, m: &[MatInfo; 256], x: u16, y: u16, r: u64) {
        let i = self.idx(x, y);
        let mut c = self.state.cells[i];
        // `MOVED`: it came here in this scan, after its own turn.
        if c.flags.contains(CellFlags::MOVED) || !self.ahead(x, y) {
            return;
        }
        let Some(b) = m[usize::from(c.mat.0)].burn else {
            return;
        };
        let r = mix64(r ^ SALT_PUSHED);
        if c.aux <= 1 {
            let fresh = self.new_cell(b.becomes, r);
            self.put(x, y, fresh);
            return;
        }
        c.aux -= 1;
        self.state.cells[i] = c;
        self.mark_changed(x, y);
        let t = self.tables.clone();
        self.burn_emit(&t, b, x, y, r);
    }

    /// The preferred horizontal direction: wind for materials that feel it, else `fallback`.
    fn drift(&self, info: &MatInfo, fallback: i32, r: u64) -> i32 {
        let wind = i32::from(self.state.wind);
        if info.wind > 0 && wind != 0 {
            // |wind| % × wind response / 255, as a 16-bit threshold.
            let p = wind.unsigned_abs() * u32::from(info.wind) * 65_536 / (100 * 255);
            if ((r >> 34) & 0xFFFF) < u64::from(p) {
                return wind.signum();
            }
        }
        fallback
    }

    /// Gases and flames: up (drifting), then sideways; into `Air` only.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn rise(&mut self, info: &MatInfo, i: usize, ci: usize, x: u16, y: u16, r: u64) -> bool {
        let wu = usize::from(self.state.w);
        let side: i16 = if (r >> 50) & 1 == 0 { -1 } else { 1 };
        let dx: i16 = match self.drift(info, 0, r) {
            0 => [-1, 0, 1][((r >> 52) % 3) as usize],
            d => d as i16, // wind.signum()
        };
        // Candidates in order: without drift up, `side` and up, `side`, `-side`; with drift
        // `dx` and up, up, `dx`, `-dx`. The same four slots, picked without a branch.
        let (a, b, c) = if dx == 0 {
            (0, side, side)
        } else {
            (dx, 0, dx)
        };
        // Flames only lick upward; gases also spread along ceilings.
        let n = if info.phase == Phase::Energy { 2 } else { 4 };
        let w = self.state.w;
        macro_rules! try_dir {
            ($ddx:expr, $ddy:expr) => {{
                let ddx: i16 = $ddx;
                let ddy: i16 = $ddy;
                if ddy == 0 || y > 0 {
                    // Off the side edge: into the abyss.
                    if (i32::from(x) + i32::from(ddx)) as u32 >= u32::from(w) {
                        self.delete(x, y, r);
                        return true;
                    }
                    let ni = i
                        .wrapping_add_signed(isize::from(ddx))
                        .wrapping_sub(if ddy < 0 { wu } else { 0 });
                    if self.state.cells[ni].mat == MatId::AIR {
                        self.swap_near(i, ci, x, y, ddx, ddy);
                        return true;
                    }
                }
            }};
        }
        try_dir!(a, -1);
        try_dir!(b, -1);
        if n == 4 {
            try_dir!(c, 0);
            try_dir!(-c, 0);
        }
        false
    }

    // ---------------------------------------------------------------- effects

    pub(super) fn enqueue(&mut self, e: Effect) {
        if self.state.effects.len() < EFFECT_QUEUE_CAP {
            self.state.effects.push_back(e);
        }
    }

    /// Enqueues a sympathetic chain/reaction explosion unless the effect queue already holds a
    /// substantial backlog (>= 24 entries) with the same blast queued within Chebyshev distance
    /// 8 px (bounded at the latest 512 entries). Small kegs, thin fuses, and multi-stage rigs
    /// keep their full chaotic ignition, while dense solid gunpowder (e.g. a 56x220 monolith)
    /// never snowballs into thousands of overlapping empty-air explosions.
    /// Direct spell impacts still use [`Self::enqueue`] directly.
    fn enqueue_chain_explode(&mut self, x: u16, y: u16, blast: u8, by: u8) {
        if self.state.effects.len() >= EFFECT_QUEUE_CAP {
            return;
        }
        if self.state.effects.len() >= 24 {
            let already_queued = self.state.effects.iter().rev().take(512).any(|e| match *e {
                Effect::Explode {
                    x: ex,
                    y: ey,
                    blast: eb,
                    ..
                } => {
                    eb == blast
                        && (i32::from(ex) - i32::from(x)).abs() <= 8
                        && (i32::from(ey) - i32::from(y)).abs() <= 8
                }
                _ => false,
            });
            if already_queued {
                return;
            }
        }
        self.state.effects.push_back(Effect::Explode {
            x,
            y,
            blast,
            impulse_pct: 100,
            power_pct: 100,
            crater_pct: 100,
            share: (0, 1),
            by,
            chain: true,
        });
    }

    /// Tech §2.6 step 4: up to [`EFFECTS_PER_TICK`] effects, first-in first-out.
    /// Shatter wave continuations are deferred until the end of the tick so waves expand at
    /// strictly [`SHATTER_WAVE_STEP`] (8 px) per tick (`terrain-flux-spec.md` §4.4).
    pub(super) fn run_effects(&mut self, out: &mut Vec<SimEvent>) {
        let tables = self.tables.clone();
        let mut next_tick: Vec<Effect> = Vec::new();
        let mut held: Vec<Effect> = Vec::new();
        let mut shoves = super::actors::ReactionShoves::default();
        for _ in 0..EFFECTS_PER_TICK {
            let Some(e) = self.state.effects.pop_front() else {
                break;
            };
            match e {
                // Reactions wait while the world stands.
                Effect::Explode { chain: true, .. } | Effect::Conduct { .. } if self.stands => {
                    held.push(e);
                }
                Effect::Explode {
                    x,
                    y,
                    blast,
                    impulse_pct,
                    power_pct,
                    crater_pct,
                    share,
                    by,
                    chain,
                } => {
                    if let Some(cont) = self.explode(&tables, x, y, blast, crater_pct, by, out) {
                        next_tick.push(cont);
                    }
                    self.blast_actors(
                        (x, y),
                        blast,
                        impulse_pct,
                        power_pct,
                        crater_pct,
                        share,
                        by,
                        chain,
                        &mut shoves,
                        out,
                    );
                }
                Effect::ShatterWave {
                    x,
                    y,
                    blast,
                    target_radius,
                    r_prev,
                    key_tick,
                } => {
                    if let Some(cont) =
                        self.shatter_ring(&tables, x, y, blast, target_radius, r_prev, key_tick)
                    {
                        next_tick.push(cont);
                    }
                }
                Effect::Stamp { shape, rule, salt } => {
                    let key = mix64(
                        tick_key(self.state.seed, self.state.tick, SALT_STAMP) ^ u64::from(salt),
                    );
                    self.stamp(shape, rule, key);
                    self.emit_stamp_event(shape, rule, out);
                }
                Effect::Conduct { x, y } => self.conduct(&tables, x, y),
            }
        }
        self.launch_reactions(shoves);
        for e in held.into_iter().rev() {
            self.state.effects.push_front(e);
        }
        for e in next_tick {
            self.enqueue(e);
        }
    }

    /// Runs one expanding ring `(r_prev, r_next]` of a shatter blast (`8 px/tick`), applying
    /// graded shattering (§3.2) and the unified `Shatter` cell rule (§2). Returns the continuation
    /// effect for next tick if `r_next < target_radius`.
    #[allow(clippy::too_many_arguments)]
    fn shatter_ring(
        &mut self,
        t: &Tables,
        x: u16,
        y: u16,
        blast: u8,
        target_radius: u16,
        r_prev: u16,
        key_tick: u32,
    ) -> Option<Effect> {
        let b = t.blasts.get(usize::from(blast))?;
        let r_next = r_prev.saturating_add(SHATTER_WAVE_STEP).min(target_radius);
        let (w, h) = (i32::from(self.state.w), i32::from(self.state.h));
        let rad = i32::from(r_next);
        let r_prev2 = i64::from(r_prev) * i64::from(r_prev);
        let r_next2 = i64::from(r_next) * i64::from(r_next);
        let target_r2 = i64::from(target_radius) * i64::from(target_radius);
        let band = t.flags.graded_band;
        let key = mix64(
            tick_key(self.state.seed, key_tick, SALT_BLAST) ^ (u64::from(x) << 16 | u64::from(y)),
        );
        let (y0, y1) = ((i32::from(y) - rad).max(0), (i32::from(y) + rad).min(h - 1));
        let (x0, x1) = ((i32::from(x) - rad).max(0), (i32::from(x) + rad).min(w - 1));
        for yy in y0..=y1 {
            let dy = i64::from(yy - i32::from(y));
            for xx in x0..=x1 {
                let dx = i64::from(xx - i32::from(x));
                let d2 = dx * dx + dy * dy;
                if d2 > r_next2 || (r_prev > 0 && d2 <= r_prev2) {
                    continue;
                }
                let (ux, uy) = (xx as u16, yy as u16);
                let c = self.state.cells[self.idx(ux, uy)];
                if c.mat == MatId::AIR {
                    continue;
                }
                let info = self.info(c.mat);
                if blast_breaks(info.hardness, b.power, d2, target_r2, band) {
                    let rr = cell_rng(key, ux, uy);
                    self.apply_shatter_cell(ux, uy, rr);
                } else {
                    self.wake(ux, uy);
                }
            }
        }
        (r_next < target_radius).then_some(Effect::ShatterWave {
            x,
            y,
            blast,
            target_radius,
            r_prev: r_next,
            key_tick,
        })
    }

    /// Carves a crater (or initiates an 8 px/tick shatter wave when `b.shatter` is true):
    /// solids and powders within the graded radius (§3.2) are destroyed; liquids stay in place and
    /// flammable ones are set `BURNING`. Explosive cells flash into [`crate::FlagRules::burning_as`]
    /// and one in three enqueues [`crate::FlagRules::chain_blast`] at full size inheriting `by`;
    /// fuel-air gases with a `FlashFill` rule against `burning_as` sympathetically flash into flame
    /// and enqueue their flash blast. A blast with `power == 0` skips terrain carving (damage &
    /// knockback only).
    #[allow(clippy::too_many_arguments)]
    fn explode(
        &mut self,
        t: &Tables,
        x: u16,
        y: u16,
        blast: u8,
        crater_pct: u16,
        by: u8,
        out: &mut Vec<SimEvent>,
    ) -> Option<Effect> {
        let b = t.blasts.get(usize::from(blast))?;
        let radius = scaled_blast_radius(b, crater_pct);
        if b.shatter {
            let at = Px {
                x: i32::from(x),
                y: i32::from(y),
            };
            out.push(SimEvent::Explosion { at, radius });
            out.push(SimEvent::Stamp {
                kind: StampKind::Shatter,
                at,
                to: at,
                size: radius,
                mat: MatId::AIR,
            });
            if b.power == 0 || radius == 0 {
                return None;
            }
            return self.shatter_ring(t, x, y, blast, radius, 0, self.state.tick);
        }
        if b.power == 0 {
            out.push(SimEvent::Explosion {
                at: Px {
                    x: i32::from(x),
                    y: i32::from(y),
                },
                radius,
            });
            return None;
        }
        let (w, h) = (i32::from(self.state.w), i32::from(self.state.h));
        let rad = i32::from(radius);
        let (r2, inner) = (rad * rad, (rad - 1) * (rad - 1));
        let r2_i64 = i64::from(r2);
        let band = t.flags.graded_band;
        let has_halo = b.ignite_pct > 0 || b.halo_spawn.is_some_and(|(_, one_in)| one_in >= 1);
        let halo_pad = if rad >= 20 {
            8
        } else if rad >= 12 {
            6
        } else {
            4
        };
        let outer = if has_halo { rad + halo_pad } else { rad };
        let halo_r2 = outer * outer;
        // Embers can settle against the ground inside a player and stop the
        // very shove that made them. Only new halo cells skip occupied pixels.
        let mut occupied = [0usize; super::turn::SANDBOX_MAX_ARTIFICERS];
        let mut count = 0;
        if b.halo_spawn.is_some() {
            let (cx, cy) = (i32::from(x), i32::from(y));
            for (i, player) in self.state.artificers.iter().enumerate() {
                let (px, py) = player.px();
                if player.standing()
                    && px <= cx + outer
                    && py <= cy + outer
                    && px + i32::from(crate::ARTIFICER_W) > cx - outer
                    && py + i32::from(crate::ARTIFICER_H) > cy - outer
                {
                    occupied[count] = i;
                    count += 1;
                }
            }
        }
        let flash_blast = |m: MatId| -> Option<u8> {
            if m == MatId::AIR || t.flags.burning_as == MatId::AIR {
                return None;
            }
            match t.reactions.get(m, t.flags.burning_as)?.effect {
                Some(ReactionEffect::FlashFill { blast }) => Some(blast),
                _ => None,
            }
        };
        let key = mix64(
            tick_key(self.state.seed, self.state.tick, SALT_BLAST)
                ^ (u64::from(x) << 16 | u64::from(y)),
        );
        // Deterministic spatial dedup for sympathetic chain/flash blasts once the queue builds up.
        let bx0 = (i32::from(x) - outer).max(0) >> 3;
        let by0 = (i32::from(y) - outer).max(0) >> 3;
        let mut chain_buckets: u64 = 0;
        let mut enqueue_chain = |s: &mut Sim, xx: u16, yy: u16, chain: u8, by: u8| {
            if s.state.effects.len() >= 24 {
                let bx = (i32::from(xx) >> 3) - bx0;
                let by_b = (i32::from(yy) >> 3) - by0;
                if (0..8).contains(&bx) && (0..8).contains(&by_b) {
                    let bit = 1u64 << ((by_b * 8 + bx) as u32);
                    if (chain_buckets & bit) != 0 {
                        return;
                    }
                    chain_buckets |= bit;
                }
            }
            s.enqueue_chain_explode(xx, yy, chain, by);
        };
        for dy in -outer..=outer {
            let yy = i32::from(y) + dy;
            if yy < 0 || yy >= h {
                continue;
            }
            for dx in -outer..=outer {
                let xx = i32::from(x) + dx;
                let d2 = dx * dx + dy * dy;
                if xx < 0 || xx >= w || d2 > halo_r2 {
                    continue;
                }
                let (xx, yy) = (xx as u16, yy as u16);
                let c = self.state.cells[self.idx(xx, yy)];
                if d2 <= r2 {
                    if c.mat == MatId::AIR {
                        continue;
                    }
                    let info = self.info(c.mat);
                    if info.phase == Phase::Liquid && !info.explosive {
                        if info.burn.is_some() {
                            let rr = cell_rng(key, xx, yy);
                            let mut c = c;
                            self.apply_flag(t, &mut c, FlagOp::Set(CellFlags::BURNING), rr);
                            self.put(xx, yy, c);
                        } else {
                            self.keep_awake(self.chunk_of(xx, yy), xx, yy);
                        }
                        continue;
                    }
                    if !blast_breaks(info.hardness, b.power, i64::from(d2), r2_i64, band) {
                        continue;
                    }
                    let rr = cell_rng(key, xx, yy);
                    let mat = if info.explosive {
                        if (rr >> 10).is_multiple_of(3)
                            && let Some(chain) = t.flags.chain_blast
                        {
                            enqueue_chain(self, xx, yy, chain, by);
                        }
                        t.flags.burning_as
                    } else if info.phase == Phase::Gas
                        && let Some(fb) = flash_blast(c.mat)
                    {
                        if (rr >> 16).is_multiple_of(12) {
                            enqueue_chain(self, xx, yy, fb, by);
                        }
                        t.flags.burning_as
                    } else if rr.is_multiple_of(4) {
                        t.flags.burning_as
                    } else if d2 > inner && (rr >> 8) & 1 == 0 {
                        b.debris.unwrap_or(MatId::AIR)
                    } else {
                        MatId::AIR
                    };
                    let fresh = self.new_cell(mat, rr);
                    self.put(xx, yy, fresh);
                } else if c.mat == MatId::AIR {
                    if let Some((mat, one_in)) = b.halo_spawn
                        && one_in >= 1
                    {
                        let rr = cell_rng(key, xx, yy);
                        if ((rr >> 48) & 0xFFFF).is_multiple_of(u64::from(one_in))
                            && !occupied[..count].iter().any(|&i| {
                                self.state.artificers[i].contains(i32::from(xx), i32::from(yy))
                            })
                        {
                            let fresh = self.new_cell(mat, rr);
                            self.put(xx, yy, fresh);
                        }
                    }
                } else if b.ignite_pct > 0 {
                    let rr = cell_rng(key, xx, yy);
                    if ((rr >> 32) & 0xFFFF) * 100 < u64::from(b.ignite_pct) * 65_536 {
                        let info = self.info(c.mat);
                        if info.explosive {
                            if ((rr >> 10) & 1) == 0
                                && let Some(chain) = t.flags.chain_blast
                            {
                                enqueue_chain(self, xx, yy, chain, by);
                            }
                            let fresh = self.new_cell(t.flags.burning_as, rr);
                            self.put(xx, yy, fresh);
                        } else if info.phase == Phase::Gas
                            && let Some(fb) = flash_blast(c.mat)
                        {
                            if (rr >> 16).is_multiple_of(10) {
                                enqueue_chain(self, xx, yy, fb, by);
                            }
                            let fresh = self.new_cell(t.flags.burning_as, rr);
                            self.put(xx, yy, fresh);
                        } else if info.burn.is_some() {
                            let mut c = c;
                            self.apply_flag(t, &mut c, FlagOp::Set(CellFlags::BURNING), rr);
                            self.put(xx, yy, c);
                        }
                    }
                }
            }
        }
        out.push(SimEvent::Explosion {
            at: Px {
                x: i32::from(x),
                y: i32::from(y),
            },
            radius,
        });
        // Couple into any active gas cloud without triggering a synchronous full-grid mask rebuild
        // inside explode() (step_gas refreshes the mask on a deterministic cadence).
        self.gas_on_explosion(i32::from(x), i32::from(y), radius, by);
        self.mark_gas_mask_dirty();
        None
    }

    /// Floods `CHARGED` through connected conductive cells from `(x, y)`, within
    /// [`CONDUCT_RADIUS`] and [`FLOOD_CAP`] cells, breadth first in a fixed neighbour order.
    fn conduct(&mut self, t: &Tables, x: u16, y: u16) {
        let (w, h) = (self.state.w, self.state.h);
        if x >= w || y >= h {
            return;
        }
        let charge = t.flags.charge_ticks.max(1);
        let ok = |s: &Sim, cx: u16, cy: u16| {
            let c = s.state.cells[s.idx(cx, cy)];
            s.info(c.mat).conductive && !c.flags.contains(CellFlags::CHARGED)
        };
        if !ok(self, x, y) {
            return;
        }
        let mut queue = core::mem::take(&mut self.flood);
        queue.clear();
        let charge_at = |s: &mut Sim, cx: u16, cy: u16, q: &mut Vec<(u16, u16)>| {
            let mut c = s.state.cells[s.idx(cx, cy)];
            c.flags.insert(CellFlags::CHARGED);
            c.aux = charge;
            s.put(cx, cy, c);
            q.push((cx, cy));
        };
        charge_at(self, x, y, &mut queue);
        let mut head = 0;
        'flood: while head < queue.len() {
            let (cx, cy) = queue[head];
            head += 1;
            for d in 0..4 {
                let Some((nx, ny)) = neighbour(cx, cy, d, w, h) else {
                    continue;
                };
                let (dx, dy) = (i32::from(nx) - i32::from(x), i32::from(ny) - i32::from(y));
                if dx * dx + dy * dy > CONDUCT_RADIUS * CONDUCT_RADIUS || !ok(self, nx, ny) {
                    continue;
                }
                if queue.len() >= FLOOD_CAP {
                    break 'flood;
                }
                charge_at(self, nx, ny, &mut queue);
            }
        }
        self.flood = queue;
    }

    // ---------------------------------------------------------------- INV-4

    pub(super) fn cell_violation(&self, c: Cell) -> Option<&'static str> {
        let info = self.info(c.mat);
        if !info.valid {
            return Some("unknown material");
        }
        if c.shade > 3 {
            return Some("shade out of range");
        }
        if (c.flags.bits() & !CellFlags::all().bits()) != 0 {
            return Some("unknown cell flag bits");
        }
        if c.flags.contains(CellFlags::MOVED) {
            return Some("MOVED set between ticks");
        }
        if c.flags.contains(CellFlags::BURNING) {
            let Some(b) = info.burn else {
                return Some("BURNING on a material without burn properties");
            };
            if c.aux == 0 || c.aux > b.ticks_min.max(b.ticks_max) {
                return Some("burn timer out of range");
            }
            return None;
        }
        if c.flags.contains(CellFlags::CHARGED) {
            if !info.conductive {
                return Some("CHARGED on a non-conductive material");
            }
            if c.aux == 0 || c.aux > self.tables.flags.charge_ticks.max(1) {
                return Some("charge timer out of range");
            }
            return None;
        }
        let ok = match info.aux {
            AuxRole::None | AuxRole::Decay { .. } => c.aux == 0,
            AuxRole::Lifetime { min, max, .. } => c.aux >= 1 && c.aux <= min.max(max),
            AuxRole::Budget(n) => c.aux <= n,
        };
        (!ok).then_some("aux out of range for the material's role")
    }
}

#[cfg(test)]
mod woken_tests {
    use super::*;

    #[test]
    fn reaction_shove_leaves_embers_beside_the_player() {
        let mut t = Tables::phase1_stub();
        let ember = MatId(t.materials.iter().position(|m| m.name == "Ember").unwrap() as u8);
        let blast = t.flags.chain_blast.unwrap();
        let powder = &mut t.blasts[usize::from(blast)];
        powder.radius = 10;
        // Every eligible cell fills, including the strip against the floor.
        powder.halo_spawn = Some((ember, 1));
        let mut init = crate::MatchInit::duel(4, &t);
        init.config.mode = crate::MatchMode::Live;
        let mut sim = Sim::new(std::sync::Arc::new(t), &init).unwrap();
        let c = sim.state.artificers[0].centre();
        let (x, y) = (c.x - 13, c.y);
        sim.enqueue_chain_explode(x as u16, y as u16, blast, 1);
        let mut out = Vec::new();
        sim.run_effects(&mut out);
        assert_eq!(sim.cell_mat(x, y - 12), Some(ember));
        let (left, top) = sim.state.artificers[0].px();
        for yy in top..top + i32::from(crate::ARTIFICER_H) {
            for xx in left..left + i32::from(crate::ARTIFICER_W) {
                assert_eq!(sim.cell_mat(xx, yy), Some(MatId::AIR));
            }
        }
        sim.tick_multi(&[crate::TickInput::default(); 2], &mut out);
        assert!(sim.state.artificers[0].centre().x > c.x);
    }

    #[test]
    fn a_gas_without_a_timer_makes_the_scan_visit_whole_rectangles() {
        let mut m = *mat_infos(&Tables::minimal());
        assert!(!restless(&m), "air doesn't count");
        let gas = MatInfo {
            valid: true,
            phase: Phase::Gas,
            aux: AuxRole::None,
            quiet: false,
            ..m[0]
        };
        m[9] = gas;
        assert!(restless(&m));
        m[9].phase = Phase::Liquid;
        assert!(!restless(&m));
        m[9] = MatInfo {
            aux: AuxRole::Lifetime {
                min: 1,
                max: 2,
                on_expire: MatId::AIR,
            },
            ..gas
        };
        assert!(!restless(&m));
    }

    #[test]
    fn rows_cover_a_rectangle_and_nothing_else() {
        let span = |x0, y0, x1, y1| Span { x0, y0, x1, y1 };
        assert_eq!(Span::EMPTY.rows(), [0; 32]);
        assert_eq!(span(0, 0, 31, 31).rows(), [u32::MAX; 32]);
        let mut rows = [0; 32];
        rows[4] = 0b1110;
        rows[5] = 0b1110;
        assert_eq!(span(1, 4, 3, 5).rows(), rows);
    }

    #[test]
    fn woken_cells_are_written_in_one_way_and_nothing_else_is_read() {
        let mut rows = [0; 32];
        rows[3] = 1 << 31;
        rows[5] = 0b110;
        let woken = Woken(vec![[0; 32], rows, [u32::MAX; 32]]);
        let bytes = woken.encode();
        assert_eq!(bytes[..3], [0, 3, 3], "nothing, then three rows from row 3");
        assert_eq!(bytes.len(), 1 + (2 + 12) + (2 + 128));
        assert_eq!(Woken::decode(&bytes).as_ref(), Some(&woken));
        assert_eq!(
            woken.spans()[1],
            Span {
                x0: 1,
                y0: 3,
                x1: 31,
                y1: 5
            }
        );
        for (what, bad) in [
            ("cut off", &bytes[..bytes.len() - 1]),
            ("no first row", &[1][..]),
            ("below the chunk", &[1, 32, 1, 0, 0, 0]),
            ("33 rows", &[&[33, 0][..], &[1; 132]].concat()),
            ("an empty first row", &[2, 0, 0, 0, 0, 0, 1, 0, 0, 0]),
            ("an empty last row", &[2, 0, 1, 0, 0, 0, 0, 0, 0, 0]),
            ("more chunks than any grid", &[0; 577]),
        ] {
            assert_eq!(Woken::decode(bad), None, "{what}");
        }
        assert!(Woken::decode(&[0; 576]).is_some());
        // Bit 31 of the second chunk is off a grid 63 cells wide.
        assert!(woken.on_grid(96, 32, 3) && !woken.on_grid(63, 64, 2));
    }

    /// Two far corners of a chunk are two cells of the budget, not the 1,024 between them.
    #[test]
    fn the_budget_counts_woken_cells() {
        let t = std::sync::Arc::new(Tables::minimal());
        let mut sim = Sim::new(t.clone(), &crate::MatchInit::duel(5, &t)).unwrap();
        let mut corners = [0; 32];
        corners[0] = 1;
        corners[31] = 1 << 31;
        let n = sim.awake.len();
        sim.state.woken = Woken(vec![corners; n]);
        sim.awake = sim.state.woken.spans();
        sim.check_unwoken_off();
        assert_eq!(
            sim.ca_step_budgeted(0, 20),
            10,
            "ten chunks, two cells each"
        );
        assert_eq!(sim.stats.awake_chunks, 10);
        assert!(
            sim.awake[10..].iter().all(|sp| !sp.is_empty()),
            "the others wait"
        );
    }
}

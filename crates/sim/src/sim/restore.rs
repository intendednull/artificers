//! Untrusted snapshot validation for [`Sim::restore`] (`hub-spec.md` §5.4).
//!
//! Guarantees for any snapshot returning `Ok(Sim)`:
//! - Payload fits `w * h * 4 + MAX_NON_GRID_BYTES` (checked via header prefix before full decode)
//!   with exact byte consumption (no trailing bytes), matching `SIM_VERSION` and `content_hash`.
//! - Structural validity, bounds & overflow safety, and bounded per-tick work (zero panics or
//!   hangs across subsequent ticks).
//! - Content-table-derived upper bounds on every `Body::node`, `Effect::Stamp`, `Effect::Explode`,
//!   `MatchConfig`, `next_body`, and `TriggerKind::Timer` without rejecting honest spellbook
//!   hot-swaps while projectiles are in flight.
//! - Immediate INV-4 (`check_cells`), INV-5 (HP/hover/stains/cooldowns), and INV-8
//!   (`bodies`/`strokes`/`effects` caps) compliance (plus Turn-Based `Action` INV-12 check;
//!   `w.stuck` is a saturating counter and is intentionally not rejected on restore).

use std::collections::VecDeque;
use std::sync::Arc;

use serde::Deserialize;
use serde::de::DeserializeSeed;

#[cfg(test)]
use super::Snapshot;
use super::actors::{
    HOVER_FULL, JUMP_EARLY_TICKS, JUMP_GRACE_TICKS, MAX_BODIES, MAX_SPEED, NO_SEAT,
};
use super::ca::{EFFECT_QUEUE_CAP, Effect, SHATTER_RADIUS_CAP, Woken};
use super::gas::GasField;
use super::live::{
    GLOBAL_RECOVERY_TICKS, LiveKind, LiveState, MAX_INVULN_TICKS, MAX_LIVE_ACTORS,
    MAX_SLOT_CD_TICKS, MAX_SWIFT_CD_TICKS, SD_WARNING_TICKS, STATUS_PERIOD_TICKS,
};
use super::spell::{
    BOULDER_RADIUS_CAP, BRUSH_TICKS, BURROW_DIST_CAP, BURROW_WIDTH_CAP, Body, DOME_RADIUS_CAP,
    FAULT_RANGE_CAP, FAULT_WIDTH_CAP, MAX_COPIES, Mode, Node, ON_BOUNCE_MAX, PHASE_STEP_MAX,
    PILLAR_HEIGHT_CAP, PILLAR_WIDTH_CAP, SHED_ECHO_MAX, SPARKS, TRAIL_MAX, TRANSMUTE_RADIUS_CAP,
    ULTIMATE_DIRECT_CAP, VORTEX_MAX_RADIUS, VORTEX_MAX_STRENGTH,
};
use super::stamp::{StampRule, StampShape};
use super::stroke::LiveStroke;
use super::turn::{NONE, SANDBOX_MAX_ARTIFICERS, TurnState};
use super::{CHUNK, MAX_H, MAX_SEATS, MAX_W, Sim, State};
use crate::enhancement as bounds;
use crate::spellbook::{SPELL_MAX_MODULES, validate_spellbook};
use crate::tables::{ConstructShape, DeliveryKind, ModuleKind, StatMod, TriggerKind};
use crate::trig::Q14;
use crate::{
    ARTIFICER_H, ARTIFICER_W, Cell, FOOTSTEP_PX, MAX_COOLDOWN, MAX_LIVE_STROKES, MatchConfig,
    MatchMode, RestoreError, SIM_VERSION, SLOTS, STROKE_MAX_INK, STROKE_MAX_RADIUS, Spellbook,
    Tables, TurnPhase,
};

/// Bounded non-grid overhead above `w * h * 4` raw cell bytes (covers the woken cells, effects,
/// bodies, strokes, books, artificers, turn and live state).
pub(super) const MAX_NON_GRID_BYTES: usize = 256 * 1024;
/// Hard ceiling on raw snapshot payload size (max `1024×576×4 + 256 KiB` ≈ 2.62 MiB).
pub(super) const MAX_SNAPSHOT_BYTES: usize =
    (MAX_W as usize) * (MAX_H as usize) * 4 + MAX_NON_GRID_BYTES;
const MAX_BOOK_NAME_BYTES: usize = 4 * Spellbook::NAME_MAX;
const SEAT_MASK_ALL: u8 = (1u8 << MAX_SEATS) - 1; // 0x3F for 6 seats
/// Overflow-safe coordinate margin on all four grid sides for high-lob projectiles and
/// timed-fuse markers of instant deliveries (`runic_bridge`, beams, drills) (B4, R1).
pub(super) const BODY_POS_MARGIN: i32 = 4096;
/// Maximum `next_body` accepted from untrusted snapshots so `wrapping_add(1)` cannot collide.
const MAX_NEXT_BODY: u32 = 100_000_000;
/// Maximum queued `Effect::Stamp` entries (at most one per live body; bounds per-tick stamp work).
const MAX_QUEUED_STAMPS: usize = MAX_BODIES;
/// Maximum Corridor length / width achievable by shipped beams & bridges (`obliteration_beam`).
const MAX_CORRIDOR_LEN: u16 = 400;
const MAX_CORRIDOR_WIDTH: u16 = 40;

// MatchConfig validation bounds (M4; aligned with lobby + test ranges).
const CONFIG_HP_MAX: u16 = 60_000;
const CONFIG_INTRO_MAX: u32 = 600;
const CONFIG_ACTION_MAX: u32 = 7_200;
const CONFIG_RETREAT_MAX: u32 = 600;
const CONFIG_CHAOS_MIN_MAX: u32 = 600;
const CONFIG_CHAOS_CAP_MAX: u32 = 1_800;
const CONFIG_RESOLVE_MAX: u32 = 600;
const CONFIG_ROUND_LIMIT_MAX: u16 = 100;
const CONFIG_SD_ROUND_MAX: u16 = 100;

/// Leading fixed-order fields of [`Snapshot`] decoded before the cell vector so oversized or
/// mismatched payloads are rejected with zero heap allocation.
#[derive(Deserialize)]
struct SnapshotPrefix {
    sim_version: u32,
    content_hash: u64,
    tick: u32,
    seed: u64,
    w: u16,
    h: u16,
}

/// Trailing fields of [`State`] immediately following `cells`, matching `State`'s canonical order.
#[derive(Deserialize)]
struct StateTail {
    seats: u8,
    wind: i8,
    woken: Woken,
    effects: VecDeque<Effect>,
    config: MatchConfig,
    books: Vec<Spellbook>,
    artificers: Vec<super::actors::Artificer>,
    bodies: Vec<Body>,
    strokes: Vec<LiveStroke>,
    watches: super::spell::persistent::Watches,
    next_body: u32,
    turn: TurnState,
    live: Option<LiveState>,
    gas: Option<GasField>,
    rig: Option<super::rig::Rig>,
}

/// Pre-sizes `Vec<Cell>` to the exact validated grid size instead of letting `serde`'s 4096-capped
/// hint double up to 4 MiB on Large maps.
struct CellsSeed(usize);

impl<'de> DeserializeSeed<'de> for CellsSeed {
    type Value = Vec<Cell>;

    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<Vec<Cell>, D::Error> {
        struct Visitor(usize);

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Vec<Cell>;

            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                write!(f, "exactly {} cells", self.0)
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Vec<Cell>, A::Error> {
                if let Some(hint) = seq.size_hint()
                    && hint != self.0
                {
                    return Err(serde::de::Error::invalid_length(hint, &self));
                }
                let mut out = Vec::with_capacity(self.0);
                while let Some(cell) = seq.next_element()? {
                    if out.len() >= self.0 {
                        return Err(serde::de::Error::invalid_length(self.0 + 1, &self));
                    }
                    out.push(cell);
                }
                if out.len() != self.0 {
                    return Err(serde::de::Error::invalid_length(out.len(), &self));
                }
                Ok(out)
            }
        }

        d.deserialize_seq(Visitor(self.0))
    }
}

/// Content-table-derived upper bounds on modifier stacking (M3).
struct TableCaps {
    max_cells_pct: u32,
    max_crater_pct: u16,
    max_impulse_pct: u16,
    max_gravity_pct: u16,
    max_mod_bounces: u8,
}

impl TableCaps {
    fn from_tables(tables: &Tables) -> TableCaps {
        let mut cells_m = 100u32;
        let mut crater_m = 100u32;
        let mut impulse_m = 100u32;
        let mut gravity_m = 100u32;
        let mut bounce_m = 0u16;
        for m in &tables.modules {
            for md in &m.mods {
                match *md {
                    StatMod::CellsPct(p) => cells_m = cells_m.max(u32::from(p)),
                    StatMod::CraterPct(p) => crater_m = crater_m.max(u32::from(p)),
                    StatMod::ImpulsePct(p) => impulse_m = impulse_m.max(u32::from(p)),
                    StatMod::GravityPct(p) => gravity_m = gravity_m.max(u32::from(p)),
                    StatMod::Bounces(n) => bounce_m = bounce_m.max(u16::from(n)),
                    _ => {}
                }
            }
        }
        let stack = |base: u32, step: u32| -> u32 {
            let mut v = base;
            for _ in 0..SPELL_MAX_MODULES.saturating_sub(1) {
                v = v.saturating_mul(step) / 100;
            }
            v
        };
        let max_base_grav = tables
            .modules
            .iter()
            .map(|m| u32::from(m.stats.gravity_pct))
            .max()
            .unwrap_or(100)
            .max(100);
        TableCaps {
            max_cells_pct: stack(100, cells_m),
            max_crater_pct: u16::try_from(stack(100, crater_m)).unwrap_or(u16::MAX),
            max_impulse_pct: u16::try_from(stack(100, impulse_m)).unwrap_or(u16::MAX),
            max_gravity_pct: u16::try_from(stack(max_base_grav, gravity_m)).unwrap_or(u16::MAX),
            max_mod_bounces: u8::try_from(bounce_m.saturating_mul((SPELL_MAX_MODULES - 1) as u16))
                .unwrap_or(u8::MAX),
        }
    }
}

impl Sim {
    /// Inverse of [`Sim::snapshot`]: validates every field of untrusted `bytes` against `tables`
    /// so any `Ok(Sim)` satisfies INV-4, INV-5, and INV-8 immediately and cannot panic or hang on
    /// subsequent ticks (`hub-spec.md` §5.4).
    pub(super) fn restore_validated(
        tables: Arc<Tables>,
        bytes: &[u8],
    ) -> Result<Sim, RestoreError> {
        if bytes.is_empty() || bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(RestoreError::Malformed);
        }
        // Pre-check header + grid dimensions with zero heap allocation so oversized payloads
        // targeting small maps are rejected before `postcard` decodes `cells` / `effects`.
        let (prefix, after_prefix): (SnapshotPrefix, &[u8]) =
            postcard::take_from_bytes(bytes).map_err(|_| RestoreError::Malformed)?;
        if prefix.sim_version != SIM_VERSION {
            return Err(RestoreError::SimVersion {
                found: prefix.sim_version,
            });
        }
        if prefix.content_hash != tables.content_hash {
            return Err(RestoreError::ContentHash {
                found: prefix.content_hash,
            });
        }
        if prefix.w == 0 || prefix.h == 0 || prefix.w > MAX_W || prefix.h > MAX_H {
            return Err(RestoreError::Malformed);
        }
        let n_cells = usize::from(prefix.w) * usize::from(prefix.h);
        let max_for_grid = n_cells * 4 + MAX_NON_GRID_BYTES;
        if bytes.len() > max_for_grid || after_prefix.len() < n_cells * 4 {
            return Err(RestoreError::Malformed);
        }

        let mut de = postcard::Deserializer::from_bytes(after_prefix);
        let cells = CellsSeed(n_cells)
            .deserialize(&mut de)
            .map_err(|_| RestoreError::Malformed)?;
        let tail = StateTail::deserialize(&mut de).map_err(|_| RestoreError::Malformed)?;
        let trailing = de.finalize().map_err(|_| RestoreError::Malformed)?;
        if !trailing.is_empty() {
            return Err(RestoreError::Malformed);
        }
        let state = State {
            tick: prefix.tick,
            seed: prefix.seed,
            w: prefix.w,
            h: prefix.h,
            cells,
            seats: tail.seats,
            wind: tail.wind,
            woken: tail.woken,
            effects: tail.effects,
            config: tail.config,
            books: tail.books,
            artificers: tail.artificers,
            bodies: tail.bodies,
            strokes: tail.strokes,
            watches: tail.watches,
            next_body: tail.next_body,
            turn: tail.turn,
            live: tail.live,
            gas: tail.gas,
            rig: tail.rig,
        };

        validate_state(&tables, &state)?;
        let mut sim = Sim::from_state(tables, state);
        #[cfg(debug_assertions)]
        {
            sim.check_unwoken = false;
        }
        if sim.check_cells().is_err() || sim.check_actors_for_restore().is_err() {
            return Err(RestoreError::Malformed);
        }
        Ok(sim)
    }
}

/// More than any hit of a [`crate::DAMAGE_TICK`] can be.
const MAX_TICK_HIT: u16 = 10_000;

fn validate_config(cfg: &MatchConfig) -> Result<(), RestoreError> {
    let pt = cfg.phase_ticks;
    if cfg.hp == 0
        || cfg.hp > CONFIG_HP_MAX
        || pt.intro > CONFIG_INTRO_MAX
        || pt.action.is_some_and(|a| a == 0 || a > CONFIG_ACTION_MAX)
        || pt.retreat > CONFIG_RETREAT_MAX
        || pt.chaos_min > CONFIG_CHAOS_MIN_MAX
        || pt.chaos_cap > CONFIG_CHAOS_CAP_MAX
        || pt.chaos_min > pt.chaos_cap
        || pt.resolve > CONFIG_RESOLVE_MAX
        || cfg.round_limit == 0
        || cfg.round_limit > CONFIG_ROUND_LIMIT_MAX
        || cfg.sudden_death.start_round > CONFIG_SD_ROUND_MAX
        || (cfg.sudden_death.calamity.is_some() && cfg.sudden_death.start_round == 0)
    {
        return Err(RestoreError::Malformed);
    }
    Ok(())
}

fn validate_state(tables: &Tables, s: &State) -> Result<(), RestoreError> {
    let caps = TableCaps::from_tables(tables);

    // 1. Grid & woken cells.
    if s.w == 0 || s.h == 0 || s.w > MAX_W || s.h > MAX_H {
        return Err(RestoreError::Malformed);
    }
    let n_cells = usize::from(s.w) * usize::from(s.h);
    let chunks = usize::from(s.w.div_ceil(CHUNK)) * usize::from(s.h.div_ceil(CHUNK));
    if s.cells.len() != n_cells
        || s.woken.0.len() != chunks
        || !s.woken.on_grid(s.w, s.h, s.w.div_ceil(CHUNK))
    {
        return Err(RestoreError::Malformed);
    }

    if let Some(rig) = &s.rig
        && !rig.valid(tables, (s.w, s.h))
    {
        return Err(RestoreError::Malformed);
    }

    // 2. Global scalars & MatchConfig (M4).
    validate_config(&s.config)?;
    if usize::from(s.seats) > MAX_SEATS
        || !(-100..=100).contains(&s.wind)
        || s.books.len() > MAX_SEATS
        || s.next_body > MAX_NEXT_BODY
    {
        return Err(RestoreError::Malformed);
    }

    // 3. Mode / TurnPhase / LiveState consistency.
    let is_sandbox = s.config.mode == MatchMode::Sandbox;
    let is_open_sandbox = is_sandbox
        && s.live
            .as_ref()
            .is_some_and(|l| l.kind == LiveKind::OpenSandbox);
    match s.config.mode {
        MatchMode::Live => {
            if s.turn.phase != TurnPhase::Sandbox
                || s.live
                    .as_ref()
                    .is_none_or(|l| l.kind != LiveKind::LiveTrial)
            {
                return Err(RestoreError::Malformed);
            }
        }
        MatchMode::Sandbox => {
            if s.turn.phase != TurnPhase::Sandbox
                || s.live
                    .as_ref()
                    .is_some_and(|l| l.kind != LiveKind::OpenSandbox)
            {
                return Err(RestoreError::Malformed);
            }
        }
        MatchMode::Duel | MatchMode::Squad | MatchMode::FreeForAll => {
            if s.live.is_some() || s.turn.phase == TurnPhase::Sandbox {
                return Err(RestoreError::Malformed);
            }
        }
    }
    if !is_sandbox && (s.seats == 0 || s.books.len() != usize::from(s.seats)) {
        return Err(RestoreError::Malformed);
    }

    // 4. Every spellbook validated through `validate_spellbook`.
    for book in &s.books {
        if book.name.len() > MAX_BOOK_NAME_BYTES
            || book.has_spell_names()
            || validate_spellbook(tables, book).is_err()
        {
            return Err(RestoreError::Malformed);
        }
    }

    // 5. TurnState.
    let t = &s.turn;
    if (t.walk_dummies && (!is_sandbox || s.live.as_ref().is_some_and(|l| l.lab_walk)))
        || usize::from(t.active_seat) >= MAX_SEATS
        || (!is_open_sandbox && s.seats > 0 && t.active_seat >= s.seats)
        || (t.active_artificer != NONE && !s.artificers.iter().any(|w| w.id == t.active_artificer))
        || (t.removed & !SEAT_MASK_ALL) != 0
        || (t.done & !SEAT_MASK_ALL) != 0
        || usize::from(t.cast_spell) >= SLOTS
        || t.tide > s.h
        || usize::from(t.teams_at_start) > MAX_SEATS
        || t.world > t.world_end
        || t.world_end
            > t.world
                .max(crate::WORLD_TICKS_PER_TURN - crate::WORLD_AFTER_LANDING)
                + crate::WORLD_AFTER_LANDING
        || t.gust > super::gas::GUST_TICKS
        || (t.gust > 0 && t.phase != TurnPhase::Action)
        || (t.world_end > 0
            && matches!(
                t.phase,
                TurnPhase::Sandbox | TurnPhase::TurnIntro | TurnPhase::Action
            ))
    {
        return Err(RestoreError::Malformed);
    }

    // 6. LiveState (when present).
    if let Some(live) = &s.live {
        validate_live_state(live, s, chunks)?;
    }
    if let Some(gas) = &s.gas {
        super::gas::validate_gas_field(gas)?;
        gas.effects.validate(tables, s.w, s.h)?;
    }

    // 7. Artificers.
    let max_art = if is_sandbox {
        SANDBOX_MAX_ARTIFICERS
    } else {
        usize::from(Sim::MAX_ARTIFICERS)
    };
    if s.artificers.len() > max_art {
        return Err(RestoreError::Malformed);
    }
    let gw = i32::from(s.w);
    let gh = i32::from(s.h);
    let mut prev_art_id: Option<u8> = None;
    for w in &s.artificers {
        if usize::from(w.id) >= MAX_LIVE_ACTORS {
            return Err(RestoreError::Malformed);
        }
        if prev_art_id.is_some_and(|p| w.id <= p) {
            return Err(RestoreError::Malformed);
        }
        prev_art_id = Some(w.id);

        if w.seat == NO_SEAT {
            if !is_sandbox {
                return Err(RestoreError::Malformed);
            }
        } else if w.seat >= s.seats || usize::from(w.seat) >= s.books.len() {
            return Err(RestoreError::Malformed);
        }

        if w.max_hp == 0
            || w.max_hp > CONFIG_HP_MAX
            || w.hp > w.max_hp
            || (!w.alive && w.hp > 0)
            || w.hover > HOVER_FULL
            || w.stains.iter().any(|&g| g > 100)
            || w.cooldowns.iter().any(|&c| c > MAX_COOLDOWN)
            || w.swift_cd > 10
            || w.stride >= FOOTSTEP_PX
            || w.keg > super::actors::KEG_FLIGHT
            || w.jump.grace > JUMP_GRACE_TICKS
            || w.jump.early > JUMP_EARLY_TICKS
            || (w.jump.rising && !w.jump.held)
            || w.dealt.iter().any(|&n| n > MAX_TICK_HIT)
            || w.reel
                > if w.travel.pull_pct != 0 {
                    super::travel::GRAPPLE_TICKS
                } else {
                    60
                }
            || (w.travel.pull_pct != 0
                && (w.travel.ticket == 0 || w.travel.next == 0 || w.travel.pull_pct < 100))
        {
            return Err(RestoreError::Malformed);
        }

        let (px, py) = w.px();
        if w.alive {
            // Note: living artificers may briefly have feet below `h` only before `off_grid`
            // kills them at `py >= h`; between ticks `0 <= px`, `px + W <= w`, `0 <= py < h`.
            if px < 0 || px + i32::from(ARTIFICER_W) > gw || py < 0 || py >= gh {
                return Err(RestoreError::Malformed);
            }
        } else if px < -64 || px > gw + 64 || py < -64 || py > gh + i32::from(ARTIFICER_H) + 64 {
            return Err(RestoreError::Malformed);
        }
        if !(-MAX_SPEED..=MAX_SPEED).contains(&w.vx)
            || !(-MAX_SPEED..=MAX_SPEED).contains(&w.vy)
            || w.travel.ticket > s.next_body.saturating_add(1)
            || w.travel.next > crate::MAX_TRIGGERS + 1
            || w.travel.pull_pct > bounds::MAX_PERCENT
            || w.fall_top < -64
            || w.fall_top > gh + 64
            || i32::from(w.reel_x) < -64
            || i32::from(w.reel_x) > gw + 64
            || i32::from(w.reel_y) < -64
            || i32::from(w.reel_y) > gh + 64
        {
            return Err(RestoreError::Malformed);
        }
    }

    // 8. Strokes (unique ids, bounded points in grid).
    if s.strokes.len() > MAX_LIVE_STROKES {
        return Err(RestoreError::Malformed);
    }
    for (i, st) in s.strokes.iter().enumerate() {
        if st.pts.is_empty()
            || st.pts.len() > usize::from(STROKE_MAX_INK) + 1
            || st.pts.iter().any(|&(x, y)| x >= s.w || y >= s.h)
            || s.strokes[..i].iter().any(|other| other.id == st.id)
        {
            return Err(RestoreError::Malformed);
        }
    }

    // 9. Bodies (unique ascending ids < next_body, table-bounded Node, Mode, and Pen<->Stroke).
    if s.bodies.len() > MAX_BODIES {
        return Err(RestoreError::Malformed);
    }
    let mut prev_body_id: Option<u32> = None;
    let mut matched_strokes = 0usize;
    for b in &s.bodies {
        if b.id >= s.next_body || prev_body_id.is_some_and(|p| b.id <= p) {
            return Err(RestoreError::Malformed);
        }
        prev_body_id = Some(b.id);
        validate_body(tables, &caps, s, b)?;
        if matches!(b.mode, Mode::Pen { .. }) {
            matched_strokes += 1;
        }
    }
    // Every LiveStroke must be owned by a Mode::Pen body (no leaked/orphan strokes).
    if matched_strokes != s.strokes.len() {
        return Err(RestoreError::Malformed);
    }
    s.watches.validate(s, tables)?;

    // 10. Pending effect queue (bounded total length and bounded Stamp count).
    if s.effects.len() > EFFECT_QUEUE_CAP {
        return Err(RestoreError::Malformed);
    }
    let mut stamp_count = 0usize;
    for eff in &s.effects {
        if matches!(eff, Effect::Stamp { .. }) {
            stamp_count += 1;
            if stamp_count > MAX_QUEUED_STAMPS {
                return Err(RestoreError::Malformed);
            }
        }
        validate_effect(tables, &caps, s.w, s.h, eff)?;
    }

    Ok(())
}

fn validate_live_state(live: &LiveState, s: &State, chunks: usize) -> Result<(), RestoreError> {
    let max_cells = u32::from(MAX_W) * u32::from(MAX_H);
    if (live.lab_walk && live.kind != LiveKind::OpenSandbox)
        || (live.occupied_seats & !SEAT_MASK_ALL) != 0
        || usize::from(live.ca_cursor) >= chunks
        || live.ca_budget < 1024
        || live.ca_budget > max_cells
        || live.status_ticks >= STATUS_PERIOD_TICKS
        || live.sd_warning_ticks > SD_WARNING_TICKS
    {
        return Err(RestoreError::Malformed);
    }
    for seat in 0..MAX_SEATS {
        if (live.occupied_seats & (1u8 << seat)) != 0 && seat >= s.books.len() {
            return Err(RestoreError::Malformed);
        }
    }
    for a in &live.actors {
        if a.global_recovery > GLOBAL_RECOVERY_TICKS
            || a.slot_cd_ticks.iter().any(|&cd| cd > MAX_SLOT_CD_TICKS)
            || a.swift_cd_ticks > MAX_SWIFT_CD_TICKS
            || a.hover_rem >= 60
            || a.invuln > MAX_INVULN_TICKS
            || a.lives > s.config.live_rules.lives()
            || a.down > super::lives::DOWN_TOTAL_TICKS
            || (live.kind != LiveKind::LiveTrial
                && (a.lives != 0 || a.down != 0 || a.hurt.is_some()))
            || a.hurt
                .is_some_and(|(seat, tick)| seat >= s.seats || tick > s.tick)
        {
            return Err(RestoreError::Malformed);
        }
    }
    Ok(())
}

fn validate_body(
    tables: &Tables,
    caps: &TableCaps,
    s: &State,
    b: &Body,
) -> Result<(), RestoreError> {
    if usize::from(b.owner) >= MAX_LIVE_ACTORS
        || (b.book != NO_SEAT && usize::from(b.book) >= s.books.len())
        || usize::from(b.slot) >= SLOTS
        || b.stage > crate::MAX_TRIGGERS
        || b.journey > s.next_body
        || b.pulse_distance > u32::from(b.node.pulse_limit) * bounds::PULSE_SPACING
        || b.drill_pause > super::spell::DRILL_PAUSE
    {
        return Err(RestoreError::Malformed);
    }
    validate_node(tables, caps, &b.node)?;
    if b.node.emitter
        && matches!(b.node.trigger, Some(TriggerKind::Timer { ticks }) if b.age >= ticks)
    {
        return Err(RestoreError::Malformed);
    }

    let gw = i32::from(s.w);
    let gh = i32::from(s.h);
    let (bx, by) = (b.x >> 8, b.y >> 8);
    if bx < -BODY_POS_MARGIN
        || bx > gw + BODY_POS_MARGIN
        || by < -BODY_POS_MARGIN
        || by > gh + BODY_POS_MARGIN
        || !b.node.valid_velocity(b.vx)
        || !b.node.valid_velocity(b.vy)
        || b.bounces > b.node.bounces
        || b.bounce_triggers > ON_BOUNCE_MAX
        || b.shed_left > SHED_ECHO_MAX
        || b.sparks > SPARKS
        || b.trail_left > TRAIL_MAX
        || b.cross_left > super::spell::crossing::CROSS_MAX
        || b.burrow_left > BURROW_DIST_CAP
        || i32::from(b.ox) < -BODY_POS_MARGIN
        || i32::from(b.ox) > gw + BODY_POS_MARGIN
        || i32::from(b.oy) < -BODY_POS_MARGIN
        || i32::from(b.oy) > gh + BODY_POS_MARGIN
        || !super::spell::possible_dir((b.dx, b.dy))
        || b.head > 2048
        || b.placed > b.node.cells.saturating_add(16)
    {
        return Err(RestoreError::Malformed);
    }

    match b.mode {
        Mode::Fly | Mode::Marker => {}
        Mode::Attached { host, dx, dy } => {
            if !b.valid_attachment(&s.artificers, host, dx, dy) {
                return Err(RestoreError::Malformed);
            }
        }
        Mode::Stuck => {
            if b.node.kind != DeliveryKind::Mine {
                return Err(RestoreError::Malformed);
            }
        }
        Mode::Brush { left } => {
            if b.node.kind != DeliveryKind::Brush || left == 0 || left > BRUSH_TICKS {
                return Err(RestoreError::Malformed);
            }
        }
        Mode::Pillar {
            x0,
            width,
            cur_y,
            target_y,
            ..
        } => {
            if b.node.kind != DeliveryKind::Construct(ConstructShape::Pillar)
                || width == 0
                || u16::from(width) > PILLAR_WIDTH_CAP
                || i32::from(x0) < -i32::from(PILLAR_WIDTH_CAP)
                || i32::from(x0) > gw
                || i32::from(cur_y) < 0
                || i32::from(cur_y) > gh
                || i32::from(target_y) < -i32::from(PILLAR_HEIGHT_CAP)
                || i32::from(target_y) > gh
                || cur_y < target_y
                || i32::from(cur_y) - i32::from(target_y) > i32::from(PILLAR_HEIGHT_CAP)
            {
                return Err(RestoreError::Malformed);
            }
        }
        Mode::Pen { cursor, radius } => {
            if b.node.kind != DeliveryKind::Paint
                || radius == 0
                || u16::from(radius) > STROKE_MAX_RADIUS
            {
                return Err(RestoreError::Malformed);
            }
            let Some(st) = s.strokes.iter().find(|st| st.id == b.id) else {
                return Err(RestoreError::Malformed);
            };
            if usize::from(cursor) > st.pts.len() {
                return Err(RestoreError::Malformed);
            }
        }
    }
    Ok(())
}

/// Validates every field of a compiled `Node` directly against `tables.modules[n.module]` and
/// content-table modifier caps (M3, M4). Never reads the seat's current spellbook, so an honest
/// mid-flight spellbook hot-swap still restores cleanly.
fn validate_node(tables: &Tables, caps: &TableCaps, n: &Node) -> Result<(), RestoreError> {
    let Some(m) = tables.modules.get(usize::from(n.module)) else {
        return Err(RestoreError::Malformed);
    };
    if m.kind != ModuleKind::Delivery(n.kind)
        && !(m.id == "ball" && n.kind == DeliveryKind::Mine && n.range <= bounds::WORLD_SPAN)
    {
        return Err(RestoreError::Malformed);
    }
    let mat_ok = match n.mat {
        None => m.materials.is_empty(),
        Some(mat) => {
            tables.mat(mat).is_some()
                && (m.materials.contains(&mat)
                    || matches!(m.id.as_str(), "brush" | "liquid")
                        && (n.deposit == Some(mat) || n.element == Some(mat)))
        }
    };
    if !mat_ok {
        return Err(RestoreError::Malformed);
    }
    // Immutable delivery stats inherited verbatim from `ModuleProps::stats` (with `ShedEcho`
    // optionally shrinking `range` on `Transmute`).
    let max_range = if matches!(m.id.as_str(), "gas" | "ball" | "brush" | "line" | "liquid") {
        bounds::WORLD_SPAN
    } else if n.kind == DeliveryKind::Transmute {
        m.stats.range.max(TRANSMUTE_RADIUS_CAP)
    } else {
        m.stats.range
    };
    let max_cells =
        u16::try_from(u32::from(m.stats.cells).saturating_mul(caps.max_cells_pct) / 100)
            .unwrap_or(u16::MAX);
    let max_bounces = m.stats.bounces.saturating_add(caps.max_mod_bounces);

    // A workshop timer stores the purchased delay. Subtract exactly its
    // Duration levels before validating against an authored base timer.
    if let Some(trig) = n.trigger {
        let base = match trig {
            TriggerKind::Timer { ticks } => {
                let extra = if n.emitter {
                    super::spell::fuse_extension(n.duration)
                } else {
                    0
                };
                if n.share > 1 {
                    // A shared delay is rounded, thus only its ceiling can be checked: the longest
                    // one an unshared spell could buy, already halved at least.
                    let longest = super::spell::fuse_extension(bounds::MAX_DURATION_PERCENT) / 2;
                    if ticks == 0 || ticks > 600 + longest {
                        return Err(RestoreError::Malformed);
                    }
                    let any = tables.modules.iter().find_map(|m| match m.kind {
                        ModuleKind::Trigger(k @ TriggerKind::Timer { .. }) => Some(k),
                        _ => None,
                    });
                    any.ok_or(RestoreError::Malformed)?
                } else {
                    let Some(base @ 1..=600) = ticks.checked_sub(extra) else {
                        return Err(RestoreError::Malformed);
                    };
                    TriggerKind::Timer { ticks: base }
                }
            }
            other => other,
        };
        let exists = tables
            .modules
            .iter()
            .any(|tm| tm.kind == ModuleKind::Trigger(base));
        if !exists {
            return Err(RestoreError::Malformed);
        }
    }

    // A ray of a Split may have less than the plainest spell, but never nothing. No other has a
    // share, and each stage multiplies it by its rays.
    let least = |base: u16| if n.share > 1 { 1 } else { base };
    if n.share == 0
        || (n.share > 1 && !n.emitter)
        || !super::spell::counts(n.ray, n.share)
        || n.rest != (0, 0)
    {
        return Err(RestoreError::Malformed);
    }
    let bomb = tables
        .modules
        .iter()
        .find(|m| m.id == "lobbed_bomb")
        .and_then(|m| m.stats.blast);
    if (n.blast != m.stats.blast && (bomb.is_none() || n.blast != bomb))
        || n.ball != (m.id == "ball")
        || (n.neutral_gas && n.burning_gas)
        || ((n.neutral_gas || n.burning_gas) && (m.id != "gas" || n.gas_emit.is_none()))
        || !(bounds::PULSE_START..=bounds::PULSE_LIMIT).contains(&u16::from(n.pulse_limit))
        || n.split > MAX_COPIES
        || !(least(100)..=bounds::MAX_DURATION_PERCENT).contains(&n.duration)
        || !(least(100)..=bounds::MAX_PERCENT).contains(&n.size_pct)
        || [n.deposit, n.element, n.transmute]
            .into_iter()
            .flatten()
            .any(|mat| mat == crate::MatId::AIR || tables.mat(mat).is_none())
        || n.blast
            .is_some_and(|bi| usize::from(bi) >= tables.blasts.len())
        || !(100..=bounds::MAX_PERCENT).contains(&n.power_pct)
        || !(least(100)..=bounds::MAX_PERCENT).contains(&n.force_pct)
        || (n.sticky && !n.ball)
        || ((n.carry || n.warp) && !n.emitter)
        || (n.pulse || n.when_near || n.on_expire) && n.trigger != Some(TriggerKind::OnImpact)
        || u8::from(n.pulse) + u8::from(n.when_near) + u8::from(n.on_expire) > 1
        || (n.when_near
            && !(least(bounds::SENSOR_BASE)..=bounds::WORLD_SPAN).contains(&n.near_radius))
        || (!n.when_near && n.near_radius != 0)
        || (n.on_expire && m.id != "gas" && !n.volcano && n.vortex_radius == 0)
        || (n.wind_pct != m.stats.wind_pct && !(n.ball && n.wind_pct == 0))
        || n.range > max_range
        || (n.width != m.stats.width
            && !((m.id == "gas" && (1..=bounds::WIDTH).contains(&n.width))
                || (m.id == "liquid" && (least(2)..=bounds::WIDTH).contains(&n.width))))
        || n.power != m.stats.power
        || (n.impulse != m.stats.impulse
            && !(m.id == "line" && n.impulse == super::spell::HIT_IMPULSE))
        || n.edge_spawn != m.stats.edge_spawn
        || n.edge_spawn
            .is_some_and(|(mat, count)| tables.mat(mat).is_none() || count == 0)
        || n.trail.is_some_and(|mat| tables.mat(mat).is_none())
        || n.speed < 0
        || !n.valid_velocity(n.speed)
        || n.gravity_pct > caps.max_gravity_pct
        || n.emitter != crate::workshop_rune(m)
        || (!n.emitter && n.damage > ULTIMATE_DIRECT_CAP)
        || n.impulse_pct > caps.max_impulse_pct
        || n.crater_pct > caps.max_crater_pct
        || n.bounces > max_bounces
        || n.copies == 0
        || n.copies > MAX_COPIES
        || if m.id == "liquid" {
            // A shared jet has more volume than room in its shorter and thinner stream.
            u64::from(n.cells) * u64::from(n.share)
                > u64::from(n.width + n.share.min(2) - 1)
                    * u64::from(n.range + n.share.min(2) - 1)
                    * u64::from(n.share).pow(2)
        } else if n.ball {
            // The material of an Element, or one ray's part of it.
            let most = |pct| {
                if n.element.is_some() {
                    bounds::element_volume(pct)
                } else {
                    0
                }
            };
            if n.share > 1 {
                n.cells > most(bounds::MAX_PERCENT)
            } else {
                n.cells != most(n.size_pct)
            }
        } else {
            n.cells > max_cells
        }
        || n.trail_radius > 2
        || n.homing > 512
        || n.phase_step > PHASE_STEP_MAX
        || n.vortex_radius > VORTEX_MAX_RADIUS
        || n.vortex_strength > VORTEX_MAX_STRENGTH
        || n.burrow_distance > BURROW_DIST_CAP
        || n.burrow_width > BURROW_WIDTH_CAP
        || n.gas_emit.is_some_and(|(_, amt, rad)| {
            amt > super::gas::GAS_DENS_MAX || rad == 0 || u16::from(rad) > bounds::GAS_RADIUS
        })
        || n.gas_impulse
            .is_some_and(|(rad, str_)| rad == 0 || rad > 10 || str_ > 1024)
    {
        return Err(RestoreError::Malformed);
    }
    Ok(())
}

fn validate_effect(
    tables: &Tables,
    caps: &TableCaps,
    w: u16,
    h: u16,
    eff: &Effect,
) -> Result<(), RestoreError> {
    let gw = i32::from(w);
    let gh = i32::from(h);
    // Only archived construction spells enqueue these shapes. Workshop
    // brushes, bores and transformations stamp synchronously, so their
    // expanded dimensions must never widen the accepted effect queue.
    let max_disc_r = BOULDER_RADIUS_CAP.max(DOME_RADIUS_CAP);
    let max_half_r = 16;
    match *eff {
        Effect::Explode {
            x,
            y,
            blast,
            impulse_pct,
            power_pct,
            crater_pct,
            share,
            by,
            source,
        } => {
            if source == super::ca::BlastSource::Storm
                || x >= w
                || y >= h
                || usize::from(blast) >= tables.blasts.len()
                || !(100..=bounds::MAX_PERCENT).contains(&power_pct)
                || impulse_pct > caps.max_impulse_pct
                || crater_pct > caps.max_crater_pct
                || share.1 == 0
                || !super::spell::counts(share.0, share.1)
                || (by != NO_SEAT && usize::from(by) >= MAX_SEATS)
            {
                return Err(RestoreError::Malformed);
            }
        }
        Effect::ShatterWave {
            x,
            y,
            blast,
            target_radius,
            r_prev,
            ..
        } => {
            if x >= w
                || y >= h
                || usize::from(blast) >= tables.blasts.len()
                || target_radius > SHATTER_RADIUS_CAP
                || r_prev > target_radius
            {
                return Err(RestoreError::Malformed);
            }
        }
        Effect::Stamp { shape, rule, .. } => {
            match shape {
                StampShape::Disc { cx, cy, r } => {
                    if r > max_disc_r
                        || cx < -BODY_POS_MARGIN
                        || cx > gw + BODY_POS_MARGIN
                        || cy < -BODY_POS_MARGIN
                        || cy > gh + BODY_POS_MARGIN
                    {
                        return Err(RestoreError::Malformed);
                    }
                }
                StampShape::HalfDisc { cx, cy, dx, dy, r } => {
                    if r > max_half_r
                        || cx < -BODY_POS_MARGIN
                        || cx > gw + BODY_POS_MARGIN
                        || cy < -BODY_POS_MARGIN
                        || cy > gh + BODY_POS_MARGIN
                        || !(-Q14..=Q14).contains(&dx)
                        || !(-Q14..=Q14).contains(&dy)
                    {
                        return Err(RestoreError::Malformed);
                    }
                }
                StampShape::Ring {
                    cx,
                    cy,
                    r_outer,
                    thickness,
                } => {
                    if r_outer > DOME_RADIUS_CAP
                        || thickness > 16
                        || thickness > r_outer
                        || cx < -BODY_POS_MARGIN
                        || cx > gw + BODY_POS_MARGIN
                        || cy < -BODY_POS_MARGIN
                        || cy > gh + BODY_POS_MARGIN
                    {
                        return Err(RestoreError::Malformed);
                    }
                }
                StampShape::Corridor {
                    ox,
                    oy,
                    dx,
                    dy,
                    len,
                    width,
                } => {
                    if ox < -BODY_POS_MARGIN
                        || ox > gw + BODY_POS_MARGIN
                        || oy < -BODY_POS_MARGIN
                        || oy > gh + BODY_POS_MARGIN
                        || !(-Q14..=Q14).contains(&dx)
                        || !(-Q14..=Q14).contains(&dy)
                        || len > MAX_CORRIDOR_LEN
                        || width > MAX_CORRIDOR_WIDTH
                    {
                        return Err(RestoreError::Malformed);
                    }
                }
                StampShape::Column {
                    x0,
                    x1,
                    y_top,
                    y_bot,
                } => {
                    if x0 > x1
                        || y_top > y_bot
                        || x1.abs_diff(x0) > u32::from(PILLAR_WIDTH_CAP)
                        || y_bot.abs_diff(y_top) > u32::from(PILLAR_HEIGHT_CAP)
                        || x0 < -BODY_POS_MARGIN
                        || x1 > gw + BODY_POS_MARGIN
                        || y_top < -BODY_POS_MARGIN
                        || y_bot > gh + BODY_POS_MARGIN
                    {
                        return Err(RestoreError::Malformed);
                    }
                }
                StampShape::FaultColumn {
                    cx,
                    y_top,
                    len,
                    width,
                } => {
                    if cx < -BODY_POS_MARGIN
                        || cx > gw + BODY_POS_MARGIN
                        || y_top < -BODY_POS_MARGIN
                        || y_top > gh + BODY_POS_MARGIN
                        || len > FAULT_RANGE_CAP
                        || width > FAULT_WIDTH_CAP
                    {
                        return Err(RestoreError::Malformed);
                    }
                }
            }
            match rule {
                StampRule::Fill { mat, .. } | StampRule::Transmute { mat } => {
                    if tables.mat(mat).is_none() {
                        return Err(RestoreError::Malformed);
                    }
                }
                StampRule::Erase { .. } | StampRule::Shatter { .. } => {}
            }
        }
        Effect::Conduct { x, y } => {
            if x >= w || y >= h {
                return Err(RestoreError::Malformed);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::actors::Artificer;
    use crate::sim::spell::{Body, Mode, Node};
    use crate::sim::stroke::LiveStroke;
    use crate::tables::DeliveryKind;
    use crate::{
        Act, CellFlags, Level, MatId, MatchConfig, MatchInit, MatchMode, Needs, SandboxOp, SeatId,
        SeatInit, SeatStart, TeamId, TickInput, TombstoneMask, buttons,
    };

    fn round_trip_mutated(
        tables: &Arc<Tables>,
        sim: &Sim,
        mutate: impl FnOnce(&mut Snapshot),
    ) -> Result<Sim, RestoreError> {
        let mut snap: Snapshot = postcard::from_bytes(&sim.snapshot()).expect("valid snap");
        mutate(&mut snap);
        let bytes = postcard::to_allocvec(&snap).expect("encode");
        Sim::restore(tables.clone(), &bytes)
    }

    fn base_duel(tables: &Arc<Tables>) -> Sim {
        Sim::new(tables.clone(), &MatchInit::duel(7, tables)).expect("duel")
    }

    fn base_live(tables: &Arc<Tables>) -> Sim {
        let mut init = MatchInit::duel(7, tables);
        init.config.mode = MatchMode::Live;
        Sim::new(tables.clone(), &init).expect("live")
    }

    #[test]
    fn the_world_clock_and_the_damage_of_a_tick_stay_in_their_bounds() {
        let tables = Arc::new(Tables::phase1_stub());
        let sim = base_duel(&tables);
        let ok =
            |sim: &Sim, set: &dyn Fn(&mut Snapshot)| round_trip_mutated(&tables, sim, set).is_ok();
        assert!(ok(&sim, &|s| s.state.artificers[0].dealt = [MAX_TICK_HIT; 5]));
        assert!(!ok(&sim, &|s| s.state.artificers[0].dealt[4] = MAX_TICK_HIT + 1));
        let clock = |phase, world, end| {
            move |s: &mut Snapshot| {
                s.state.turn.phase = phase;
                (s.state.turn.world, s.state.turn.world_end) = (world, end);
            }
        };
        let turn = crate::WORLD_TICKS_PER_TURN;
        for (world, end, fine) in [
            (0, 0, true),
            (0, turn, true),
            (turn, turn, true),
            (turn, turn + 60, true),
            (5, 4, false),
            (0, turn + 1, false),
            (turn, turn + 61, false),
        ] {
            assert_eq!(
                ok(&sim, &clock(TurnPhase::Chaos, world, end)),
                fine,
                "{world} of {end}"
            );
        }
        assert!(
            !ok(&sim, &clock(TurnPhase::Action, 0, turn)),
            "nothing runs while somebody aims"
        );
        let gust = |phase, n| {
            move |s: &mut Snapshot| {
                s.state.turn.phase = phase;
                s.state.turn.gust = n;
            }
        };
        let full = super::super::gas::GUST_TICKS;
        assert!(ok(&sim, &gust(TurnPhase::Action, full)));
        assert!(!ok(&sim, &gust(TurnPhase::Action, full + 1)));
        assert!(!ok(&sim, &gust(TurnPhase::Chaos, 1)));
    }

    fn valid_body(sim: &Sim) -> Body {
        let node = sim.node_of(0, 0, 0).expect("root node");
        Body {
            id: 0,
            owner: 0,
            book: 0,
            slot: 0,
            journey: 0,
            stage: 0,
            node,
            x: 100 << 8,
            y: 100 << 8,
            vx: 0,
            vy: 0,
            age: 0,
            bounces: 0,
            bounced: false,
            bounce_triggers: 0,
            shed_left: 0,
            armed: false,
            mode: Mode::Fly,
            turn: 0,
            sparks: 0,
            trail_left: 0,
            cross_left: 0,
            hit: false,
            burrowing: false,
            burrow_left: 0,
            burrow_used: false,
            drill_pause: 0,
            pulse_distance: 0,
            ox: 100,
            oy: 100,
            dx: Q14 as i16,
            dy: 0,
            head: 0,
            placed: 0,
        }
    }

    #[test]
    fn sticky_restore_validates_contact_and_host_identity() {
        let mut tables = Tables::minimal();
        tables.modules[0].id = "ball".into();
        tables.modules[0].kind = ModuleKind::Delivery(DeliveryKind::Lob);
        let tables = Arc::new(tables);
        let sim = base_duel(&tables);
        let mut b = valid_body(&sim);
        b.node.sticky = true;
        b.hit = true;
        b.armed = true;
        let host = sim.state.artificers[1].centre();
        b.x = (host.x - 6) << 8;
        b.y = host.y << 8;
        let restore = |host, dx, dy| {
            round_trip_mutated(&tables, &sim, |s| {
                s.state.bodies.push(Body {
                    mode: Mode::Attached { host, dx, dy },
                    ..b
                });
                s.state.next_body = 1;
            })
        };
        assert!(restore(Some(1), -6, 0).is_ok());
        for (host, dx, dy) in [
            (Some(255), -6, 0),
            (Some(1), i8::MIN, 0),
            (Some(1), 0, i8::MAX),
            (None, 0, 0),
            (None, 0, 2),
        ] {
            assert_eq!(restore(host, dx, dy).unwrap_err(), RestoreError::Malformed);
        }
    }

    #[test]
    fn compiled_growth_limits_accept_the_last_unit_and_reject_one_more() {
        let mut t = Tables::minimal();
        t.modules[0].id = "ball".into();
        t.modules[0].kind = ModuleKind::Delivery(DeliveryKind::Lob);
        let t = Arc::new(t);
        let s = base_duel(&t);
        let mut b = valid_body(&s);
        b.node.duration = bounds::MAX_DURATION_PERCENT;
        b.node.size_pct = bounds::MAX_PERCENT;
        b.node.power_pct = bounds::MAX_PERCENT;
        b.node.force_pct = bounds::MAX_PERCENT;
        b.node.speed = bounds::BALL_SPEED;
        b.node.pulse_limit = bounds::PULSE_LIMIT as u8;
        b.node.vortex_radius = bounds::WORLD_SPAN;
        b.node.vortex_strength = VORTEX_MAX_STRENGTH;
        b.node.range = bounds::WORLD_SPAN;
        b.node.burrow_distance = bounds::WORLD_SPAN;
        b.node.burrow_width = bounds::WIDTH;
        b.pulse_distance = u32::from(bounds::PULSE_LIMIT) * bounds::PULSE_SPACING;
        b.vx = -bounds::BALL_SPEED;
        let read = |body: Body| {
            round_trip_mutated(&t, &s, |snap| {
                snap.state.bodies.push(body);
                snap.state.next_body = 1;
            })
        };
        read(b).unwrap();
        let invalid: [fn(&mut Body); 13] = [
            |b| b.node.duration += 1,
            |b| b.node.size_pct += 1,
            |b| b.node.power_pct += 1,
            |b| b.node.force_pct += 1,
            |b| b.node.speed += 1,
            |b| b.node.pulse_limit += 1,
            |b| b.node.vortex_radius += 1,
            |b| b.node.vortex_strength += 1,
            |b| b.node.range += 1,
            |b| b.node.burrow_distance += 1,
            |b| b.node.burrow_width += 1,
            |b| b.pulse_distance += 1,
            |b| b.vx -= 1,
        ];
        for edit in invalid {
            let mut changed = b;
            edit(&mut changed);
            assert_eq!(read(changed).unwrap_err(), RestoreError::Malformed);
        }
        let live = base_live(&t);
        let switched = round_trip_mutated(&t, &live, |snap| {
            snap.state.live.as_mut().unwrap().lab_walk = true
        });
        assert_eq!(switched.unwrap_err(), RestoreError::Malformed);
    }

    #[test]
    fn a_live_trial_cannot_restore_the_practice_walker() {
        let t = Arc::new(Tables::minimal());
        let live = base_live(&t);
        let altered = round_trip_mutated(&t, &live, |snap| snap.state.turn.walk_dummies = true);
        assert_eq!(altered.unwrap_err(), RestoreError::Malformed);
    }

    #[test]
    fn cooldown_limits_accept_the_new_ceiling_and_reject_the_next_tick_or_turn() {
        let tables = Arc::new(Tables::minimal());
        assert_eq!(crate::MAX_COOLDOWN, 12);
        let turn = base_duel(&tables);
        let live = base_live(&tables);
        for extra in [0, 1] {
            let turn_state = round_trip_mutated(&tables, &turn, |s| {
                s.state.artificers[0].cooldowns[0] = 12 + extra;
            });
            let live_state = round_trip_mutated(&tables, &live, |s| {
                s.state.live.as_mut().unwrap().actors[0].slot_cd_ticks[0] = 3600 + u16::from(extra);
            });
            for state in [turn_state, live_state] {
                if extra == 0 {
                    state.unwrap().check_actors().unwrap();
                } else {
                    assert_eq!(state.unwrap_err(), RestoreError::Malformed);
                }
            }
        }
    }

    #[test]
    fn restore_rejects_extreme_signed_motion_and_stamp_bounds_without_arithmetic() {
        let tables = Arc::new(Tables::minimal());
        let sim = base_live(&tables);
        for sign in [i32::MIN, i32::MAX] {
            for horizontal in [false, true] {
                let (dx, dy) = if horizontal { (sign, 0) } else { (0, sign) };
                let actor = round_trip_mutated(&tables, &sim, |s| {
                    s.state.artificers[0].vx = dx;
                    s.state.artificers[0].vy = dy;
                });
                assert_eq!(actor.unwrap_err(), RestoreError::Malformed);
                let body = round_trip_mutated(&tables, &sim, |s| {
                    let mut b = valid_body(&sim);
                    b.vx = dx;
                    b.vy = dy;
                    s.state.bodies.push(b);
                    s.state.next_body = 1;
                });
                assert_eq!(body.unwrap_err(), RestoreError::Malformed);
                let stamps = [
                    StampShape::HalfDisc {
                        cx: 100,
                        cy: 100,
                        dx,
                        dy,
                        r: 4,
                    },
                    StampShape::Corridor {
                        ox: 100,
                        oy: 100,
                        dx,
                        dy,
                        len: 4,
                        width: 1,
                    },
                    StampShape::Column {
                        x0: dx.min(50),
                        x1: dx.max(50),
                        y_top: dy.min(50),
                        y_bot: dy.max(50),
                    },
                ];
                for shape in stamps {
                    let checked = round_trip_mutated(&tables, &sim, |s| {
                        s.state.effects.push_back(Effect::Stamp {
                            shape,
                            rule: StampRule::Erase { power: 50 },
                            salt: 0,
                        });
                    });
                    assert_eq!(checked.unwrap_err(), RestoreError::Malformed);
                }
            }
        }
    }

    #[test]
    fn rejects_crafted_crash_vectors_in_every_state_section() {
        let tables = Arc::new(Tables::minimal());
        let duel = base_duel(&tables);
        let live = base_live(&tables);

        // 1. Mode::Pillar width >= 64 (would shift-overflow `1u64 << c`).
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                let mut b = valid_body(&duel);
                b.mode = Mode::Pillar {
                    x0: 100,
                    width: 200,
                    cur_y: 200,
                    target_y: 150,
                    blocked: 0,
                    rooted: false,
                    damaged: 0,
                };
                s.state.bodies.push(b);
                s.state.next_body = 1;
            })
            .unwrap_err(),
            RestoreError::Malformed
        );

        // 2. TurnState::active_seat >= 8 (would shift-overflow `1 << active_seat`).
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.turn.active_seat = 9;
            })
            .unwrap_err(),
            RestoreError::Malformed
        );

        // 3. seats == 0 in Duel (would div-by-zero in next_seat).
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.seats = 0;
            })
            .unwrap_err(),
            RestoreError::Malformed
        );

        // 4. Artificer stride/coords/cooldown/hp/id/fall_top bounds.
        for case in 0..9 {
            assert_eq!(
                round_trip_mutated(&tables, &duel, |s| {
                    let w: &mut Artificer = &mut s.state.artificers[0];
                    match case {
                        0 => w.stride = u16::MAX,
                        1 => w.x = i32::MAX,
                        2 => w.cooldowns[0] = crate::MAX_COOLDOWN + 1,
                        3 => w.hp = w.max_hp + 1,
                        4 => w.id = 20,
                        5 => w.jump.grace = JUMP_GRACE_TICKS + 1,
                        6 => w.jump.early = JUMP_EARLY_TICKS + 1,
                        7 => w.jump.rising = true,
                        _ => w.fall_top = i32::MIN,
                    }
                })
                .unwrap_err(),
                RestoreError::Malformed,
                "artificer case {case}"
            );
        }

        // R2: `stuck > 30` (saturating counter) must NOT be rejected by `Sim::restore`.
        for stuck_val in [31u8, 60, 255] {
            let mut restored = round_trip_mutated(&tables, &duel, |s| {
                s.state.artificers[0].stuck = stuck_val;
            })
            .expect("R2: stuck > 30 must restore cleanly");
            assert_eq!(restored.state.artificers[0].stuck, stuck_val);
            let mut ev = Vec::new();
            restored.tick(TickInput::default(), &mut ev);
        }

        // 5. Invalid Body stage/slot/book/Node/Timer fields (M3/M4).
        for case in 0..8 {
            assert_eq!(
                round_trip_mutated(&tables, &duel, |s| {
                    let mut b = valid_body(&duel);
                    match case {
                        0 => b.stage = crate::MAX_TRIGGERS + 1,
                        1 => b.slot = 9,
                        2 => b.book = 5,
                        3 => b.node.copies = 0,
                        4 => {
                            b.node = Node {
                                kind: DeliveryKind::Bolt,
                                blast: Some(250),
                                ..b.node
                            }
                        }
                        5 => b.node.cells = 4096, // exceeds table cap for spark_bolt (0)
                        6 => b.node.trigger = Some(TriggerKind::Timer { ticks: 5000 }),
                        _ => b.mode = Mode::Brush { left: 10 }, // mode/kind mismatch
                    }
                    s.state.bodies.push(b);
                    s.state.next_body = 1;
                })
                .unwrap_err(),
                RestoreError::Malformed,
                "body case {case}"
            );
        }

        // B4 + R1: Bodies and StampShapes within +-4096 margin on ALL four sides are accepted!
        let (gw, gh) = (i32::from(duel.state.w), i32::from(duel.state.h));
        for &(bx, by) in &[
            (-4096, 100),
            (gw + 4096, 100),
            (100, -4096),
            (100, gh + 4096),
            (-380, -380),
            (gw + 380, gh + 380),
        ] {
            assert!(
                round_trip_mutated(&tables, &duel, |s| {
                    let mut b = valid_body(&duel);
                    b.x = bx << 8;
                    b.y = by << 8;
                    b.ox = bx as i16;
                    b.oy = by as i16;
                    b.mode = Mode::Marker;
                    s.state.bodies.push(b);
                    s.state.next_body = 1;
                    s.state.effects.push_back(Effect::Stamp {
                        shape: StampShape::Disc {
                            cx: bx,
                            cy: by,
                            r: 8,
                        },
                        rule: StampRule::Erase { power: 50 },
                        salt: 0,
                    });
                })
                .is_ok(),
                "R1: body/stamp at ({bx}, {by}) within +-4096 margin must restore cleanly"
            );
        }
        // Outside +-4096 on any of the four sides is still rejected!
        for &(bx, by) in &[
            (-4097, 100),
            (gw + 4097, 100),
            (100, -4097),
            (100, gh + 4097),
        ] {
            assert_eq!(
                round_trip_mutated(&tables, &duel, |s| {
                    let mut b = valid_body(&duel);
                    b.x = bx << 8;
                    b.y = by << 8;
                    s.state.bodies.push(b);
                    s.state.next_body = 1;
                })
                .unwrap_err(),
                RestoreError::Malformed,
                "R1: body at ({bx}, {by}) outside +-4096 must be rejected"
            );
            assert_eq!(
                round_trip_mutated(&tables, &duel, |s| {
                    s.state.effects.push_back(Effect::Stamp {
                        shape: StampShape::Disc {
                            cx: bx,
                            cy: by,
                            r: 8,
                        },
                        rule: StampRule::Erase { power: 50 },
                        salt: 0,
                    });
                })
                .unwrap_err(),
                RestoreError::Malformed,
                "R1: stamp at ({bx}, {by}) outside +-4096 must be rejected"
            );
        }

        // 6. Orphan LiveStroke & invalid Mode::Pen cursor.
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.strokes.push(LiveStroke {
                    id: 99,
                    pts: vec![(10, 10)],
                });
            })
            .unwrap_err(),
            RestoreError::Malformed
        );
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                let mut b = valid_body(&duel);
                b.mode = Mode::Pen {
                    cursor: 5,
                    radius: 4,
                };
                s.state.bodies.push(b);
                s.state.strokes.push(LiveStroke {
                    id: 0,
                    pts: vec![(10, 10), (11, 10)],
                });
                s.state.next_body = 1;
            })
            .unwrap_err(),
            RestoreError::Malformed
        );

        // 7. Invalid Effect (OOB, bad blast, oversized Stamp, > 256 Stamps).
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.effects.push_back(Effect::Conduct { x: 9999, y: 0 });
            })
            .unwrap_err(),
            RestoreError::Malformed
        );
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.effects.push_back(Effect::Explode {
                    x: 10,
                    y: 10,
                    blast: 250,
                    impulse_pct: 100,
                    power_pct: 100,
                    crater_pct: 100,
                    share: (0, 1),
                    by: 0,
                    source: crate::sim::ca::BlastSource::Shot,
                });
            })
            .unwrap_err(),
            RestoreError::Malformed
        );
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.effects.push_back(Effect::Stamp {
                    shape: StampShape::Disc {
                        cx: 50,
                        cy: 50,
                        r: 120,
                    },
                    rule: StampRule::Erase { power: 100 },
                    salt: 0,
                });
            })
            .unwrap_err(),
            RestoreError::Malformed
        );
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                for i in 0..=MAX_QUEUED_STAMPS {
                    s.state.effects.push_back(Effect::Stamp {
                        shape: StampShape::Disc {
                            cx: 50,
                            cy: 50,
                            r: 8,
                        },
                        rule: StampRule::Erase { power: 100 },
                        salt: i as u32,
                    });
                }
            })
            .unwrap_err(),
            RestoreError::Malformed
        );

        // 8. Cell INV-4 violations (MOVED, unknown MatId, bad shade).
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.cells[0].flags.insert(CellFlags::MOVED);
            })
            .unwrap_err(),
            RestoreError::Malformed
        );
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.cells[0].mat = MatId(63);
            })
            .unwrap_err(),
            RestoreError::Malformed
        );
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.cells[0].shade = 7;
            })
            .unwrap_err(),
            RestoreError::Malformed
        );

        // 9. Invalid Spellbook in State::books.
        assert_eq!(
            round_trip_mutated(&tables, &duel, |s| {
                s.state.books[0].spells[0].0.clear();
            })
            .unwrap_err(),
            RestoreError::Malformed
        );

        // Woken cells for another grid.
        assert_eq!(
            round_trip_mutated(&tables, &live, |s| {
                s.state.woken.0.pop();
            })
            .unwrap_err(),
            RestoreError::Malformed
        );

        // 10. Mode / LiveState mismatches, LiveState timers, MatchConfig & next_body (M4).
        assert_eq!(
            round_trip_mutated(&tables, &live, |s| {
                s.state.config = MatchConfig::duel();
            })
            .unwrap_err(),
            RestoreError::Malformed
        );
        assert_eq!(
            round_trip_mutated(&tables, &live, |s| {
                s.state.live = None;
            })
            .unwrap_err(),
            RestoreError::Malformed
        );
        for case in 0..9 {
            assert_eq!(
                round_trip_mutated(&tables, &live, |s| {
                    match case {
                        0 => s.state.live.as_mut().unwrap().ca_cursor = 9999,
                        1 => s.state.live.as_mut().unwrap().status_ticks = 120,
                        2 => s.state.live.as_mut().unwrap().actors[0].global_recovery = 99,
                        3 => s.state.live.as_mut().unwrap().actors[0].slot_cd_ticks[0] = 9999,
                        4 => s.state.next_body = u32::MAX,
                        5 => s.state.config.round_limit = 0,
                        6 => s.state.config.phase_ticks.intro = 9999,
                        7 => s.state.config.phase_ticks.chaos_min = 999,
                        _ => s.state.config.sudden_death.start_round = 999,
                    }
                })
                .unwrap_err(),
                RestoreError::Malformed,
                "live/config case {case}"
            );
        }

        // Low: oversized payload relative to small map rejected pre-decode.
        let mut small_init = MatchInit::duel(1, &tables);
        small_init.level = Level::flat(64, 64);
        let small = Sim::new(tables.clone(), &small_init).expect("small");
        let mut bloated = small.snapshot();
        bloated.resize(64 * 64 * 4 + MAX_NON_GRID_BYTES + 64, 0);
        assert_eq!(
            Sim::restore(tables, &bloated).unwrap_err(),
            RestoreError::Malformed
        );
    }

    struct TestRng(u64);
    impl TestRng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn range(&mut self, n: usize) -> usize {
            (self.next() as usize) % n.max(1)
        }
    }

    fn random_input(rng: &mut TestRng, w: u16, h: u16, sandbox: bool) -> TickInput {
        let buttons = (rng.next() as u8) & (buttons::LEFT | buttons::RIGHT | buttons::HOVER);
        let aim = (rng.next() & 0xFFFF) as u16;
        let act = match rng.range(18) {
            0..=2 => Some(Act::Cast {
                slot: rng.range(SLOTS) as u8,
                power: (rng.range(100) + 1) as u8,
            }),
            3 => Some(Act::Swift {
                power: (rng.range(100) + 1) as u8,
            }),
            4 => Some(Act::EndTurn),
            5 if sandbox => {
                // Intentionally exercise edge coordinates (B1): 0, 3, 4, w-4, w-1, y=0, 12, 13, h-1.
                let xs = [0, 3, 4, w / 2, w.saturating_sub(4), w.saturating_sub(1)];
                let ys = [0, 12, 13, h / 2, h.saturating_sub(2), h.saturating_sub(1)];
                Some(Act::Sandbox(SandboxOp::SpawnDummy {
                    x: xs[rng.range(xs.len())],
                    y: ys[rng.range(ys.len())],
                }))
            }
            6 if sandbox => Some(Act::Sandbox(SandboxOp::Paint {
                x: rng.range(usize::from(w)) as u16,
                y: rng.range(usize::from(h)) as u16,
                mat: MatId((rng.next() % 2) as u8),
                radius: (rng.next() % 5) as u8,
            })),
            7 if sandbox => Some(Act::Sandbox(SandboxOp::NoCooldowns(rng.range(2) == 0))),
            8 if sandbox => {
                let mut stroke = crate::Stroke::from_slice(&[(0, 0)]).unwrap();
                stroke.n = rng.range(18) as u8;
                for p in &mut stroke.pts {
                    *p = (rng.range(80) as u16, rng.range(80) as u16);
                }
                Some(Act::Sandbox(SandboxOp::PaintStroke {
                    stroke,
                    mat: MatId((rng.next() % 2) as u8),
                    radius: (rng.next() % 5) as u8,
                }))
            }
            _ => None,
        };
        TickInput { buttons, aim, act }
    }

    /// Honest-play INV-3 roundtrip fuzzer across all 4 modes: Duel, 4-seat FFA, 6-seat Live, and
    /// Open Sandbox (with edge-coord `SpawnDummy`, dead-dummy cleanup, seat churn `add_seat` /
    /// `remove_seat`, and high-angle lobs). Asserts `Sim::restore(sim.snapshot())` succeeds with
    /// identical `state_hash()` every 16 ticks and continues identically after restore.
    #[test]
    fn honest_play_roundtrip_across_all_four_modes() {
        let tables = Arc::new(Tables::minimal());
        let mut rng = TestRng(0xA0B1_C2D3_E4F5_6789);
        let seat_init = |team: u8| SeatInit {
            team: TeamId(team),
            artificers: 1,
            spellbook: tables.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
        };
        let seat_start = |team: u8| SeatStart {
            team: TeamId(team),
            artificers: 1,
            spellbook: tables.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
            skin: None,
        };
        let arena = |w: u16, h: u16, spawns: Vec<(u16, u16)>| {
            let mut lv = Level::flat(w, h);
            lv.spawns = spawns;
            lv
        };

        // 1. Duel (2 seats), 2. 4-seat FFA, 3. 6-seat Live, 4. Open Sandbox with seat churn.
        let mut sims: Vec<(&'static str, Sim)> = vec![
            (
                "duel",
                Sim::new(tables.clone(), &MatchInit::duel(11, &tables)).unwrap(),
            ),
            (
                "ffa4",
                Sim::new(
                    tables.clone(),
                    &MatchInit {
                        seed: 22,
                        config: MatchConfig {
                            mode: MatchMode::FreeForAll,
                            ..MatchConfig::duel()
                        },
                        level: arena(256, 160, vec![(40, 150), (96, 150), (160, 150), (216, 150)]),
                        seats: (0..4).map(seat_init).collect(),
                    },
                )
                .unwrap(),
            ),
            (
                "live6",
                Sim::new(
                    tables.clone(),
                    &MatchInit {
                        seed: 33,
                        config: MatchConfig {
                            mode: MatchMode::Live,
                            ..MatchConfig::duel()
                        },
                        level: arena(
                            256,
                            160,
                            vec![
                                (24, 150),
                                (64, 150),
                                (104, 150),
                                (144, 150),
                                (184, 150),
                                (224, 150),
                            ],
                        ),
                        seats: (0..6).map(seat_init).collect(),
                    },
                )
                .unwrap(),
            ),
            (
                "open_sandbox",
                Sim::new_open_sandbox(
                    tables.clone(),
                    &MatchInit {
                        seed: 44,
                        config: MatchConfig {
                            mode: MatchMode::Sandbox,
                            hp: 50,
                            ..MatchConfig::duel()
                        },
                        level: arena(256, 160, vec![(60, 150), (190, 150)]),
                        seats: vec![seat_init(0), seat_init(1)],
                    },
                )
                .unwrap(),
            ),
        ];

        let mut ev = Vec::new();
        for (name, sim) in &mut sims {
            let (w, h) = sim.size();
            let sandbox = sim.is_open_sandbox();
            for tk in 0..320u32 {
                // Seat churn + edge-coord SpawnDummy + dummy cap exercise in Open Sandbox.
                if sandbox && tk % 19 == 7 {
                    let s = SeatId((rng.next() % 6) as u8);
                    if rng.range(2) == 0 {
                        let _ = sim.add_seat(s, seat_start(s.0), None, &mut ev);
                    } else {
                        sim.remove_seat(s);
                    }
                }
                ev.clear();
                if sim.is_live() {
                    let ins = [
                        random_input(&mut rng, w, h, sandbox),
                        random_input(&mut rng, w, h, sandbox),
                        random_input(&mut rng, w, h, sandbox),
                        random_input(&mut rng, w, h, sandbox),
                        random_input(&mut rng, w, h, sandbox),
                        random_input(&mut rng, w, h, sandbox),
                    ];
                    sim.tick_multi(&ins, &mut ev);
                } else {
                    let inp = match sim.needs() {
                        Needs::Input(_) => random_input(&mut rng, w, h, false),
                        _ => TickInput::default(),
                    };
                    sim.tick(inp, &mut ev);
                }

                if tk % 16 == 15 {
                    let snap = sim.snapshot();
                    let mut back = Sim::restore(tables.clone(), &snap).unwrap_or_else(|e| {
                        panic!("{name} tick {tk}: honest snapshot rejected: {e:?}")
                    });
                    assert_eq!(
                        back.state_hash(),
                        sim.state_hash(),
                        "{name} tick {tk}: INV-3 hash mismatch"
                    );
                    // Continue 4 ticks identically on both original and restored!
                    for _ in 0..4 {
                        ev.clear();
                        let mut ev2 = Vec::new();
                        if sim.is_live() {
                            let ins = [
                                random_input(&mut rng, w, h, sandbox),
                                random_input(&mut rng, w, h, sandbox),
                                random_input(&mut rng, w, h, sandbox),
                                random_input(&mut rng, w, h, sandbox),
                                random_input(&mut rng, w, h, sandbox),
                                random_input(&mut rng, w, h, sandbox),
                            ];
                            sim.tick_multi(&ins, &mut ev);
                            back.tick_multi(&ins, &mut ev2);
                        } else {
                            let inp = match sim.needs() {
                                Needs::Input(_) => random_input(&mut rng, w, h, false),
                                _ => TickInput::default(),
                            };
                            sim.tick(inp, &mut ev);
                            back.tick(inp, &mut ev2);
                        }
                    }
                    assert_eq!(
                        back.state_hash(),
                        sim.state_hash(),
                        "{name} tick {tk}: post-restore divergence"
                    );
                }
            }
        }
    }
}

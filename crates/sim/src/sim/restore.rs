//! Untrusted snapshot validation for [`Sim::restore`] (`hub-spec.md` §5.4).
//!
//! Every field decoded from untrusted bytes is checked before returning `Ok(Sim)`:
//! - Payload size cap and exact consumption (no trailing bytes)
//! - Version and content-table hash
//! - Grid dimensions, cell validity (INV-4), and awake-span bounds
//! - Every spellbook via `validate_spellbook`
//! - Every Artificer (unique ascending ids `< 16`, seat, HP, hover, stains, cooldowns, bounds,
//!   velocities, INV-6 stuck cap, stride, grapple anchor)
//! - Every Body and its `Node`, `Mode`, and `(book, slot, stage)` reference
//! - Every active `LiveStroke` (1:1 paired with `Mode::Pen` bodies, bounds, ink cap)
//! - Every queued `Effect` (length `<= EFFECT_QUEUE_CAP`, valid blast/mat indices and bounds)
//! - TurnState & LiveState mode/phase/seat/timer consistency
//! - Final INV-4 (`check_cells`) and INV-5/6/8/12 (`check_actors`) gates.

use std::sync::Arc;

use super::actors::{HOVER_FULL, MAX_BODIES, MAX_SPEED, NO_SEAT};
use super::ca::{EFFECT_QUEUE_CAP, Effect, SHATTER_RADIUS_CAP};
use super::live::{
    GLOBAL_RECOVERY_TICKS, LiveKind, LiveState, MAX_INVULN_TICKS, MAX_LIVE_ACTORS,
    MAX_SLOT_CD_TICKS, MAX_SWIFT_CD_TICKS, SD_WARNING_TICKS, STATUS_PERIOD_TICKS,
};
use super::spell::{
    BRUSH_TICKS, BURROW_DIST_CAP, BURROW_WIDTH_CAP, Body, MAX_COPIES, Mode, Node, ON_BOUNCE_MAX,
    PHASE_STEP_MAX, PILLAR_HEIGHT_CAP, PILLAR_WIDTH_CAP, SHED_ECHO_MAX, SKY_CULL_Y, SPARKS,
    TRAIL_MAX, VORTEX_MAX_RADIUS, VORTEX_MAX_STRENGTH,
};
use super::stamp::{StampRule, StampShape};
use super::turn::{NONE, SANDBOX_MAX_ARTIFICERS};
use super::{CHUNK, MAX_H, MAX_SEATS, MAX_W, Sim, Snapshot, State};
use crate::spellbook::validate_spellbook;
use crate::trig::Q14;
use crate::{
    ARTIFICER_W, FOOTSTEP_PX, MAX_COOLDOWN, MAX_LIVE_STROKES, MatchMode, RestoreError, SIM_VERSION,
    SLOTS, STROKE_MAX_INK, STROKE_MAX_RADIUS, Tables, TurnPhase,
};

/// Hard ceiling on raw snapshot payload size (4 MiB; max 1024×576 state is ~2.7 MiB).
pub(super) const MAX_SNAPSHOT_BYTES: usize = 4 * 1024 * 1024;
const MAX_BOOK_NAME_BYTES: usize = 64;
const SEAT_MASK_ALL: u8 = (1u8 << MAX_SEATS) - 1; // 0x3F for 6 seats

impl Sim {
    /// Inverse of [`Sim::snapshot`]: validates every field of untrusted `bytes` against `tables`
    /// so any `Ok(Sim)` satisfies INV-4, INV-5, INV-6, INV-8, and INV-12 immediately and cannot
    /// panic on subsequent ticks (`hub-spec.md` §5.4).
    pub(super) fn restore_validated(
        tables: Arc<Tables>,
        bytes: &[u8],
    ) -> Result<Sim, RestoreError> {
        if bytes.is_empty() || bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(RestoreError::Malformed);
        }
        let (snap, trailing): (Snapshot, &[u8]) =
            postcard::take_from_bytes(bytes).map_err(|_| RestoreError::Malformed)?;
        if !trailing.is_empty() {
            return Err(RestoreError::Malformed);
        }
        if snap.sim_version != SIM_VERSION {
            return Err(RestoreError::SimVersion {
                found: snap.sim_version,
            });
        }
        if snap.content_hash != tables.content_hash {
            return Err(RestoreError::ContentHash {
                found: snap.content_hash,
            });
        }

        validate_state(&tables, &snap.state)?;
        let sim = Sim::from_state(tables, snap.state);
        if sim.check_cells().is_err() || !sim.spans_in_bounds() || sim.check_actors().is_err() {
            return Err(RestoreError::Malformed);
        }
        // Validate every body's `(book, slot, stage)` compiles to a live stage in its spellbook.
        for b in &sim.state.bodies {
            if sim.node_of(b.book, b.slot, b.stage).is_none() {
                return Err(RestoreError::Malformed);
            }
        }
        Ok(sim)
    }
}

fn validate_state(tables: &Tables, s: &State) -> Result<(), RestoreError> {
    // 1. Grid & awake array dimensions.
    if s.w == 0 || s.h == 0 || s.w > MAX_W || s.h > MAX_H {
        return Err(RestoreError::Malformed);
    }
    let n_cells = usize::from(s.w) * usize::from(s.h);
    let chunks = usize::from(s.w.div_ceil(CHUNK)) * usize::from(s.h.div_ceil(CHUNK));
    if s.cells.len() != n_cells || s.awake.len() != chunks {
        return Err(RestoreError::Malformed);
    }

    // 2. Global scalars & config.
    if usize::from(s.seats) > MAX_SEATS
        || !(-100..=100).contains(&s.wind)
        || s.config.hp == 0
        || s.books.len() > MAX_SEATS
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
        if book.name.len() > MAX_BOOK_NAME_BYTES || validate_spellbook(tables, book).is_err() {
            return Err(RestoreError::Malformed);
        }
    }

    // 5. TurnState.
    let t = &s.turn;
    if usize::from(t.active_seat) >= MAX_SEATS
        || (!is_open_sandbox && s.seats > 0 && t.active_seat >= s.seats)
        || (t.active_artificer != NONE && !s.artificers.iter().any(|w| w.id == t.active_artificer))
        || (t.removed & !SEAT_MASK_ALL) != 0
        || (t.done & !SEAT_MASK_ALL) != 0
        || usize::from(t.cast_spell) >= SLOTS
        || t.tide > s.h
        || usize::from(t.teams_at_start) > MAX_SEATS
    {
        return Err(RestoreError::Malformed);
    }

    // 6. LiveState (when present).
    if let Some(live) = &s.live {
        validate_live_state(live, s, chunks)?;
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
            || w.hp > w.max_hp
            || (!w.alive && w.hp > 0)
            || w.hover > HOVER_FULL
            || w.stains.iter().any(|&g| g > 100)
            || w.cooldowns.iter().any(|&c| c > MAX_COOLDOWN)
            || w.swift_cd > 10
            || w.stuck > 30
            || w.stride >= FOOTSTEP_PX
            || w.contact_acc > 10_000
            || w.capped_contact > 1_000
            || w.reel > 60
        {
            return Err(RestoreError::Malformed);
        }

        let (px, py) = w.px();
        if w.alive {
            if px < 0 || px + i32::from(ARTIFICER_W) > gw || py < 0 || py >= gh {
                return Err(RestoreError::Malformed);
            }
        } else if px < -64 || px > gw + 64 || py < -64 || py > gh + 64 {
            return Err(RestoreError::Malformed);
        }
        if w.vx.abs() > MAX_SPEED
            || w.vy.abs() > MAX_SPEED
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

    // 9. Bodies (unique ascending ids < next_body, valid Node, Mode, and Pen<->Stroke pairing).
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
        validate_body(tables, s, b)?;
        if matches!(b.mode, Mode::Pen { .. }) {
            matched_strokes += 1;
        }
    }
    // Every LiveStroke must be owned by a Mode::Pen body (no leaked/orphan strokes).
    if matched_strokes != s.strokes.len() {
        return Err(RestoreError::Malformed);
    }

    // 10. Pending effect queue.
    if s.effects.len() > EFFECT_QUEUE_CAP {
        return Err(RestoreError::Malformed);
    }
    for eff in &s.effects {
        validate_effect(tables, s.w, s.h, eff)?;
    }

    Ok(())
}

fn validate_live_state(live: &LiveState, s: &State, chunks: usize) -> Result<(), RestoreError> {
    let max_cells = u32::from(MAX_W) * u32::from(MAX_H);
    if (live.occupied_seats & !SEAT_MASK_ALL) != 0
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
        {
            return Err(RestoreError::Malformed);
        }
    }
    Ok(())
}

fn validate_body(tables: &Tables, s: &State, b: &Body) -> Result<(), RestoreError> {
    if usize::from(b.owner) >= MAX_LIVE_ACTORS
        || (b.book != NO_SEAT && usize::from(b.book) >= s.books.len())
        || usize::from(b.slot) >= SLOTS
        || b.stage >= 3
    {
        return Err(RestoreError::Malformed);
    }
    validate_node(tables, &b.node)?;

    let gw = i32::from(s.w);
    let gh = i32::from(s.h);
    let (bx, by) = (b.x >> 8, b.y >> 8);
    if bx < -64
        || bx > gw + 64
        || by < SKY_CULL_Y - 64
        || by > gh + 64
        || b.vx.abs() > MAX_SPEED
        || b.vy.abs() > MAX_SPEED
        || b.bounces > 20
        || b.bounce_triggers > ON_BOUNCE_MAX
        || b.shed_left > SHED_ECHO_MAX
        || b.sparks > SPARKS
        || b.trail_left > TRAIL_MAX
        || b.burrow_left > BURROW_DIST_CAP
        || i32::from(b.ox) < -256
        || i32::from(b.ox) > gw + 256
        || i32::from(b.oy) < -256
        || i32::from(b.oy) > gh + 256
        || i32::from(b.dx).abs() > Q14
        || i32::from(b.dy).abs() > Q14
        || b.head > 2048
        || b.placed > 2048
    {
        return Err(RestoreError::Malformed);
    }

    match b.mode {
        Mode::Fly | Mode::Stuck | Mode::Marker => {}
        Mode::Brush { left } => {
            if left == 0 || left > BRUSH_TICKS {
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
            if width == 0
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
            if radius == 0 || u16::from(radius) > STROKE_MAX_RADIUS {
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

fn validate_node(tables: &Tables, n: &Node) -> Result<(), RestoreError> {
    if usize::from(n.module) >= tables.modules.len()
        || n.mat.is_some_and(|m| tables.mat(m).is_none())
        || n.trail.is_some_and(|m| tables.mat(m).is_none())
        || n.edge_spawn
            .is_some_and(|(m, count)| tables.mat(m).is_none() || count == 0)
        || n.blast
            .is_some_and(|bi| usize::from(bi) >= tables.blasts.len())
        || n.speed < 0
        || n.speed > MAX_SPEED
        || n.gravity_pct > 2000
        || n.wind_pct > 2000
        || n.damage > 200
        || n.impulse_pct > 2000
        || n.crater_pct > 2000
        || n.bounces > 20
        || n.copies == 0
        || n.copies > MAX_COPIES
        || n.cells > 4096
        || n.range > 1024
        || n.width > 64
        || n.impulse.abs() > MAX_SPEED * 4
        || n.trail_radius > 4
        || n.homing > 512
        || n.phase_step > PHASE_STEP_MAX
        || n.vortex_radius > VORTEX_MAX_RADIUS
        || n.vortex_strength > VORTEX_MAX_STRENGTH
        || n.burrow_distance > BURROW_DIST_CAP
        || n.burrow_width > BURROW_WIDTH_CAP
    {
        return Err(RestoreError::Malformed);
    }
    Ok(())
}

fn validate_effect(tables: &Tables, w: u16, h: u16, eff: &Effect) -> Result<(), RestoreError> {
    let gw = i32::from(w);
    let gh = i32::from(h);
    match *eff {
        Effect::Explode {
            x,
            y,
            blast,
            impulse_pct,
            crater_pct,
            by,
        } => {
            if x >= w
                || y >= h
                || usize::from(blast) >= tables.blasts.len()
                || impulse_pct > 2000
                || crater_pct > 2000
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
                    if r > 128 || cx < -128 || cx > gw + 128 || cy < -128 || cy > gh + 128 {
                        return Err(RestoreError::Malformed);
                    }
                }
                StampShape::HalfDisc { cx, cy, dx, dy, r } => {
                    if r > 128
                        || cx < -128
                        || cx > gw + 128
                        || cy < -128
                        || cy > gh + 128
                        || dx.abs() > Q14
                        || dy.abs() > Q14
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
                    if r_outer > 128
                        || thickness > r_outer
                        || cx < -128
                        || cx > gw + 128
                        || cy < -128
                        || cy > gh + 128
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
                    if ox < -256
                        || ox > gw + 256
                        || oy < -256
                        || oy > gh + 256
                        || dx.abs() > Q14
                        || dy.abs() > Q14
                        || len > 512
                        || width > 64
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
                        || x0 < -64
                        || x1 > gw + 64
                        || y_top < -64
                        || y_bot > gh + 64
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
                    if cx < -64
                        || cx > gw + 64
                        || y_top < -64
                        || y_top > gh + 64
                        || len > 512
                        || width > 64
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
    use crate::{CellFlags, MatId, MatchConfig, MatchInit, MatchMode};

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

    fn valid_body(sim: &Sim) -> Body {
        let node = sim.node_of(0, 0, 0).expect("root node");
        Body {
            id: 0,
            owner: 0,
            book: 0,
            slot: 0,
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
            hit: false,
            burrowing: false,
            burrow_left: 0,
            burrow_used: false,
            ox: 100,
            oy: 100,
            dx: Q14 as i16,
            dy: 0,
            head: 0,
            placed: 0,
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

        // 4. Artificer stride/coords/stuck/cooldown/hp bounds.
        for case in 0..7 {
            assert_eq!(
                round_trip_mutated(&tables, &duel, |s| {
                    let w: &mut Artificer = &mut s.state.artificers[0];
                    match case {
                        0 => w.stride = u16::MAX,
                        1 => w.x = i32::MAX,
                        2 => w.stuck = 31,
                        3 => w.cooldowns[0] = crate::MAX_COOLDOWN + 1,
                        4 => w.hp = w.max_hp + 1,
                        5 => w.id = 20,
                        _ => w.fall_top = i32::MIN,
                    }
                })
                .unwrap_err(),
                RestoreError::Malformed,
                "artificer case {case}"
            );
        }

        // 5. Invalid Body stage/slot/book/Node fields.
        for case in 0..5 {
            assert_eq!(
                round_trip_mutated(&tables, &duel, |s| {
                    let mut b = valid_body(&duel);
                    match case {
                        0 => b.stage = 9,
                        1 => b.slot = 9,
                        2 => b.book = 5,
                        3 => b.node.copies = 0,
                        _ => {
                            b.node = Node {
                                kind: DeliveryKind::Bolt,
                                blast: Some(250),
                                ..b.node
                            }
                        }
                    }
                    s.state.bodies.push(b);
                    s.state.next_body = 1;
                })
                .unwrap_err(),
                RestoreError::Malformed,
                "body case {case}"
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

        // 7. Invalid Effect (OOB, bad blast, over EFFECT_QUEUE_CAP).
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
                    crater_pct: 100,
                    by: 0,
                });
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

        // 10. Mode / LiveState mismatches & LiveState timer bounds.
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
        for case in 0..4 {
            assert_eq!(
                round_trip_mutated(&tables, &live, |s| {
                    let l = s.state.live.as_mut().unwrap();
                    match case {
                        0 => l.ca_cursor = 9999,
                        1 => l.status_ticks = 120,
                        2 => l.actors[0].global_recovery = 99,
                        _ => l.actors[0].slot_cd_ticks[0] = 9999,
                    }
                })
                .unwrap_err(),
                RestoreError::Malformed,
                "live case {case}"
            );
        }
    }
}

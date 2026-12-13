//! Heuristic bots (UA §3.4 `Easy Bot` / `Tactical Bot`). Each returns a [`TurnPlan`] at the start
//! of its `Action` phase, which a [`crate::Controller`] then runs like any agent's plan, so bots use
//! the one input path (tech §5.1). Deterministic given the match seed: all noise comes from
//! `sim::rng::rng(seed, turn, artificer, ..)`.
//!
//! - **Easy:** a random ready spell, the angle/power whose previewed impact (`Sim::preview_shot`)
//!   lands closest to the nearest enemy but not within 40 px of itself, then ±6° and ±12 % of
//!   noise. Flees after casting.
//! - **Tactical:** every ready spell × a symmetric angle grid × 6 powers through
//!   `Sim::preview_shot` (capped at 1 104 previews per position: 46 angles for ≤ 4 ready slots,
//!   thinned evenly above 4 — e.g. 26 angles when all 7 slots are ready), scored by estimated hit
//!   and blast damage (the spell's largest blast, payloads included) to enemies minus twice the
//!   damage to itself (and allies); up to six shortlisted shots (every ready Ultimate's best shot
//!   always kept, then the highest-scoring remaining ready slots' best shots, then the next best
//!   overall) are replayed on a cloned sim through the end of the turn, as is a pass, and the best
//!   real outcome is cast unless passing scores better (status damage, burning terrain and sudden
//!   death count for both).
//!   Shots that hit terrain within 24 px of the caster are discarded. When no shot really
//!   beats passing (QA2 N6: it parked in a pocket and shot its own cover every turn), it tries
//!   up to four spots (a walk of up to 48 px either way, then `move_to` 32/64/96 px towards the
//!   enemy, hovering as needed) that end on safe footing with walking room, and casts from the
//!   first whose best shot beats passing there.

use sim::tables::{ConstructShape, DeliveryKind};
use sim::{
    ArtificerId, ArtificerView, Needs, PreviewHit, PreviewImpact, SeatId, Sim, Stroke, TickInput,
};

use crate::action::{Retreat, Step, TurnPlan, check_cast, check_cast_stroke};
use crate::aim::ShotParams;
use crate::world::{blocks, dangerous, dist, line_of_sight, walk_room};
use crate::{Controller, MatchInfo, angle_from_decideg};

/// Preview horizon for bots: 5 s of flight.
const HORIZON: u16 = 300;
/// Easy rejects shots landing closer than this to itself.
const SELF_CLEARANCE: i32 = 40;
/// Ticks a verification replay may run before giving up (a turn is ~1 700 at most).
const VERIFY_TICKS: u32 = 2_400;
/// Tactical discards shots that hit terrain this close to where they leave (point-blank into
/// a wall: wasted, and often self-damage).
const MUZZLE_CLEARANCE: i32 = 24;
/// How far Tactical walks to look for a shot when none from where it stands beats passing.
const REPOSITION_PX: i32 = 48;
/// `move_to` spots Tactical tries (px towards the nearest enemy), after walking.
const MOVE_SPOTS: [i32; 3] = [32, 64, 96];
/// Spots tried per turn at most (each costs a rehearsal and up to six turn replays).
const MAX_SPOTS: usize = 4;
/// Maximum `Sim::preview_shot` calls per position for Tactical (`4 * 46 * 6 = 1 104`,
/// `artificer-spec.md` §6).
const TACTICAL_PREVIEW_BUDGET: usize = 1_104;
/// Power fractions (%) sampled per angle by Tactical.
const TACTICAL_POWERS: [u8; 6] = [35, 50, 65, 80, 90, 100];
/// Half-grid angle count for `<= 4` ready slots (`23 * 2 = 46` angles, 4° step across `0..=88°`).
const TACTICAL_MAX_ANGLE_PAIRS: usize = 23;
/// Maximum verification replays per position (`artificer-spec.md` §6).
const SHORTLIST_MAX: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotKind {
    Easy,
    Tactical,
}

impl BotKind {
    pub fn parse(s: &str) -> Option<BotKind> {
        match s {
            "easy" => Some(BotKind::Easy),
            "tactical" => Some(BotKind::Tactical),
            _ => None,
        }
    }
}

/// A bot seat.
#[derive(Clone, Copy, Debug)]
pub struct Bot {
    pub kind: BotKind,
    pub seat: SeatId,
}

/// One aim option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Candidate {
    slot: u8,
    /// Tenths of a degree.
    aim: i32,
    power: u8,
    /// Heuristic score (higher is better).
    score: i32,
}

impl Bot {
    pub fn new(kind: BotKind, seat: SeatId) -> Bot {
        Bot { kind, seat }
    }

    /// The plan for the current `Action` phase of this bot's seat.
    pub fn plan(&self, sim: &Sim, info: &MatchInfo) -> TurnPlan {
        self.plan_slots(sim, info, sim::SLOTS as u8)
    }

    fn plan_slots(&self, sim: &Sim, info: &MatchInfo, max_slots: u8) -> TurnPlan {
        let pass = TurnPlan {
            steps: vec![Step::EndTurn],
        };
        let t = sim.turn();
        let Some(me) = t
            .active_artificer
            .and_then(|id| sim.artificers().into_iter().find(|w| w.id == id))
        else {
            return pass;
        };
        let cands = candidates(sim, info, &me, self.kind, max_slots);
        let chosen = match self.kind {
            BotKind::Easy => easy(sim, info, &me, &cands),
            BotKind::Tactical => {
                let best = if cands.first().is_some_and(|c| c.score > 0) {
                    tactical(sim, info, self.seat, &cands)
                } else {
                    None
                };
                // Check offensive Paint strokes (triggered or hazardous) if any exist.
                let off_paint = tactical_offensive_paint(sim, info, self.seat, &me, max_slots);
                let best_hurt = best.map_or(0, |(_, h)| h);
                if let Some((step, hurt)) = off_paint
                    && hurt > best_hurt
                    && hurt > 0
                {
                    return TurnPlan { steps: vec![step] };
                }
                // 2-point defensive/bridge/painter strokes or Bastion Dome when exposed or facing a gap.
                if let Some(plan) =
                    tactical_paint_or_defense(sim, info, self.seat, &me, best_hurt, max_slots)
                {
                    return plan;
                }
                // QA2 N6: no shot from here does better than passing (it parked in a pocket
                // and fired into its own cover every turn): move somewhere with a real shot,
                // or carve out of a close enclosure (e.g. enemy Bastion Dome) with a Drill spell.
                // The estimate here was wrong if the replay hurt no one: count it as nothing.
                let here = 0;
                if best.is_none_or(|(_, hurt)| hurt <= 0) {
                    if let Some(p) = reposition(sim, info, self.seat, &me, here, max_slots) {
                        if !matches!(p.steps.last(), Some(Step::EndTurn)) {
                            return p;
                        }
                        if let Some(escape) =
                            tactical_drill_escape(sim, info, self.seat, &me, max_slots)
                        {
                            return escape;
                        }
                        return p;
                    }
                    if let Some(escape) =
                        tactical_drill_escape(sim, info, self.seat, &me, max_slots)
                    {
                        return escape;
                    }
                }
                // Nowhere better to go: the best shot unless passing beats it.
                match best {
                    Some((c, _)) => Some(c),
                    None => tactical(sim, info, self.seat, &cands).map(|(c, _)| c),
                }
            }
        };
        match chosen {
            Some(c) => TurnPlan {
                steps: vec![Step::Cast {
                    slot: c.slot,
                    aim: c.aim,
                    power: c.power,
                    retreat: Retreat::Flee,
                    only_if_arrived: false,
                    allow_self_blast: true,
                }],
            },
            None => pass,
        }
    }
}

fn rand(info: &MatchInfo, sim: &Sim, me: &ArtificerView, stream: u8) -> u32 {
    sim::rng::rng(
        info.seed ^ 0xB07_B07,
        sim.turn().turn,
        u16::from(me.id.0),
        0,
        stream,
    )
}

fn enemies(sim: &Sim, me: &ArtificerView) -> Vec<ArtificerView> {
    sim.artificers()
        .into_iter()
        .filter(|w| w.alive && w.hp > 0 && w.team != me.team)
        .collect()
}

/// Estimated HP loss of `w` from a shot ending at `end`.
fn estimate(sim: &Sim, shot: &ShotParams, end: Option<PreviewImpact>, w: &ArtificerView) -> i32 {
    let mut dmg = 0;
    if let Some(PreviewImpact {
        hit: PreviewHit::Artificer(id),
        ..
    }) = end
        && id == w.id
    {
        dmg += i32::from(shot.damage);
    }
    if let (Some(at), Some(b)) = (
        landing(end),
        shot.blast
            .and_then(|b| sim.tables().blasts.get(usize::from(b))),
    ) {
        let reach = i32::from(shot.blast_radius.unwrap_or(b.radius).min(64)) + 12;
        let d = dist(w.pos.x - at.x, w.pos.y - at.y);
        if d < reach {
            dmg += (i32::from(b.damage) * (reach - d) + reach - 1) / reach;
        }
    }
    dmg.min(i32::from(w.hp))
}

/// Where a previewed shot takes effect (not when it leaves the map or is still flying).
fn landing(end: Option<PreviewImpact>) -> Option<sim::Px> {
    end.filter(|i| i.hit != PreviewHit::OutOfBounds)
        .map(|i| i.at)
}

/// Symmetric Tactical angle grid (tenths of a degree) keeping total previews per position within
/// [`TACTICAL_PREVIEW_BUDGET`] (`artificer-spec.md` §6): 46 angles for `<= 4` ready slots, thinned
/// evenly above 4 (`5 -> 36`, `6 -> 30`, `7 -> 26`).
fn tactical_angles(ready_slots: usize) -> Vec<i32> {
    let n = ready_slots.max(1);
    let max_angles = TACTICAL_PREVIEW_BUDGET / (n * TACTICAL_POWERS.len());
    let pairs = (max_angles / 2).clamp(1, TACTICAL_MAX_ANGLE_PAIRS);
    if pairs == 1 {
        return vec![450, 1350];
    }
    let denom = (pairs - 1) as i32; // <= 22
    (0..pairs as i32)
        .flat_map(|k| {
            let a = (880 * k) / denom;
            [a, 1800 - a]
        })
        .collect()
}

/// Every ready spell × a grid of angles and powers, scored by the heuristic.
fn candidates(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    kind: BotKind,
    max_slots: u8,
) -> Vec<Candidate> {
    let foes = enemies(sim, me);
    let Some(target) = foes
        .iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))
        .copied()
    else {
        return Vec::new();
    };
    let side = if target.pos.x >= me.pos.x { 1 } else { -1 };
    let mut pv = sim::ShotPreview::default();
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let mut ready: Vec<(u8, ShotParams)> = Vec::new();
    for slot in 0..max_slots.min(sim::SLOTS as u8) {
        if check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let Some((spell, _)) = book.slot(slot) else {
            continue;
        };
        if let Some(shot) = ShotParams::of_spell(sim.tables(), &spell.0) {
            ready.push((slot, shot));
        }
    }
    if ready.is_empty() {
        return Vec::new();
    }
    let all = sim.artificers();
    let (angles, powers): (Vec<i32>, &[u8]) = match kind {
        // Toward the nearest enemy only.
        BotKind::Easy => (
            (0..=17)
                .map(|k| if side > 0 { 50 * k } else { 1800 - 50 * k })
                .collect(),
            &[45, 60, 75, 90, 100],
        ),
        // Both sides, so a bank shot or an overhead lob can win; thinned evenly above 4 ready
        // slots to keep previews per position <= 1 104.
        BotKind::Tactical => (tactical_angles(ready.len()), &TACTICAL_POWERS),
    };
    let mut out = Vec::new();
    for (slot, shot) in ready {
        let slot_powers: &[u8] = if shot.kind == DeliveryKind::Drill {
            &[100]
        } else {
            powers
        };
        for &aim in &angles {
            for &power in slot_powers {
                let aim_a = angle_from_decideg(aim);
                if sim
                    .preview_shot(me.id, slot, aim_a, power, HORIZON, &mut pv)
                    .is_err()
                {
                    continue;
                }
                let end = pv.impact;
                let score = match kind {
                    BotKind::Easy => {
                        let at = match shot.kind {
                            DeliveryKind::Drill | DeliveryKind::Paint => pv.path.last().copied(),
                            _ => landing(end),
                        };
                        match at {
                            // Even an Easy bot does not aim at its own feet.
                            Some(at)
                                if shot.kind != DeliveryKind::Drill
                                    && dist(at.x - me.pos.x, at.y - me.pos.y) < SELF_CLEARANCE =>
                            {
                                i32::MIN / 4
                            }
                            Some(at) if shot.kind == DeliveryKind::Drill => {
                                let closest = pv
                                    .path
                                    .iter()
                                    .step_by(4)
                                    .map(|p| dist(p.x - target.pos.x, p.y - target.pos.y))
                                    .min()
                                    .unwrap_or_else(|| {
                                        dist(at.x - target.pos.x, at.y - target.pos.y)
                                    });
                                -closest
                            }
                            Some(at) => -dist(at.x - target.pos.x, at.y - target.pos.y),
                            None => i32::MIN / 2,
                        }
                    }
                    BotKind::Tactical if shot.kind == DeliveryKind::Drill => {
                        if pv.path.is_empty() {
                            i32::MIN / 2
                        } else {
                            let hit_r = i32::from(shot.width) / 2 + 8;
                            let far_end = pv.path.last().copied();
                            let fake_end = far_end.map(|at| PreviewImpact {
                                tick: 0,
                                at,
                                hit: PreviewHit::Terrain(sim::MatId::AIR),
                            });
                            let mut s = 0;
                            for w in all.iter().filter(|w| w.alive && w.hp > 0) {
                                let mut d = 0;
                                if w.id != me.id
                                    && pv
                                        .path
                                        .iter()
                                        .step_by(4)
                                        .any(|p| dist(p.x - w.pos.x, p.y - w.pos.y) <= hit_r)
                                {
                                    d += i32::from(shot.damage);
                                }
                                // Include trigger payload blast at the far end (e.g. obliteration_beam + tectonic_quake).
                                d += estimate(sim, &shot, fake_end, w);
                                d = d.min(i32::from(w.hp));
                                if w.id == me.id {
                                    s -= 2 * d;
                                } else if w.team == me.team {
                                    s -= 3 * d / 2;
                                } else {
                                    s += 10 * d / 9;
                                    if d >= i32::from(w.hp) {
                                        s += 40;
                                    }
                                }
                            }
                            let near = foes
                                .iter()
                                .filter_map(|w| {
                                    pv.path
                                        .iter()
                                        .step_by(6)
                                        .map(|p| dist(p.x - w.pos.x, p.y - w.pos.y))
                                        .min()
                                })
                                .min()
                                .unwrap_or(999);
                            s * 16 + (80 - near).max(0) / 4
                        }
                    }
                    BotKind::Tactical
                        if matches!(end, Some(PreviewImpact { hit: PreviewHit::Terrain(_), at, .. })
                            if dist(at.x - me.pos.x, at.y - me.pos.y) < MUZZLE_CLEARANCE) =>
                    {
                        i32::MIN / 4
                    }
                    BotKind::Tactical => {
                        let mut s = 0;
                        for w in all.iter().filter(|w| w.alive && w.hp > 0) {
                            let d = estimate(sim, &shot, end, w);
                            if w.id == me.id {
                                s -= 2 * d;
                            } else if w.team == me.team {
                                s -= 3 * d / 2;
                            } else {
                                s += 10 * d / 9;
                                if d >= i32::from(w.hp) {
                                    s += 40;
                                }
                            }
                        }
                        // Tie-break towards landing near an enemy across the whole map (payload
                        // arcs reach 140 px, homing 170 px, cluster fans spread 36°).
                        match landing(end) {
                            Some(at) => {
                                let near = foes
                                    .iter()
                                    .map(|w| dist(at.x - w.pos.x, at.y - w.pos.y))
                                    .min()
                                    .unwrap_or(999);
                                s * 128 + (512 - near).max(0) / 8
                            }
                            None => i32::MIN / 2,
                        }
                    }
                };
                out.push(Candidate {
                    slot,
                    aim,
                    power,
                    score,
                });
            }
        }
    }
    // Best first; ties by spell, angle, power for determinism.
    out.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(a.slot.cmp(&b.slot))
            .then(a.aim.cmp(&b.aim))
            .then(a.power.cmp(&b.power))
    });
    out
}

fn easy(sim: &Sim, info: &MatchInfo, me: &ArtificerView, cands: &[Candidate]) -> Option<Candidate> {
    let mut slots: Vec<u8> = cands
        .iter()
        .filter(|c| c.score > i32::MIN / 4)
        .map(|c| c.slot)
        .collect();
    slots.sort_unstable();
    slots.dedup();
    if slots.is_empty() {
        return None;
    }
    let slot = slots[(rand(info, sim, me, 1) as usize) % slots.len()];
    let best = cands.iter().find(|c| c.slot == slot)?;
    let n_aim = (rand(info, sim, me, 2) % 121) as i32 - 60; // ±6.0°
    let n_pow = (rand(info, sim, me, 3) % 25) as i32 - 12; // ±12 %
    Some(Candidate {
        aim: best.aim + n_aim,
        power: (i32::from(best.power) + n_pow).clamp(20, 100) as u8, // clamped
        ..*best
    })
}

/// Real outcome of running `step` now, replayed on a clone through the end of the turn:
/// `(score, enemy_hp_lost, self_safe)`.
fn verify_step(sim: &Sim, info: &MatchInfo, seat: SeatId, step: Step) -> (i32, i32, bool) {
    let mut s = sim.clone();
    let before = s.artificers();
    let me = s.turn().active_artificer;
    let turn = s.turn().turn;
    let mut ctl = Controller::new(seat);
    ctl.set_plan(&s, &TurnPlan { steps: vec![step] });
    let mut ev = Vec::new();
    let mut rejected = false;
    for _ in 0..VERIFY_TICKS {
        if s.turn().turn != turn {
            break;
        }
        let input = match s.needs() {
            Needs::Input(x) if x == seat => ctl.input(&s, info),
            Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        s.tick(input, &mut ev);
        ctl.observe(&ev);
        if ev
            .iter()
            .any(|e| matches!(e, sim::SimEvent::InputRejected { .. }))
        {
            rejected = true;
        }
        ev.clear();
    }
    let after = s.artificers();
    let my_team = before.iter().find(|w| Some(w.id) == me).map(|w| w.team);
    let mut score = 0;
    let mut dealt = 0;
    let mut self_ok = !rejected && ctl.reports().iter().all(|r| r.ok);
    for (b, a) in before.iter().zip(&after) {
        if !b.alive || b.hp == 0 {
            continue;
        }
        let lost = i32::from(b.hp) - i32::from(if a.alive { a.hp } else { 0 });
        let ko = !a.alive || a.hp == 0;
        if Some(b.id) == me {
            score -= 2 * lost + if ko { 200 } else { 0 };
            if ko || lost > 0 {
                self_ok = false;
            }
        } else if Some(b.team) == my_team {
            score -= 3 * lost / 2;
        } else {
            score += lost + if ko { 60 } else { 0 };
            dealt += lost;
        }
    }
    (score, dealt, self_ok)
}

/// Real outcome of casting `c` (or passing, for `None`) now, replayed on a clone through the end
/// of the turn: enemy HP lost (plus 60 per knockout) minus twice own HP lost (plus 200 for a
/// self-knockout) minus 1.5× ally HP lost.
/// Also returns the enemy HP lost alone.
fn verify(sim: &Sim, info: &MatchInfo, seat: SeatId, c: Option<&Candidate>) -> (i32, i32) {
    let step = match c {
        Some(c) => Step::Cast {
            slot: c.slot,
            aim: c.aim,
            power: c.power,
            retreat: Retreat::Flee,
            only_if_arrived: false,
            allow_self_blast: true,
        },
        None => Step::EndTurn,
    };
    let (score, dealt, _) = verify_step(sim, info, seat, step);
    (score, dealt)
}

/// Clamps `(x, y)` into `[0..w, 0..h]` as `(u16, u16)` for a 2-point [`Stroke`].
fn two_point_stroke(sim: &Sim, a: (i32, i32), b: (i32, i32)) -> Stroke {
    let (w, h) = sim.size();
    let max_x = i32::from(w.saturating_sub(1));
    let max_y = i32::from(h.saturating_sub(1));
    let p0 = (a.0.clamp(0, max_x) as u16, a.1.clamp(0, max_y) as u16);
    let p1 = (b.0.clamp(0, max_x) as u16, b.1.clamp(0, max_y) as u16);
    Stroke::from_slice(&[p0, p1]).unwrap_or(Stroke {
        n: 1,
        pts: [(0, 0); sim::STROKE_MAX_PTS],
    })
}

/// Offensive 2-point Paint strokes for slots with triggers or hazardous/explosive materials
/// (e.g. `runic_painter[Gunpowder] -> timed_fuse -> spark_bolt`, `world_brush[Acid]`).
fn tactical_offensive_paint(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    me: &ArtificerView,
    max_slots: u8,
) -> Option<(Step, i32)> {
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let (baseline, base_dealt) = verify(sim, info, seat, None);
    let mut best: Option<(i32, i32, Step)> = None;
    for slot in 0..max_slots.min(sim::SLOTS as u8) {
        if check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let Some((spell, _)) = book.slot(slot) else {
            continue;
        };
        let Some(shot) = ShotParams::of_spell(sim.tables(), &spell.0) else {
            continue;
        };
        if shot.kind != DeliveryKind::Paint {
            continue;
        }
        let offensive_mat = shot.material.is_some_and(|m| {
            dangerous(sim, m)
                || sim
                    .tables()
                    .mat(m)
                    .is_some_and(|p| p.tags.contains(sim::tables::MatTags::EXPLOSIVE))
        });
        if !shot.has_trigger && !offensive_mat {
            continue;
        }
        let d = dist(foe.pos.x - me.pos.x, foe.pos.y - me.pos.y);
        if d > i32::from(shot.range) + 60 {
            continue;
        }
        let side = if foe.pos.x >= me.pos.x { 1 } else { -1 };
        let stroke = two_point_stroke(
            sim,
            (me.pos.x + side * 14, me.pos.y),
            (foe.pos.x, foe.pos.y),
        );
        if check_cast_stroke(sim, info, me.id, slot, stroke).is_err() {
            continue;
        }
        let step = Step::CastStroke {
            slot,
            stroke,
            retreat: Retreat::Flee,
            only_if_arrived: false,
        };
        let (v, dealt, _) = verify_step(sim, info, seat, step);
        if v > baseline && dealt > base_dealt && best.is_none_or(|(bv, _, _)| v > bv) {
            best = Some((v, dealt - base_dealt, step));
        }
    }
    best.map(|(_, hurt, step)| (step, hurt))
}

/// 2-point defensive/bridge/painter strokes (`runic_painter`, `world_brush`) and `bastion_dome`
/// cover for Tactical bots when facing a gap or exposed without a strong offensive shot.
fn tactical_paint_or_defense(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    me: &ArtificerView,
    best_hurt: i32,
    max_slots: u8,
) -> Option<TurnPlan> {
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let toward = if foe.pos.x >= me.pos.x { 1 } else { -1 };

    let mut std_paint: Option<u8> = None;
    let mut ult_paint: Option<u8> = None;
    let mut dome_slot: Option<u8> = None;
    for slot in 0..max_slots.min(sim::SLOTS as u8) {
        if check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let Some((spell, ultimate)) = book.slot(slot) else {
            continue;
        };
        let Some(shot) = ShotParams::of_spell(sim.tables(), &spell.0) else {
            continue;
        };
        match shot.kind {
            DeliveryKind::Paint => {
                let solid = shot.material.is_some_and(|m| {
                    sim.tables()
                        .mat(m)
                        .is_some_and(|p| p.phase == sim::Phase::Solid)
                });
                if solid {
                    if ultimate {
                        ult_paint.get_or_insert(slot);
                    } else {
                        std_paint.get_or_insert(slot);
                    }
                }
            }
            DeliveryKind::Construct(ConstructShape::Dome) => {
                dome_slot.get_or_insert(slot);
            }
            _ => {}
        }
    }
    if std_paint.is_none() && ult_paint.is_none() && dome_slot.is_none() {
        return None;
    }

    let (baseline, _) = verify(sim, info, seat, None);

    // 1. Bridge across an immediate gap toward the enemy when no offensive shot hits.
    if best_hurt <= 0
        && me.grounded
        && let Some(slot) = std_paint.or(ult_paint)
    {
        let room = walk_room(sim, me, toward, 36);
        let gap_ahead = room < 20 && !blocks(sim, me.pos.x + toward * 24, me.pos.y + 12);
        if gap_ahead {
            let stroke = two_point_stroke(
                sim,
                (me.pos.x + toward * 12, me.pos.y + 10),
                (me.pos.x + toward * 92, me.pos.y + 10),
            );
            if check_cast_stroke(sim, info, me.id, slot, stroke).is_ok() {
                let step = Step::CastStroke {
                    slot,
                    stroke,
                    retreat: Retreat::Stay,
                    only_if_arrived: false,
                };
                let (v, _, safe) = verify_step(sim, info, seat, step);
                if safe && v >= baseline {
                    return Some(TurnPlan { steps: vec![step] });
                }
            }
        }
    }

    // 2. Exposed in open LOS to the enemy without a big offensive punish: paint a 2-point shield
    //    wall (Metal world_brush or Stone runic_painter) or drop a Bastion Dome.
    let exposed = line_of_sight(sim, me.pos, foe.pos).is_none();
    if !exposed {
        return None;
    }

    let try_wall = |slot: u8, top_dy: i32| -> Option<TurnPlan> {
        let wall_x = me.pos.x + toward * 24;
        let stroke = two_point_stroke(sim, (wall_x, me.pos.y + 10), (wall_x, me.pos.y - top_dy));
        if check_cast_stroke(sim, info, me.id, slot, stroke).is_err() {
            return None;
        }
        let step = Step::CastStroke {
            slot,
            stroke,
            retreat: Retreat::Stay,
            only_if_arrived: false,
        };
        let (v, _, safe) = verify_step(sim, info, seat, step);
        (safe && v >= baseline).then(|| TurnPlan { steps: vec![step] })
    };

    let try_dome = |slot: u8| -> Option<TurnPlan> {
        let aim = if toward > 0 { 650 } else { 1150 };
        let step = Step::Cast {
            slot,
            aim,
            power: 25,
            retreat: Retreat::Stay,
            only_if_arrived: false,
            allow_self_blast: true,
        };
        let (v, _, safe) = verify_step(sim, info, seat, step);
        (safe && v >= baseline).then(|| TurnPlan { steps: vec![step] })
    };

    if let Some(slot) = ult_paint
        && best_hurt < 20
        && let Some(plan) = try_wall(slot, 40)
    {
        return Some(plan);
    }
    if best_hurt < 12 {
        let prefer_dome = (sim.turn().turn / 2).is_multiple_of(2);
        if prefer_dome {
            if let Some(slot) = dome_slot
                && let Some(plan) = try_dome(slot)
            {
                return Some(plan);
            }
            if let Some(slot) = std_paint
                && let Some(plan) = try_wall(slot, 32)
            {
                return Some(plan);
            }
        } else {
            if let Some(slot) = std_paint
                && let Some(plan) = try_wall(slot, 32)
            {
                return Some(plan);
            }
            if let Some(slot) = dome_slot
                && let Some(plan) = try_dome(slot)
            {
                return Some(plan);
            }
        }
    }
    None
}

/// When boxed in by close terrain (e.g., sealed inside an enemy `Bastion Dome` or cave pocket)
/// with no damaging shot, carve a walkable exit toward the nearest enemy with a ready `Drill`
/// spell (`tunnel_drill`, `carving_lance`, `abyssal_drill`, `obliteration_beam`).
fn tactical_drill_escape(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    me: &ArtificerView,
    max_slots: u8,
) -> Option<TurnPlan> {
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let blocked_close = line_of_sight(sim, me.pos, foe.pos)
        .is_some_and(|(at, _)| dist(at.x - me.pos.x, at.y - me.pos.y) <= 48);
    let boxed_in = walk_room(sim, me, -1, 24) + walk_room(sim, me, 1, 24) < 16;
    if !blocked_close && !boxed_in {
        return None;
    }
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let mut drill_slot = None;
    for slot in 0..max_slots.min(sim::SLOTS as u8) {
        if check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let Some((spell, _)) = book.slot(slot) else {
            continue;
        };
        let Some(shot) = ShotParams::of_spell(sim.tables(), &spell.0) else {
            continue;
        };
        if shot.kind == DeliveryKind::Drill {
            drill_slot = Some(slot);
            break;
        }
    }
    let slot = drill_slot?;
    let (baseline, _) = verify(sim, info, seat, None);
    // Try angled escape corridors toward the enemy first, then steep/skylight angles to punch out
    // of a dome roof without igniting the floor underneath us; flee clear of any carved embers.
    let aims = if foe.pos.x >= me.pos.x {
        [350, 500, 150, 750, 1050, 1250]
    } else {
        [1450, 1300, 1650, 1050, 750, 550]
    };
    for aim in aims {
        let step = Step::Cast {
            slot,
            aim,
            power: 100,
            retreat: Retreat::Flee,
            only_if_arrived: false,
            allow_self_blast: true,
        };
        let (v, _, safe) = verify_step(sim, info, seat, step);
        if safe && v >= baseline {
            return Some(TurnPlan { steps: vec![step] });
        }
    }
    None
}

/// Tactical with no shot from here that beats passing: try spots up to [`REPOSITION_PX`] away
/// (walking first, then `move_to`, which hovers over steps and gaps), towards the nearest enemy
/// first, and cast from the first one whose best shot really beats passing there. A spot must
/// end on safe footing with room to walk (never a pocket: QA2 N6) and cost no HP. `None` when no
/// spot helps.
fn reposition(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    me: &ArtificerView,
    here: i32,
    max_slots: u8,
) -> Option<TurnPlan> {
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let toward = if foe.pos.x >= me.pos.x { 1 } else { -1 };
    let dir_of = |d: i32| {
        if d > 0 {
            crate::action::Dir::Right
        } else {
            crate::action::Dir::Left
        }
    };
    let mut moves = Vec::new();
    for dir in [toward, -toward] {
        let room = crate::world::walk_room(sim, me, dir, REPOSITION_PX);
        if room >= 16 {
            moves.push(Step::Walk {
                dir: dir_of(dir),
                px: room as u16, // ≤ REPOSITION_PX
            });
        }
    }
    for dx in MOVE_SPOTS {
        let x = me.pos.x + toward * dx;
        // The first surface at or below 40 px above us at that column.
        if let Some(y) = crate::world::stand_below(sim, x, me.pos.y - 40) {
            moves.push(Step::MoveTo {
                x,
                y,
                max_ticks: 240,
            });
        }
    }
    let cast = |c: &Candidate| Step::Cast {
        slot: c.slot,
        aim: c.aim,
        power: c.power,
        retreat: Retreat::Flee,
        only_if_arrived: true,
        allow_self_blast: true,
    };
    // No spot with a shot that beats passing: the spot whose best estimated shot beats the one
    // from here, so the bot does not repeat a shot that does nothing (QA2 N6).
    let mut fallback: Option<(i32, TurnPlan)> = None;
    // Failing that, the safe spot nearest the enemy: towards open ground and a line or arc.
    let mut nearer: Option<(i32, TurnPlan)> = None;
    let gap = dist(foe.pos.x - me.pos.x, foe.pos.y - me.pos.y);
    for mv in moves.into_iter().take(MAX_SPOTS) {
        let Some(r) = crate::control::rehearse(sim, info, seat, &[mv]) else {
            continue;
        };
        if r.reports.iter().any(|x| !x.ok) {
            continue;
        }
        let Some(there) = r
            .sim
            .turn()
            .active_artificer
            .and_then(|id| r.sim.artificers().into_iter().find(|w| w.id == id))
        else {
            continue;
        };
        let room = |d| crate::world::walk_room(&r.sim, &there, d, 16);
        let safe = there.alive
            && there.grounded
            && there.hp >= me.hp
            && there
                .standing_on
                .is_none_or(|m| !crate::world::dangerous(&r.sim, m))
            && room(-1) + room(1) >= 8;
        if !safe {
            continue;
        }
        let cands = candidates(&r.sim, info, &there, BotKind::Tactical, max_slots);
        let d = dist(foe.pos.x - there.pos.x, foe.pos.y - there.pos.y);
        let Some(top) = cands.first().filter(|c| c.score > 0) else {
            if d < gap && nearer.as_ref().is_none_or(|n| d < n.0) {
                nearer = Some((
                    d,
                    TurnPlan {
                        steps: vec![mv, Step::EndTurn],
                    },
                ));
            }
            continue;
        };
        let best = tactical(&r.sim, info, seat, &cands);
        if let Some((c, hurt)) = best
            && hurt > 0
        {
            return Some(TurnPlan {
                steps: vec![mv, cast(&c)],
            });
        }
        if top.score > here && fallback.as_ref().is_none_or(|f| top.score > f.0) {
            // Just the move: a cast that hurts no one, then a flee back, repeats forever.
            fallback = Some((
                top.score,
                TurnPlan {
                    steps: vec![mv, Step::EndTurn],
                },
            ));
        }
    }
    fallback.or(nearer).map(|f| f.1)
}

/// Selects up to [`SHORTLIST_MAX`] candidates to replay (`artificer-spec.md` §6):
/// every ready Ultimate's best shot is always kept, then the highest-scoring ready standard slots'
/// best shots, then the next best distinct shots overall.
fn shortlist_candidates(cands: &[Candidate]) -> Vec<Candidate> {
    let mut ult_best: Vec<Candidate> = Vec::new();
    let mut std_best: Vec<Candidate> = Vec::new();
    for slot in 0..sim::SLOTS as u8 {
        if let Some(c) = cands
            .iter()
            .find(|c| c.slot == slot && c.score > i32::MIN / 4)
        {
            if usize::from(slot) >= sim::STANDARD_SLOTS {
                ult_best.push(*c);
            } else {
                std_best.push(*c);
            }
        }
    }
    let rank = |a: &Candidate, b: &Candidate| {
        b.score
            .cmp(&a.score)
            .then(a.slot.cmp(&b.slot))
            .then(a.aim.cmp(&b.aim))
            .then(a.power.cmp(&b.power))
    };
    ult_best.sort_by(rank);
    std_best.sort_by(rank);

    let mut shortlist: Vec<Candidate> = Vec::with_capacity(SHORTLIST_MAX);
    for c in ult_best {
        if shortlist.len() >= SHORTLIST_MAX {
            break;
        }
        shortlist.push(c);
    }
    for c in std_best {
        if shortlist.len() >= SHORTLIST_MAX {
            break;
        }
        shortlist.push(c);
    }
    for c in cands {
        if shortlist.len() >= SHORTLIST_MAX {
            break;
        }
        if c.score <= i32::MIN / 4 {
            continue;
        }
        // Distinct enough from what is already on the list.
        if shortlist.iter().all(|s| {
            s.slot != c.slot || (s.aim - c.aim).abs() > 60 || s.power.abs_diff(c.power) > 10
        }) {
            shortlist.push(*c);
        }
    }
    // Keep deterministic score-first order for replay evaluation tie-breaking.
    shortlist.sort_by(rank);
    shortlist
}

/// The best shortlisted shot by its real outcome, and the enemy HP it takes that passing would
/// not; `None` when every shot leaves it worse off than passing.
fn tactical(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    cands: &[Candidate],
) -> Option<(Candidate, i32)> {
    // The best shot of every ready Ultimate plus the highest-scoring standard slots (the heuristic
    // cannot see trails, payloads, multi-copy fans or the material under the caster), then the
    // next best overall, up to six replays.
    let shortlist = shortlist_candidates(cands);
    // What the turn costs anyway (statuses ticking, terrain burning, sudden death): passing.
    let (baseline, base_dealt) = verify(sim, info, seat, None);
    let mut best: Option<(i32, i32, Candidate)> = None;
    for c in shortlist {
        let (v, dealt) = verify(sim, info, seat, Some(&c));
        if best.is_none_or(|(bv, _, _)| v > bv) {
            best = Some((v, dealt, c));
        }
    }
    match best {
        // Cast only when a shot strictly beats passing (a tied 0-damage wall shot in a pocket
        // would repeat identically every turn: QA2 N6).
        Some((v, dealt, c)) if v > baseline => Some((c, dealt - base_dealt)),
        _ => None,
    }
}

/// The artificer a bot plays this turn, if it is the bot's turn.
pub fn active_for(sim: &Sim, seat: SeatId) -> Option<ArtificerId> {
    let t = sim.turn();
    (t.active_seat == Some(seat))
        .then_some(t.active_artificer)
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tactical_angle_grid_stays_within_preview_budget() {
        // <= 4 ready slots keep the exact 46-angle baseline grid.
        let base: Vec<i32> = (0..=22).flat_map(|k| [40 * k, 1800 - 40 * k]).collect();
        for n in 1..=4 {
            assert_eq!(tactical_angles(n), base, "ready={n}");
        }
        // 5..=7 ready slots thin evenly and stay <= 1 104 previews per position.
        assert_eq!(tactical_angles(5).len(), 36);
        assert_eq!(tactical_angles(6).len(), 30);
        assert_eq!(tactical_angles(7).len(), 26);
        for n in 1..=sim::SLOTS {
            let a = tactical_angles(n);
            assert!(
                n * a.len() * TACTICAL_POWERS.len() <= TACTICAL_PREVIEW_BUDGET,
                "ready={n} angles={} exceeds budget",
                a.len()
            );
            assert!(a.iter().all(|&deg| (0..=1800).contains(&deg)));
        }
    }

    #[test]
    fn shortlist_always_keeps_ready_ultimates_and_ranks_standard_slots_by_score() {
        // All 7 slots ready; standard slots outscore both Ultimates on the single-copy heuristic.
        let mut cands = vec![
            Candidate {
                slot: 0,
                aim: 200,
                power: 80,
                score: 500,
            },
            Candidate {
                slot: 1,
                aim: 200,
                power: 80,
                score: 400,
            },
            Candidate {
                slot: 2,
                aim: 200,
                power: 80,
                score: 100,
            }, // lowest standard -> dropped
            Candidate {
                slot: 3,
                aim: 200,
                power: 80,
                score: 300,
            },
            Candidate {
                slot: 4,
                aim: 200,
                power: 80,
                score: 200,
            },
            Candidate {
                slot: 5,
                aim: 200,
                power: 80,
                score: 50,
            }, // U1: kept despite low score
            Candidate {
                slot: 6,
                aim: 200,
                power: 80,
                score: 10,
            }, // U2: kept despite low score
        ];
        cands.sort_by(|a, b| b.score.cmp(&a.score).then(a.slot.cmp(&b.slot)));
        let list = shortlist_candidates(&cands);
        assert_eq!(list.len(), SHORTLIST_MAX);
        let slots: Vec<u8> = list.iter().map(|c| c.slot).collect();
        assert!(slots.contains(&5), "U1 must be shortlisted: {slots:?}");
        assert!(slots.contains(&6), "U2 must be shortlisted: {slots:?}");
        assert!(
            !slots.contains(&2),
            "lowest-scoring standard slot 2 should be the one dropped: {slots:?}"
        );
    }

    /// SB-2 (`artificer-spec.md` §6):
    /// 1. Slot-count scaling (apples-to-apples spell complexity, 4 ready slots vs 7 ready slots):
    ///    angle thinning + 6-shot shortlist keeps 7-slot `plan()` within the 4-slot baseline.
    /// 2. Shipped 5+2 books (Ignis, Volta, Vial): preview-grid search (`candidates`) stays within
    ///    budget across all 7 slots, and full `plan()` latency with real Ultimates is reported.
    #[test]
    fn tactical_seven_slot_plan_time_stays_within_four_slot_baseline() {
        use std::sync::Arc;
        use std::time::Instant;

        let set = content::load(&content::builtin::files()).expect("content");
        let tables = Arc::new(content::compile(&set).expect("compile"));
        let books = content::spellbooks(&set, &tables).expect("books");
        let levels = content::builtin::levels().expect("levels");

        let round2_sim = |level: &content::LevelData, book: &sim::Spellbook, seed: u64| {
            let seats = [
                content::LocalSeat {
                    team: sim::TeamId(0),
                    spellbook: book.clone(),
                    skin: None,
                },
                content::LocalSeat {
                    team: sim::TeamId(1),
                    spellbook: book.clone(),
                    skin: None,
                },
            ];
            let (start, blobs) =
                content::local_start(seed, sim::MatchConfig::duel(), level, &seats).expect("start");
            let init = content::resolve(&start, &blobs, &tables).expect("resolve");
            let mut sim = Sim::new(tables.clone(), &init).expect("sim");
            let info = MatchInfo::from_init(&init);
            let mut ev = Vec::new();
            while sim.turn().phase != sim::TurnPhase::Action {
                sim.tick(TickInput::default(), &mut ev);
                ev.clear();
            }
            for _ in 0..2 {
                let turn = sim.turn().turn;
                while sim.turn().turn == turn {
                    let input = match sim.needs() {
                        Needs::Input(_) if sim.turn().phase == sim::TurnPhase::Action => {
                            TickInput {
                                act: Some(sim::Act::EndTurn),
                                ..Default::default()
                            }
                        }
                        _ => TickInput::default(),
                    };
                    sim.tick(input, &mut ev);
                    ev.clear();
                }
                while sim.turn().phase != sim::TurnPhase::Action {
                    sim.tick(TickInput::default(), &mut ev);
                    ev.clear();
                }
            }
            (sim, info)
        };

        // 1. Apples-to-apples slot-count scaling: slots 4..7 mirror the same spell complexity as
        //    slots 0..4, isolating 4-slot -> 7-slot scaling from Ultimate CA replay cost.
        let ignis = books
            .iter()
            .find(|b| b.name.eq_ignore_ascii_case("Ignis"))
            .expect("Ignis");
        let parity_book = sim::Spellbook {
            name: "Parity7".into(),
            spells: [
                ignis.spells[0].clone(),
                ignis.spells[1].clone(),
                ignis.spells[2].clone(),
                ignis.spells[3].clone(),
                ignis.spells[0].clone(),
            ],
            ultimates: [ignis.spells[1].clone(), ignis.spells[3].clone()],
            swift: ignis.swift,
        };
        sim::validate_spellbook(&tables, &parity_book).expect("parity book valid");

        let mut parity_4_us = 0u128;
        let mut parity_7_us = 0u128;
        let mut parity_n = 0u32;
        for (_, level) in levels
            .iter()
            .filter(|(id, _)| matches!(*id, "drowned_apothecary" | "gallows_bridges"))
        {
            for seed in 1..=6u64 {
                let (sim, info) = round2_sim(level, &parity_book, seed);
                let seat = sim.turn().active_seat.expect("seat");
                let bot = Bot::new(BotKind::Tactical, seat);
                let t0 = Instant::now();
                let p4 = bot.plan_slots(&sim, &info, 4);
                parity_4_us += t0.elapsed().as_micros();
                let t1 = Instant::now();
                let p7 = bot.plan_slots(&sim, &info, sim::SLOTS as u8);
                parity_7_us += t1.elapsed().as_micros();
                assert!(!p4.steps.is_empty() && !p7.steps.is_empty());
                parity_n += 1;
            }
        }
        let parity_ratio = parity_7_us as f64 / parity_4_us.max(1) as f64;
        eprintln!(
            "Tactical slot-count scaling ({parity_n} parity states, same spell mix): \
             4-slot total {} ms (mean {:.1} ms), 7-slot total {} ms (mean {:.1} ms), ratio {:.3}x",
            parity_4_us / 1000,
            parity_4_us as f64 / f64::from(parity_n) / 1000.0,
            parity_7_us / 1000,
            parity_7_us as f64 / f64::from(parity_n) / 1000.0,
            parity_ratio
        );
        assert!(
            parity_ratio <= 1.20,
            "7-slot Tactical scaling regressed vs 4-slot baseline: {parity_ratio:.3}x \
             ({parity_7_us} us vs {parity_4_us} us)"
        );

        // 2. Real shipped 5+2 books: preview-grid budget stays flat across all 7 slots; report
        //    full plan latency (including 240-cell / 5-copy Ultimate CA replays).
        let mut cand_4_us = 0u128;
        let mut cand_7_us = 0u128;
        let mut shipped_7_us = 0u128;
        let mut shipped_n = 0u32;
        for (map_id, level) in levels
            .iter()
            .filter(|(id, _)| matches!(*id, "drowned_apothecary" | "gallows_bridges"))
        {
            for book in &books {
                for seed in 1..=2u64 {
                    let (sim, info) = round2_sim(level, book, seed);
                    let seat = sim.turn().active_seat.expect("seat");
                    let me = sim.turn().active_artificer.expect("me");
                    let me_view = sim.artificers().into_iter().find(|w| w.id == me).unwrap();
                    assert_eq!(
                        me_view.cooldowns.iter().filter(|&&cd| cd == 0).count(),
                        sim::SLOTS,
                        "{map_id} {} seed {seed}",
                        book.name
                    );
                    // Min of 5 interleaved runs per state: wall-clock ratios of a few ms are
                    // otherwise at the mercy of a loaded machine (1.39x seen under a parallel
                    // nextest run vs 1.04x alone).
                    let (mut best4, mut best7) = (u128::MAX, u128::MAX);
                    let (mut c4, mut c7) = (Vec::new(), Vec::new());
                    for _ in 0..5 {
                        let tc4 = Instant::now();
                        c4 = candidates(&sim, &info, &me_view, BotKind::Tactical, 4);
                        best4 = best4.min(tc4.elapsed().as_micros());
                        let tc7 = Instant::now();
                        c7 = candidates(&sim, &info, &me_view, BotKind::Tactical, sim::SLOTS as u8);
                        best7 = best7.min(tc7.elapsed().as_micros());
                    }
                    cand_4_us += best4;
                    cand_7_us += best7;
                    let bot = Bot::new(BotKind::Tactical, seat);
                    let tp7 = Instant::now();
                    let p7 = bot.plan(&sim, &info);
                    shipped_7_us += tp7.elapsed().as_micros();
                    assert!(!c4.is_empty() && !c7.is_empty() && !p7.steps.is_empty());
                    shipped_n += 1;
                }
            }
        }
        let cand_ratio = cand_7_us as f64 / cand_4_us.max(1) as f64;
        eprintln!(
            "Tactical shipped 5+2 books ({shipped_n} states): preview grid 4-slot {:.1} ms vs \
             7-slot {:.1} ms (ratio {:.3}x); full 7-slot plan mean {:.1} ms",
            cand_4_us as f64 / f64::from(shipped_n) / 1000.0,
            cand_7_us as f64 / f64::from(shipped_n) / 1000.0,
            cand_ratio,
            shipped_7_us as f64 / f64::from(shipped_n) / 1000.0
        );
        assert!(
            cand_ratio <= 1.25,
            "shipped 5+2 preview-grid time grew too much: {cand_ratio:.3}x"
        );
    }
}

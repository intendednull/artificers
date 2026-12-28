//! Heuristic bots (UA §3.4 `Easy Bot` / `Tactical Bot`). Each returns a [`TurnPlan`] at the start
//! of its `Action` phase, which a [`crate::Controller`] then runs like any agent's plan, so bots use
//! the one input path (tech §5.1). Deterministic given the match seed: all noise comes from
//! `sim::rng::rng(seed, turn, artificer, ..)`.
//!
//! - **Easy:** a random ready spell across all seven slots, the angle/power whose previewed impact
//!   (`Sim::preview_shot`) lands closest to the nearest enemy but not within 40 px of itself, then
//!   an error that mostly throws long. On about half of the turns it drops a spell that cannot get
//!   near for one that can, and with none it sometimes walks closer first. On most turns it plays
//!   the shot forward and swaps a spell that would hurt it, then keeps moving out of harm
//!   (`footwork`). Now and then it wastes a turn, and more often when it is well ahead.
//! - **Tactical (`Bot-Terrain-1`):** terrain-first, chain-reaction-aware planner:
//!   - Precomputes battlefield terrain & elemental intel once per position: enemy bridge/ledge
//!     undercut vulnerability (abyss, lava, acid, oil, water, deep drops), nearby reactive clusters
//!     (gunpowder, oil, toxic gas, brimstone, slime, conductive water/metal), enemy stains, and
//!     rising Lava Tide.
//!   - Scores every ready spell across an angle/power grid (strictly within the 1 104 preview budget
//!     per position; instant deliveries `Arc`/`Drill`/`Brush` sample 360° + targeted bearings at 1
//!     power, while ballistic slots blend the symmetric arc grid with downward/undercut/reactive
//!     bearings) by direct/blast damage PLUS undercut carving/burning/acid, elemental ignition,
//!     conductive shock, knockback hazard-dunk, and setup/combo bonuses.
//!   - Replays up to six shortlisted shots (prioritizing the best shot per ready Ultimate,
//!     then other spells) on a cloned sim through the end of the turn, scoring real HP loss, KOs,
//!     terrain drops, newly applied statuses/hazards, and caster self-preservation.
//!   - Uses Swift utilities (`cleanse_splash`, `gust_wave`, `blink_step`, `vine_grapple`,
//!     `bridge_wood`/`bridge_ice`) and proactive escape/repositioning when in danger (burning wood,
//!     acid, lava tide, thin overhangs) or pocketed.
//!   - Without a shot worth it: leaves a spell that waits where its rival is or will pass (`traps`),
//!     else goes the shortest way there, around walls or through them (`route`).

use sim::tables::{ConstructShape, DeliveryKind, StatusKind, UtilityKind, UtilityProps};
use sim::{
    ArtificerId, ArtificerView, Needs, PreviewHit, PreviewImpact, Px, SeatId, Sim, Stroke,
    TickInput,
};

use crate::action::{Dir, Retreat, Step, TurnPlan, check_cast, check_cast_stroke, check_swift};
use crate::aim::{ShotParams, is_ultimate};
use crate::footwork::Care;
use crate::terrain::{
    BookCapabilities, GAS_DENSE_BRINE, GAS_DENSE_FLAME, MaterialRoles, SpellProfile, TacticalIntel,
    analyze_footing, angle_diff, angles_for_slot, build_intel, candidate_terrain_bonus,
    dense_gas_hazard_at, gas_at_artificer, lava_tide_y, nearby_liquid_hazard, nearest_igniter_near,
    path_passes_near, self_in_urgent_danger, volatile_cells_near,
};
use crate::think::{Notes, breathe, finish};
use crate::world::{self, Danger, blocks, dist, line_of_sight, walk_room};
use crate::{Controller, MatchInfo, angle_from_decideg, decideg_from_angle};

mod route;
mod traps;

/// Preview horizon for bots: 5 s of flight.
const HORIZON: u16 = 300;
/// Easy rejects shots landing closer than this to itself.
const SELF_CLEARANCE: i32 = 40;
/// Turns in a hundred on which Easy does not mind its own blast, or its feet.
const EASY_CARELESS_PCT: u32 = 12;
const EASY_CLUMSY_PCT: u32 = 15;
/// Spells Easy thinks through before it settles for the least painful, one turn replay each.
const EASY_SECOND_THOUGHTS: usize = 3;
/// How far ahead it thinks about one spell, and about all of them together, in ticks. A cloud
/// takes about three seconds to do its worst. The bot plans within one frame of the browser, so the
/// second figure is also what a plan may cost.
const EASY_FORESIGHT: u32 = 180;
const EASY_PATIENCE: u32 = 270;
/// Health it will lose to its own spell without a second thought.
const EASY_SHRUG: i32 = 4;
/// Room it leaves beside a blast it does mind: its aim is off by up to 6 degrees.
const EASY_MARGIN: i32 = 24;
/// Turns in a hundred on which Easy overcooks its throw, and by how many pixels.
const EASY_WILD_PCT: u32 = 50;
const EASY_WILD_PX: (i32, i32) = (45, 110);
/// Its usual error is this many times smaller on those.
const EASY_WILD_STEADY: i32 = 5;
/// Turns in a hundred that Easy wastes, by wandering off or lobbing something at nobody.
const EASY_IDLE_PCT: u32 = 12;
/// With this much more health than every rival, it shows off instead: more of its turns are wasted.
const EASY_AHEAD: u16 = 25;
const EASY_AHEAD_IDLE_PCT: u32 = 50;
/// Easy's error, in tenths of a degree and points of power. It mostly throws long, so a miss
/// flies past the rival instead of landing at its own feet, and now and then it is dead on.
const EASY_AIM_LONG: u32 = 100;
const EASY_AIM_SHORT: u32 = 40;
const EASY_POWER_LONG: u32 = 20;
const EASY_POWER_SHORT: u32 = 6;
/// An aim that ends this close to its rival, in pixels, is one Easy calls a shot.
const EASY_NEAR: i32 = 60;
/// Turns in a hundred on which Easy drops a spell that cannot get near for one that can.
const EASY_SWITCH_PCT: u32 = 30;
/// Turns in a hundred on which, with nothing that gets near, it walks closer first, and how far.
const EASY_CLOSER_PCT: u32 = 30;
const EASY_CLOSER_PX: i32 = 96;
/// Ticks between Easy's looks around after a cast: a third of a second.
const EASY_REACTION: u8 = 20;
/// Ticks a verification replay may run before giving up (a turn is ~1 700 at most).
const VERIFY_TICKS: u32 = 2_400;
/// Tactical discards shots that hit terrain this close to where they leave (point-blank into
/// a wall: wasted, and often self-damage).
const MUZZLE_CLEARANCE: i32 = 24;
/// How far Tactical steps aside or back to look for a shot when none from where it stands beats
/// passing, and how far it goes towards its rival. A turn has time for more, but the search from
/// there would still be the same size.
const REPOSITION_PX: i32 = 48;
const APPROACH_PX: i32 = 160;
/// Time for one such move, in ticks: a third of a turn's.
const APPROACH_TICKS: u16 = 400;
const LAND_TICKS: u16 = 30;
/// Health such a move may cost: a puff of steam is no reason to stand still.
const APPROACH_CHIP: u16 = 8;
/// On a way around walls it puts up with a worse place to stop if that is so much closer.
const WAY_STEP_PX: i32 = 24;
/// It stops this far short of its rival.
const ARMS_LENGTH_PX: i32 = 60;
/// `move_to` spots Tactical tries (px towards the nearest enemy), after walking.
const MOVE_SPOTS: [i32; 5] = [160, 96, 128, 48, 64];
/// Spots tried per turn at most (each costs up to four turn replays).
const MAX_SPOTS: usize = 2;
/// Moves rehearsed for them at most: many end in a fire or against a wall.
const MAX_MOVES: usize = 4;
/// Tactical looks for cover before anything else with no more health than this.
const LOW_HP: u16 = 55;
/// It builds no cover against a rival further away than this.
const WALL_GAP: i32 = 300;
/// Breaking out of an enclosure: how far around it looks, spells tried, and health it may cost.
const WAY_OUT_PX: i32 = 72;
const BREAK_OUT_TOOLS: usize = 2;
const BREAK_OUT_HURT: i32 = 12;
const BREAK_OUT_HEAVY: i32 = 40;
/// Enough if it costs nothing.
const BREAK_OUT_CHIP: i32 = 2;
/// The least room one such spell must make. Thick walls take several.
const BREAK_OUT_GAIN: i32 = 6;
/// Maximum `Sim::preview_shot` calls per position for Tactical (`4 * 46 * 6 = 1 104`,
/// `artificer-spec.md` §6).
const TACTICAL_PREVIEW_BUDGET: usize = 1_104;
/// Power fractions (%) sampled per angle by Tactical for ballistic deliveries.
const TACTICAL_POWERS: [u8; 6] = [35, 50, 65, 80, 90, 100];
/// Instant deliveries (`Arc`, `Drill`, `Brush`) ignore power, so one power suffices.
const INSTANT_POWERS: [u8; 1] = [100];
/// Half-grid angle count for `<= 4` ready slots (`23 * 2 = 46` angles, 4° step across `0..=88°`).
const TACTICAL_MAX_ANGLE_PAIRS: usize = 23;
/// Maximum verification replays per position (`artificer-spec.md` §6).
const SHORTLIST_MAX: usize = 6;
/// How many of them it replays from a place it has yet to walk to.
const SPOT_SHOTS: usize = 3;
/// Spells on that list whatever the others score.
const SHORTLIST_SPELLS: usize = 3;
/// Minimum non-damage tactical advantage (e.g. Oiled/Burning/Corroding/Hot-danger/drop) that
/// justifies firing a setup or undercut cast instead of repositioning.
const MIN_SETUP_GAIN: i32 = 70;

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
    /// Tenths of a degree (`0..3600`).
    aim: i32,
    power: u8,
    /// Heuristic score (higher is better).
    score: i32,
    /// Where it comes down, as far as the preview sees (Tactical only).
    at: Option<Px>,
}

/// Verified end-of-turn outcome of a candidate plan replayed on a cloned sim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VerifyOutcome {
    score: i32,
    /// Real enemy HP lost.
    dealt: i32,
    /// Real caster HP lost.
    self_hurt: i32,
    /// Real non-HP terrain/status advantage gained against enemies.
    tactical_gain: i32,
    /// True if all steps succeeded with zero sim rejections.
    clean: bool,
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
        finish(self.think_slots(sim, info, max_slots, &Notes::default()))
    }

    /// [`Bot::plan`] in pieces. `notes` holds the best plans so far, for a caller that cannot wait.
    pub(crate) async fn think(&self, sim: &Sim, info: &MatchInfo, notes: &Notes) -> TurnPlan {
        self.think_slots(sim, info, sim::SLOTS as u8, notes).await
    }

    async fn think_slots(
        &self,
        sim: &Sim,
        info: &MatchInfo,
        max_slots: u8,
        notes: &Notes,
    ) -> TurnPlan {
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
        match self.kind {
            BotKind::Easy => {
                if let Some(steps) = easy_idle(sim, info, &me, max_slots).await {
                    return TurnPlan { steps };
                }
                let cands = candidates(sim, info, &me, BotKind::Easy, max_slots, notes).await;
                if !cands.iter().any(comes_near)
                    && let Some(steps) = easy_closer(sim, info, &me, max_slots, notes).await
                {
                    return TurnPlan { steps };
                }
                match easy(sim, info, &me, &cands).await {
                    Some(c) => TurnPlan {
                        steps: vec![easy_cast(sim, info, &me, &c)],
                    },
                    None => pass,
                }
            }
            BotKind::Tactical => self.plan_tactical(sim, info, &me, max_slots, notes).await,
        }
    }

    async fn plan_tactical(
        &self,
        sim: &Sim,
        info: &MatchInfo,
        me: &ArtificerView,
        max_slots: u8,
        notes: &Notes,
    ) -> TurnPlan {
        let roles = MaterialRoles::from_tables(sim.tables());
        let mut prefix: Vec<Step> = Vec::new();
        let mut cur_sim = sim.clone();
        let mut cur_me = *me;

        // A falling shelf still moves during aim. Rehearse the escape
        // first and plan the cast from the new position.
        if let Some((dir, px)) = world::fall_exit(sim, me) {
            let walk = Step::Walk {
                dir: if dir < 0 { Dir::Left } else { Dir::Right },
                px,
            };
            if let Some(r) = crate::control::rehearse_slowly(sim, info, self.seat, &[walk]).await
                && r.reports.len() == 1
                && r.reports[0].ok
                && let Some(after) = active_view(&r.sim)
                && after.alive
                && after.hp >= me.hp
                && after.grounded
            {
                prefix.push(walk);
                cur_sim = r.sim;
                cur_me = after;
            }
        }

        // 1. Immediate self-cleanse when coated in Burning, Corroding, Slimed, or endangered Oiled.
        if let Some(cleanse) = maybe_cleanse(&cur_sim, info, &roles, &cur_me)
            && let Some(r) =
                crate::control::rehearse_slowly(&cur_sim, info, self.seat, &[cleanse]).await
            && r.reports.len() == 1
            && r.reports[0].ok
            && let Some(after_me) = active_view(&r.sim)
            && after_me.alive
        {
            prefix.push(cleanse);
            cur_sim = r.sim;
            cur_me = after_me;
        }

        notes.start_with(&prefix);
        let with_prefix = |tail: Vec<Step>| -> TurnPlan {
            let mut steps = prefix.clone();
            steps.extend(tail);
            TurnPlan { steps }
        };

        // 2. Self-preservation escape when standing on hot terrain, burning wood, razor overhang,
        //    or threatened by rising Lava Tide.
        if self_in_urgent_danger(&cur_sim, info, &roles, &cur_me)
            && let Some(escaped) = escape_danger(
                &cur_sim,
                info,
                self.seat,
                &roles,
                &cur_me,
                prefix.is_empty(),
                max_slots,
                notes,
            )
            .await
        {
            return with_prefix(escaped);
        }

        // 3. Evaluate all non-Paint shots AND freehand offensive/reactive Paint strokes (`CastStroke`)
        //    from the current position on the same verified end-of-turn score scale.
        let cands = candidates(&cur_sim, info, &cur_me, BotKind::Tactical, max_slots, notes).await;
        let (best_cast, baseline) = if cands.first().is_some_and(|c| c.score > 0) {
            tactical(
                &cur_sim,
                info,
                self.seat,
                &roles,
                &cur_me,
                &cands,
                SHORTLIST_MAX,
                notes,
            )
            .await
        } else {
            let base = verify_plan(&cur_sim, info, self.seat, &roles, &[Step::EndTurn], None).await;
            (None, base)
        };
        let best_paint = tactical_offensive_paint(
            &cur_sim, info, self.seat, &roles, &cur_me, baseline, max_slots, notes,
        )
        .await;
        let best_step_and_out: Option<(Step, VerifyOutcome)> = match (best_cast, best_paint) {
            (Some((c, retreat, co)), Some((pstep, po))) => {
                if po.score > co.score {
                    Some((pstep, po))
                } else {
                    Some((
                        Step::Cast {
                            slot: c.slot,
                            aim: c.aim,
                            power: c.power,
                            retreat,
                            only_if_arrived: false,
                            allow_self_blast: true,
                        },
                        co,
                    ))
                }
            }
            (Some((c, retreat, co)), None) => Some((
                Step::Cast {
                    slot: c.slot,
                    aim: c.aim,
                    power: c.power,
                    retreat,
                    only_if_arrived: false,
                    allow_self_blast: true,
                },
                co,
            )),
            (None, Some((pstep, po))) => Some((pstep, po)),
            (None, None) => None,
        };

        // 4. Offensive / gas-clearing Gust Wave check when an enemy is within cone reach or
        //    caster is choking in gas.
        if prefix.is_empty()
            && let Some(gust_plan) = maybe_gust(
                &cur_sim,
                info,
                self.seat,
                &roles,
                &cur_me,
                best_cast.as_ref(),
                baseline,
            )
            .await
        {
            return gust_plan;
        }

        // 5. No shot or stroke from here does anything: go where one does, or closer, or break out
        //    (QA2 N6). A wall comes first only for a player who is nearly out.
        let best_out = best_step_and_out.map(|(_, o)| o);
        let best_slot = best_step_and_out.and_then(|(s, _)| match s {
            Step::Cast { slot, .. } | Step::CastStroke { slot, .. } => Some(slot),
            _ => None,
        });
        let best_effective =
            best_out.is_some_and(|o| o.dealt > 0 || o.tactical_gain >= MIN_SETUP_GAIN);
        let here_score = cands.first().map_or(0, |c| c.score);
        let route = if best_effective {
            None
        } else {
            route::Route::to_rivals(&cur_sim, info, &roles, &cur_me)
                .await
                .filter(|r| r.leads_on(cur_me.pos))
        };
        if !best_effective
            && let Some(steps) =
                traps::set_trap(&cur_sim, info, self.seat, &roles, &cur_me, &cands, baseline).await
        {
            return with_prefix(steps);
        }
        // Nowhere to go but through rock: dig before pacing up and down in the pocket.
        let shut_in = route.as_ref().is_some_and(|r| {
            r.rock_ahead(cur_me.pos, WAY_OUT_PX).is_some() && r.walks(&cur_sim, &cur_me).is_empty()
        });
        if shut_in
            && let Some(steps) = break_out(
                &cur_sim,
                info,
                self.seat,
                &roles,
                &cur_me,
                baseline,
                max_slots,
                route.as_ref(),
            )
            .await
        {
            return with_prefix(steps);
        }
        if !best_effective && cur_me.hp > LOW_HP {
            if let Some(moved) = reposition(
                &cur_sim,
                info,
                self.seat,
                &roles,
                &cur_me,
                prefix.is_empty(),
                here_score,
                max_slots,
                route.as_ref(),
            )
            .await
            {
                // On its way without a shot, and in plain sight: a heap in between first.
                let shoots = |s: &Step| matches!(s, Step::Cast { .. } | Step::CastStroke { .. });
                if !moved.iter().any(shoots)
                    && let Some(steps) = traps::take_cover(
                        &cur_sim, info, self.seat, &roles, &cur_me, &cands, baseline,
                    )
                    .await
                {
                    return with_prefix(steps);
                }
                return with_prefix(moved);
            }
            if let Some(steps) = break_out(
                &cur_sim,
                info,
                self.seat,
                &roles,
                &cur_me,
                baseline,
                max_slots,
                route.as_ref(),
            )
            .await
            {
                return with_prefix(steps);
            }
        }

        // 6. Terrain-Flux `CastStroke` bridges, hazard dams, bastion shield walls, `Bastion Dome`,
        //    or `Runic Bridge` when facing a gap/hazard or exposed without a strong punish.
        if let Some(def_steps) = tactical_paint_or_defense(
            &cur_sim, info, self.seat, &roles, &cur_me, best_out, best_slot, baseline, max_slots,
        )
        .await
        {
            return with_prefix(def_steps);
        }
        if !best_effective
            && let Some(steps) =
                traps::take_cover(&cur_sim, info, self.seat, &roles, &cur_me, &cands, baseline)
                    .await
        {
            return with_prefix(steps);
        }
        if !best_effective && cur_me.hp <= LOW_HP {
            if let Some(moved) = reposition(
                &cur_sim,
                info,
                self.seat,
                &roles,
                &cur_me,
                prefix.is_empty(),
                here_score,
                max_slots,
                route.as_ref(),
            )
            .await
            {
                return with_prefix(moved);
            }
            if let Some(steps) = break_out(
                &cur_sim,
                info,
                self.seat,
                &roles,
                &cur_me,
                baseline,
                max_slots,
                route.as_ref(),
            )
            .await
            {
                return with_prefix(steps);
            }
        }

        // 7. Emit the best verified shot or stroke, or pass if passing scores better.
        if let Some((step, _)) = best_step_and_out {
            return with_prefix(vec![step]);
        }
        with_prefix(vec![Step::EndTurn])
    }
}

fn active_view(sim: &Sim) -> Option<ArtificerView> {
    let id = sim.turn().active_artificer?;
    sim.artificers().into_iter().find(|w| w.id == id)
}

fn swift_utility<'a>(
    sim: &'a Sim,
    info: &'a MatchInfo,
    me: &ArtificerView,
) -> Option<&'a UtilityProps> {
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    sim.tables().utilities.get(usize::from(book.swift.0))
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
fn estimate(
    sim: &Sim,
    me_id: ArtificerId,
    shot: &ShotParams,
    end: Option<PreviewImpact>,
    path: &[Px],
    w: &ArtificerView,
) -> i32 {
    let mut dmg = 0;
    if let Some(PreviewImpact {
        hit: PreviewHit::Artificer(id),
        ..
    }) = end
        && id == w.id
    {
        dmg += i32::from(shot.damage);
    } else if shot.kind == DeliveryKind::Drill && w.id != me_id {
        let hit_r = (i32::from(shot.width) / 2 + 8).max(9);
        if path_passes_near(path, w.pos, hit_r) {
            dmg += i32::from(shot.damage);
        }
    }
    // Include trigger payload / airburst / fuse blasts (e.g. obliteration_beam + tectonic_quake,
    // singularity_collapse + short_fuse).
    let blast_at = effective_landing(shot, end, path);
    if let (Some(at), Some(b)) = (
        blast_at,
        shot.blast
            .and_then(|b| sim.tables().blasts.get(usize::from(b))),
    ) {
        let share = i32::from(shot.blast_share.max(1));
        let reach = i32::from(shot.blast_radius.unwrap_or(b.radius).min(88)) + 12 / share;
        let d = dist(w.pos.x - at.x, w.pos.y - at.y);
        if d < reach {
            dmg += (i32::from(b.damage) / share * (reach - d) + reach - 1) / reach;
        }
    }
    dmg.min(i32::from(w.hp))
}

/// Where a previewed shot takes effect (not when it leaves the map or is still flying).
fn landing(end: Option<PreviewImpact>) -> Option<Px> {
    end.filter(|i| i.hit != PreviewHit::OutOfBounds)
        .map(|i| i.at)
}

/// Effective target point for scoring: `landing(end)`, falling back to `path.last()` for instant
/// deliveries (`Drill`, `Arc`, `Brush`, `Construct(Bridge)`) and mid-air fuse/apex trigger
/// detonations (`Timer` / `Apex`, which return `end = None` before `HORIZON`).
fn effective_landing(shot: &ShotParams, end: Option<PreviewImpact>, path: &[Px]) -> Option<Px> {
    if matches!(
        end,
        Some(PreviewImpact {
            hit: PreviewHit::OutOfBounds,
            ..
        })
    ) {
        return None;
    }
    landing(end).or_else(|| {
        let trigger_detonation =
            shot.has_trigger && !path.is_empty() && path.len() < usize::from(HORIZON);
        let instant_end = matches!(
            shot.kind,
            DeliveryKind::Arc
                | DeliveryKind::Drill
                | DeliveryKind::Brush
                | DeliveryKind::Construct(ConstructShape::Bridge)
        );
        (instant_end || trigger_detonation)
            .then(|| path.last().copied())
            .flatten()
    })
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
async fn candidates(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    kind: BotKind,
    max_slots: u8,
    notes: &Notes,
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
    let intel: Option<TacticalIntel> =
        (kind == BotKind::Tactical).then(|| build_intel(sim, info, me, &foes));
    breathe().await;

    let mut ready_easy: Vec<(u8, ShotParams)> = Vec::new();
    let mut ready_tactical: Vec<SpellProfile> = Vec::new();
    let mut ready_recipes = Vec::new();
    for slot in 0..max_slots.min(sim::SLOTS as u8) {
        if check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let Some((spell, _)) = book.slot(slot) else {
            continue;
        };
        // Only the first ready copy needs a trajectory search. A second
        // shortcut is still eligible when the first is cooling down.
        if ready_recipes.contains(&spell) {
            continue;
        }
        ready_recipes.push(spell);
        if let Some(ref ti) = intel {
            if let Some(prof) = SpellProfile::of_spell(sim.tables(), &ti.roles, slot, &spell.0) {
                // Tactical handles `DeliveryKind::Paint` with dedicated freehand `CastStroke`
                // planning (`tactical_offensive_paint` & `tactical_paint_or_defense`).
                if !prof.is_paint {
                    ready_tactical.push(prof);
                }
            }
        } else if let Some(shot) = ShotParams::of_spell(sim.tables(), &spell.0) {
            ready_easy.push((slot, shot));
        }
    }

    let mut out = Vec::new();

    match kind {
        BotKind::Easy => {
            if ready_easy.is_empty() {
                return Vec::new();
            }
            let mut angles: Vec<i32> = (0..=17)
                .map(|k| if side > 0 { 50 * k } else { 1800 - 50 * k })
                .collect();
            // Let Easy aim slightly downward when its target sits below it.
            if target.pos.y > me.pos.y + 20 {
                if side > 0 {
                    angles.extend([3450, 3300]);
                } else {
                    angles.extend([1950, 2100]);
                }
            }
            let powers: &[u8] = &[45, 60, 75, 90, 100];
            let careless = easy_careless(sim, info, me);
            for (slot, shot) in ready_easy {
                let Some(preview) = sim.lead_previewer(me.id, slot, HORIZON) else {
                    continue;
                };
                let clearance = match shot.blast_radius {
                    Some(r) if !careless => SELF_CLEARANCE.max(i32::from(r) + EASY_MARGIN),
                    _ => SELF_CLEARANCE,
                };
                let slot_powers: &[u8] = if matches!(
                    shot.kind,
                    DeliveryKind::Drill
                        | DeliveryKind::Arc
                        | DeliveryKind::Brush
                        | DeliveryKind::Construct(ConstructShape::Bridge)
                ) {
                    &INSTANT_POWERS
                } else {
                    powers
                };
                for &aim in &angles {
                    for &power in slot_powers {
                        let aim_a = angle_from_decideg(aim);
                        preview(aim_a, power, &mut pv);
                        breathe().await;
                        let end = pv.impact;
                        let at = match shot.kind {
                            DeliveryKind::Drill
                            | DeliveryKind::Paint
                            | DeliveryKind::Construct(ConstructShape::Bridge) => {
                                pv.path.last().copied()
                            }
                            _ => landing(end),
                        };
                        let score = match at {
                            // Even an Easy bot does not aim at its own feet.
                            Some(at)
                                if shot.kind != DeliveryKind::Drill
                                    && dist(at.x - me.pos.x, at.y - me.pos.y) < clearance =>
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
                        };
                        // The aim above is the middle ray's. The low one of a level Fan ends
                        // right beside the caster, and its blast takes the others with it.
                        let score = if score > i32::MIN / 4
                            && shot.copies > 1
                            && shot.blast.is_some()
                            && !careless
                        {
                            fan_score(sim, me, target.pos, slot, aim_a, power, &mut pv)
                        } else {
                            score
                        };
                        out.push(Candidate {
                            slot,
                            aim,
                            power,
                            score,
                            at: None,
                        });
                    }
                }
            }
        }
        BotKind::Tactical => {
            let Some(ref intel) = intel else {
                return Vec::new();
            };
            if ready_tactical.is_empty() {
                return Vec::new();
            }
            let all = sim.artificers();
            // Share the fixed search budget across actual rays and extra
            // stages. Always preserve bearings aimed directly at a target.
            let work = ready_tactical
                .iter()
                .map(|p| usize::from(p.shot.copies.max(1)) + usize::from(p.shot.has_trigger))
                .sum();
            let base_grid = tactical_angles(work);
            let mut lead: Option<Candidate> = None;
            for prof in ready_tactical {
                let Some(preview) = sim.lead_previewer(me.id, prof.slot, HORIZON) else {
                    continue;
                };
                let angles = angles_for_slot(me, intel, &prof, &base_grid);
                let powers: &[u8] = if prof.is_instant {
                    &INSTANT_POWERS
                } else {
                    &TACTICAL_POWERS
                };
                for &aim in &angles {
                    for &power in powers {
                        let aim_a = angle_from_decideg(aim);
                        preview(aim_a, power, &mut pv);
                        breathe().await;
                        let end = pv.impact;
                        let close_wall = matches!(
                            end,
                            Some(PreviewImpact {
                                hit: PreviewHit::Terrain(_),
                                at,
                                ..
                            }) if dist(at.x - me.pos.x, at.y - me.pos.y) < MUZZLE_CLEARANCE
                        );
                        // Allow Drill to bore nearby terrain; discard point-blank wall hits for
                        // other deliveries unless an enemy stands right against that wall.
                        let enemy_adjacent = foes
                            .iter()
                            .any(|w| dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y) < 30);
                        let score = if close_wall
                            && prof.shot.kind != DeliveryKind::Drill
                            && !enemy_adjacent
                        {
                            i32::MIN / 4
                        } else if let Some(at) = effective_landing(&prof.shot, end, &pv.path) {
                            let mut s = 0;
                            for w in all.iter().filter(|w| w.alive && w.hp > 0) {
                                let d = estimate(sim, me.id, &prof.shot, end, &pv.path, w);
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
                            s += candidate_terrain_bonus(sim, me, &prof, intel, at, &pv.path);
                            let near = if prof.shot.kind == DeliveryKind::Drill {
                                foes.iter()
                                    .filter_map(|w| {
                                        pv.path
                                            .iter()
                                            .step_by(6)
                                            .map(|p| dist(p.x - w.pos.x, p.y - w.pos.y))
                                            .min()
                                    })
                                    .min()
                                    .unwrap_or(999)
                            } else {
                                foes.iter()
                                    .map(|w| dist(at.x - w.pos.x, at.y - w.pos.y))
                                    .min()
                                    .unwrap_or(999)
                            };
                            s * 128 + (512 - near).max(0) / 8
                        } else {
                            i32::MIN / 2
                        };
                        let c = Candidate {
                            slot: prof.slot,
                            aim,
                            power,
                            score,
                            at: effective_landing(&prof.shot, end, &pv.path),
                        };
                        if c.score > lead.map_or(0, |l| l.score) {
                            lead = Some(c);
                        }
                        out.push(c);
                    }
                }
                notes.guess(lead.map(|c| cast_step(sim, info, &intel.roles, me, &c).1));
            }
        }
    }

    breathe().await;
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

/// Easy's score for a Fan that explodes: its best ray's, or as bad as its own feet if any ray ends
/// right beside it.
fn fan_score(
    sim: &Sim,
    me: &ArtificerView,
    target: Px,
    slot: u8,
    aim: sim::Angle,
    power: u8,
    pv: &mut sim::ShotPreview,
) -> i32 {
    if (sim.preview_volley(me.id, slot, aim, power, HORIZON, pv)).is_err() {
        return i32::MIN / 2;
    }
    let ends = || {
        std::iter::once(&pv.path)
            .chain(&pv.extra_paths)
            .filter_map(|ray| ray.last())
    };
    if ends().any(|at| dist(at.x - me.pos.x, at.y - me.pos.y) < SELF_CLEARANCE) {
        return i32::MIN / 4;
    }
    ends()
        .map(|at| -dist(at.x - target.x, at.y - target.y))
        .max()
        .unwrap_or(i32::MIN / 2)
}

/// Easy would call this a shot at its rival.
fn comes_near(c: &Candidate) -> bool {
    c.score > -EASY_NEAR
}

fn easy_cast(sim: &Sim, info: &MatchInfo, me: &ArtificerView, c: &Candidate) -> Step {
    Step::Cast {
        slot: c.slot,
        aim: c.aim,
        power: c.power,
        retreat: easy_retreat(sim, info, me),
        only_if_arrived: false,
        allow_self_blast: true,
    }
}

/// With no shot from here, Easy walks towards its rival on some turns, and casts from there.
async fn easy_closer(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    max_slots: u8,
    notes: &Notes,
) -> Option<Vec<Step>> {
    if rand(info, sim, me, 11) % 100 >= EASY_CLOSER_PCT {
        return None;
    }
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let gap = dist(foe.pos.x - me.pos.x, foe.pos.y - me.pos.y);
    let toward = (foe.pos.x - me.pos.x).signum();
    let room = walk_room(sim, me, toward, EASY_CLOSER_PX);
    let walk = (room >= 24).then_some(Step::Walk {
        dir: if toward > 0 { Dir::Right } else { Dir::Left },
        px: room as u16, // <= EASY_CLOSER_PX
    });
    // A wall in the way: over it.
    let x = me.pos.x + toward * EASY_CLOSER_PX * 2 / 3;
    let climb = world::stand_below(sim, x, me.pos.y - 40).map(|y| Step::MoveTo {
        x,
        y,
        max_ticks: 240,
    });
    for step in [walk, climb].into_iter().flatten() {
        let Some(r) = crate::control::rehearse_slowly(sim, info, me.seat?, &[step]).await else {
            continue;
        };
        let Some(there) = active_view(&r.sim).filter(|w| w.alive && w.hp >= me.hp) else {
            continue;
        };
        if dist(foe.pos.x - there.pos.x, foe.pos.y - there.pos.y) > gap - 16 {
            continue;
        }
        let cands = candidates(&r.sim, info, &there, BotKind::Easy, max_slots, notes).await;
        let last = match easy(&r.sim, info, &there, &cands).await {
            Some(c) => easy_cast(&r.sim, info, &there, &c),
            None => Step::EndTurn,
        };
        return Some(vec![step, last]);
    }
    None
}

/// Easy does not mind its own blast this turn.
fn easy_careless(sim: &Sim, info: &MatchInfo, me: &ArtificerView) -> bool {
    rand(info, sim, me, 4) % 100 < EASY_CARELESS_PCT
}

/// Easy watches its step on most turns, a little late. On the others it trots off the way it
/// always did, sometimes straight into its own lava: beginners meet this bot, and its blunders
/// are part of the fun.
fn easy_retreat(sim: &Sim, info: &MatchInfo, me: &ArtificerView) -> Retreat {
    if rand(info, sim, me, 5) % 100 < EASY_CLUMSY_PCT {
        Retreat::Flee
    } else {
        Retreat::Dodge(Care {
            delay: EASY_REACTION,
            cover: false,
        })
    }
}

/// Health `step` would cost Easy in the first [`EASY_FORESIGHT`] ticks after now, or as far as its
/// `patience` lasts. It stops looking once that is more than `enough`.
async fn easy_harm(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    step: Step,
    enough: i32,
    patience: &mut u32,
) -> i32 {
    let seat = me.seat.unwrap_or(SeatId(0));
    let mut s = sim.clone();
    breathe().await;
    let mut ctl = Controller::new(seat);
    ctl.set_plan(&s, &TurnPlan { steps: vec![step] });
    let (turn, mut lost, mut ev) = (s.turn().turn, 0, Vec::new());
    for _ in 0..EASY_FORESIGHT.min(*patience) {
        *patience -= 1;
        let input = match s.needs() {
            Needs::Input(x) if x == seat => ctl.input(&s, info),
            Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        s.tick(input, &mut ev);
        breathe().await;
        ctl.observe(&ev);
        for e in ev.drain(..) {
            if let sim::SimEvent::Damage {
                artificer, amount, ..
            } = e
                && artificer == me.id
            {
                lost += i32::from(amount);
            }
        }
        if lost > enough || s.turn().turn != turn {
            break;
        }
    }
    lost
}

/// Now and then Easy wastes its turn, and it shows: it lobs a spell away from everyone, or
/// strolls off, hops and strolls some more. Never while something here burns it. Well ahead, it does so
/// about every second turn, which gives whoever is losing a way back.
async fn easy_idle(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    max_slots: u8,
) -> Option<Vec<Step>> {
    let hot = matches!(world::danger(sim, me), Some(Danger::Hot { .. }));
    let foes = enemies(sim, me);
    let ahead = |w: &ArtificerView| me.hp >= w.hp.saturating_add(EASY_AHEAD);
    let ahead = !foes.is_empty() && foes.iter().all(ahead);
    let wasted = if ahead {
        EASY_AHEAD_IDLE_PCT
    } else {
        EASY_IDLE_PCT
    };
    if hot || rand(info, sim, me, 8) % 100 >= wasted {
        return None;
    }
    let dice = rand(info, sim, me, 9);
    let foe = foes
        .iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id));
    let away = foe.is_none_or(|w| w.pos.x < me.pos.x);
    let ready: Vec<u8> = (0..max_slots.min(sim::SLOTS as u8))
        .filter(|slot| check_cast(sim, info, me.id, *slot).is_ok())
        .collect();
    if dice.is_multiple_of(2) && !ready.is_empty() {
        let slot = ready[(dice / 2) as usize % ready.len()];
        let up = 350 + (dice / 16 % 250) as i32;
        let step = Step::Cast {
            slot,
            aim: if away { up } else { 1800 - up },
            power: 100,
            retreat: easy_retreat(sim, info, me),
            only_if_arrived: false,
            allow_self_blast: true,
        };
        // A wasted turn, not a painful one.
        if easy_harm(sim, info, me, step, EASY_SHRUG, &mut { EASY_FORESIGHT }).await <= EASY_SHRUG {
            return Some(vec![step]);
        }
    }
    let (left, right) = (walk_room(sim, me, -1, 90), walk_room(sim, me, 1, 90));
    let right = if left.min(right) > 30 {
        dice & 2 != 0
    } else {
        right > left
    };
    let (there, back) = if right {
        (Dir::Right, Dir::Left)
    } else {
        (Dir::Left, Dir::Right)
    };
    Some(vec![
        Step::Walk {
            dir: there,
            px: 40 + (dice / 8 % 50) as u16,
        },
        Step::Hover {
            dir: None,
            ticks: 12,
        },
        Step::Wait { ticks: 30 },
        Step::Walk { dir: back, px: 20 },
        Step::EndTurn,
    ])
}

async fn easy(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    cands: &[Candidate],
) -> Option<Candidate> {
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
    let near = |slot: u8| cands.iter().any(|c| c.slot == slot && comes_near(c));
    let mut pick = (rand(info, sim, me, 1) as usize) % slots.len();
    // It draws an ice wall for no reason often enough, but not every time.
    if !near(slots[pick])
        && slots.iter().any(|s| near(*s))
        && rand(info, sim, me, 10) % 100 < EASY_SWITCH_PCT
    {
        slots.retain(|s| near(*s));
        pick %= slots.len();
    }
    let first = cands.iter().find(|c| c.slot == slots[pick])?;
    // Most turns it thinks the shot through, and takes another spell if this one would hurt it.
    // It does not look at what the shot does to anyone else: that would make it pick its best
    // attack. Its aim still wobbles afterwards, so it is never quite safe.
    let best = if easy_careless(sim, info, me) {
        first
    } else {
        let mut patience = EASY_PATIENCE;
        let mut harm = async |c: &Candidate, enough: i32| {
            let step = Step::Cast {
                slot: c.slot,
                aim: c.aim,
                power: c.power,
                retreat: easy_retreat(sim, info, me),
                only_if_arrived: false,
                allow_self_blast: true,
            };
            easy_harm(sim, info, me, step, enough, &mut patience).await
        };
        let mut calm: Option<(i32, &Candidate)> = None;
        for k in 0..slots.len().min(EASY_SECOND_THOUGHTS) {
            let slot = slots[(pick + k) % slots.len()];
            let Some(c) = cands.iter().find(|c| c.slot == slot) else {
                continue;
            };
            let h = harm(c, calm.map_or(i32::MAX, |(least, _)| least)).await;
            if calm.is_none_or(|(least, _)| h < least) {
                calm = Some((h, c));
            }
            if h <= EASY_SHRUG {
                break;
            }
        }
        calm.map_or(first, |(_, c)| c)
    };
    // Some turns it overcooks the throw: a scary near miss that sails past.
    let mut wobble = 1;
    let best = if rand(info, sim, me, 6) % 100 < EASY_WILD_PCT {
        let in_band = |c: &&Candidate| {
            c.slot == best.slot && (-EASY_WILD_PX.1..=-EASY_WILD_PX.0).contains(&c.score)
        };
        // Long if it can be. A spell already at full power, or a straight Line, goes wide.
        let mut wide: Vec<_> = cands
            .iter()
            .filter(in_band)
            .filter(|c| c.power > best.power)
            .collect();
        if wide.is_empty() {
            wide = cands.iter().filter(in_band).collect();
        }
        let n = rand(info, sim, me, 7) as usize % wide.len().max(1);
        // That is the miss. Much more wobble and it would only look aimless.
        wide.get(n).copied().map_or(best, |c| {
            wobble = EASY_WILD_STEADY;
            c
        })
    } else {
        best
    };
    let n_aim = (rand(info, sim, me, 2) % (EASY_AIM_LONG + EASY_AIM_SHORT + 1)) as i32
        - EASY_AIM_SHORT as i32;
    let n_pow = (rand(info, sim, me, 3) % (EASY_POWER_LONG + EASY_POWER_SHORT + 1)) as i32
        - EASY_POWER_SHORT as i32;
    Some(Candidate {
        aim: best.aim + n_aim * longer(best.aim) / wobble,
        power: (i32::from(best.power) + n_pow / wobble).clamp(20, 100) as u8, // clamped
        ..*best
    })
}

/// Which way to turn an aim (tenths of a degree) so that a throw carries further: up below 45
/// degrees, down above.
fn longer(aim: i32) -> i32 {
    match aim.rem_euclid(3600) {
        450..=900 | 1350..=2700 => -1,
        _ => 1,
    }
}

/// Chooses a smart retreat policy for a cast: climbs/hovers away from rising Lava Tide or hot
/// terrain, avoids backing into dead-end corners, and otherwise flees away from the shot.
pub(crate) fn choose_retreat(
    sim: &Sim,
    info: &MatchInfo,
    roles: &MaterialRoles,
    me: &ArtificerView,
    aim: i32,
    power: u8,
) -> Retreat {
    let room_l = world::walk_room(sim, me, -1, 32);
    let room_r = world::walk_room(sim, me, 1, 32);

    // Rising Lava Tide: hover upward toward whichever side has more open footing, and if already
    // on an elevated perch with a drop-off behind us, never step off the ledge back toward the lava!
    let tide = lava_tide_y(sim, info, roles);
    if let Some(ty) = tide
        && me.pos.y + 56 >= ty
    {
        return if room_r > room_l {
            Retreat::HoverRight
        } else {
            Retreat::HoverLeft
        };
    }

    // Standing in hot terrain or dense Flame/Brine gas: retreat briskly toward whichever side has
    // walking room.
    if matches!(world::danger(sim, me), Some(Danger::Hot { .. })) || dense_gas_hazard_at(sim, me) {
        if room_l >= 16 && room_l >= room_r {
            return Retreat::Left;
        }
        if room_r >= 16 {
            return Retreat::Right;
        }
        return if room_r > room_l {
            Retreat::HoverRight
        } else {
            Retreat::HoverLeft
        };
    }

    // Default: flee away from the horizontal aim direction, switching sides or holding position if
    // fleeing would step off a ledge or back into a dead-end wall.
    let aim_a = angle_from_decideg(aim);
    let shot_right = sim::trig::cos(aim_a) >= 0;
    let flee_room = if shot_right { room_l } else { room_r };
    let opp_room = if shot_right { room_r } else { room_l };
    let min_safe_flee = if tide.is_some() { 18 } else { 10 };
    if flee_room < min_safe_flee {
        if opp_room >= 20 && power >= 50 {
            if shot_right {
                Retreat::Right
            } else {
                Retreat::Left
            }
        } else {
            Retreat::Stay
        }
    } else {
        Retreat::Flee
    }
}

/// Real outcome of running `steps` from `sim`, replayed on a clone through the end of the turn,
/// returning both the scored [`VerifyOutcome`] and the post-turn [`Sim`] for structural checks
/// (LOS shielding, painted bridges, hazard dams, drill exits):
/// - Enemy HP lost (10 pts/HP + 650 per KO) minus 20 pts/HP own loss (+ 2 200 self KO) minus
///   15 pts/HP ally loss (+ 1 200 ally KO).
/// - Post-turn terrain & status delta: enemy newly in hot danger, enemy vertical drop, footing
///   degradation / burning underfoot, newly applied stains (`Burning`, `Corroding`, `Oiled`, `Wet`,
///   `Slimed`, `Polymorphed`, `Choking`, `Chilled`), and newly placed volatile hazards near enemy.
/// - Self-preservation penalty: ending in hot terrain, burning/corroding, thin overhang, or near
///   rising Lava Tide.
async fn verify_plan_with_sim(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    steps: &[Step],
    cast_slot: Option<u8>,
) -> (VerifyOutcome, Sim) {
    let mut s = sim.clone();
    breathe().await;
    let before = s.artificers();
    let me_id = s.turn().active_artificer;
    let turn = s.turn().turn;
    let my_team = before.iter().find(|w| Some(w.id) == me_id).map(|w| w.team);
    let book = me_id
        .and_then(|id| before.iter().find(|w| w.id == id))
        .and_then(|w| w.seat)
        .and_then(|seat_id| info.book(seat_id))
        .unwrap_or(&sim.tables().default_spellbook);
    let book_caps = BookCapabilities::of_book(sim.tables(), roles, book);

    breathe().await;

    // Pre-turn enemy terrain baseline (only for living enemies).
    let before_enemy_meta: Vec<(ArtificerId, bool, i32, i32, bool, i32)> = before
        .iter()
        .filter(|w| w.alive && w.hp > 0 && Some(w.team) != my_team)
        .map(|w| {
            let hot = matches!(world::danger(&s, w), Some(Danger::Hot { .. }));
            let foot = analyze_footing(&s, roles, w);
            let vol = volatile_cells_near(&s, roles, w.pos);
            (
                w.id,
                hot,
                foot.undercut_value,
                foot.thickness,
                foot.burning_underfoot,
                vol,
            )
        })
        .collect();

    let mut ctl = Controller::new(seat);
    ctl.set_plan(
        &s,
        &TurnPlan {
            steps: steps.to_vec(),
        },
    );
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
        breathe().await;
        ctl.observe(&ev);
        if ev.iter().any(|e| {
            matches!(
                e,
                sim::SimEvent::InputRejected { seat: rs, .. } if *rs == seat
            )
        }) {
            rejected = true;
        }
        ev.clear();
    }
    breathe().await;
    let clean = !rejected && ctl.reports().iter().all(|r| r.ok);

    let after = s.artificers();
    let mut score = 0i32;
    let mut dealt = 0i32;
    let mut self_hurt = 0i32;
    let mut tactical_gain = 0i32;

    for (b, a) in before.iter().zip(&after) {
        if !b.alive || b.hp == 0 {
            continue;
        }
        breathe().await;
        let lost = i32::from(b.hp) - i32::from(if a.alive { a.hp } else { 0 });
        let ko = !a.alive || a.hp == 0;
        if Some(b.id) == me_id {
            self_hurt += lost;
            score -= 20 * lost + if ko { 2_200 } else { 0 };
            if !ko {
                if matches!(world::danger(&s, a), Some(Danger::Hot { .. })) {
                    score -= 150;
                }
                if let Some(gas) = s.gas_snapshot() {
                    let gs = gas_at_artificer(&gas, s.size(), a);
                    if gs.flame >= GAS_DENSE_FLAME {
                        score -= 120;
                    } else if gs.brine >= GAS_DENSE_BRINE {
                        score -= 70;
                    }
                }
                if a.stains[StatusKind::Burning as usize] >= 25
                    || a.stains[StatusKind::Corroding as usize] >= 25
                {
                    score -= 60;
                }
                let my_foot = analyze_footing(&s, roles, a);
                if my_foot.burning_underfoot {
                    score -= 80;
                } else if my_foot.undercut_value >= 80 && my_foot.thickness <= 8 {
                    score -= 35;
                }
                if let Some(ty) = lava_tide_y(&s, info, roles)
                    && a.pos.y + 48 > ty
                {
                    score -= 3 * (a.pos.y + 48 - ty).min(80);
                }
            }
        } else if Some(b.team) == my_team {
            score -= 15 * lost + if ko { 1_200 } else { 0 };
        } else {
            score += 10 * lost + if ko { 650 } else { 0 };
            dealt += lost;

            if !ko {
                let mut gain = 0i32;
                let meta = before_enemy_meta.iter().find(|m| m.0 == b.id);
                let after_hot = matches!(world::danger(&s, a), Some(Danger::Hot { .. }));
                let after_foot = analyze_footing(&s, roles, a);
                let after_vol = volatile_cells_near(&s, roles, a.pos);

                if let Some(&(_, b_hot, b_undercut, b_thick, b_burn_foot, b_vol)) = meta {
                    if after_hot && !b_hot {
                        gain += 95;
                    }
                    if after_foot.burning_underfoot && !b_burn_foot {
                        gain += 75;
                    }
                    if (after_foot.undercut_value > b_undercut + 15)
                        || (b_thick - after_foot.thickness >= 4 && after_foot.drop_severity >= 40)
                    {
                        gain += 65;
                    }
                    if after_vol > b_vol + 2 {
                        let mult = if book_caps.has_fire_igniter { 10 } else { 8 };
                        let cap = if book_caps.has_fire_igniter { 75 } else { 50 };
                        gain += ((after_vol - b_vol) * mult).min(cap);
                    }
                }

                // Vertical drop (knocked off bridge/ledge toward pits or hazards).
                let drop_y = a.pos.y - b.pos.y;
                if drop_y >= 14 {
                    gain += 2 * drop_y.min(60);
                }

                // Newly applied or substantially increased stains.
                let new_stain = |k: StatusKind| -> bool {
                    let prev = b.stains[k as usize];
                    let cur = a.stains[k as usize];
                    (cur >= 25 && prev < 25) || cur >= prev.saturating_add(40)
                };
                if new_stain(StatusKind::Burning) {
                    gain += 90;
                }
                if new_stain(StatusKind::Corroding) {
                    gain += 80;
                }
                if new_stain(StatusKind::Polymorphed) {
                    gain += 75;
                }
                if new_stain(StatusKind::Oiled) && (book_caps.has_fire_igniter || after_hot) {
                    gain += 65;
                }
                if new_stain(StatusKind::Wet) && book_caps.has_electric {
                    gain += 65;
                }
                if new_stain(StatusKind::Slimed) {
                    gain += 50;
                }
                if new_stain(StatusKind::Choking) || new_stain(StatusKind::Chilled) {
                    gain += 35;
                }

                tactical_gain += gain;
                score += gain;
            }
        }
    }

    // Rule 12 party-game spectacle tie-breaker: when a ready Ultimate deals real damage or big
    // terrain disruption, nudge it ahead of a similar-value chip shot so all seven slots
    // shine in matches.
    if let Some(slot) = cast_slot
        && is_ultimate(sim.tables(), book, slot)
        && (dealt > 0 || tactical_gain >= MIN_SETUP_GAIN)
    {
        score += 55;
    }

    (
        VerifyOutcome {
            score,
            dealt,
            self_hurt,
            tactical_gain,
            clean,
        },
        s,
    )
}

async fn verify_plan(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    steps: &[Step],
    cast_slot: Option<u8>,
) -> VerifyOutcome {
    verify_plan_with_sim(sim, info, seat, roles, steps, cast_slot)
        .await
        .0
}

/// The first of `plans` that runs cleanly from here and either beats passing or costs the bot no
/// more health than passing would. `pass_as` is passing's score and cost, if known.
pub(crate) async fn first_sound_plan(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    plans: Vec<TurnPlan>,
    pass_as: Option<(i32, i32)>,
) -> Option<TurnPlan> {
    let roles = MaterialRoles::from_tables(sim.tables());
    let (pass, hurt) = match pass_as {
        Some(known) => known,
        None => {
            let out = verify_plan(sim, info, seat, &roles, &[Step::EndTurn], None).await;
            (out.score, out.self_hurt)
        }
    };
    for plan in plans {
        let out = verify_plan(sim, info, seat, &roles, &plan.steps, None).await;
        if out.clean && (out.score > pass || out.self_hurt <= hurt) {
            return Some(plan);
        }
    }
    None
}

/// Clamps waypoints to map bounds, validates with `check_cast_stroke`, and verifies via
/// `Sim::plan_stroke` that the resulting ink-clamped stroke paints at least `min_px` pixels.
fn build_stroke(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    slot: u8,
    raw_pts: &[(i32, i32)],
    min_px: usize,
) -> Option<Stroke> {
    if raw_pts.is_empty() || raw_pts.len() > sim::STROKE_MAX_PTS {
        return None;
    }
    let (w, h) = sim.size();
    let max_x = i32::from(w.saturating_sub(1));
    let max_y = i32::from(h.saturating_sub(1));
    let pts: Vec<(u16, u16)> = raw_pts
        .iter()
        .map(|&(x, y)| (x.clamp(0, max_x) as u16, y.clamp(0, max_y) as u16))
        .collect();
    let stroke = Stroke::from_slice(&pts)?;
    check_cast_stroke(sim, info, me.id, slot, stroke).ok()?;
    let planned = sim.plan_stroke(me.id, slot, &stroke).ok()?;
    (planned.pixels.len() >= min_px).then_some(stroke)
}

/// Offensive and reactive-trail freehand `CastStroke` tactics for `DeliveryKind::Paint` slots:
/// - Triggered Paint spells (`runic_painter[Gunpowder] -> timed_fuse -> spark_bolt`, etc.)
/// - Direct hazard Paint spells (`Acid`, `Lava`, `HexOoze`) painted right over the enemy
/// - Gunpowder / Oil / Brimstone / Slime paint trails right beneath/beside an enemy — and instant
///   fuse-bridging from any nearby active `Fire`/`Ember`/`Lava` cell right onto the enemy!
#[allow(clippy::too_many_arguments)]
async fn tactical_offensive_paint(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    baseline: VerifyOutcome,
    max_slots: u8,
    notes: &Notes,
) -> Option<(Step, VerifyOutcome)> {
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let toward = if foe.pos.x >= me.pos.x { 1 } else { -1 };
    let d_foe = dist(foe.pos.x - me.pos.x, foe.pos.y - me.pos.y);

    let mut best: Option<(Step, VerifyOutcome)> = None;
    for slot in 0..max_slots.min(sim::SLOTS as u8) {
        if check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let Some((spell, _)) = book.slot(slot) else {
            continue;
        };
        let Some(prof) = SpellProfile::of_spell(sim.tables(), roles, slot, &spell.0) else {
            continue;
        };
        if !prof.is_paint {
            continue;
        }
        let is_direct_offense =
            prof.shot.has_trigger || prof.places_hazard || prof.places_lava || prof.corrosive;
        let is_reactive_trail = prof.places_gunpowder
            || prof.places_oil
            || prof.places_brimstone
            || prof.places_slime
            || prof.places_flux;
        if !is_direct_offense && !is_reactive_trail {
            continue;
        }
        let range = i32::from(prof.shot.range);
        if d_foe > range + 48 {
            continue;
        }

        let mut stroke_candidates: Vec<Stroke> = Vec::new();
        // 1. Auto-fuse bridge from a nearby active Fire/Ember/Lava cell straight to the enemy!
        if is_reactive_trail
            && let Some(ig) = nearest_igniter_near(sim, roles, foe.pos, 72)
            && dist(ig.x - me.pos.x, ig.y - me.pos.y) <= range + 16
            && let Some(st) = build_stroke(
                sim,
                info,
                me,
                slot,
                &[
                    (ig.x, ig.y),
                    (foe.pos.x, foe.pos.y + 4),
                    (foe.pos.x + toward * 10, foe.pos.y + 2),
                ],
                6,
            )
        {
            stroke_candidates.push(st);
        }

        // 2. Direct offensive / triggered Paint stroke onto the enemy.
        if is_direct_offense {
            if prof.shot.has_trigger {
                // Aim the final segment straight into the enemy so trigger payloads fire on target.
                let start_x = if d_foe > 54 {
                    foe.pos.x - toward * 36
                } else {
                    me.pos.x + toward * 16
                };
                if let Some(st) = build_stroke(
                    sim,
                    info,
                    me,
                    slot,
                    &[(start_x, foe.pos.y - 4), (foe.pos.x, foe.pos.y)],
                    6,
                ) {
                    stroke_candidates.push(st);
                }
            } else if let Some(st) = build_stroke(
                sim,
                info,
                me,
                slot,
                &[
                    (foe.pos.x - 14, foe.pos.y - 6),
                    (foe.pos.x, foe.pos.y + 2),
                    (foe.pos.x + 14, foe.pos.y - 6),
                ],
                6,
            ) {
                stroke_candidates.push(st);
            }
        }

        // 3. Underfoot Gunpowder / Oil / Brimstone / Slime paint trail around the enemy.
        if is_reactive_trail
            && let Some(st) = build_stroke(
                sim,
                info,
                me,
                slot,
                &[
                    (foe.pos.x - 18, foe.pos.y + 4),
                    (foe.pos.x, foe.pos.y + 6),
                    (foe.pos.x + 18, foe.pos.y + 4),
                ],
                6,
            )
        {
            stroke_candidates.push(st);
        }

        let retreat = if d_foe <= 70 {
            Retreat::Flee
        } else {
            Retreat::Stay
        };
        for stroke in stroke_candidates {
            let step = Step::CastStroke {
                slot,
                stroke,
                retreat,
                only_if_arrived: false,
            };
            let out = verify_plan(sim, info, seat, roles, &[step], Some(slot)).await;
            if !out.clean || out.score <= baseline.score {
                continue;
            }
            let delta = VerifyOutcome {
                score: out.score,
                dealt: out.dealt - baseline.dealt,
                self_hurt: out.self_hurt,
                tactical_gain: out.tactical_gain - baseline.tactical_gain,
                clean: out.clean,
            };
            let helps = delta.dealt > 0 || delta.tactical_gain >= MIN_SETUP_GAIN;
            if helps {
                notes.rehearsed(out.score, &[step]);
            }
            if helps && best.is_none_or(|(_, bo)| delta.score > bo.score) {
                best = Some((step, delta));
            }
        }
    }
    best
}

/// Terrain-Flux structural `CastStroke`, `Runic Bridge`, and `Bastion Dome` tactics:
/// 1. **Bridge-building** across water/lava/acid/abyss gaps toward the enemy when no offensive
///    shot is effective.
/// 2. **Hazard-plugging / damming** nearby `Lava`/`Acid`/`Oil` threats with a solid Paint stroke.
/// 3. **Defensive bastion shield wall** (3-point L-wall + roof overhang via `runic_painter` /
///    `world_brush`) or **`Bastion Dome`** when exposed in direct LOS (especially when low HP or
///    without a strong offensive punish), verified to actually block LOS!
#[allow(clippy::too_many_arguments)]
async fn tactical_paint_or_defense(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    best_out: Option<VerifyOutcome>,
    best_slot: Option<u8>,
    baseline: VerifyOutcome,
    max_slots: u8,
) -> Option<Vec<Step>> {
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let toward = if foe.pos.x >= me.pos.x { 1 } else { -1 };

    let mut std_paint: Option<(u8, ShotParams)> = None;
    let mut ult_paint: Option<(u8, ShotParams)> = None;
    let mut bridge_slot: Option<u8> = None;
    let mut dome_slot: Option<u8> = None;

    for slot in 0..max_slots.min(sim::SLOTS as u8) {
        if check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let Some((spell, _)) = book.slot(slot) else {
            continue;
        };
        let Some(prof) = SpellProfile::of_spell(sim.tables(), roles, slot, &spell.0) else {
            continue;
        };
        if prof.is_paint && prof.places_solid {
            if prof.is_ultimate {
                ult_paint.get_or_insert((slot, prof.shot));
            } else {
                std_paint.get_or_insert((slot, prof.shot));
            }
        } else if prof.is_bridge && prof.places_solid {
            bridge_slot.get_or_insert(slot);
        } else if prof.is_dome {
            dome_slot.get_or_insert(slot);
        }
    }
    if std_paint.is_none() && ult_paint.is_none() && bridge_slot.is_none() && dome_slot.is_none() {
        return None;
    }

    let best_dealt = best_out.map_or(0, |o| o.dealt);
    let best_gain = best_out.map_or(0, |o| o.tactical_gain);
    let best_effective = best_dealt > 0 || best_gain >= MIN_SETUP_GAIN;
    let foot_y = me.pos.y + world::H / 2 + 2;

    // 1. Bridge across an immediate gap or liquid/hazard pit toward the enemy when no offensive
    //    shot is effective.
    if !best_effective && me.grounded {
        let room = walk_room(sim, me, toward, 36);
        let gap_ahead = room < 20 && !blocks(sim, me.pos.x + toward * 24, foot_y);
        if gap_ahead {
            if let Some((slot, shot)) = std_paint.or(ult_paint) {
                let max_span = (i32::from(shot.range) - 12).clamp(48, 108);
                // Anchor to opposite ledge if visible within reach; else span a clean level bridge.
                let mut far_pt = (me.pos.x + toward * max_span.min(92), foot_y);
                for dx in (28..=max_span).step_by(6) {
                    let cx = me.pos.x + toward * dx;
                    if let Some(cy) = (foot_y - 12..=foot_y + 12).find(|&y| blocks(sim, cx, y)) {
                        far_pt = (cx, cy);
                        break;
                    }
                }
                let start_pt = (me.pos.x + toward * 10, foot_y);
                if let Some(stroke) = build_stroke(sim, info, me, slot, &[start_pt, far_pt], 10) {
                    let step = Step::CastStroke {
                        slot,
                        stroke,
                        retreat: Retreat::Stay,
                        only_if_arrived: false,
                    };
                    let (out, after_sim) =
                        verify_plan_with_sim(sim, info, seat, roles, &[step], Some(slot)).await;
                    let bridged =
                        (-4..=4).any(|dy| blocks(&after_sim, me.pos.x + toward * 24, foot_y + dy));
                    if out.clean && out.self_hurt == 0 && out.score >= baseline.score && bridged {
                        return Some(vec![step]);
                    }
                }
            }
            if let Some(slot) = bridge_slot {
                let aim = if toward > 0 { 3550 } else { 1850 };
                let step = Step::Cast {
                    slot,
                    aim,
                    power: 100,
                    retreat: Retreat::Stay,
                    only_if_arrived: false,
                    allow_self_blast: true,
                };
                let (out, after_sim) =
                    verify_plan_with_sim(sim, info, seat, roles, &[step], Some(slot)).await;
                let bridged =
                    (-5..=5).any(|dy| blocks(&after_sim, me.pos.x + toward * 24, foot_y + dy));
                if out.clean && out.self_hurt == 0 && out.score >= baseline.score && bridged {
                    return Some(vec![step]);
                }
            }
        }
    }

    // 2. Hazard-plugging / damming nearby Lava / Acid / Oil threats when no offensive shot works.
    if !best_effective && let Some((hpos, is_hot, is_acid)) = nearby_liquid_hazard(sim, roles, me) {
        let pick_dam_slot = |cand: Option<(u8, ShotParams)>| -> Option<(u8, ShotParams)> {
            let (slot, shot) = cand?;
            let mat = shot.material?;
            if is_hot && roles.flammable_solid(mat) {
                return None;
            }
            if is_acid && roles.corrodible(mat) {
                return None;
            }
            Some((slot, shot))
        };
        let dam_slot = pick_dam_slot(std_paint)
            .or_else(|| pick_dam_slot(ult_paint))
            .or(std_paint)
            .or(ult_paint);
        if let Some((slot, _)) = dam_slot {
            let cap_y = hpos.y - 2;
            let raw_pts = if hpos.y < me.pos.y + 4 {
                // Hazard sits near/above foot level: paint a vertical dam between caster and hazard.
                let dx = if hpos.x >= me.pos.x { 1 } else { -1 };
                let dam_x = (me.pos.x + hpos.x) / 2 + dx * 2;
                [(dam_x, me.pos.y + 10), (dam_x, hpos.y - 12)]
            } else {
                // Hazard pool below/beside us: cap across its surface to plug & create footing.
                [(hpos.x - 18, cap_y), (hpos.x + 18, cap_y)]
            };
            let mid_x = (raw_pts[0].0 + raw_pts[1].0) / 2;
            let mid_y = (raw_pts[0].1 + raw_pts[1].1) / 2;
            let plugged = |s: &Sim| (-4..=4).any(|dy| blocks(s, mid_x, mid_y + dy));
            // One dam is enough: not where most of the line is solid already.
            let solid = |k: &i32| {
                let along = |a: i32, b: i32| a + (b - a) * k / 8;
                let x = along(raw_pts[0].0, raw_pts[1].0);
                let y = along(raw_pts[0].1, raw_pts[1].1);
                (-1..=1).any(|dy| blocks(sim, x, y + dy))
            };
            if (0..=8).filter(solid).count() < 7
                && let Some(stroke) = build_stroke(sim, info, me, slot, &raw_pts, 8)
            {
                let step = Step::CastStroke {
                    slot,
                    stroke,
                    retreat: Retreat::Stay,
                    only_if_arrived: false,
                };
                let (out, after_sim) =
                    verify_plan_with_sim(sim, info, seat, roles, &[step], Some(slot)).await;
                if out.clean
                    && out.self_hurt == 0
                    && out.score >= baseline.score
                    && plugged(&after_sim)
                {
                    return Some(vec![step]);
                }
            }
        }
    }

    // 3. Exposed in direct LOS to the enemy, OR standing under open sky (vulnerable to lobbed
    //    artillery) with no effective shot: paint a 3-point L-bunker wall + overhead roof
    //    (Metal `world_brush` or Stone `runic_painter`) or drop a `Bastion Dome`.
    let open_los = line_of_sight(sim, me.pos, foe.pos).is_none();
    let open_sky = !(10..=34)
        .step_by(4)
        .any(|dy| blocks(sim, me.pos.x, me.pos.y - dy));
    let exposed = open_los || (open_sky && best_dealt <= 4 && best_gain < MIN_SETUP_GAIN);
    // Nor against a rival too far off to hit anything: the wall would only shut its builder in.
    let gap = dist(foe.pos.x - me.pos.x, foe.pos.y - me.pos.y);
    if !exposed || gap > WALL_GAP {
        return None;
    }

    let check_shielded = |after_sim: &Sim| -> bool {
        let after_all = after_sim.artificers();
        let Some(after_me) = after_all.iter().find(|w| w.id == me.id && w.alive) else {
            return false;
        };
        if open_los {
            let Some(after_foe) = after_all.iter().find(|w| w.id == foe.id && w.alive) else {
                return true;
            };
            line_of_sight(after_sim, after_me.pos, after_foe.pos).is_some()
        } else {
            // Artillery shelter check: solid roof now sits overhead above the caster.
            (8..=44)
                .step_by(3)
                .any(|dy| blocks(after_sim, after_me.pos.x, after_me.pos.y - dy))
        }
    };

    let elev_extra = (me.pos.y - foe.pos.y).clamp(0, 14);
    let try_wall = async |slot: u8, wall_off: i32, tall: i32| -> Option<Vec<Step>> {
        let wall_x = me.pos.x + toward * wall_off;
        let top_y = me.pos.y - (tall + elev_extra);
        // L-shaped bastion shield (front wall + overhead roof extending over `me.pos.x`), with
        // 2-point vertical wall fallback when open LOS only needs a front barrier.
        let roof_end_x = me.pos.x - toward * 10;
        let shapes: [&[(i32, i32)]; 2] = [
            &[
                (wall_x, me.pos.y + 12),
                (wall_x, top_y),
                (roof_end_x, top_y - 2),
            ],
            &[(wall_x, me.pos.y + 12), (wall_x, top_y)],
        ];
        for pts in shapes {
            let Some(stroke) = build_stroke(sim, info, me, slot, pts, 8) else {
                continue;
            };
            let step = Step::CastStroke {
                slot,
                stroke,
                retreat: Retreat::Stay,
                only_if_arrived: false,
            };
            let (out, after_sim) =
                verify_plan_with_sim(sim, info, seat, roles, &[step], Some(slot)).await;
            if out.clean
                && out.self_hurt == 0
                && out.score >= baseline.score
                && check_shielded(&after_sim)
            {
                return Some(vec![step]);
            }
        }
        None
    };

    let try_dome = async |slot: u8| -> Option<Vec<Step>> {
        // Aim straight down at our own feet first so the 38-px hollow dome centers right around us
        // even on narrow bridges/ledges, with a forward lob fallback for tight roofs.
        let candidates = if toward > 0 {
            [(2700, 20u8), (650, 25u8)]
        } else {
            [(2700, 20u8), (1150, 25u8)]
        };
        for (aim, power) in candidates {
            let step = Step::Cast {
                slot,
                aim,
                power,
                retreat: Retreat::Stay,
                only_if_arrived: false,
                allow_self_blast: true,
            };
            let (out, after_sim) =
                verify_plan_with_sim(sim, info, seat, roles, &[step], Some(slot)).await;
            if out.clean
                && out.self_hurt == 0
                && out.score >= baseline.score
                && check_shielded(&after_sim)
            {
                return Some(vec![step]);
            }
        }
        None
    };

    let can_ko = best_dealt >= i32::from(foe.hp);
    let best_is_ult = best_slot.is_some_and(|s| is_ultimate(sim.tables(), book, s));
    let low_hp_defense = open_los && me.hp <= LOW_HP && !can_ko;
    let is_builder_book = std_paint.is_some() || ult_paint.is_some();
    let std_thresh = if is_builder_book { 22 } else { 14 };
    if let Some((slot, _)) = ult_paint
        && !can_ko
        && !(best_is_ult && best_effective)
        && (low_hp_defense || (open_los && best_dealt < 24 && best_gain < 140))
        && let Some(steps) = try_wall(slot, 26, 26).await
    {
        return Some(steps);
    }
    let want_std_defense = if is_builder_book {
        low_hp_defense || (best_dealt < std_thresh && best_gain < 140)
    } else {
        !best_effective
    };
    if !can_ko && !(best_is_ult && best_effective) && want_std_defense {
        let prefer_dome = (sim.turn().turn / 2).is_multiple_of(2);
        let paint_slot = if !open_los {
            ult_paint.or(std_paint)
        } else {
            std_paint
        };
        if prefer_dome {
            if let Some(slot) = dome_slot
                && let Some(steps) = try_dome(slot).await
            {
                return Some(steps);
            }
            if let Some((slot, _)) = paint_slot
                && let Some(steps) = try_wall(slot, 22, 24).await
            {
                return Some(steps);
            }
        } else {
            if let Some((slot, _)) = paint_slot
                && let Some(steps) = try_wall(slot, 22, 24).await
            {
                return Some(steps);
            }
            if let Some(slot) = dome_slot
                && let Some(steps) = try_dome(slot).await
            {
                return Some(steps);
            }
        }
    }
    None
}

/// How open it is around `me` on the way to its rival: room to walk, and to fly level or up.
fn way_out(sim: &Sim, me: &ArtificerView, toward: i32) -> i32 {
    let clear = |deg: i32| {
        let a = angle_from_decideg(if toward > 0 { deg } else { 1800 - deg });
        let (cx, sy) = (sim::trig::cos(a), -sim::trig::sin(a));
        (6..=WAY_OUT_PX)
            .step_by(3)
            .find(|k| blocks(sim, me.pos.x + cx * k / 16_384, me.pos.y + sy * k / 16_384))
            .unwrap_or(WAY_OUT_PX)
    };
    walk_room(sim, me, toward, WAY_OUT_PX) + clear(0).max(clear(350)).max(clear(700))
}

/// Walled in, by the map or by its own bunker, with nowhere to go and nothing to hit: digs or blows
/// up whatever stands between it and its rival. A few scratches are worth it.
#[allow(clippy::too_many_arguments)]
async fn break_out(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    baseline: VerifyOutcome,
    max_slots: u8,
    route: Option<&route::Route>,
) -> Option<Vec<Step>> {
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let toward = if foe.pos.x >= me.pos.x { 1 } else { -1 };
    // The wall that the shortest way goes through.
    let wall = route.and_then(|r| r.rock_ahead(me.pos, WAY_OUT_PX));
    if wall.is_none() && walk_room(sim, me, toward, WAY_OUT_PX) >= WAY_OUT_PX / 2 {
        return None;
    }
    let shut = way_out(sim, me, toward);
    let book = info.book(seat).unwrap_or(&sim.tables().default_spellbook);
    let mut tools: Vec<SpellProfile> = (0..max_slots.min(sim::SLOTS as u8))
        .filter(|slot| check_cast(sim, info, me.id, *slot).is_ok())
        .filter_map(|slot| {
            let (spell, _) = book.slot(slot)?;
            SpellProfile::of_spell(sim.tables(), roles, slot, &spell.0)
        })
        .filter(|p| {
            !p.is_paint && {
                p.carves_soft || p.drill_power > 0 || p.max_blast_radius > 0 || p.corrosive
            }
        })
        .collect();
    // What digs first: it hurts least.
    tools.sort_by_key(|p| {
        let digs = p.carves_soft || p.drill_power > 0;
        (!digs, p.max_blast_radius, p.slot)
    });
    let mut best: Option<(i32, Step)> = None;
    // Shut in for good, a healthy player blows itself free.
    let most = if wall.is_some() {
        (i32::from(me.hp) - i32::from(LOW_HP)).clamp(BREAK_OUT_HURT, BREAK_OUT_HEAVY)
    } else {
        BREAK_OUT_HURT
    };
    let ahead = |deg: i32| if toward > 0 { deg } else { 1800 - deg };
    let aims = match &wall {
        Some((at, _)) => {
            let a = crate::obs::bearing(at.x - me.pos.x, me.pos.y - at.y);
            [decideg_from_angle(a), ahead(100)]
        }
        None => [ahead(100), ahead(450)],
    };
    for p in tools.iter().take(BREAK_OUT_TOOLS) {
        for aim in aims {
            let step = Step::Cast {
                slot: p.slot,
                aim,
                power: 100,
                retreat: Retreat::Flee,
                only_if_arrived: false,
                allow_self_blast: true,
            };
            let (out, after) =
                verify_plan_with_sim(sim, info, seat, roles, &[step], Some(p.slot)).await;
            let hurt = out.self_hurt - baseline.self_hurt;
            let mut gain = way_out(&after, me, toward) - shut;
            // What goes from the rock on the way counts for more than room to move.
            if let Some((_, cells)) = &wall {
                gain = gain.max((route::rock(sim, cells) - route::rock(&after, cells)) / 8);
            }
            let least = if wall.is_some() && hurt <= 0 {
                BREAK_OUT_CHIP
            } else {
                BREAK_OUT_GAIN
            };
            // More than a few scratches only for a real hole.
            let worth = 2 * gain - hurt;
            if !out.clean || gain < least || hurt > most || hurt > BREAK_OUT_HURT && worth <= 0 {
                continue;
            }
            if best.is_none_or(|(w, _)| worth > w) {
                best = Some((worth, step));
            }
        }
    }
    best.map(|(_, step)| vec![step])
}

/// `Cleanse Splash` swift utility trigger when coated in damaging or dangerous stains.
fn maybe_cleanse(
    sim: &Sim,
    info: &MatchInfo,
    roles: &MaterialRoles,
    me: &ArtificerView,
) -> Option<Step> {
    if check_swift(sim, info, me.id).is_err() {
        return None;
    }
    let u = swift_utility(sim, info, me)?;
    if u.kind != UtilityKind::Cleanse {
        return None;
    }
    let burning = me.stains[StatusKind::Burning as usize] >= 25;
    let corroding = me.stains[StatusKind::Corroding as usize] >= 25;
    let slimed = me.stains[StatusKind::Slimed as usize] >= 25;
    let oiled_risk = me.stains[StatusKind::Oiled as usize] >= 25
        && (matches!(world::danger(sim, me), Some(Danger::Hot { .. }))
            || volatile_cells_near(sim, roles, me.pos) >= 3);
    (burning || corroding || slimed || oiled_risk).then_some(Step::Swift {
        aim: 900,
        power: 100,
    })
}

/// Offensive / gas-clearing `Gust Wave` swift utility: when an enemy stands within cone reach
/// (especially near a ledge/hazard) or the caster is choking in gas, check whether `[Swift, Cast]`
/// beats the best cast alone.
async fn maybe_gust(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    best: Option<&(Candidate, Retreat, VerifyOutcome)>,
    baseline: VerifyOutcome,
) -> Option<TurnPlan> {
    if check_swift(sim, info, me.id).is_err() {
        return None;
    }
    let u = swift_utility(sim, info, me)?;
    if u.kind != UtilityKind::Gust {
        return None;
    }
    let range = i32::from(u.range);
    let foes = enemies(sim, me);
    let close_foe = foes
        .iter()
        .filter(|w| dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y) <= range.saturating_sub(2))
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))
        .copied();
    let choking = me.stains[StatusKind::Choking as usize] >= 25;

    let gust_aim = if let Some(f) = close_foe {
        decideg_from_angle(crate::obs::bearing(
            f.pos.x - me.pos.x,
            -(f.pos.y - me.pos.y),
        ))
    } else if choking {
        // Blow gas away toward the nearest enemy (or right).
        let dir = foes
            .first()
            .map_or(1, |f| if f.pos.x >= me.pos.x { 1 } else { -1 });
        if dir > 0 { 150 } else { 1650 }
    } else {
        return None;
    };

    let gust = Step::Swift {
        aim: gust_aim,
        power: 100,
    };
    let tail = match best {
        Some((c, retreat, _)) => Step::Cast {
            slot: c.slot,
            aim: c.aim,
            power: c.power,
            retreat: *retreat,
            only_if_arrived: false,
            allow_self_blast: true,
        },
        None => Step::EndTurn,
    };
    let steps = vec![gust, tail];
    let slot = best.map(|(c, _, _)| c.slot);
    let out = verify_plan(sim, info, seat, roles, &steps, slot).await;
    let ref_score = best.map_or(baseline.score, |(_, _, o)| o.score.max(baseline.score));
    if out.clean && out.score > ref_score + 15 {
        Some(TurnPlan { steps })
    } else {
        None
    }
}

/// Candidate Swift movement plans (`Blink`, `Grapple`, `Bridge`) for escaping danger or breaking
/// out of a blocked pocket.
fn swift_movement_candidates(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    toward: i32,
    climb: bool,
) -> Vec<Vec<Step>> {
    if check_swift(sim, info, me.id).is_err() {
        return Vec::new();
    }
    let Some(u) = swift_utility(sim, info, me) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let dir_step = |d: i32| if d > 0 { Dir::Right } else { Dir::Left };
    match u.kind {
        UtilityKind::Blink => {
            let angles: [i32; 8] = if climb {
                if toward > 0 {
                    [450, 600, 300, 1350, 1200, 1500, 750, 1050]
                } else {
                    [1350, 1200, 1500, 450, 600, 300, 1050, 750]
                }
            } else if toward > 0 {
                [350, 600, 1450, 1200, 200, 1600, 750, 1050]
            } else {
                [1450, 1200, 350, 600, 1600, 200, 1050, 750]
            };
            let range = i32::from(u.range);
            for aim in angles {
                let a = angle_from_decideg(aim);
                let (cx, sy) = (sim::trig::cos(a), -sim::trig::sin(a));
                let d = range * 90 / 100;
                let dest_x = me.pos.x + cx * d / 16_384;
                let dest_y = me.pos.y + sy * d / 16_384;
                let blocked = (4..=d).step_by(4).any(|k| {
                    world::blocks(sim, me.pos.x + cx * k / 16_384, me.pos.y + sy * k / 16_384)
                });
                if blocked {
                    continue;
                }
                let Some(land_y) = world::stand_below(sim, dest_x, dest_y) else {
                    continue;
                };
                if climb && land_y > me.pos.y - 8 {
                    continue;
                }
                if land_y - dest_y > 55 {
                    continue;
                }
                out.push(vec![
                    Step::Swift { aim, power: 90 },
                    Step::Wait { ticks: 18 },
                ]);
                if out.len() >= 2 {
                    break;
                }
            }
        }
        UtilityKind::Grapple => {
            let angles: [i32; 4] = if toward > 0 {
                [500, 700, 1100, 1300]
            } else {
                [1300, 1100, 700, 500]
            };
            let range = i32::from(u.range);
            for aim in angles {
                let a = angle_from_decideg(aim);
                let (cx, sy) = (sim::trig::cos(a), -sim::trig::sin(a));
                let hits_anchor = (24..=range).step_by(4).any(|k| {
                    world::blocks(sim, me.pos.x + cx * k / 16_384, me.pos.y + sy * k / 16_384)
                });
                if hits_anchor {
                    out.push(vec![
                        Step::Swift { aim, power: 100 },
                        Step::Wait { ticks: 55 },
                    ]);
                    if out.len() >= 2 {
                        break;
                    }
                }
            }
        }
        UtilityKind::Bridge => {
            // Paint a bridge across a gap/hazard in our travel direction, then walk onto it.
            for d in [toward, -toward] {
                if world::walk_room(sim, me, d, 20) < 12 {
                    let aim = if d > 0 { 50 } else { 1750 };
                    out.push(vec![
                        Step::Swift { aim, power: 100 },
                        Step::Walk {
                            dir: dir_step(d),
                            px: 28,
                        },
                    ]);
                    break;
                }
            }
        }
        UtilityKind::Gust | UtilityKind::Cleanse => {}
    }
    out
}

/// Checks whether a post-rehearsal position `there` is safe and strictly safer than `me`.
fn is_safe_spot(
    sim: &Sim,
    roles: &MaterialRoles,
    me: &ArtificerView,
    there: &ArtificerView,
    require_walk_room: bool,
    max_escape_chip: u16,
) -> bool {
    if !there.alive || !there.grounded || there.hp.saturating_add(max_escape_chip) < me.hp {
        return false;
    }
    if matches!(world::danger(sim, there), Some(Danger::Hot { .. })) {
        return false;
    }
    if dense_gas_hazard_at(sim, there) {
        return false;
    }
    if there.standing_on.is_some_and(|m| world::dangerous(sim, m)) {
        return false;
    }
    let foot = analyze_footing(sim, roles, there);
    if foot.burning_underfoot {
        return false;
    }
    if require_walk_room {
        let room_l = world::walk_room(sim, there, -1, 16);
        let room_r = world::walk_room(sim, there, 1, 16);
        if room_l + room_r < 8 {
            return false;
        }
    }
    true
}

/// Good enough to stop at on the way to somewhere: a narrow ledge, or a tank of acid with its lid on.
fn will_do(
    sim: &Sim,
    roles: &MaterialRoles,
    me: &ArtificerView,
    there: &ArtificerView,
    closer: i32,
) -> bool {
    let chip = if me.hp > LOW_HP + 20 {
        APPROACH_CHIP + (closer / 40).clamp(0, 8) as u16 // clamped
    } else {
        APPROACH_CHIP
    };
    let hot = matches!(
        world::danger(sim, there),
        Some(Danger::Hot { burning, px, .. }) if burning || px < 3
    );
    there.alive
        && there.grounded
        && there.hp.saturating_add(chip) >= me.hp
        && !hot
        && !dense_gas_hazard_at(sim, there)
        && !there.standing_on.is_some_and(|m| world::dangerous(sim, m))
        && !analyze_footing(sim, roles, there).burning_underfoot
}

/// Proactive self-preservation escape when `me` starts the turn in hot terrain, on burning wood,
/// on a razor-thin overhang over lava/abyss, or threatened by rising Lava Tide.
#[allow(clippy::too_many_arguments)]
async fn escape_danger(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    allow_swift: bool,
    max_slots: u8,
    notes: &Notes,
) -> Option<Vec<Step>> {
    let foes = enemies(sim, me);
    let toward = foes
        .iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))
        .map_or(1, |w| if w.pos.x >= me.pos.x { 1 } else { -1 });
    let tide_y = lava_tide_y(sim, info, roles);
    let climbing = tide_y.is_some_and(|ty| me.pos.y + 44 >= ty);
    let hot_now =
        matches!(world::danger(sim, me), Some(Danger::Hot { .. })) || dense_gas_hazard_at(sim, me);
    let dir_of = |d: i32| if d > 0 { Dir::Right } else { Dir::Left };

    let mut plans: Vec<Vec<Step>> = Vec::new();
    if allow_swift {
        plans.extend(swift_movement_candidates(sim, info, me, toward, climbing));
    }

    if climbing {
        // Rising Lava Tide: prioritize climbing to higher ledges FIRST before walking sideways.
        for dx in [36, -36, 68, -68] {
            let x = me.pos.x + toward * dx;
            let search_top = (me.pos.y - 80).max(16);
            if let Some(y) = world::stand_below(sim, x, search_top)
                && y < me.pos.y - 8
            {
                plans.push(vec![Step::MoveTo {
                    x,
                    y,
                    max_ticks: 240,
                }]);
            }
        }
    } else {
        // Walk away from immediate fire/burning wood/acid/overhang in both directions.
        // Note: when already standing on hot cells (`hot_now`), `walk_room` stops immediately on
        // the adjacent hot cell, so also offer a direct walk out of the hazard patch.
        for dir in [-toward, toward] {
            let room = world::walk_room(sim, me, dir, REPOSITION_PX);
            let px = if room >= 12 {
                room as u16
            } else if hot_now {
                36
            } else {
                0
            };
            if px > 0 {
                plans.push(vec![Step::Walk {
                    dir: dir_of(dir),
                    px,
                }]);
            }
        }
        // MoveTo higher or clearer ground nearby.
        for dx in [-44, 44, -72, 72] {
            let x = me.pos.x + toward * dx;
            let search_top = (me.pos.y - 60).max(16);
            if let Some(y) = world::stand_below(sim, x, search_top) {
                plans.push(vec![Step::MoveTo {
                    x,
                    y,
                    max_ticks: 240,
                }]);
            }
        }
    }

    let baseline = verify_plan(sim, info, seat, roles, &[Step::EndTurn], None).await;
    notes.passing(baseline.score, baseline.self_hurt);
    let max_chip = if hot_now { 12 } else { 0 };
    let mut best_escape_only: Option<(i32, Vec<Step>)> = None;

    for mv in plans.into_iter().take(6) {
        let Some(r) = crate::control::rehearse_slowly(sim, info, seat, &mv).await else {
            continue;
        };
        if r.reports.len() != mv.len() || r.reports.iter().any(|x| !x.ok) {
            continue;
        }
        let Some(there) = active_view(&r.sim) else {
            continue;
        };
        if !is_safe_spot(&r.sim, roles, me, &there, false, max_chip) {
            continue;
        }
        if dist(there.pos.x - me.pos.x, there.pos.y - me.pos.y) < 10 {
            continue;
        }
        if climbing && there.pos.y > me.pos.y - 6 {
            continue;
        }

        // We found a genuinely safe spot! Try to cast from here.
        let cands = candidates(
            &r.sim,
            info,
            &there,
            BotKind::Tactical,
            max_slots,
            &Notes::default(),
        )
        .await;
        if cands.first().is_some_and(|c| c.score > 0) {
            let (best, _) = tactical(
                &r.sim,
                info,
                seat,
                roles,
                &there,
                &cands,
                SPOT_SHOTS,
                &Notes::default(),
            )
            .await;
            if let Some((c, retreat, out)) = best
                && (out.dealt > 0
                    || out.tactical_gain >= MIN_SETUP_GAIN
                    || out.score > baseline.score)
            {
                let mut full = mv;
                full.push(Step::Cast {
                    slot: c.slot,
                    aim: c.aim,
                    power: c.power,
                    retreat,
                    only_if_arrived: true,
                    allow_self_blast: true,
                });
                return Some(full);
            }
        }
        // Even without a cast, escaping danger and passing beats burning alive.
        let mut esc = mv;
        esc.push(Step::EndTurn);
        let esc_out = verify_plan(sim, info, seat, roles, &esc, None).await;
        if esc_out.clean
            && esc_out.score > baseline.score
            && best_escape_only
                .as_ref()
                .is_none_or(|b| esc_out.score > b.0)
        {
            notes.rehearsed(esc_out.score, &esc);
            best_escape_only = Some((esc_out.score, esc));
        }
    }

    best_escape_only.map(|(_, steps)| steps)
}

/// Tactical with no effective shot from here: try up to [`MAX_SPOTS`] moves, towards the nearest enemy
/// first (on foot, with `Blink`/`Grapple`/`Bridge` if ready, then `move_to`), and cast from the
/// first one whose best shot deals damage or achieves a real terrain/status setup. With none, take
/// the most promising move: a walk that stops short still counts, and so brings the next turn
/// closer.
#[allow(clippy::too_many_arguments)]
async fn reposition(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    allow_swift: bool,
    here: i32,
    max_slots: u8,
    route: Option<&route::Route>,
) -> Option<Vec<Step>> {
    let foe = enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))?;
    let toward = if foe.pos.x >= me.pos.x { 1 } else { -1 };
    let dir_of = |d: i32| if d > 0 { Dir::Right } else { Dir::Left };
    // How far off: along the way there, not through the rock in between.
    let left = |p: Px| match route {
        Some(r) => r.left(p),
        None => dist(foe.pos.x - p.x, foe.pos.y - p.y),
    };
    let gap = left(me.pos);
    // Along the way, a few px are only a shuffle on the spot.
    let least = if route.is_some() { WAY_STEP_PX } else { 12 };

    // Whoever stops short may still be in the air.
    let land = Step::Wait { ticks: LAND_TICKS };
    let mut moves: Vec<Vec<Step>> = Vec::new();
    // How many of the first moves follow the way around walls.
    let mut on_way = 0;
    // Not right into the rival's arms.
    let ahead = ((foe.pos.x - me.pos.x).abs() - ARMS_LENGTH_PX).clamp(0, APPROACH_PX);
    let room = world::walk_room(sim, me, toward, ahead);
    if room < ahead
        && let Some(r) = route
    {
        moves.extend(r.walks(sim, me).into_iter().map(|w| vec![w, land]));
        on_way = moves.len();
    }
    if room >= 16 {
        let walk = Step::Walk {
            dir: dir_of(toward),
            px: room as u16, // <= APPROACH_PX
        };
        moves.push(vec![walk, land]);
    }
    if allow_swift {
        moves.extend(swift_movement_candidates(sim, info, me, toward, false));
    }
    for dx in MOVE_SPOTS {
        // Where the walk ends anyway, or past the rival. Right above or below them, a step will do.
        if dx <= room || dx > ahead.max(REPOSITION_PX) {
            continue;
        }
        let x = me.pos.x + toward * dx;
        // The first surface at or below 40 px above us at that column.
        if let Some(y) = world::stand_below(sim, x, (me.pos.y - 40).max(16)) {
            let go = Step::MoveTo {
                x,
                y,
                max_ticks: APPROACH_TICKS,
            };
            moves.push(vec![go, land]);
        }
    }
    let back = world::walk_room(sim, me, -toward, REPOSITION_PX);
    if back >= 16 {
        let walk = Step::Walk {
            dir: dir_of(-toward),
            px: back as u16, // <= REPOSITION_PX
        };
        moves.push(vec![walk, land]);
    }

    let mut fallback: Option<(i32, Vec<Step>)> = None;
    let mut nearer: Option<(i32, Vec<Step>)> = None;
    let (mut tried, mut seen) = (0, Vec::<Px>::new());

    for (n, mv) in moves
        .into_iter()
        .take(MAX_MOVES + on_way.min(1))
        .enumerate()
    {
        if tried >= MAX_SPOTS {
            break;
        }
        let Some(r) = crate::control::rehearse_slowly(sim, info, seat, &mv).await else {
            continue;
        };
        // As rehearsed, or not at all: a move may stop short, but not fail.
        if r.reports.len() != mv.len() || r.reports.iter().any(|x| !x.ok && !x.partial) {
            continue;
        }
        let Some(there) = active_view(&r.sim) else {
            continue;
        };
        // A flight that runs out of fuel can end on the rim of a lava vat, whatever its way was.
        if n < on_way && route::brink(&r.sim, there.pos) && !route::brink(sim, me.pos) {
            continue;
        }
        let closer = gap - left(there.pos);
        if !is_safe_spot(&r.sim, roles, me, &there, true, APPROACH_CHIP)
            && !(n < on_way && closer >= WAY_STEP_PX && will_do(&r.sim, roles, me, &there, closer))
        {
            continue;
        }
        if dist(there.pos.x - me.pos.x, there.pos.y - me.pos.y) < 8
            || seen
                .iter()
                .any(|p| dist(there.pos.x - p.x, there.pos.y - p.y) < 8)
        {
            continue;
        }
        seen.push(there.pos);
        tried += 1;
        let cands = candidates(
            &r.sim,
            info,
            &there,
            BotKind::Tactical,
            max_slots,
            &Notes::default(),
        )
        .await;
        let d = left(there.pos);
        let top = cands.first().map_or(0, |c| c.score);
        if top > 0 {
            let (best, _) = tactical(
                &r.sim,
                info,
                seat,
                roles,
                &there,
                &cands,
                SPOT_SHOTS,
                &Notes::default(),
            )
            .await;
            if let Some((c, retreat, out)) = best
                && (out.dealt > 0 || out.tactical_gain >= MIN_SETUP_GAIN)
            {
                let mut steps = mv;
                steps.push(Step::Cast {
                    slot: c.slot,
                    aim: c.aim,
                    power: c.power,
                    retreat,
                    // A move that stopped short was rehearsed as it is.
                    only_if_arrived: r.reports.iter().all(|x| x.ok),
                    allow_self_blast: true,
                });
                return Some(steps);
            }
        }
        let mut steps = mv;
        steps.push(Step::EndTurn);
        if top > here.max(0) + 128 && d <= gap + 12 && fallback.as_ref().is_none_or(|f| top > f.0) {
            fallback = Some((top, steps));
        } else if d + least < gap && nearer.as_ref().is_none_or(|n| d < n.0) {
            nearer = Some((d, steps));
        }
    }
    fallback.or(nearer).map(|f| f.1)
}

/// Selects up to [`SHORTLIST_MAX`] candidates to replay (`artificer-spec.md` §6):
/// rank the best shot per Ultimate first (all seven can qualify), then the best shot of up to
/// [`SHORTLIST_SPELLS`] other spells, then the next best distinct shots overall.
fn shortlist_candidates(cands: &[Candidate], earned: impl Fn(u8) -> bool) -> Vec<Candidate> {
    let mut ult_best: Vec<Candidate> = Vec::new();
    let mut std_best: Vec<Candidate> = Vec::new();
    for slot in 0..sim::SLOTS as u8 {
        if let Some(c) = cands
            .iter()
            .find(|c| c.slot == slot && c.score > i32::MIN / 4)
        {
            if earned(slot) {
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
    // A second aim of a promising spell is worth more than the only one of a poor spell. In 92 studied
    // turns that found shots worth a fifth more, for the same six replays.
    std_best.truncate(SHORTLIST_SPELLS);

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
            s.slot != c.slot || angle_diff(s.aim, c.aim) > 60 || s.power.abs_diff(c.power) > 10
        }) {
            shortlist.push(*c);
        }
    }
    // Keep deterministic score-first order for replay evaluation tie-breaking.
    shortlist.sort_by(rank);
    shortlist
}

/// `c` as a step, with the way to get clear afterwards.
fn cast_step(
    sim: &Sim,
    info: &MatchInfo,
    roles: &MaterialRoles,
    me: &ArtificerView,
    c: &Candidate,
) -> (Retreat, Step) {
    let retreat = choose_retreat(sim, info, roles, me, c.aim, c.power);
    let step = Step::Cast {
        slot: c.slot,
        aim: c.aim,
        power: c.power,
        retreat,
        only_if_arrived: false,
        allow_self_blast: true,
    };
    (retreat, step)
}

/// The best of the first `shots` shortlisted shots by its real outcome (plus the pass baseline); `None` when every
/// shortlisted shot leaves the caster worse off than passing.
#[allow(clippy::too_many_arguments)]
async fn tactical(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    cands: &[Candidate],
    shots: usize,
    notes: &Notes,
) -> (Option<(Candidate, Retreat, VerifyOutcome)>, VerifyOutcome) {
    let book = info.book(seat).unwrap_or(&sim.tables().default_spellbook);
    let mut shortlist = shortlist_candidates(cands, |slot| is_ultimate(sim.tables(), book, slot));
    shortlist.truncate(shots);
    let cast = |c: &Candidate| cast_step(sim, info, roles, me, c);
    notes.guess(shortlist.first().map(|c| cast(c).1));
    let baseline = verify_plan(sim, info, seat, roles, &[Step::EndTurn], None).await;
    notes.passing(baseline.score, baseline.self_hurt);
    let mut best: Option<(Candidate, Retreat, VerifyOutcome)> = None;
    for (n, c) in shortlist.iter().enumerate() {
        let c = *c;
        let (retreat, step) = cast(&c);
        let out = verify_plan(sim, info, seat, roles, &[step], Some(c.slot)).await;
        notes.guess(shortlist.get(n + 1).map(|c| cast(c).1));
        if !out.clean {
            continue;
        }
        if out.score > baseline.score {
            notes.rehearsed(out.score, &[step]);
        } else if out.self_hurt <= baseline.self_hurt {
            notes.no_use(out.score, step);
        }
        if best.is_none_or(|(_, _, bo)| out.score > bo.score) {
            best = Some((c, retreat, out));
        }
    }
    let chosen = match best {
        // Cast only when a shot strictly beats passing (a tied 0-damage wall shot in a pocket
        // would repeat identically every turn: QA2 N6).
        Some((c, retreat, out)) if out.score > baseline.score => {
            let delta = VerifyOutcome {
                score: out.score,
                dealt: out.dealt - baseline.dealt,
                self_hurt: out.self_hurt,
                tactical_gain: out.tactical_gain - baseline.tactical_gain,
                clean: out.clean,
            };
            Some((c, retreat, delta))
        }
        _ => None,
    };
    (chosen, baseline)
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
    fn shortlist_prioritizes_earned_ultimates_within_the_replay_limit() {
        let cands: Vec<_> = (0..sim::SLOTS as u8)
            .rev()
            .map(|slot| Candidate {
                slot,
                aim: 200,
                power: 80,
                score: i32::from(slot) * 10,
                at: None,
            })
            .collect();
        let slots = |list: Vec<Candidate>| list.into_iter().map(|c| c.slot).collect::<Vec<_>>();

        // The lowest scores earn priority even when stored in the first two slots.
        let mixed = shortlist_candidates(&cands, |slot| slot < 2);
        assert_eq!(slots(mixed), [6, 5, 4, 3, 1, 0]);
        // With seven Ultimates, only the six highest scores fit.
        let heavy = shortlist_candidates(&cands, |_| true);
        assert_eq!(heavy.len(), SHORTLIST_MAX);
        assert_eq!(slots(heavy), [6, 5, 4, 3, 2, 1]);
    }

    /// Runs `work` to the end and counts its pieces: one for every previewed shot and every rehearsed
    /// tick. The same on every computer, however busy.
    fn pieces<F: std::future::Future>(work: F) -> (F::Output, u64) {
        use std::task::{Context, Poll, Waker};
        let mut work = std::pin::pin!(work);
        let mut cx = Context::from_waker(Waker::noop());
        let mut n = 0;
        loop {
            if let Poll::Ready(out) = work.as_mut().poll(&mut cx) {
                return (out, n);
            }
            n += 1;
        }
    }

    /// SB-2 (`artificer-spec.md` §6), counted in [`pieces`] of planning and not in time:
    /// 1. Slot-count scaling (apples-to-apples spell complexity, 4 ready slots vs 7 ready slots):
    ///    angle thinning + 6-shot shortlist keeps the work of a 7-slot plan within the 4-slot baseline.
    /// 2. Shipped seven-spell books (Ignis, Volta, Vial): preview-grid search (`candidates`) stays within
    ///    budget across all 7 slots, and the full plan with real Ultimates is reported.
    #[test]
    fn tactical_seven_slot_plan_work_stays_within_four_slot_baseline() {
        use std::sync::Arc;

        let set = content::load(&content::builtin::files()).expect("content");
        let tables = Arc::new(content::compile(&set).expect("compile"));
        let books: Vec<_> = content::starter::books(&tables)
            .expect("books")
            .into_iter()
            .map(|(b, _)| b)
            .collect();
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
            assert_eq!(
                init.seats[0].spellbook, *book,
                "benchmark used the fallback book"
            );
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
        // The bot looks at a repeated recipe once, so each copy has one level of Range more: another
        // recipe with as many rays and stages.
        let range = tables.modules.iter().position(|m| m.id == "range_up");
        let copy = |k: usize| {
            let mut spell = ignis.spells[k].clone();
            spell.0.push(sim::ModuleRef {
                module: range.expect("Range") as u8,
                material: None,
            });
            spell
        };
        let parity_book = sim::Spellbook {
            name: "Parity7".into(),
            spell_names: Default::default(),
            spells: [
                ignis.spells[0].clone(),
                ignis.spells[1].clone(),
                ignis.spells[2].clone(),
                ignis.spells[3].clone(),
                copy(0),
            ],
            ultimates: [copy(2), copy(3)],
            swift: ignis.swift,
        };
        sim::validate_spellbook(&tables, &parity_book).expect("parity book valid");

        let (mut parity_4, mut parity_7) = (0u64, 0u64);
        let mut parity_n = 0u32;
        for (_, level) in levels
            .iter()
            .filter(|(id, _)| matches!(*id, "drowned_apothecary" | "gallows_bridges"))
        {
            for seed in 1..=6u64 {
                let (sim, info) = round2_sim(level, &parity_book, seed);
                let seat = sim.turn().active_seat.expect("seat");
                let bot = Bot::new(BotKind::Tactical, seat);
                let notes = [Notes::default(), Notes::default()];
                let (p4, n4) = pieces(bot.think_slots(&sim, &info, 4, &notes[0]));
                let all = sim::SLOTS as u8;
                let (p7, n7) = pieces(bot.think_slots(&sim, &info, all, &notes[1]));
                parity_4 += n4;
                parity_7 += n7;
                assert!(!p4.steps.is_empty() && !p7.steps.is_empty());
                parity_n += 1;
            }
        }
        eprintln!(
            "Tactical slot-count scaling ({parity_n} parity states, same spell mix): \
             {parity_4} pieces with 4 slots, {parity_7} with 7"
        );
        // At most 1.20 times the work.
        assert!(
            parity_7 * 100 <= parity_4 * 120,
            "7-slot Tactical scaling regressed: {parity_7} pieces vs {parity_4} with 4 slots"
        );

        // 2. Real shipped seven-spell books: preview-grid budget stays flat across all 7 slots; report
        //    the full plan (including 240-cell / 5-copy Ultimate CA replays).
        let (mut cand_4, mut cand_7, mut shipped_7) = (0u64, 0u64, 0u64);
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
                    let search = |slots| {
                        let notes = Notes::default();
                        let kind = BotKind::Tactical;
                        pieces(candidates(&sim, &info, &me_view, kind, slots, &notes))
                    };
                    let ((c4, n4), (c7, n7)) = (search(4), search(sim::SLOTS as u8));
                    cand_4 += n4;
                    cand_7 += n7;
                    let bot = Bot::new(BotKind::Tactical, seat);
                    let notes = Notes::default();
                    let (p7, n) = pieces(bot.think_slots(&sim, &info, sim::SLOTS as u8, &notes));
                    shipped_7 += n;
                    assert!(!c4.is_empty() && !c7.is_empty() && !p7.steps.is_empty());
                    shipped_n += 1;
                }
            }
        }
        eprintln!(
            "Tactical shipped seven-spell books ({shipped_n} states): preview grid {cand_4} pieces \
             with 4 slots, {cand_7} with 7; full plans {shipped_7}"
        );
        // At most 1.25 times the work.
        assert!(
            cand_7 * 100 <= cand_4 * 125,
            "shipped seven-spell preview grid grew too much: {cand_7} pieces vs {cand_4}"
        );
    }
}

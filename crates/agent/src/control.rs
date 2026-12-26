//! Controllers (tech §5.1, §5.3): a [`TurnPlan`] compiled tick by tick into the same
//! `TickInput`s a human produces. Pure functions of the sim state and the controller's own
//! progress, so a seat driven by a controller replays exactly.
//!
//! Drive it on every tick the sim needs this seat's input:
//!
//! ```text
//! if sim.needs() == Needs::Input(seat) {
//!     if ctl.wants_plan(&sim) { ctl.set_plan(&sim, plan) }   // once per Action phase
//!     let input = ctl.input(&sim, &info);
//!     sim.tick(input, &mut events);
//!     ctl.observe(&events);                                  // picks up InputRejected
//! }
//! ```
//!
//! Movement is greedy and literal except where noted: `move_to` and the walking retreat
//! policies refuse to step onto an unsafe drop (more than [`SAFE_DROP`] px, the abyss, or a
//! dangerous material); `walk` and `hover` do what they are told.

use std::collections::VecDeque;

use serde::Serialize;
use sim::buttons::{HOVER, LEFT, RIGHT};
use sim::{
    Act, ArtificerId, ArtificerView, DamageCause, SeatId, Sim, SimEvent, TickInput, TurnPhase,
};

use crate::action::{
    Retreat, Step, TurnPlan, check_cast, check_cast_stroke, check_swift, reject_text, self_blast,
    swift_name,
};
use crate::footwork::{Brake, Footwork, Lift, brakes, can_rise};
use crate::world::{near_edge, safe_ahead, top_left};
use crate::{MatchInfo, angle_from_decideg};

/// Drops a walking controller will take on purpose (falls over 70 px hurt, CD §1.2).
pub const SAFE_DROP: i32 = 60;
/// How far a walking artificer slides after letting go, rounded up (1 px/tick, friction 48).
const GROUND_STOP_PX: i32 = 4;
/// A movement step that makes no horizontal progress for this many ticks is blocked.
const STALL_TICKS: u16 = 6;
/// Retreat hover bursts last at most this long before falling back to walking.
const RETREAT_HOVER_TICKS: u16 = 45;
/// Walking and hovering retreat policies stop this far (px across) from where the retreat
/// began (QA2 N1: a whole retreat window of walking carried artificers 180-230 px into edge
/// pockets).
pub const RETREAT_MAX_PX: i32 = 72;
/// Retreat hover bursts stop rising this far above the start: higher, nothing below is within
/// a safe drop and the airborne rescue flies on looking for footing.
const RETREAT_RISE_PX: i32 = 24;
/// Before a cast (or the end of the plan), a artificer still sliding on the ground is let come to
/// rest for at most this many ticks, so the cast leaves from where it stands (QA2 N3: a shot
/// fired at walking speed hit its own caster, which the preview cannot show).
const SETTLE_TICKS: u16 = 24;
/// A `move_to` wedged with no movement either way for this many ticks backs off and climbs.
const WEDGED_TICKS: u16 = 8;
/// Ticks of one back-off (away from the target, hovering); at most [`MAX_BACKOFFS`] per step.
const BACKOFF_TICKS: u16 = 24;
/// Following a way ends when the next point comes no closer for this long.
const NO_HEADWAY_TICKS: u16 = 50;
const AFLOAT_TICKS: u16 = 15;
/// A jump without fuel goes 35 px up at normal gravity.
const MAX_JUMP_PX: i32 = 34;
/// It steps off ledges up to this high without hovering.
const LEDGE_PX: i32 = 12;
const MAX_BACKOFFS: u8 = 2;

/// The outcome of one step (tech §5.3: `{ok, reason?, ended_at?, events}`; events are the
/// observation's job).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StepReport {
    /// 0-based index in the plan as submitted this turn.
    pub step: usize,
    pub name: &'static str,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Did part of what was asked: blocked sideways, cut short. `ok` is then `false`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
    /// What happened, for steps that succeed too (a swift's utility and aim).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The artificer's hitbox centre when the step ended.
    pub ended_at: [i32; 2],
    /// Displacement over the step, `[dx, dy]` (y down).
    pub moved: [i32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Walk {
        start_x: i32,
    },
    Hover {
        left: u16,
        done: u16,
    },
    MoveTo,
    Wait {
        left: u16,
    },
    Follow {
        /// The next point.
        at: usize,
        /// The nearest it has been to that point, and when, in ticks of the step.
        best: i32,
        since: u16,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Progress {
    run: Run,
    ticks: u16,
    last_x: i32,
    last_y: i32,
    stall: u16,
    /// Ticks without vertical movement.
    stall_y: u16,
    /// Ticks a sideways hover made no horizontal progress.
    side_blocked: u16,
    start: [i32; 2],
    start_hover: u8,
    /// `move_to` is hovering across a gap towards footing it saw on the far side.
    crossing: bool,
    /// Ticks left of a `move_to` back-off (wedged under a ceiling against a step).
    backoff: u16,
    backoffs: u8,
    /// After a back-off: hover towards the target until past this column (the wedge).
    climb_past: Option<i32>,
    /// Highest (smallest) top-left `y` since the artificer was last grounded or hovering, for
    /// braking falls before `FALL_SAFE_PX` (QA3 R1).
    air_top: i32,
    /// `move_to` reached the target window while airborne and is descending gently to land.
    landing: bool,
    /// Fall damage taken during this step (a `move_to` that hurts on landing is never `ok`).
    fall_dmg: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RetreatRun {
    policy: Retreat,
    /// Resolved walking direction (for `flee`), `0` until the first retreat tick.
    dir: i32,
    ticks: u16,
    last_x: i32,
    stall: u16,
    hover_ticks: u16,
    crossing: bool,
    /// Where the retreat began (for [`RETREAT_MAX_PX`] and [`RETREAT_RISE_PX`]).
    start_x: i32,
    start_y: i32,
    air_top: i32,
    feet: Footwork,
}

/// Runs one seat's plan.
#[derive(Clone, Debug)]
pub struct Controller {
    pub seat: SeatId,
    /// Pass when the plan runs out without a cast or `end_turn` (all-at-once agents and bots).
    /// Turn it off for one-step-at-a-time agents, which are asked for more instead.
    pub auto_pass: bool,
    turn: Option<u32>,
    steps: VecDeque<Step>,
    /// Index of the front of `steps` in this turn's submissions.
    next_index: usize,
    cur: Option<Progress>,
    retreat: Option<RetreatRun>,
    /// Aim of the planned cast, held on every tick (the HUD and a steerable brush read it).
    aim: i32,
    /// Report index of the step whose act the last tick carried.
    pending_act: Option<usize>,
    /// Swift step awaiting post-tick position update: `(report_index, start_pos, is_blink)`.
    pending_swift: Option<(usize, [i32; 2], bool)>,
    finished: bool,
    reports: Vec<StepReport>,
    /// Where the current step started (for `moved`).
    step_start: Option<[i32; 2]>,
    /// The first movement step this turn that did not arrive: `(1-based step, reason)`.
    short: Option<(usize, String)>,
    /// Ticks spent letting the artificer come to rest before the final step.
    settle: u16,
    /// The last input was a settling tick (for [`rehearse`]).
    settling: bool,
    /// Active artificer driven on the last `input()` tick (for fall-damage observation).
    active_artificer: Option<ArtificerId>,
    lift: Lift,
}

impl Controller {
    pub fn new(seat: SeatId) -> Controller {
        Controller {
            seat,
            auto_pass: true,
            turn: None,
            steps: VecDeque::new(),
            next_index: 0,
            cur: None,
            retreat: None,
            aim: 900,
            pending_act: None,
            pending_swift: None,
            finished: false,
            reports: Vec::new(),
            step_start: None,
            short: None,
            settle: 0,
            settling: false,
            active_artificer: None,
            lift: Lift::default(),
        }
    }

    fn me(sim: &Sim) -> Option<ArtificerView> {
        let id = sim.turn().active_artificer?;
        sim.artificers().into_iter().find(|w| w.id == id)
    }

    fn sync_turn(&mut self, sim: &Sim) {
        let t = sim.turn().turn;
        if self.turn != Some(t) {
            self.turn = Some(t);
            self.steps.clear();
            self.next_index = 0;
            self.cur = None;
            self.retreat = None;
            self.pending_act = None;
            self.pending_swift = None;
            self.finished = false;
            self.aim = 900;
            self.reports.clear();
            self.step_start = None;
            self.short = None;
            self.settle = 0;
            self.settling = false;
            self.active_artificer = None;
        }
    }

    /// True when it is this seat's `Action` phase and there is nothing left to run.
    pub fn wants_plan(&mut self, sim: &Sim) -> bool {
        let t = sim.turn();
        if t.phase != TurnPhase::Action || t.active_seat != Some(self.seat) {
            return false;
        }
        self.sync_turn(sim);
        !self.finished && self.steps.is_empty() && self.cur.is_none()
    }

    /// Queues `plan` for the current turn (after any steps still queued). The plan should have
    /// passed [`TurnPlan::check`]; steps that turn out illegal are reported, never sent.
    pub fn set_plan(&mut self, sim: &Sim, plan: &TurnPlan) {
        self.sync_turn(sim);
        if self.finished {
            return;
        }
        self.steps.extend(plan.steps.iter().copied());
    }

    /// Reports of this turn's steps so far.
    pub fn reports(&self) -> &[StepReport] {
        &self.reports
    }

    /// The artificer being driven, if it is this seat's turn.
    pub fn artificer(&self, sim: &Sim) -> Option<ArtificerId> {
        let t = sim.turn();
        (t.active_seat == Some(self.seat))
            .then_some(t.active_artificer)
            .flatten()
    }

    /// Feeds back the events of the tick that consumed the last input.
    pub fn observe(&mut self, events: &[SimEvent]) {
        if let (Some(p), Some(me)) = (&mut self.cur, self.active_artificer) {
            for ev in events {
                if let SimEvent::Damage {
                    artificer,
                    amount,
                    cause: DamageCause::Fall,
                    ..
                } = *ev
                    && artificer == me
                {
                    p.fall_dmg = p.fall_dmg.saturating_add(amount);
                }
            }
        }
        let Some(i) = self.pending_act.take() else {
            return;
        };
        for ev in events {
            if let SimEvent::InputRejected { seat, reason } = ev
                && *seat == self.seat
                && let Some(r) = self.reports.get_mut(i)
            {
                r.ok = false;
                r.reason = Some(format!("the sim rejected it: {}", reject_text(*reason)));
                if self.pending_swift.is_some_and(|(si, _, _)| si == i) {
                    self.pending_swift = None;
                }
            }
        }
    }

    fn report(
        &mut self,
        step: &Step,
        ok: bool,
        reason: Option<String>,
        me: &ArtificerView,
    ) -> usize {
        let partial = reason.as_deref().is_some_and(|r| r.starts_with("partial"));
        self.push_report(step, ok, partial, reason, None, me)
    }

    fn push_report(
        &mut self,
        step: &Step,
        ok: bool,
        partial: bool,
        reason: Option<String>,
        note: Option<String>,
        me: &ArtificerView,
    ) -> usize {
        let start = self.step_start.take().unwrap_or([me.pos.x, me.pos.y]);
        let movement = matches!(
            step,
            Step::Walk { .. } | Step::Hover { .. } | Step::MoveTo { .. } | Step::Follow { .. }
        );
        if movement && !ok && self.short.is_none() {
            self.short = Some((
                self.next_index + 1,
                reason.clone().unwrap_or_else(|| "did not arrive".into()),
            ));
        }
        self.reports.push(StepReport {
            step: self.next_index,
            name: step.name(),
            ok,
            reason,
            partial,
            note,
            ended_at: [me.pos.x, me.pos.y],
            moved: [me.pos.x - start[0], me.pos.y - start[1]],
        });
        self.next_index += 1;
        self.reports.len() - 1
    }

    /// The input for the next tick. Call only when the sim needs this seat's input.
    pub fn input(&mut self, sim: &Sim, info: &MatchInfo) -> TickInput {
        self.sync_turn(sim);
        let t = sim.turn();
        let Some(me) = Controller::me(sim) else {
            return TickInput::default();
        };
        if let Some((i, start, is_blink)) = self.pending_swift.take()
            && let Some(r) = self.reports.get_mut(i)
        {
            r.ended_at = [me.pos.x, me.pos.y];
            r.moved = [me.pos.x - start[0], me.pos.y - start[1]];
            if is_blink
                && r.ok
                && r.moved == [0, 0]
                && let Some(note) = &mut r.note
            {
                note.push_str(" (blocked: did not move)");
            }
        }
        self.active_artificer = Some(me.id);
        let idle = TickInput {
            aim: angle_from_decideg(self.aim),
            ..TickInput::default()
        };
        let mut input = match t.phase {
            TurnPhase::Action => self.action_input(sim, info, &me, t.ticks_left),
            TurnPhase::Retreat => match self.retreat {
                Some(mut r) => {
                    let buttons = retreat_buttons(sim, &me, &mut r);
                    self.retreat = Some(r);
                    TickInput { buttons, ..idle }
                }
                None => idle,
            },
            _ => idle,
        };
        input.buttons = self.lift.press(&me, input.buttons);
        input
    }

    fn action_input(
        &mut self,
        sim: &Sim,
        info: &MatchInfo,
        me: &ArtificerView,
        ticks_left: Option<u32>,
    ) -> TickInput {
        if let Some(Step::Cast { aim, .. }) = self.steps.back() {
            self.aim = *aim;
        }
        let aim = angle_from_decideg(self.aim);
        // Out of time: drop pending movement so a planned cast still happens.
        if ticks_left.is_some_and(|l| l <= 2)
            && self.steps.iter().any(Step::is_final)
            && !self.steps.front().is_some_and(Step::is_final)
        {
            if let Some(step) = self.steps.pop_front() {
                self.cur = None;
                self.report(&step, false, Some("the action timer ran out".into()), me);
            }
            while self.steps.front().is_some_and(|s| !s.is_final()) {
                if let Some(step) = self.steps.pop_front() {
                    self.report(&step, false, Some("skipped: out of time".into()), me);
                }
            }
        }
        self.settling = false;
        // At most one step finishes per pass; bounded by the queue length.
        for _ in 0..=self.steps.len() {
            let Some(step) = self.steps.front().copied() else {
                break;
            };
            if step.is_final()
                && let Some(i) = self.settle_input(me, aim)
            {
                return i;
            }
            match step {
                Step::Cast {
                    slot,
                    aim: dd,
                    power,
                    retreat,
                    only_if_arrived,
                    allow_self_blast,
                } => {
                    self.steps.pop_front();
                    let Some(artificer) = sim.turn().active_artificer else {
                        break;
                    };
                    let guard = match &self.short {
                        Some((n, why)) if only_if_arrived => Err(format!(
                            "not cast: step {n} did not arrive ({why}); you are at [{}, {}]. \
                             Set only_if_arrived: false to cast from wherever you end up",
                            me.pos.x, me.pos.y
                        )),
                        _ if !allow_self_blast => {
                            match self_blast(sim, info, artificer, slot, dd, power) {
                                Some(why) => Err(why),
                                None => Ok(()),
                            }
                        }
                        _ => Ok(()),
                    };
                    match guard.and_then(|()| check_cast(sim, info, artificer, slot)) {
                        Ok(()) => {
                            // QA2 N8 & QA3 R3: snap a mid-air target to the footing below it, and
                            // a target buried inside solid terrain to the surface above it first.
                            let (retreat, note) = match retreat {
                                Retreat::To([x, y]) => {
                                    use crate::world::RetreatSnap;
                                    match crate::world::snap_retreat_target(sim, x, y) {
                                        RetreatSnap::Keep => (retreat, None),
                                        RetreatSnap::MidAir(sy) => (
                                            Retreat::To([x, sy]),
                                            Some(format!(
                                                "retreat target [{x}, {y}] is mid-air; retreating to \
                                                 the footing under it at [{x}, {sy}]"
                                            )),
                                        ),
                                        RetreatSnap::BuriedAbove(sy) => (
                                            Retreat::To([x, sy]),
                                            Some(format!(
                                                "retreat target [{x}, {y}] is inside solid terrain; \
                                                 retreating to the surface above it at [{x}, {sy}]"
                                            )),
                                        ),
                                        RetreatSnap::BuriedBelow(sy) => (
                                            Retreat::To([x, sy]),
                                            Some(format!(
                                                "retreat target [{x}, {y}] is inside solid terrain \
                                                 (no surface above); retreating to the footing \
                                                 under it at [{x}, {sy}]"
                                            )),
                                        ),
                                        RetreatSnap::Abyss => (
                                            retreat,
                                            Some(format!(
                                                "retreat target [{x}, {y}] has no footing under it \
                                                 (the abyss): you will fall once the fuel runs out"
                                            )),
                                        ),
                                        RetreatSnap::Blocked => (
                                            retreat,
                                            Some(format!(
                                                "retreat target [{x}, {y}] is inside solid terrain \
                                                 with no open footing in that column"
                                            )),
                                        ),
                                    }
                                }
                                r => (r, None),
                            };
                            let i = self.push_report(&step, true, false, None, note, me);
                            self.pending_act = Some(i);
                            self.finished = true;
                            self.retreat = Some(RetreatRun {
                                policy: retreat,
                                dir: 0,
                                ticks: 0,
                                last_x: me.pos.x,
                                stall: 0,
                                hover_ticks: 0,
                                crossing: false,
                                start_x: me.pos.x,
                                start_y: me.pos.y,
                                air_top: top_left(me).1,
                                feet: Default::default(),
                            });
                            return TickInput {
                                buttons: 0,
                                aim: angle_from_decideg(dd),
                                act: Some(Act::Cast { slot, power }),
                            };
                        }
                        Err(m) => {
                            self.report(&step, false, Some(m), me);
                        }
                    }
                }
                Step::CastStroke {
                    slot,
                    stroke,
                    retreat,
                    only_if_arrived,
                } => {
                    self.steps.pop_front();
                    let Some(artificer) = sim.turn().active_artificer else {
                        break;
                    };
                    let guard = match &self.short {
                        Some((n, why)) if only_if_arrived => Err(format!(
                            "not cast: step {n} did not arrive ({why}); you are at [{}, {}]. \
                             Set only_if_arrived: false to cast from wherever you end up",
                            me.pos.x, me.pos.y
                        )),
                        _ => Ok(()),
                    };
                    match guard.and_then(|()| check_cast_stroke(sim, info, artificer, slot, stroke))
                    {
                        Ok(()) => {
                            let (retreat, note) = match retreat {
                                Retreat::To([x, y]) => {
                                    use crate::world::RetreatSnap;
                                    match crate::world::snap_retreat_target(sim, x, y) {
                                        RetreatSnap::Keep => (retreat, None),
                                        RetreatSnap::MidAir(sy) => (
                                            Retreat::To([x, sy]),
                                            Some(format!(
                                                "retreat target [{x}, {y}] is mid-air; retreating to \
                                                 the footing under it at [{x}, {sy}]"
                                            )),
                                        ),
                                        RetreatSnap::BuriedAbove(sy) => (
                                            Retreat::To([x, sy]),
                                            Some(format!(
                                                "retreat target [{x}, {y}] is inside solid terrain; \
                                                 retreating to the surface above it at [{x}, {sy}]"
                                            )),
                                        ),
                                        RetreatSnap::BuriedBelow(sy) => (
                                            Retreat::To([x, sy]),
                                            Some(format!(
                                                "retreat target [{x}, {y}] is inside solid terrain \
                                                 (no surface above); retreating to the footing \
                                                 under it at [{x}, {sy}]"
                                            )),
                                        ),
                                        RetreatSnap::Abyss => (
                                            retreat,
                                            Some(format!(
                                                "retreat target [{x}, {y}] has no footing under it \
                                                 (the abyss): you will fall once the fuel runs out"
                                            )),
                                        ),
                                        RetreatSnap::Blocked => (
                                            retreat,
                                            Some(format!(
                                                "retreat target [{x}, {y}] is inside solid terrain \
                                                 with no open footing in that column"
                                            )),
                                        ),
                                    }
                                }
                                r => (r, None),
                            };
                            let p0 = stroke.pts[0];
                            let (dx, dy) = (i32::from(p0.0) - me.pos.x, i32::from(p0.1) - me.pos.y);
                            let cast_aim = if dx != 0 || dy != 0 {
                                let a = crate::obs::bearing(dx, -dy);
                                self.aim = crate::decideg_from_angle(a);
                                a
                            } else {
                                aim
                            };
                            let i = self.push_report(&step, true, false, None, note, me);
                            self.pending_act = Some(i);
                            self.finished = true;
                            self.retreat = Some(RetreatRun {
                                policy: retreat,
                                dir: 0,
                                ticks: 0,
                                last_x: me.pos.x,
                                stall: 0,
                                hover_ticks: 0,
                                crossing: false,
                                start_x: me.pos.x,
                                start_y: me.pos.y,
                                air_top: top_left(me).1,
                                feet: Default::default(),
                            });
                            return TickInput {
                                buttons: 0,
                                aim: cast_aim,
                                act: Some(Act::CastStroke { slot, stroke }),
                            };
                        }
                        Err(m) => {
                            self.report(&step, false, Some(m), me);
                        }
                    }
                }
                Step::EndTurn => {
                    self.steps.pop_front();
                    let i = self.report(&step, true, None, me);
                    self.pending_act = Some(i);
                    self.finished = true;
                    return TickInput {
                        aim,
                        act: Some(Act::EndTurn),
                        ..TickInput::default()
                    };
                }
                Step::Swift { aim: dd, power } => {
                    self.steps.pop_front();
                    let Some(artificer) = sim.turn().active_artificer else {
                        break;
                    };
                    match check_swift(sim, info, artificer) {
                        Ok(()) => {
                            let is_blink = me
                                .seat
                                .and_then(|s| info.book(s))
                                .or(Some(&sim.tables().default_spellbook))
                                .and_then(|b| sim.tables().utilities.get(usize::from(b.swift.0)))
                                .is_some_and(|u| u.kind == sim::tables::UtilityKind::Blink);
                            let note = format!(
                                "{} at {:.1}° power {power}%",
                                swift_name(sim, info, artificer),
                                f64::from(dd) / 10.0
                            );
                            let start = [me.pos.x, me.pos.y];
                            let i = self.push_report(&step, true, false, None, Some(note), me);
                            self.pending_act = Some(i);
                            self.pending_swift = Some((i, start, is_blink));
                            return TickInput {
                                buttons: 0,
                                aim: angle_from_decideg(dd),
                                act: Some(Act::Swift { power }),
                            };
                        }
                        Err(m) => {
                            self.report(&step, false, Some(m), me);
                        }
                    }
                }
                Step::Walk { .. }
                | Step::Hover { .. }
                | Step::MoveTo { .. }
                | Step::Follow { .. }
                | Step::Wait { .. } => match self.start_movement(sim, me, step) {
                    Ok(buttons) => {
                        return TickInput {
                            buttons,
                            aim,
                            act: None,
                        };
                    }
                    Err((ok, reason)) => {
                        self.steps.pop_front();
                        self.cur = None;
                        self.report(&step, ok, reason, me);
                    }
                },
            }
        }
        if self.steps.is_empty()
            && self.cur.is_none()
            && let Some(i) = self.settle_input(me, aim)
        {
            return i;
        }
        if self.steps.is_empty() && !self.finished && self.auto_pass {
            self.finished = true;
            return TickInput {
                aim,
                act: Some(Act::EndTurn),
                ..TickInput::default()
            };
        }
        TickInput {
            aim,
            ..TickInput::default()
        }
    }

    /// Movement done and a cast (or the end of the plan) next: a artificer still sliding on the
    /// ground comes to rest first, for at most [`SETTLE_TICKS`].
    fn settle_input(&mut self, me: &ArtificerView, aim: sim::Angle) -> Option<TickInput> {
        let moved = self.reports.iter().any(|r| r.moved != [0, 0]);
        if self.finished || !moved || !me.grounded || me.vx == 0 || self.settle >= SETTLE_TICKS {
            return None;
        }
        self.settle += 1;
        self.settling = true;
        Some(TickInput {
            // Ground friction brakes; the opposite button would set the walking speed the
            // other way.
            buttons: 0,
            aim,
            act: None,
        })
    }

    #[allow(clippy::type_complexity)]
    fn start_movement(
        &mut self,
        sim: &Sim,
        me: &ArtificerView,
        step: Step,
    ) -> Result<u8, (bool, Option<String>)> {
        if self.cur.is_none() {
            self.step_start = Some([me.pos.x, me.pos.y]);
        }
        self.movement(sim, me, step)
    }

    /// Buttons for one tick of a movement step, or `Err((ok, reason))` when it has ended.
    /// A reason starting `partial` marks a step that did some of what was asked.
    #[allow(clippy::type_complexity)]
    fn movement(
        &mut self,
        sim: &Sim,
        me: &ArtificerView,
        step: Step,
    ) -> Result<u8, (bool, Option<String>)> {
        let mut p = self.cur.unwrap_or(Progress {
            run: match step {
                Step::Walk { .. } => Run::Walk { start_x: me.pos.x },
                Step::Hover { ticks, .. } => Run::Hover {
                    left: ticks,
                    done: 0,
                },
                Step::Wait { ticks } => Run::Wait { left: ticks },
                Step::Follow { .. } => Run::Follow {
                    at: 0,
                    best: i32::MAX,
                    since: 0,
                },
                _ => Run::MoveTo,
            },
            ticks: 0,
            last_x: me.pos.x,
            last_y: me.pos.y,
            stall: 0,
            stall_y: 0,
            side_blocked: 0,
            start: [me.pos.x, me.pos.y],
            start_hover: me.hover,
            crossing: false,
            backoff: 0,
            backoffs: 0,
            climb_past: None,
            air_top: top_left(me).1,
            landing: false,
            fall_dmg: 0,
        });
        let (_, cur_py) = top_left(me);
        if me.grounded || me.hovering {
            p.air_top = cur_py;
        } else {
            p.air_top = p.air_top.min(cur_py);
        }
        if me.pos.x == p.last_x {
            p.stall = p.stall.saturating_add(1);
        } else {
            p.stall = 0;
        }
        if me.pos.y == p.last_y {
            p.stall_y = p.stall_y.saturating_add(1);
        } else {
            p.stall_y = 0;
        }
        p.last_x = me.pos.x;
        p.last_y = me.pos.y;
        let (dx, dy) = (me.pos.x - p.start[0], me.pos.y - p.start[1]);
        let fuel = format!("hover fuel {} -> {}", p.start_hover, me.hover);
        let out = match (step, &mut p.run) {
            (Step::Walk { dir, px }, Run::Walk { start_x }) => {
                let moved = (me.pos.x - *start_x).abs();
                if moved >= i32::from(px) {
                    Err((true, None))
                } else if p.ticks > 0 && p.stall >= STALL_TICKS {
                    Err((
                        false,
                        Some(format!(
                            "{}: blocked after {moved} of {px} px (a wall or step over 3 px)",
                            if moved > 0 { "partial" } else { "blocked" }
                        )),
                    ))
                } else {
                    Ok(dir_button(dir.sign()))
                }
            }
            (Step::Hover { dir, ticks }, Run::Hover { left, done }) => {
                if dir.is_some() && p.ticks > 0 && p.stall > 0 {
                    p.side_blocked = p.side_blocked.saturating_add(1);
                }
                let boxed = p.ticks >= STALL_TICKS * 2
                    && p.stall >= STALL_TICKS
                    && p.stall_y >= STALL_TICKS;
                let side = match dir {
                    Some(d) if p.side_blocked >= STALL_TICKS && dx * d.sign() < 4 => format!(
                        "partial: sideways movement blocked (moved {dx:+} px across, {:+} px up)",
                        -dy
                    ),
                    _ => String::new(),
                };
                if *left == 0 {
                    if side.is_empty() {
                        Err((true, None))
                    } else {
                        Err((false, Some(format!("{side}; {fuel}"))))
                    }
                } else if boxed {
                    Err((
                        false,
                        Some(format!(
                            "{}: boxed in, no movement for {STALL_TICKS} ticks after {done} of \
                             {ticks} ticks (moved [{dx:+}, {dy:+}]); {fuel}",
                            if dx != 0 || dy != 0 {
                                "partial"
                            } else {
                                "blocked"
                            }
                        )),
                    ))
                } else if me.hover == 0 && (*done > 0 || !me.grounded) {
                    Err((
                        false,
                        Some(format!(
                            "partial: hover fuel ran out after {done} of {ticks} ticks \
                             (moved [{dx:+}, {dy:+}])"
                        )),
                    ))
                } else {
                    *left -= 1;
                    *done += 1;
                    Ok(HOVER | dir.map_or(0, |d| dir_button(d.sign())))
                }
            }
            (Step::Wait { .. }, Run::Wait { left }) => {
                if *left == 0 {
                    Err((true, None))
                } else {
                    *left -= 1;
                    Ok(0)
                }
            }
            (Step::MoveTo { x, y, max_ticks }, Run::MoveTo) => {
                let far = crate::world::dist(x - me.pos.x, y - me.pos.y);
                let part = if dx != 0 || dy != 0 {
                    "partial"
                } else {
                    "blocked"
                };
                // Wedged (QA2 N5: a step up ahead, a ceiling 1 px over the head, so walking,
                // stepping and hovering all stall): back away from the target hovering, then
                // seek again, which climbs the first wall it meets.
                let away = -(x - me.pos.x).signum();
                if p.backoff == 0
                    && p.backoffs < MAX_BACKOFFS
                    && p.stall >= WEDGED_TICKS
                    && p.stall_y >= WEDGED_TICKS
                    && me.hover > 0
                    && away != 0
                {
                    p.backoff = BACKOFF_TICKS;
                    p.backoffs += 1;
                    p.climb_past = Some(me.pos.x - away * (crate::world::W + 4));
                }
                let seek_out = if p.landing {
                    // Reached target window while airborne: descend gently until grounded (QA3 R1).
                    if me.grounded {
                        p.landing = false;
                        if p.fall_dmg > 0 {
                            Seek::Unsafe(format!("landed with {} HP fall damage", p.fall_dmg))
                        } else if (x - me.pos.x).abs() <= 2 && (y - me.pos.y).abs() <= 10 {
                            Seek::Arrived
                        } else if (y - me.pos.y).abs() <= 10 {
                            // Landed within vertical tolerance after drifting horizontally: walk
                            // the remaining few pixels on foot.
                            seek(sim, me, x, y, p.stall, p.air_top, &mut p.crossing, true)
                        } else {
                            Seek::Unsafe(
                                "target is in mid-air; landed safely on the footing below".into(),
                            )
                        }
                    } else if !footing_below(sim, me) {
                        Seek::Unsafe("airborne over an unsafe drop while landing".into())
                    } else {
                        let (px, py) = top_left(me);
                        let dx_t = x - me.pos.x;
                        let h = if dx_t.abs() > 1
                            && safe_ahead(sim, px, py, dx_t.signum(), SAFE_DROP)
                        {
                            guarded(sim, me, dx_t.signum())
                        } else if me.vx != 0 {
                            dir_button(-me.vx.signum())
                        } else {
                            coast(sim, me)
                        };
                        let brake = me.hover > 0 && brakes(me, Brake::Early { air_top: p.air_top });
                        Seek::Go(h | if brake { HOVER } else { 0 })
                    }
                } else if p.backoff > 0 {
                    p.backoff -= 1;
                    let h = guarded(sim, me, away);
                    if p.backoff == 0 || me.hover == 0 || h != dir_button(away) {
                        // Then hover towards the target at this height until footing.
                        p.backoff = 0;
                        p.stall = 0;
                        p.stall_y = 0;
                    }
                    Seek::Go(h | if me.hover > 0 { HOVER } else { 0 })
                } else if let Some(cx) = p.climb_past
                    && me.hover > 0
                    && (cx - me.pos.x) * away < 0
                {
                    // Up and over the obstacle (rising along it while blocked), as far as the
                    // wedge; ordinary seeking, with its drop guard, takes over past it.
                    if near_edge(sim, top_left(me).0, -away) {
                        p.climb_past = None;
                    }
                    let lift = p.stall >= 1
                        || me.vy > 0
                        || brakes(me, Brake::Early { air_top: p.air_top });
                    Seek::Go(dir_button(-away) | if lift { HOVER } else { 0 })
                } else {
                    p.climb_past = None;
                    let s = seek(sim, me, x, y, p.stall, p.air_top, &mut p.crossing, true);
                    match s {
                        Seek::Arrived if !me.grounded => {
                            // Never report `ok` while airborne (QA3 R1): land gently first.
                            p.landing = true;
                            if !footing_below(sim, me) {
                                Seek::Unsafe(
                                    "target is in mid-air with no safe footing below".into(),
                                )
                            } else {
                                let brake =
                                    me.hover > 0 && brakes(me, Brake::Early { air_top: p.air_top });
                                Seek::Go(coast(sim, me) | if brake { HOVER } else { 0 })
                            }
                        }
                        Seek::Arrived if p.fall_dmg > 0 => {
                            Seek::Unsafe(format!("took {} HP fall damage on the way", p.fall_dmg))
                        }
                        other => other,
                    }
                };
                match seek_out {
                    Seek::Arrived => Err((true, None)),
                    Seek::Unsafe(why) => Err((
                        false,
                        Some(format!(
                            "{part}: stopped {far} px from target: {why}; {fuel}"
                        )),
                    )),
                    Seek::Go(_) if p.ticks >= max_ticks => Err((
                        false,
                        Some(format!(
                            "{part}: max_ticks ({max_ticks}) used up {far} px from target; {fuel}"
                        )),
                    )),
                    Seek::Go(_) if p.backoff == 0 && p.stall >= 40 && p.stall_y >= 40 => Err((
                        false,
                        Some(format!(
                            "{part}: stuck for 40 ticks {far} px from target ({}); {fuel}",
                            if me.hover == 0 {
                                "hover fuel used up"
                            } else {
                                "a wall or ceiling blocks the way"
                            }
                        )),
                    )),
                    Seek::Go(b) => Ok(b),
                }
            }
            (Step::Follow { way, max_ticks }, Run::Follow { at, best, since }) => {
                let near = |q: Option<sim::Px>, r: i32| {
                    q.is_some_and(|q| {
                        (q.x - me.pos.x).abs() <= r && (q.y - me.pos.y).abs() <= r + 3
                    })
                };
                let point = |k: usize| way.points().nth(k);
                while point(*at + 1).is_some() && (near(point(*at), 3) || near(point(*at + 1), 3)) {
                    *at += 1;
                    *best = i32::MAX;
                }
                let left = way.points().len() - 1 - *at;
                if let Some(q) = point(*at) {
                    let gap = (q.x - me.pos.x).abs() + (q.y - me.pos.y).abs();
                    if gap < *best {
                        (*best, *since) = (gap, p.ticks);
                    }
                }
                let idle = p.ticks.saturating_sub(*since);
                // On an empty tank it can still jump, but no longer get up there.
                let dry = me.grounded
                    && me.hover == 0
                    && point(*at).is_some_and(|q| me.pos.y - q.y > MAX_JUMP_PX);
                let stuck = dry || idle >= NO_HEADWAY_TICKS;
                match point(*at) {
                    None => Err((false, Some("blocked: an empty way".into()))),
                    // Afloat, nobody ever stands.
                    q if left == 0 && near(q, 6) && (me.grounded || idle >= AFLOAT_TICKS) => {
                        Err((true, None))
                    }
                    _ if p.ticks >= max_ticks || stuck => Err((
                        false,
                        Some(format!(
                            "{}: {} with {left} points of the way left; {fuel}",
                            if dx != 0 || dy != 0 {
                                "partial"
                            } else {
                                "blocked"
                            },
                            if p.ticks >= max_ticks {
                                "out of time"
                            } else {
                                "stuck"
                            }
                        )),
                    )),
                    Some(q) => Ok(steer(sim, me, q, p.stall, p.air_top)),
                }
            }
            _ => Err((false, Some("internal: step state mismatch".into()))),
        };
        p.ticks = p.ticks.saturating_add(1);
        self.cur = out.is_ok().then_some(p);
        out
    }
}

/// Horizontal buttons for moving in `dir` without ending up somewhere unsafe: checks the column
/// past the airborne braking distance (air control is the only brake, 16 Fx/tick²) and brakes
/// against momentum that would carry the artificer into the edge margin, a long drop or a hazard.
fn guarded(sim: &Sim, me: &ArtificerView, dir: i32) -> u8 {
    let (px, py) = top_left(me);
    let toward = me.vx * dir; // Fx/tick in the direction of travel
    let brake = if me.grounded {
        // Walking speed is set at once and slides ~3 px to a stop on release (ground
        // friction 48 Fx/tick²): look that far ahead too.
        GROUND_STOP_PX
    } else if toward <= 0 {
        0
    } else {
        toward * toward / (2 * 16 * 256) + 1
    };
    if safe_ahead(sim, px + dir * brake, py, dir, SAFE_DROP)
        && !near_edge(sim, px + dir * brake, dir)
    {
        dir_button(dir)
    } else if !me.grounded && toward > 0 {
        dir_button(-dir)
    } else {
        0
    }
}

/// One tick towards the next point of a [`crate::action::Way`]: up only when below the line, and
/// slow enough in the air not to shoot past.
fn steer(sim: &Sim, me: &ArtificerView, to: sim::Px, stall: u16, air_top: i32) -> u8 {
    let (dx, dy) = (to.x - me.pos.x, to.y - me.pos.y);
    let dir = if dx.abs() > 1 { dx.signum() } else { 0 };
    // Where the present fall or rise leads in a moment: hover to be on the line then, not to be
    // above it now, or the flight bobs up and down.
    let soon = me.vy * 6 / 256;
    // Off a little ledge there is ground right below. Up is still a jump then, and it would hop along.
    let (px, py) = top_left(me);
    let ground = || {
        let below = py + crate::world::H..py + crate::world::H + LEDGE_PX;
        below
            .into_iter()
            .any(|y| (px..px + crate::world::W).any(|x| crate::world::blocks(sim, x, y)))
    };
    // On foot, a gentle rise is a slope or stairs until something stops it.
    let up = (me.grounded && dy < -6 && (dx.abs() < -dy || stall >= 2))
        || (!me.grounded && dy < soon && (dy < -6 || !ground()))
        || (dir != 0 && stall >= 3 && dy < 8)
        || brakes(me, Brake::Early { air_top });
    let lift = if up && can_rise(me) { HOVER } else { 0 };
    let toward = me.vx * dir;
    let side = if me.grounded {
        // Letting go slides a little further.
        let there = dx.abs() < GROUND_STOP_PX && (toward > 0 || dx.abs() <= 2);
        if there { 0 } else { dir_button(dir) }
    } else if dir == 0 || toward > 0 && toward * toward / (2 * 16 * 256) > dx.abs() {
        dir_button(-me.vx.signum())
    } else {
        dir_button(dir)
    };
    if side == dir_button(dir) && near_edge(sim, px, dir) {
        return lift;
    }
    side | lift
}

/// Brakes any airborne drift towards danger when no direction is wanted.
fn coast(sim: &Sim, me: &ArtificerView) -> u8 {
    match me.vx.signum() {
        0 => 0,
        d if guarded(sim, me, d) == dir_button(d) => 0,
        d => dir_button(-d),
    }
}

fn dir_button(sign: i32) -> u8 {
    match sign {
        s if s < 0 => LEFT,
        s if s > 0 => RIGHT,
        _ => 0,
    }
}

enum Seek {
    Arrived,
    /// Refused, and why.
    Unsafe(String),
    Go(u8),
}

/// Pixels of hover reach per unit of hover fuel, as a fraction (a full gauge thrusts ~2 s at
/// ~1 px/tick across; kept conservative for the climb and the wind-up).
const CROSS_REACH_NUM: i32 = 3;
const CROSS_REACH_DEN: i32 = 5;

/// The first column within `reach` px in `dir` (towards a target `limit` px away) with safe
/// footing for a artificer whose top-left is `(px, py)`: a non-dangerous blocking cell between a
/// hitbox height above its feet and [`SAFE_DROP`] below. `None` when there is none.
fn landing_ahead(sim: &Sim, px: i32, py: i32, dir: i32, reach: i32) -> Option<i32> {
    let feet = py + crate::world::H - 1;
    (2..=reach).find(|&k| {
        let x = if dir > 0 {
            px + crate::world::W - 1 + k
        } else {
            px - k
        };
        if near_edge(sim, x - if dir > 0 { crate::world::W } else { 0 }, dir) {
            return false;
        }
        (feet - crate::world::H..=feet + SAFE_DROP).any(|y| {
            crate::world::blocks(sim, x, y)
                && !crate::world::mat_at(sim, x, y).is_some_and(|m| crate::world::dangerous(sim, m))
                && !crate::world::blocks(sim, x, y - 1)
        })
    })
}

/// Greedy walk-and-hover towards `(x, y)` (hitbox centre). At a gap or ledge it hovers across
/// when it can see footing on the far side within its fuel's reach (`crossing`).
///
/// When `strict_tolerance` is true (`move_to`), ending grounded > 10 px directly above the target
/// reports `Unsafe` (PARTIAL) rather than `Arrived` (QA3 R5), honouring the 2 px × 10 px primer
/// tolerance.
#[allow(clippy::too_many_arguments)]
fn seek(
    sim: &Sim,
    me: &ArtificerView,
    x: i32,
    y: i32,
    stall: u16,
    air_top: i32,
    crossing: &mut bool,
    strict_tolerance: bool,
) -> Seek {
    let (dx, dy) = (x - me.pos.x, y - me.pos.y);
    if dx.abs() <= 2 && dy.abs() <= 10 {
        return Seek::Arrived;
    }
    if dx.abs() <= 2 && me.grounded && dy > 10 {
        // Directly above a target below us with solid terrain underfoot: cannot drop through.
        if strict_tolerance {
            return Seek::Unsafe(format!(
                "standing {dy} px above target (vertical tolerance is 10 px); solid terrain \
                 blocks the way down"
            ));
        }
        return Seek::Arrived;
    }
    let dir = if dx.abs() > 2 { dx.signum() } else { 0 };
    let (px, py) = top_left(me);
    if me.grounded {
        *crossing = false;
    } else if *crossing
        && footing_below(sim, me)
        && (dir == 0 || safe_ahead(sim, px, py, dir, SAFE_DROP))
    {
        // Reached safe footing on the far side of the gap: resume normal descent/seeking.
        *crossing = false;
    }
    if *crossing && dir != 0 {
        // QA3 R1: pulse hover to hold cruise height and brake falls instead of burning all fuel
        // climbing to the ceiling and plummeting on the far side.
        let hover = me.hover > 0
            && (stall >= 1
                || me.pos.y > y - 4
                || (!footing_below(sim, me) && me.vy >= 64)
                || brakes(me, Brake::Early { air_top }));
        return Seek::Go(dir_button(dir) | if hover { HOVER } else { 0 });
    }
    // Airborne and below the target: climb (QA2 N11: bobbing within 10 px under a ledge lip
    // never cleared it and burned all the fuel).
    let want_up = dy < -10
        || (!me.grounded && dir != 0 && dy < 0)
        || (dir != 0 && stall >= 3)
        || brakes(me, Brake::Early { air_top });
    let hover = want_up && can_rise(me);
    let lift = if hover { HOVER } else { 0 };
    if dir == 0 {
        return Seek::Go(coast(sim, me) | lift);
    }
    // Never towards the map edge; on foot, never off a long drop or into a hazard unless
    // there is footing across the gap within hover reach.
    if near_edge(sim, px, dir) {
        return Seek::Unsafe("the map edge is ahead".into());
    }
    if !hover && !safe_ahead(sim, px, py, dir, SAFE_DROP) {
        let reach = (i32::from(me.hover) * CROSS_REACH_NUM / CROSS_REACH_DEN).min(dx.abs() + 8);
        return match landing_ahead(sim, px, py, dir, reach) {
            Some(_) if me.hover >= 20 => {
                *crossing = true;
                Seek::Go(HOVER | dir_button(dir))
            }
            // A jump can end up over a drop it cannot cross. Steer back.
            _ if !me.grounded => Seek::Go(guarded(sim, me, dir)),
            _ => Seek::Unsafe(format!(
                "a drop of more than {SAFE_DROP} px, the abyss or a hazard is ahead, and no \
                 footing across it within hover reach ({reach} px with {} fuel), so it did not \
                 try to hover across",
                me.hover
            )),
        };
    }
    let h = if hover {
        dir_button(dir)
    } else {
        guarded(sim, me, dir)
    };
    Seek::Go(h | lift)
}

fn retreat_buttons(sim: &Sim, me: &ArtificerView, r: &mut RetreatRun) -> u8 {
    let (_, cur_py) = top_left(me);
    if me.grounded || me.hovering {
        r.air_top = cur_py;
    } else {
        r.air_top = r.air_top.min(cur_py);
    }
    if me.pos.x == r.last_x {
        r.stall = r.stall.saturating_add(1);
    } else {
        r.stall = 0;
    }
    r.last_x = me.pos.x;
    r.ticks = r.ticks.saturating_add(1);
    // Every policy (even `stay`): airborne over an unsafe drop, hover to the nearest footing,
    // the same drop rule `move_to` keeps.
    if let Some(b) = rescue(sim, me) {
        return b;
    }
    // Past (or about to coast past) RETREAT_MAX_PX in `dir`: stop there, braking any drift.
    let start_x = r.start_x;
    let low = r.start_y - me.pos.y < RETREAT_RISE_PX;
    let spent = |dir: i32| -> bool {
        let toward = (me.vx * dir).max(0);
        let stop = if me.grounded {
            GROUND_STOP_PX
        } else {
            toward * toward / (2 * 16 * 256)
        };
        (me.pos.x + dir * stop - start_x) * dir >= RETREAT_MAX_PX
    };
    let halt = |dir: i32| -> u8 {
        if !me.grounded && me.vx * dir > 0 {
            dir_button(-dir)
        } else {
            coast(sim, me)
        }
    };
    let walk = |dir: i32, r: &mut RetreatRun| -> u8 {
        if spent(dir) {
            return halt(dir);
        }
        // Grounded or mid-hop: never towards the edge margin, a long drop or a hazard, braking
        // against momentum. (A hop over the map's border wall used to carry the artificer off the
        // grid: a ring-out.)
        let h = guarded(sim, me, dir);
        if h != dir_button(dir) {
            return h;
        }
        // Blocked by a wall: hop over it with a short hover burst.
        if r.stall >= 3 && can_rise(me) && r.hover_ticks < RETREAT_HOVER_TICKS && low {
            r.hover_ticks += 1;
            return h | HOVER;
        }
        h
    };
    match r.policy {
        Retreat::Stay => coast(sim, me),
        Retreat::Left => walk(-1, r),
        Retreat::Right => walk(1, r),
        Retreat::HoverLeft | Retreat::HoverRight => {
            let dir = if r.policy == Retreat::HoverLeft {
                -1
            } else {
                1
            };
            if spent(dir) {
                halt(dir)
            } else if can_rise(me) && r.hover_ticks < RETREAT_HOVER_TICKS && low {
                r.hover_ticks += 1;
                guarded(sim, me, dir) | HOVER
            } else {
                walk(dir, r)
            }
        }
        Retreat::Flee => {
            if r.dir == 0 {
                r.dir = flee_dir(sim, me);
            }
            walk(r.dir, r)
        }
        // It minds walls and drops itself. In the air, `rescue` above looks after it.
        Retreat::Dodge(care) => {
            let brake = if brakes(me, Brake::Late) { HOVER } else { 0 };
            r.feet.keys(sim, me, care) | brake
        }
        Retreat::To([x, y]) => {
            match seek(sim, me, x, y, r.stall, r.air_top, &mut r.crossing, false) {
                Seek::Go(b) => b,
                Seek::Arrived | Seek::Unsafe(_) => coast(sim, me),
            }
        }
    }
}

/// Is there safe footing under an airborne artificer: a blocking, non-dangerous cell within
/// [`SAFE_DROP`] px below its feet (and not the abyss)?
pub fn footing_below(sim: &Sim, me: &ArtificerView) -> bool {
    let (px, py) = top_left(me);
    let feet = py + crate::world::H - 1;
    (px..px + crate::world::W).any(|x| {
        for d in 1..=SAFE_DROP {
            match crate::world::mat_at(sim, x, feet + d) {
                None => return false,
                Some(m) if crate::world::dangerous(sim, m) => return false,
                Some(_) if crate::world::blocks(sim, x, feet + d) => return true,
                Some(_) => {}
            }
        }
        false
    })
}

/// Buttons that steer an airborne artificer over an unsafe drop towards the nearest footing
/// (hovering while it has fuel), or `None` when it is grounded or has footing below.
fn rescue(sim: &Sim, me: &ArtificerView) -> Option<u8> {
    if me.grounded || footing_below(sim, me) {
        return None;
    }
    let (px, py) = top_left(me);
    let reach = 96;
    let l = landing_ahead(sim, px, py, -1, reach);
    let r = landing_ahead(sim, px, py, 1, reach);
    let dir = match (l, r) {
        (Some(a), Some(b)) => {
            if b < a || (b == a && me.vx >= 0) {
                1
            } else {
                -1
            }
        }
        (Some(_), None) => -1,
        (None, Some(_)) => 1,
        (None, None) => return Some(coast(sim, me) | if me.hover > 0 { HOVER } else { 0 }),
    };
    Some(dir_button(dir) | if me.hover > 0 { HOVER } else { 0 })
}

/// Away from where this artificer's shots are heading (20 ticks ahead), else away from facing.
fn flee_dir(sim: &Sim, me: &ArtificerView) -> i32 {
    let ahead = sim
        .bodies()
        .into_iter()
        .filter(|b| b.owner == me.id)
        .map(|b| b.pos.x + b.vx * 20 / 256)
        .next();
    let d = match ahead {
        Some(x) => (me.pos.x - x).signum(),
        None => 0,
    };
    if d != 0 {
        d
    } else if me.facing == sim::Facing::Left {
        1
    } else {
        -1
    }
}

/// Ticks [`rehearse`] runs at most (one `Action` phase is 1 200 by default).
const REHEARSE_TICKS: u32 = 1_800;

/// What [`rehearse`] found.
#[derive(Clone, Debug)]
pub struct Rehearsal {
    /// The sim after the movement steps, at the tick the cast would go out.
    pub sim: Sim,
    pub reports: Vec<StepReport>,
}

/// Runs `steps` up to (not including) the first cast or `end_turn` on a clone of `sim`, as
/// the seat's controller would in its `Action` phase. For previews from where a plan's movement
/// really ends, and for bots weighing a move. `None` when it is not `seat`'s `Action` phase.
pub fn rehearse(sim: &Sim, info: &MatchInfo, seat: SeatId, steps: &[Step]) -> Option<Rehearsal> {
    crate::think::finish(rehearse_slowly(sim, info, seat, steps))
}

/// [`rehearse`] in pieces of one tick.
pub(crate) async fn rehearse_slowly(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    steps: &[Step],
) -> Option<Rehearsal> {
    let t = sim.turn();
    if t.phase != TurnPhase::Action || t.active_seat != Some(seat) {
        return None;
    }
    let mut s = sim.clone();
    let moves: Vec<Step> = steps
        .iter()
        .copied()
        .take_while(|x| !x.is_final())
        .collect();
    let mut ctl = Controller::new(seat);
    ctl.auto_pass = false;
    ctl.set_plan(&s, &TurnPlan { steps: moves });
    let mut ev = Vec::new();
    for _ in 0..REHEARSE_TICKS {
        if s.needs() != sim::Needs::Input(seat) || s.turn().phase != TurnPhase::Action {
            break;
        }
        let input = ctl.input(&s, info);
        if ctl.steps.is_empty() && ctl.cur.is_none() && input.act.is_none() && !ctl.settling {
            // The last step just ended: this tick is the one the cast would go out on.
            break;
        }
        ev.clear();
        s.tick(input, &mut ev);
        crate::think::breathe().await;
        ctl.observe(&ev);
    }
    Some(Rehearsal {
        reports: ctl.reports().to_vec(),
        sim: s,
    })
}

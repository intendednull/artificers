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
use sim::{Act, SeatId, Sim, SimEvent, TickInput, TurnPhase, WizardId, WizardView};

use crate::action::{Retreat, Step, TurnPlan, check_cast, check_swift, reject_text};
use crate::world::{near_edge, safe_ahead, top_left};
use crate::{MatchInfo, angle_from_decideg};

/// Drops a walking controller will take on purpose (falls over 70 px hurt, CD §1.2).
pub const SAFE_DROP: i32 = 60;
/// A movement step that makes no horizontal progress for this many ticks is blocked.
const STALL_TICKS: u16 = 6;
/// Retreat hover bursts last at most this long before falling back to walking.
const RETREAT_HOVER_TICKS: u16 = 45;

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
    /// The wizard's hitbox centre when the step ended.
    pub ended_at: [i32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Run {
    Walk { start_x: i32 },
    Hover { left: u16, done: u16 },
    MoveTo,
    Wait { left: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Progress {
    run: Run,
    ticks: u16,
    last_x: i32,
    stall: u16,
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
    finished: bool,
    reports: Vec<StepReport>,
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
            finished: false,
            reports: Vec::new(),
        }
    }

    fn me(sim: &Sim) -> Option<WizardView> {
        let id = sim.turn().active_wizard?;
        sim.wizards().into_iter().find(|w| w.id == id)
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
            self.finished = false;
            self.aim = 900;
            self.reports.clear();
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

    /// The wizard being driven, if it is this seat's turn.
    pub fn wizard(&self, sim: &Sim) -> Option<WizardId> {
        let t = sim.turn();
        (t.active_seat == Some(self.seat))
            .then_some(t.active_wizard)
            .flatten()
    }

    /// Feeds back the events of the tick that consumed the last input.
    pub fn observe(&mut self, events: &[SimEvent]) {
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
            }
        }
    }

    fn report(&mut self, step: &Step, ok: bool, reason: Option<String>, me: &WizardView) -> usize {
        self.reports.push(StepReport {
            step: self.next_index,
            name: step.name(),
            ok,
            reason,
            ended_at: [me.pos.x, me.pos.y],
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
        let idle = TickInput {
            aim: angle_from_decideg(self.aim),
            ..TickInput::default()
        };
        match t.phase {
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
        }
    }

    fn action_input(
        &mut self,
        sim: &Sim,
        info: &MatchInfo,
        me: &WizardView,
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
        // At most one step finishes per pass; bounded by the queue length.
        for _ in 0..=self.steps.len() {
            let Some(step) = self.steps.front().copied() else {
                break;
            };
            match step {
                Step::Cast {
                    wand,
                    aim: dd,
                    power,
                    overcast,
                    retreat,
                } => {
                    self.steps.pop_front();
                    let Some(wizard) = sim.turn().active_wizard else {
                        break;
                    };
                    match check_cast(sim, info, wizard, wand, overcast) {
                        Ok(()) => {
                            let i = self.report(&step, true, None, me);
                            self.pending_act = Some(i);
                            self.finished = true;
                            self.retreat = Some(RetreatRun {
                                policy: retreat,
                                dir: 0,
                                ticks: 0,
                                last_x: me.pos.x,
                                stall: 0,
                                hover_ticks: 0,
                            });
                            return TickInput {
                                buttons: 0,
                                aim: angle_from_decideg(dd),
                                act: Some(Act::Cast {
                                    wand,
                                    power,
                                    overcast,
                                }),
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
                    let Some(wizard) = sim.turn().active_wizard else {
                        break;
                    };
                    match check_swift(sim, info, wizard) {
                        Ok(()) => {
                            let i = self.report(&step, true, None, me);
                            self.pending_act = Some(i);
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
                | Step::Wait { .. } => match self.movement(sim, me, step) {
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

    /// Buttons for one tick of a movement step, or `Err((ok, reason))` when it has ended.
    #[allow(clippy::type_complexity)]
    fn movement(
        &mut self,
        sim: &Sim,
        me: &WizardView,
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
                _ => Run::MoveTo,
            },
            ticks: 0,
            last_x: me.pos.x,
            stall: 0,
        });
        if me.pos.x == p.last_x {
            p.stall = p.stall.saturating_add(1);
        } else {
            p.stall = 0;
        }
        p.last_x = me.pos.x;
        let out = match (step, &mut p.run) {
            (Step::Walk { dir, px }, Run::Walk { start_x }) => {
                let moved = (me.pos.x - *start_x).abs();
                if moved >= i32::from(px) {
                    Err((true, None))
                } else if p.ticks > 0 && p.stall >= STALL_TICKS {
                    Err((false, Some(format!("blocked after {moved} px"))))
                } else {
                    Ok(dir_button(dir.sign()))
                }
            }
            (Step::Hover { dir, .. }, Run::Hover { left, done }) => {
                if *left == 0 {
                    Err((true, None))
                } else if me.hover == 0 {
                    Err((false, Some(format!("hover gauge empty after {done} ticks"))))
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
            (Step::MoveTo { x, y, max_ticks }, Run::MoveTo) => match seek(sim, me, x, y, p.stall) {
                Seek::Arrived => Err((true, None)),
                Seek::Unsafe => Err((
                    false,
                    Some(format!(
                        "stopped: unsafe drop or hazard ahead ({} px from target)",
                        (x - me.pos.x).abs()
                    )),
                )),
                Seek::Go(_) if p.ticks >= max_ticks => Err((
                    false,
                    Some(format!(
                        "stopped after {max_ticks} ticks, {} px from target",
                        crate::world::dist(x - me.pos.x, y - me.pos.y)
                    )),
                )),
                Seek::Go(_) if p.stall >= 40 && me.hover == 0 => Err((
                    false,
                    Some("blocked: no way forward and no hover fuel".into()),
                )),
                Seek::Go(b) => Ok(b),
            },
            _ => Err((false, Some("internal: step state mismatch".into()))),
        };
        p.ticks = p.ticks.saturating_add(1);
        self.cur = out.is_ok().then_some(p);
        out
    }
}

/// Horizontal buttons for moving in `dir` without ending up somewhere unsafe: checks the column
/// past the airborne braking distance (air control is the only brake, 16 Fx/tick²) and brakes
/// against momentum that would carry the wizard into the edge margin, a long drop or a hazard.
fn guarded(sim: &Sim, me: &WizardView, dir: i32) -> u8 {
    let (px, py) = top_left(me);
    let toward = me.vx * dir; // Fx/tick in the direction of travel
    let brake = if me.grounded || toward <= 0 {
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

/// Brakes any airborne drift towards danger when no direction is wanted.
fn coast(sim: &Sim, me: &WizardView) -> u8 {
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
    Unsafe,
    Go(u8),
}

/// Greedy walk-and-hover towards `(x, y)` (hitbox centre).
fn seek(sim: &Sim, me: &WizardView, x: i32, y: i32, stall: u16) -> Seek {
    let (dx, dy) = (x - me.pos.x, y - me.pos.y);
    if dx.abs() <= 2 && dy.abs() <= 10 {
        return Seek::Arrived;
    }
    if dx.abs() <= 2 && me.grounded && dy > 10 {
        // Directly above a target below us with no way down here: done as far as greedy goes.
        return Seek::Arrived;
    }
    let dir = if dx.abs() > 2 { dx.signum() } else { 0 };
    let want_up = dy < -10 || (dir != 0 && stall >= 3);
    let hover = want_up && me.hover > 0;
    let (px, py) = top_left(me);
    let lift = if hover { HOVER } else { 0 };
    if dir == 0 {
        return Seek::Go(coast(sim, me) | lift);
    }
    // Never towards the map edge (a ring-out); on foot, never off a long drop or into a hazard.
    if near_edge(sim, px, dir)
        || (me.grounded && !hover && !safe_ahead(sim, px, py, dir, SAFE_DROP))
    {
        return Seek::Unsafe;
    }
    let h = if hover {
        dir_button(dir)
    } else {
        guarded(sim, me, dir)
    };
    Seek::Go(h | lift)
}

fn retreat_buttons(sim: &Sim, me: &WizardView, r: &mut RetreatRun) -> u8 {
    if me.pos.x == r.last_x {
        r.stall = r.stall.saturating_add(1);
    } else {
        r.stall = 0;
    }
    r.last_x = me.pos.x;
    r.ticks = r.ticks.saturating_add(1);
    let walk = |dir: i32, r: &mut RetreatRun| -> u8 {
        // Grounded or mid-hop: never towards the edge margin, a long drop or a hazard, braking
        // against momentum. (A hop over the map's border wall used to carry the wizard off the
        // grid: a ring-out.)
        let h = guarded(sim, me, dir);
        if h != dir_button(dir) {
            return h;
        }
        // Blocked by a wall: hop over it with a short hover burst.
        if r.stall >= 3 && me.hover > 0 && r.hover_ticks < RETREAT_HOVER_TICKS {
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
            if me.hover > 0 && r.hover_ticks < RETREAT_HOVER_TICKS {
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
        Retreat::To([x, y]) => match seek(sim, me, x, y, r.stall) {
            Seek::Go(b) => b,
            Seek::Arrived | Seek::Unsafe => coast(sim, me),
        },
    }
}

/// Away from where this wizard's shots are heading (20 ticks ahead), else away from facing.
fn flee_dir(sim: &Sim, me: &WizardView) -> i32 {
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

//! Turn planning in small pieces, so a page that drives a bot keeps drawing while it thinks.
//!
//! The planners in [`crate::bot`] are `async` only to be able to pause: they [`breathe`] after
//! every previewed shot and every rehearsed tick. [`crate::Bot::plan`] runs one to the end in a
//! single call. A [`Mind`] runs one for as long as its caller allows and keeps the rest for later.
//!
//! The world moves on meanwhile, so a mind plans for the tick it will act on. Between two players'
//! turns the sim takes no input and the bot stands still at first, thus a copy that runs ahead
//! arrives at exactly the world the match will have. A state hash confirms it. A plan that is
//! late is replayed once more from where the world has got to.
//!
//! How far a mind gets depends on the computer, so its plan may differ between two of them. Only
//! the client that owns the seat may think for it. Everyone else receives its inputs.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use sim::{Needs, SeatId, Sim, TickInput, TurnPhase};

use crate::{Bot, BotKind, MatchInfo, Step, TurnPlan};

/// A bot stands this long before it acts, in ticks: turns should not feel instant.
pub const BEAT_TICKS: u32 = 30;
/// It stops looking for something better after this many ticks of its turn, if it has rehearsed a
/// plan that beats doing nothing.
pub const CONTENT_TICKS: u32 = 150;
/// It stops looking for anything at all after this many.
pub const PATIENCE_TICKS: u32 = 300;
/// A late plan is replayed from this many ticks ahead, which is how long the replay may take.
const RECHECK_TICKS: u32 = 20;
/// Ticks after [`PATIENCE_TICKS`] at which it acts on a plan it has not finished replaying.
const LAST_CALL_TICKS: u32 = PATIENCE_TICKS + 90;
/// With this little left on the turn clock it acts on what it has.
const HURRY_TICKS: u32 = 240;
/// Longest wait for the next `Action` phase that a mind looks through (chaos, resolve, intro).
const FORECAST_TICKS: u32 = 1_800;
/// Plans kept in case the best one no longer works.
const SPARES: usize = 3;

/// Lets a [`Mind`] stop here.
pub(crate) async fn breathe() {
    let mut paused = false;
    std::future::poll_fn(|_| {
        if std::mem::replace(&mut paused, true) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await
}

/// Runs `work` to the end.
pub(crate) fn finish<F: Future>(work: F) -> F::Output {
    let mut work = pin!(work);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(out) = work.as_mut().poll(&mut cx) {
            return out;
        }
    }
}

/// The best plans a search has come across so far.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    /// Steps every plan starts with.
    prefix: RefCell<Vec<Step>>,
    /// The most promising shot, not rehearsed yet.
    guess: Cell<Option<Step>>,
    /// What doing nothing comes to: its score and the health it costs.
    pass: Cell<Option<(i32, i32)>>,
    /// Rehearsed plans that beat doing nothing, best first.
    good: RefCell<Vec<(i32, TurnPlan)>>,
    /// The best rehearsed shot that does no better than nothing, and no harm: something to throw
    /// when there is no time left to look for a better place.
    harmless: Cell<Option<(i32, Step)>>,
}

impl Notes {
    pub(crate) fn start_with(&self, prefix: &[Step]) {
        *self.prefix.borrow_mut() = prefix.to_vec();
    }

    pub(crate) fn guess(&self, step: Option<Step>) {
        self.guess.set(step);
    }

    pub(crate) fn passing(&self, score: i32, hurt: i32) {
        self.pass.set(Some((score, hurt)));
    }

    pub(crate) fn rehearsed(&self, score: i32, steps: &[Step]) {
        let mut good = self.good.borrow_mut();
        let at = good.partition_point(|(s, _)| *s >= score);
        good.insert(at, (score, self.with_prefix(steps)));
        good.truncate(SPARES);
    }

    pub(crate) fn no_use(&self, score: i32, step: Step) {
        if self.harmless.get().is_none_or(|(best, _)| score > best) {
            self.harmless.set(Some((score, step)));
        }
    }

    fn with_prefix(&self, steps: &[Step]) -> TurnPlan {
        let mut all = self.prefix.borrow().clone();
        all.extend_from_slice(steps);
        TurnPlan { steps: all }
    }

    /// Best first.
    fn plans(&self) -> Vec<TurnPlan> {
        let mut out: Vec<_> = self.good.borrow().iter().map(|(_, p)| p.clone()).collect();
        if out.is_empty()
            && let Some(step) = self
                .guess
                .get()
                .or(self.harmless.get().map(|(_, step)| step))
        {
            out.push(self.with_prefix(&[step]));
        }
        out
    }
}

fn pass() -> TurnPlan {
    TurnPlan {
        steps: vec![Step::EndTurn],
    }
}

/// The turn a mind is planning, once its forecast has got there.
#[derive(Clone, Copy, Debug)]
struct Appointment {
    bot: Bot,
    turn: u32,
    /// Tick to act on, and the world's hash then.
    tick: u32,
    hash: u64,
}

#[derive(Default)]
struct Shared {
    due: Cell<Option<Appointment>>,
    /// The world it plans for.
    scene: RefCell<Option<Sim>>,
    notes: Notes,
}

enum Stage {
    /// `None` when the coming turn is not one of ours.
    Planning(Pin<Box<dyn Future<Output = Option<TurnPlan>>>>),
    Planned(TurnPlan),
    Checking {
        best: TurnPlan,
        work: Pin<Box<dyn Future<Output = TurnPlan>>>,
        tick: u32,
    },
    Checked {
        plan: TurnPlan,
        tick: u32,
    },
    /// Someone else's turn, or already acted.
    Idle,
}

/// Plans one coming turn of the bots it is given, in pieces.
pub struct Mind {
    bots: Vec<Bot>,
    info: Rc<MatchInfo>,
    stage: Stage,
    shared: Rc<Shared>,
    /// Ticks of the turn spent thinking.
    waited: u32,
    /// It began in the bot's own turn: the page that had thought ahead for it has gone.
    late: bool,
}

impl std::fmt::Debug for Mind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mind")
            .field("stage", &self.stage_name())
            .field("due", &self.shared.due.get())
            .field("waited", &self.waited)
            .finish_non_exhaustive()
    }
}

impl Mind {
    /// Starts on the next turn if it belongs to one of `bots`, or on the rest of the present one.
    /// `None` while a player has the turn: what they do cannot be foreseen.
    pub fn new(bots: Vec<Bot>, sim: &Sim, info: &MatchInfo) -> Option<Mind> {
        let ready = match sim.needs() {
            Needs::Nothing => !bots.is_empty(),
            Needs::Input(seat) => {
                sim.turn().phase == TurnPhase::Action && bots.iter().any(|b| b.seat == seat)
            }
            _ => false,
        };
        ready.then(|| {
            let turn = sim.turn();
            let mut mind = Mind {
                late: matches!(turn.phase, TurnPhase::TurnIntro | TurnPhase::Action)
                    && bots.iter().any(|b| Some(b.seat) == turn.active_seat),
                bots,
                info: Rc::new(info.clone()),
                stage: Stage::Idle,
                shared: Rc::default(),
                waited: 0,
            };
            mind.start(sim);
            mind
        })
    }

    fn start(&mut self, sim: &Sim) {
        self.shared = Rc::default();
        self.stage = Stage::Planning(Box::pin(plan_ahead(
            sim.clone(),
            self.info.clone(),
            self.bots.clone(),
            self.shared.clone(),
        )));
    }

    /// Whether this mind is of no more use to the match at `sim`, whose bots here are `bots`.
    pub fn is_stale(&self, sim: &Sim, bots: &[Bot]) -> bool {
        let turn = sim.turn();
        match (sim.needs(), self.shared.due.get()) {
            (Needs::Finished(_), _) => true,
            _ if self.bots.len() != bots.len()
                || self.bots.iter().zip(bots).any(|(a, b)| a.seat != b.seat) =>
            {
                true
            }
            (Needs::Input(seat), Some(due)) => due.turn != turn.turn || due.bot.seat != seat,
            (Needs::Input(seat), None) => self.bots.iter().all(|b| b.seat != seat),
            // Not our turn after all, or it is over: look at the next one.
            (_, Some(due)) => due.turn < turn.turn || (self.idle() && due.turn == turn.turn),
            (_, None) => false,
        }
    }

    fn idle(&self) -> bool {
        matches!(self.stage, Stage::Idle)
    }

    /// For the logs.
    pub fn stage_name(&self) -> &'static str {
        match self.stage {
            Stage::Planning(_) if self.shared.due.get().is_none() => "looking ahead",
            Stage::Planning(_) => "planning",
            Stage::Planned(_) => "planned",
            Stage::Checking { .. } => "checking",
            Stage::Checked { .. } => "checked",
            Stage::Idle => "idle",
        }
    }

    /// Thinks for as long as `more` allows. It is asked after each piece, which takes well under
    /// a millisecond.
    pub fn work(&mut self, mut more: impl FnMut() -> bool) {
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match &mut self.stage {
                Stage::Planning(work) => {
                    if let Poll::Ready(plan) = work.as_mut().poll(&mut cx) {
                        self.stage = plan.map_or(Stage::Idle, Stage::Planned);
                    }
                }
                Stage::Checking { work, tick, .. } => {
                    if let Poll::Ready(plan) = work.as_mut().poll(&mut cx) {
                        let tick = *tick;
                        self.stage = Stage::Checked { plan, tick };
                    }
                }
                _ => return,
            }
            if !more() {
                return;
            }
        }
    }

    /// The plan, on the tick to start it. Ask once on every tick of the bot's `Action` phase and
    /// send an empty input until the answer comes.
    pub fn decide(&mut self, sim: &mut Sim) -> Option<TurnPlan> {
        let now = sim.tick_count();
        let left = sim.turn().ticks_left.unwrap_or(u32::MAX);
        let hurry = left < HURRY_TICKS;
        let content = self.waited >= CONTENT_TICKS && !self.shared.notes.good.borrow().is_empty();
        // Without the turn before to think in, a slow page would only pass: it may use the clock.
        let empty_handed = self.late && self.shared.notes.plans().is_empty();
        let out_of_patience = hurry || content || self.waited >= PATIENCE_TICKS && !empty_handed;
        let last_call = hurry || self.waited >= LAST_CALL_TICKS && !self.late;
        self.waited += 1;
        let due = self.shared.due.get();
        if due.is_some_and(|d| d.tick == now && d.hash != sim.state_hash()) {
            // Not the world it was thinking about: a player left, or the room corrected a turn.
            self.start(sim);
        }
        let take = match &self.stage {
            Stage::Planning(_) if last_call => true,
            Stage::Planning(_) if out_of_patience => self.check(sim, None),
            Stage::Planned(_) => match due {
                Some(d) if now < d.tick => false,
                Some(d) if now == d.tick => true,
                _ if last_call || self.easy() => true,
                _ => {
                    let Stage::Planned(plan) = std::mem::replace(&mut self.stage, Stage::Idle)
                    else {
                        return None;
                    };
                    self.check(sim, Some(plan))
                }
            },
            Stage::Checking { .. } => last_call,
            Stage::Checked { tick, .. } => now >= *tick || hurry,
            Stage::Planning(_) => false,
            Stage::Idle => {
                // Asked again after it acted, or on a turn it took for someone else's.
                self.start(sim);
                false
            }
        };
        if !take {
            return None;
        }
        Some(match std::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Planned(plan) | Stage::Checked { plan, .. } => plan,
            Stage::Checking { best, .. } => best,
            Stage::Planning(_) | Stage::Idle => self
                .shared
                .notes
                .plans()
                .into_iter()
                .next()
                .unwrap_or(pass()),
        })
    }

    /// Easy means its blunders, so it does not look twice.
    fn easy(&self) -> bool {
        self.shared
            .due
            .get()
            .is_some_and(|d| d.bot.kind == BotKind::Easy)
    }

    /// Whether nothing has happened since the world it planned for.
    fn unchanged(&self, sim: &Sim) -> bool {
        self.shared.scene.borrow().as_ref().is_some_and(|scene| {
            sim.gas_snapshot().is_none()
                && scene.gas_snapshot().is_none()
                && scene.cells() == sim.cells()
                && scene.artificers() == sim.artificers()
        })
    }

    /// Replays the best plans from a little ahead of now: `plan`, then the runners-up. `true` if
    /// the best needs no replay.
    fn check(&mut self, sim: &Sim, plan: Option<TurnPlan>) -> bool {
        let mut plans: Vec<TurnPlan> = plan.into_iter().collect();
        for p in self.shared.notes.plans() {
            if !plans.contains(&p) {
                plans.push(p);
            }
        }
        plans.truncate(SPARES);
        let Needs::Input(seat) = sim.needs() else {
            return false;
        };
        if self.unchanged(sim)
            && let Some(plan) = plans.first()
        {
            self.stage = Stage::Planned(plan.clone());
            return true;
        }
        let pass_as = self.shared.notes.pass.get();
        self.stage = Stage::Checking {
            best: plans.first().cloned().unwrap_or(pass()),
            work: Box::pin(recheck(
                sim.clone(),
                self.info.clone(),
                seat,
                plans,
                pass_as,
            )),
            tick: sim.tick_count() + RECHECK_TICKS,
        };
        false
    }
}

/// Runs the match on without input until one of `bots` has stood still for a beat, then plans.
async fn plan_ahead(
    mut sim: Sim,
    info: Rc<MatchInfo>,
    bots: Vec<Bot>,
    shared: Rc<Shared>,
) -> Option<TurnPlan> {
    let mut ev = Vec::new();
    for _ in 0..FORECAST_TICKS {
        if sim.needs() != Needs::Nothing {
            break;
        }
        sim.tick(TickInput::default(), &mut ev);
        ev.clear();
        breathe().await;
    }
    let turn = sim.turn().turn;
    let Needs::Input(seat) = sim.needs() else {
        return None;
    };
    let bot = *bots.iter().find(|b| b.seat == seat)?;
    stand_still(&mut sim, seat, BEAT_TICKS).await;
    shared.due.set(Some(Appointment {
        bot,
        turn,
        tick: sim.tick_count(),
        hash: sim.state_hash(),
    }));
    breathe().await;
    *shared.scene.borrow_mut() = Some(sim.clone());
    breathe().await;
    if sim.needs() != Needs::Input(seat) {
        return Some(pass());
    }
    Some(bot.think(&sim, &info, &shared.notes).await)
}

async fn stand_still(sim: &mut Sim, seat: SeatId, ticks: u32) {
    let mut ev = Vec::new();
    for _ in 0..ticks {
        if sim.needs() != Needs::Input(seat) {
            return;
        }
        sim.tick(TickInput::default(), &mut ev);
        ev.clear();
        breathe().await;
    }
}

/// The first of `plans` that still works a moment from now and does the bot no harm it would not
/// come to anyway, unless the harm is worth it.
async fn recheck(
    mut sim: Sim,
    info: Rc<MatchInfo>,
    seat: SeatId,
    plans: Vec<TurnPlan>,
    pass_as: Option<(i32, i32)>,
) -> TurnPlan {
    stand_still(&mut sim, seat, RECHECK_TICKS).await;
    crate::bot::first_sound_plan(&sim, &info, seat, plans, pass_as)
        .await
        .unwrap_or(pass())
}

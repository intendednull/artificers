//! Why each hit and fall happened, found by replaying the duel without one cast at a time.
//!
//! `SimEvent::Damage::by` names nobody for embers, lava, falls and slams, so it cannot say whose
//! spell a knockout came from. The sim is deterministic, so this asks it directly: take the state
//! before a cast, pass instead, let both scripts carry on, and see whether the loser still falls.
use super::shake::Shake;
use super::{Entry, Pilot, seat_input};
use agent::{Controller, MatchInfo, Retreat, Step, TurnPlan};
use std::collections::BTreeMap;

use serde_json::{Value, json};
use sim::{Act, ArtificerId, Needs, SeatId, ShotPreview, Sim, SimEvent, TickInput, TurnPhase};

/// Casts to look back through for the cause of a fall.
const LOOK_BACK: usize = 6;
/// Ticks one replayed turn may take. A normal turn is at most about 2 000.
const TURN_TICKS: u32 = 4_000;
/// What the HUD draws, and the whole flight.
const VISIBLE: u16 = agent::aim::HUD_TICKS;
const FLIGHT: u16 = 600;

/// The duel as it stood when a seat was first asked to act.
pub struct Before {
    pub sim: Sim,
    scripts: [Pilot; 2],
    seat: usize,
    turn: u32,
    cast: Option<Cast>,
    /// Health each seat lost before the next seat was asked, by cause.
    from: [BTreeMap<String, u32>; 2],
}

impl Before {
    pub fn new(sim: &Sim, scripts: &[Pilot; 2], seat: SeatId) -> Self {
        Before {
            sim: sim.clone(),
            scripts: scripts.clone(),
            seat: usize::from(seat.0),
            turn: sim.turn().turn,
            cast: None,
            from: Default::default(),
        }
    }

    /// Note a tick of the real duel. `at` is the state before it.
    pub fn saw(&mut self, at: Option<Sim>, input: TickInput, events: &[SimEvent]) {
        for ev in events {
            match (ev, input.act, &at) {
                (
                    SimEvent::Cast {
                        artificer, slot, ..
                    },
                    Some(Act::Cast { power, .. }),
                    Some(at),
                ) => {
                    self.cast = Some(Cast {
                        from: *artificer,
                        slot: *slot,
                        aim: input.aim,
                        power,
                        at: at.clone(),
                    });
                }
                (
                    SimEvent::Damage {
                        artificer,
                        amount,
                        cause,
                        ..
                    },
                    ..,
                ) => {
                    if let Some(seat) = self.from.get_mut(usize::from(artificer.0)) {
                        let cause = super::cause_name(self.sim.tables(), cause);
                        *seat.entry(cause).or_default() += u32::from(*amount);
                    }
                }
                _ => {}
            }
        }
    }
}

struct Cast {
    from: ArtificerId,
    slot: u8,
    aim: u16,
    power: u8,
    /// State on the tick the cast went out, after any walking.
    at: Sim,
}

/// Run until the next seat may act or the duel ends.
pub fn play(mut sim: Sim, mut input: impl FnMut(&Sim) -> TickInput) -> Sim {
    let turn = sim.turn().turn;
    let mut events = Vec::new();
    for _ in 0..TURN_TICKS {
        let next = match sim.needs() {
            Needs::Finished(_) => break,
            Needs::Input(_) if sim.turn().turn != turn => break,
            Needs::Input(_) => input(&sim),
            _ => TickInput::default(),
        };
        events.clear();
        sim.tick(next, &mut events);
    }
    sim
}

pub fn pass(sim: &Sim) -> TickInput {
    TickInput {
        act: (sim.turn().phase == TurnPhase::Action).then_some(Act::EndTurn),
        ..TickInput::default()
    }
}

pub fn health(sim: &Sim, seat: usize) -> i32 {
    sim.artificers()
        .iter()
        .find(|a| usize::from(a.id.0) == seat && a.alive)
        .map_or(0, |a| i32::from(a.hp))
}

/// Would `victim` still be up after `turn` if the cast in `from` had been a pass?
fn survives_without(
    from: &Before,
    victim: usize,
    turn: u32,
    players: [&Entry; 2],
    info: &MatchInfo,
    shake: Shake,
) -> bool {
    let mut scripts = from.scripts.clone();
    let mut sim = play(from.sim.clone(), pass);
    while sim.turn().turn <= turn && !matches!(sim.needs(), Needs::Finished(_)) {
        let start = sim.turn().turn;
        sim = play(sim, |s| seat_input(s, &mut scripts, &players, info, shake));
        if sim.turn().turn == start {
            break;
        }
    }
    health(&sim, victim) > 0
}

/// The most recent cast without which the loser would still be standing.
pub fn cause(
    history: &[Before],
    victim: usize,
    turn: u32,
    players: [&Entry; 2],
    info: &MatchInfo,
    shake: Shake,
) -> &'static str {
    let casts = history.iter().rev().filter(|b| b.turn <= turn);
    for from in casts.take(LOOK_BACK) {
        if survives_without(from, victim, turn, players, info, shake) {
            return if from.seat == victim {
                "own_spell"
            } else {
                "rival_spell"
            };
        }
    }
    "arena"
}

/// One row per turn: the harm its cast did beyond passing, and what the caster could have known.
/// `after` is the state when the next seat was asked, or the end of the duel.
pub fn turn(from: &Before, after: &Sim, players: [&Entry; 2], info: &MatchInfo) -> Value {
    let (me, foe) = (from.seat, 1 - from.seat);
    let lost = |s: &Sim, who| health(&from.sim, who) - health(s, who);
    let idle = play(from.sim.clone(), pass);
    let mut row = json!({"turn": from.turn + 1, "seat": me, "cast": null,
        "own_loss": lost(after, me), "foe_loss": lost(after, foe),
        "own_loss_passing": lost(&idle, me), "foe_loss_passing": lost(&idle, foe),
        "own_from": from.from[me], "foe_from": from.from[foe]});
    let Some(c) = &from.cast else {
        return row;
    };
    let mut path = ShotPreview::default();
    let mut warns = |ticks| {
        c.at.guide_warnings(c.from, c.slot, c.aim, c.power, ticks, &mut path)
            .is_ok_and(|w| !w.is_empty())
    };
    let aim = agent::decideg_from_angle(c.aim);
    row["cast"] = json!({"slot": c.slot + 1, "aim_decideg": aim, "power": c.power,
        "warned": warns(VISIBLE), "warned_full_flight": warns(FLIGHT)});
    if players[me].script.guided() {
        return row;
    }
    // A blind script stands still. The same cast with the retreat a player would use:
    let mut walker = Controller::new(SeatId(me as u8));
    walker.set_plan(
        &c.at,
        &TurnPlan {
            steps: vec![Step::Cast {
                slot: c.slot,
                aim,
                power: c.power,
                retreat: Retreat::Flee,
                only_if_arrived: false,
                allow_self_blast: true,
            }],
        },
    );
    let fled = play(c.at.clone(), |s| walker.input(s, info));
    row["cast"]["own_loss_retreating"] = json!(lost(&fled, me));
    row
}

//! A stand-in for somebody's first evening with the game (`--beginner`), to judge the Easy Bot by.
//!
//! It casts whatever its script says, badly (`--aim-error`). When something burns or chokes it, it
//! notices after [`SLOW`] ticks and heads for the nearest place that looks fine, and it climbs
//! when the tide comes near. Otherwise it stands about. It shares no code with the bots' own
//! footwork, so changing them does not change it.
use agent::world::{self, Danger};
use sim::{
    Act, ArtificerView, Sim, TickInput, TurnPhase,
    buttons::{HOVER, LEFT, RIGHT},
};

/// Ticks before it reacts: two thirds of a second.
const SLOW: u32 = 40;
/// Ticks it looks at the board before casting, and the longest it runs first.
const LOOK: u32 = 45;
const RUN: u32 = 300;
/// It starts to climb when the tide is this close below its feet.
const TIDE_PX: i32 = 56;
/// A cloud this dense hurts.
const DENSE: u16 = 900;

#[derive(Clone, Debug, Default)]
pub struct Beginner {
    turn: Option<u32>,
    began: u32,
    trouble_since: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trouble {
    Hurts,
    Tide,
}

impl Beginner {
    /// `cast` is what the script would do right now.
    pub fn input(&mut self, sim: &Sim, cast: TickInput) -> TickInput {
        let (now, turn) = (sim.tick_count(), sim.turn());
        if self.turn != Some(turn.turn) {
            self.turn = Some(turn.turn);
            self.began = now;
        }
        let me = sim
            .artificers()
            .into_iter()
            .find(|a| Some(a.id) == turn.active_artificer && a.alive);
        let Some(me) = me else {
            return cast;
        };
        let trouble = trouble(sim, &me);
        self.trouble_since = trouble.and(self.trouble_since.or(Some(now)));
        let noticed = self.trouble_since.is_some_and(|t| now - t >= SLOW);
        let run = trouble.filter(|_| noticed).map(|t| run(sim, &me, t));
        match turn.phase {
            TurnPhase::Action if run.is_some() && now - self.began < RUN => TickInput {
                buttons: run.unwrap_or(0),
                ..TickInput::default()
            },
            // Let go of the keys and come to rest before casting.
            TurnPhase::Action if now - self.began >= LOOK && (me.vx == 0 || !me.grounded) => cast,
            TurnPhase::Action if now - self.began >= RUN + 60 => TickInput {
                act: cast.act.or(Some(Act::EndTurn)),
                ..cast
            },
            TurnPhase::Retreat => TickInput {
                buttons: run.unwrap_or(0),
                aim: cast.aim,
                act: None,
            },
            _ => TickInput::default(),
        }
    }
}

fn hurts(sim: &Sim, me: &ArtificerView) -> bool {
    if matches!(world::danger(sim, me), Some(Danger::Hot { px, .. }) if px <= 2) {
        return true;
    }
    let (w, h) = sim.size();
    sim.gas_snapshot().is_some_and(|g| {
        let x = me.pos.x * i32::from(g.w) / i32::from(w);
        let y = me.pos.y * i32::from(g.h) / i32::from(h);
        let i = (y.max(0) * i32::from(g.w) + x.max(0)) as usize;
        [&g.flame, &g.brine, &g.steam]
            .iter()
            .any(|f| f.get(i).is_some_and(|n| *n >= DENSE))
    })
}

/// The tide's surface is close below.
fn tide_near(sim: &Sim, me: &ArtificerView) -> bool {
    sim.turn().sudden_death
        && (0..TIDE_PX).step_by(4).any(|d| {
            let m = world::mat_at(sim, me.pos.x, me.pos.y + 8 + d);
            m.is_some_and(|m| sim.tables().mat(m).is_some_and(|p| p.name == "Lava"))
        })
}

fn trouble(sim: &Sim, me: &ArtificerView) -> Option<Trouble> {
    if tide_near(sim, me) {
        Some(Trouble::Tide)
    } else {
        hurts(sim, me).then_some(Trouble::Hurts)
    }
}

/// Keys towards the nearest place that looks fine, or higher up from the tide.
fn run(sim: &Sim, me: &ArtificerView, why: Trouble) -> u8 {
    let rise = if why == Trouble::Tide { 90 } else { 30 };
    let mut best: Option<(i32, i32, i32)> = None;
    for k in 1..=12 {
        for dir in [1, -1] {
            let x = me.pos.x + dir * k * 12;
            let Some(y) = world::stand_below(sim, x, (me.pos.y - rise).max(12)) else {
                continue;
            };
            let there = ArtificerView {
                pos: sim::Px { x, y },
                ..*me
            };
            if hurts(sim, &there) || y > me.pos.y + 60 {
                continue;
            }
            // From the tide, height counts for more than distance.
            let cost = k * 12
                + if why == Trouble::Tide {
                    3 * (y - me.pos.y)
                } else {
                    0
                };
            if best.is_none_or(|(c, ..)| cost < c) {
                best = Some((cost, x, y));
            }
        }
    }
    let hot_feet = me.grounded && why == Trouble::Hurts;
    let Some((_, x, y)) = best else {
        return HOVER;
    };
    let key = if x > me.pos.x { RIGHT } else { LEFT };
    let dir = (x - me.pos.x).signum();
    let up = y < me.pos.y - 3 || world::walk_room(sim, me, dir, 8) < 8 || hot_feet;
    // On the ground a fresh press jumps, whatever is in the tank.
    let press = me.hover > 20 || (me.grounded && sim.tick_count().is_multiple_of(2));
    key | if up && press { HOVER } else { 0 }
}

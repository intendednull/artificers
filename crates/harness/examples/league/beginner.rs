//! A stand-in for somebody's first evening with the game (`--beginner`), to judge the Easy Bot by.
//!
//! It casts any spell that is ready, no favourites and no thought for its own skin, drags the aim
//! line roughly onto its rival and lets go badly (`--aim-error`). When something burns or chokes it, it
//! notices after [`SLOW`] ticks and heads for the nearest place that looks fine, and it climbs
//! when the tide comes near. Otherwise it stands about. It shares no code with the bots' own
//! footwork, so changing them does not change it.
use agent::world::{self, Danger};
use sim::{
    Act, ArtificerView, PreviewHit, ShotPreview, Sim, TickInput, TurnPhase,
    buttons::{HOVER, LEFT, RIGHT},
};

/// Ticks before it reacts: two thirds of a second.
const SLOW: u32 = 40;
/// Ticks it looks at the board before casting, and the longest it runs first.
const LOOK: u32 = 45;
const RUN: u32 = 300;
/// It starts to climb when the tide is this close below its feet.
const TIDE_PX: i32 = 56;
/// How far ahead the aim line shows a shot, in ticks.
const SEEN: u16 = 240;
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
    pub fn input(&mut self, sim: &Sim) -> TickInput {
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
            return TickInput::default();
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
            TurnPhase::Action
                if now - self.began >= RUN + 60
                    || (now - self.began >= LOOK && (me.vx == 0 || !me.grounded)) =>
            {
                cast(sim, &me)
            }
            TurnPhase::Retreat => TickInput {
                buttons: run.unwrap_or(0),
                ..TickInput::default()
            },
            _ => TickInput::default(),
        }
    }
}

/// Any ready spell, with the aim line dragged about until it ends near the rival.
fn cast(sim: &Sim, me: &ArtificerView) -> TickInput {
    let pass = TickInput {
        act: Some(Act::EndTurn),
        ..TickInput::default()
    };
    let foe = sim
        .artificers()
        .into_iter()
        .filter(|a| a.team != me.team && a.alive)
        .min_by_key(|a| world::dist(a.pos.x - me.pos.x, a.pos.y - me.pos.y));
    let ready: Vec<u8> = (0..7u8)
        .filter(|s| {
            me.cooldowns.get(usize::from(*s)) == Some(&0)
                && sim.lead_previewer(me.id, *s, SEEN).is_some()
        })
        .collect();
    let (Some(foe), false) = (foe, ready.is_empty()) else {
        return pass;
    };
    let dice = (u64::from(sim.tick_count()) << 16 ^ me.pos.x as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        >> 40;
    let slot = ready[dice as usize % ready.len()];
    let Some(look) = sim.lead_previewer(me.id, slot, SEEN) else {
        return pass;
    };
    let mut line = ShotPreview::default();
    let mut best = (i32::MAX, 0, 0);
    for up in (-40..=80).step_by(10) {
        for power in [50, 75, 100] {
            let side = if foe.pos.x >= me.pos.x { up } else { 180 - up };
            let aim = agent::angle_from_decideg(side * 10);
            look(aim, power, &mut line);
            let end = line.impact.map(|i| (i.at, i.hit));
            let Some(at) = end.map(|e| e.0).or(line.path.last().copied()) else {
                continue;
            };
            let hit = matches!(end, Some((_, PreviewHit::Artificer(id))) if id == foe.id);
            let off = world::dist(at.x - foe.pos.x, at.y - foe.pos.y);
            best = best.min((if hit { 0 } else { off }, aim, power));
        }
    }
    TickInput {
        aim: best.1,
        act: Some(Act::Cast {
            slot,
            power: best.2,
        }),
        ..TickInput::default()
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

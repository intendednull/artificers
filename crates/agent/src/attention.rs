//! Whom a Live Trial bot has its mind on: nobody gets shot in the first seconds, and nobody who
//! keeps out of the fight is forgotten.
//!
//! What counts is what a player does. Somebody who hides still gets hurt now and then, by a stray shot or
//! the ground, and is no more in the fight for it.
//!
//! Every bot in a trial watches the same match and comes to the same answer about who has been
//! quiet, so they need not talk: the one nearest to a quiet player goes looking for them, a second one only if
//! that takes too long, and never everybody.
//!
//! Integer-only and bounded: a handful of comparisons a tick for each player.

use sim::{ArtificerId, ArtificerView, Sim};

use crate::world;

/// Bots move and look around this long before the first shot: time to see where one is.
const OPENING_TICKS: u32 = 240;
/// Out of every fight for this long, a player draws somebody's attention.
const QUIET_TICKS: u32 = 480;
/// And after so many more, a second bot's.
const MORE_TICKS: u32 = 300;
/// Never more than this many.
const HUNTERS: u32 = 2;
/// Somebody this near to a quiet player is company enough.
const COMPANY_PX: i32 = 220;
/// A bot that has found its player stays with them this long after it last saw them.
const STAY_TICKS: u32 = 360;
/// Players it can watch.
const MOST: usize = 8;

#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    hp: u16,
    /// Was getting its breath back from a cast.
    casting: bool,
    /// The last tick it cast, or came into the world.
    busy: u32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Attention {
    seen: [Seen; MOST],
    /// Whom it is after, and until when at least.
    after: Option<(ArtificerId, u32)>,
}

/// The first seconds of a trial, in which nobody shoots.
pub(crate) fn opening(sim: &Sim) -> bool {
    sim.tick_count() < OPENING_TICKS
}

impl Attention {
    /// Looks at everyone once.
    pub(crate) fn watch(&mut self, sim: &Sim, actors: &[ArtificerView]) {
        let now = sim.tick_count();
        for a in actors {
            let Some(seen) = self.seen.get_mut(usize::from(a.id.0)) else {
                continue;
            };
            let casting = sim
                .live_cooldowns(a.id)
                .is_some_and(|(_, _, recovery)| recovery > 0);
            let up = a.alive && a.hp > 0;
            // More health than before: a new life.
            if !up || opening(sim) || (casting && !seen.casting) || a.hp > seen.hp {
                seen.busy = now;
            }
            seen.hp = a.hp;
            seen.casting = casting;
        }
    }

    fn quiet(&self, id: ArtificerId, now: u32) -> u32 {
        let seen = self.seen.get(usize::from(id.0));
        seen.map_or(0, |s| now.saturating_sub(s.busy))
    }

    /// The player `me` goes looking for, whoever else is nearer: the one who has been out of the fight
    /// for longest, if it is this bot's turn. It keeps after them until they are knocked out or cast.
    pub(crate) fn target(
        &mut self,
        sim: &Sim,
        me: &ArtificerView,
        actors: &[ArtificerView],
    ) -> Option<ArtificerId> {
        let now = sim.tick_count();
        let up = |a: &&ArtificerView| a.alive && a.hp > 0;
        if let Some((id, until)) = self.after {
            let there = actors.iter().filter(up).any(|a| a.id == id);
            if there && (now < until || self.quiet(id, now) >= QUIET_TICKS) {
                return Some(id);
            }
            self.after = None;
        }
        let far = |a: &ArtificerView, b: &ArtificerView| {
            world::dist(a.pos.x - b.pos.x, a.pos.y - b.pos.y)
        };
        let id = actors
            .iter()
            .filter(up)
            .filter(|a| a.team != me.team && self.quiet(a.id, now) >= QUIET_TICKS)
            .filter(|a| {
                // How many others are nearer to them, and in the fight themselves.
                let nearer = actors
                    .iter()
                    .filter(up)
                    .filter(|o| o.team != a.team && o.id != me.id)
                    .filter(|o| self.quiet(o.id, now) < QUIET_TICKS)
                    .filter(|o| (far(o, a), o.id) < (far(me, a), me.id))
                    .count() as u32; // at most a handful
                nearer < HUNTERS && self.quiet(a.id, now) >= QUIET_TICKS + nearer * MORE_TICKS
            })
            .max_by_key(|a| (self.quiet(a.id, now), a.id))
            .map(|a| a.id)?;
        self.after = Some((id, now + STAY_TICKS));
        Some(id)
    }

    /// The player who has been out of the fight for longest, if nobody is with them yet.
    pub(crate) fn lonely<'a>(
        &self,
        sim: &Sim,
        actors: &'a [ArtificerView],
        me: &ArtificerView,
    ) -> Option<&'a ArtificerView> {
        let now = sim.tick_count();
        let up = |a: &&ArtificerView| a.alive && a.hp > 0;
        actors
            .iter()
            .filter(up)
            .filter(|a| a.team != me.team && self.quiet(a.id, now) >= QUIET_TICKS)
            .filter(|a| {
                !actors.iter().filter(up).any(|o| {
                    o.team != a.team
                        && world::dist(o.pos.x - a.pos.x, o.pos.y - a.pos.y) <= COMPANY_PX
                })
            })
            .max_by_key(|a| (self.quiet(a.id, now), a.id))
    }

    /// It has them in sight: it stays with them a while.
    pub(crate) fn found(&mut self, now: u32) {
        if let Some((_, until)) = &mut self.after {
            *until = now + STAY_TICKS;
        }
    }

    /// Knocked out, it starts afresh.
    pub(crate) fn forget(&mut self) {
        self.after = None;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sim::{Act, Level, MatId, MatchInit, MatchMode, Tables, TeamId, TickInput};

    use super::*;

    /// Two players keep firing straight up, the third never does a thing. The nearer of the two goes
    /// looking for the third, and the other one only if that takes too long.
    #[test]
    fn one_bot_after_another_is_drawn_to_whoever_keeps_out_of_the_fight() {
        let files = content::builtin::files();
        let t: Arc<Tables> = Arc::new(content::compile(&content::load(&files).unwrap()).unwrap());
        let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
        let mut init = MatchInit::duel(3, &t);
        init.config.mode = MatchMode::Live;
        init.config.sudden_death.calamity = None;
        init.config.hp = 30_000;
        init.level = Level::flat(1024, 288);
        init.level.spawns = vec![(100, 192), (400, 192), (900, 192)];
        for (i, cell) in init.level.cells.iter_mut().enumerate() {
            *cell = if i / 1024 >= 200 { stone } else { MatId::AIR };
        }
        init.seats.push(init.seats[0].clone());
        for (i, s) in init.seats.iter_mut().enumerate() {
            s.team = TeamId(i as u8);
            *s.spellbook.slot_mut(0).unwrap().0 = content::starter::recipe(&t, 0, "ball").unwrap();
        }
        let mut sim = Sim::new(t, &init).unwrap();
        let mut minds = [Attention::default(), Attention::default()];
        let mut since = [None, None];
        let mut casts = [0, 0];
        let mut ev = vec![];
        for tick in 0..1_400u32 {
            let actors = sim.artificers();
            for (i, mind) in minds.iter_mut().enumerate() {
                mind.watch(&sim, &actors);
                let target = mind.target(&sim, &actors[i], &actors);
                assert!(target.is_none_or(|id| id == actors[2].id), "{target:?}");
                if target.is_some() && since[i].is_none() {
                    since[i] = Some(tick);
                }
            }
            let up = TickInput {
                aim: crate::angle_from_decideg(900),
                act: (tick % 120 == 0).then_some(Act::Cast { slot: 0, power: 40 }),
                ..TickInput::default()
            };
            sim.tick_multi(&[up, up, TickInput::default()], &mut ev);
            for e in ev.drain(..) {
                if let sim::SimEvent::Cast { artificer, .. } = e {
                    casts[usize::from(artificer.0)] += 1;
                }
            }
        }
        let [far, near] = since;
        assert!(
            casts.iter().all(|n| *n >= 10),
            "both stay in the fight: {casts:?}"
        );
        let quiet = OPENING_TICKS + QUIET_TICKS;
        assert!(
            near.is_some_and(|t| (quiet - 2..quiet + 2).contains(&t)),
            "{near:?}"
        );
        assert!(far.is_some_and(|t| t >= quiet + MORE_TICKS - 2), "{far:?}");
    }
}

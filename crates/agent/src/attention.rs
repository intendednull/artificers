//! Whom a Live Trial bot has its mind on: nobody gets shot in the first seconds, and nobody who
//! keeps out of every fight is forgotten.
//!
//! Every bot in a trial watches the same match and comes to the same answer about who has been
//! quiet, so they need not talk: the one nearest to a quiet player goes looking for them, and the next one only if
//! that takes too long.
//!
//! Integer-only and bounded: a handful of comparisons a tick for each player.

use sim::{ArtificerId, ArtificerView, Sim};

use crate::world;

/// Bots move and look around this long before the first shot: time to see where one is.
const OPENING_TICKS: u32 = 240;
/// Out of every fight for this long, a player draws somebody's attention.
const QUIET_TICKS: u32 = 480;
/// And for each of these on top, one more bot's.
const MORE_TICKS: u32 = 300;
/// A bot that has found its player stays with them this long after it last saw them.
const STAY_TICKS: u32 = 360;
/// Health lost at once that counts as a hit. Less is a burn or a fall that anyone can have alone.
const HIT: u16 = 4;
/// Players it can watch.
const MOST: usize = 8;

#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    hp: u16,
    /// Was getting its breath back from a cast.
    casting: bool,
    /// The last tick it was in a fight, or came into the world.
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
    /// Looks at everyone once. Taking a hit or casting is being in a fight.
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
            if !up
                || opening(sim)
                || (casting && !seen.casting)
                || a.hp + HIT <= seen.hp
                || a.hp > seen.hp
            {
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

    /// The player `me` goes looking for, whoever else is nearer: the one who has been out of every
    /// fight for longest, if it is this bot's turn.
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
                self.quiet(a.id, now) >= QUIET_TICKS + nearer * MORE_TICKS
            })
            .max_by_key(|a| (self.quiet(a.id, now), a.id))
            .map(|a| a.id)?;
        self.after = Some((id, now + STAY_TICKS));
        Some(id)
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

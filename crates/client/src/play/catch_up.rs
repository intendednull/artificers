//! What a page that fell behind still shows of the ticks it hurried through. A page that is
//! behind plays everything that waited in one go. Its effects, damage numbers and sounds used to
//! be dropped, so a short freeze hid the spell that hit you.
//!
//! The ticks are held until the page is level again and then shown together, once:
//! the last [`RECENT_TICKS`] in full, and from up to [`FREEZE_TICKS`] back only the casts, the
//! knockouts, world damage ticks and one direct total per Artificer. A fresh
//! page and a longer reconnect skip Held entirely while replaying history.
//!
//! What lands in that one frame is bounded by the limits every frame has: `juice.rs` caps its
//! particles, rings and full blasts, and the sound director its voices and repeats.

use std::collections::VecDeque;

use sim::{SimEvent, TICKS_PER_SECOND, TickStats};

/// Shown in full: half a second.
const RECENT_TICKS: usize = TICKS_PER_SECOND as usize / 2;
/// The longest catch-up that counts as a freeze: three seconds.
const FREEZE_TICKS: u32 = 3 * TICKS_PER_SECOND;
pub(super) const FREEZE_MS: u64 = FREEZE_TICKS as u64 * 1000 / TICKS_PER_SECOND as u64;

/// The world clock stands while aiming. Stamp its separate movement
/// boundaries on the renderer's copy before quiet ticks are dropped.
/// Contact happened before the phase age advanced on this step.
pub(super) fn mark_walking_tick(stats: &mut TickStats, phase: sim::TurnPhase, age: u32) {
    if phase == sim::TurnPhase::Action && age > 0 && (age - 1).is_multiple_of(sim::DAMAGE_TICK) {
        stats.damage_tick = true;
    }
}

/// One tick's worth for the renderer, the sound and the callouts.
pub(super) struct Shown {
    pub tick: u32,
    pub stats: TickStats,
    pub events: Vec<SimEvent>,
    pub callout: Option<(&'static str, u32)>,
}

#[derive(Default)]
pub(super) struct Held {
    recent: VecDeque<Shown>,
    /// The older ticks, cut down to what matters.
    older: Vec<Shown>,
    ticks: u32,
}

impl Held {
    pub fn push(&mut self, tick: Shown) {
        self.ticks = self.ticks.saturating_add(1);
        self.recent.push_back(tick);
        if self.recent.len() > RECENT_TICKS
            && let Some(old) = self.recent.pop_front()
        {
            if self.ticks > FREEZE_TICKS {
                self.older.clear();
            } else {
                self.keep_important(old);
            }
        }
    }

    fn keep_important(&mut self, old: Shown) {
        let mut kept = Vec::new();
        for e in old.events {
            match e {
                SimEvent::Cast { .. } | SimEvent::Knockout { .. } | SimEvent::RingOut { .. } => {
                    kept.push(e);
                }
                SimEvent::Damage {
                    artificer,
                    amount,
                    ticked: false,
                    ..
                } => {
                    // Later hits are added to the first one.
                    let total = (self.older.iter_mut().flat_map(|t| &mut t.events))
                        .chain(&mut kept)
                        .find_map(|e| match e {
                            SimEvent::Damage {
                                artificer: a,
                                amount: sum,
                                ticked: false,
                                ..
                            } if *a == artificer => Some(sum),
                            _ => None,
                        });
                    match total {
                        Some(sum) => *sum = sum.saturating_add(amount),
                        None => kept.push(e),
                    }
                }
                SimEvent::Damage { ticked: true, .. } => kept.push(e),
                _ => {}
            }
        }
        if !kept.is_empty() || old.stats.damage_tick {
            let mut stats = TickStats::default();
            stats.damage_tick = old.stats.damage_tick;
            self.older.push(Shown {
                tick: old.tick,
                stats,
                events: kept,
                callout: None,
            });
        }
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.recent.is_empty()
    }

    /// Everything held, oldest first. Leaves nothing behind, so no tick is shown twice.
    pub fn release(&mut self) -> impl Iterator<Item = Shown> + use<> {
        let held = std::mem::take(self);
        held.older.into_iter().chain(held.recent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{ArtificerId, DamageCause, DamageKind, Px};

    fn hit(who: u8, amount: u16) -> SimEvent {
        SimEvent::Damage {
            artificer: ArtificerId(who),
            amount,
            kind: DamageKind::Burn,
            at: Px { x: 0, y: 0 },
            cause: DamageCause::Hit,
            by: None,
            ticked: false,
        }
    }

    fn cast() -> SimEvent {
        SimEvent::Cast {
            artificer: ArtificerId(0),
            slot: 1,
            aim: 0,
            power: 50,
        }
    }

    fn step(n: u32) -> SimEvent {
        SimEvent::SuddenDeath { round: n as u16 }
    }

    /// Holds `n` ticks: a cast on the first, two hits each on two Artificers, a knockout, and an
    /// unimportant event on every tick.
    fn held(n: u32) -> Held {
        let mut held = Held::default();
        for tick in 0..n {
            let mut events = vec![step(tick)];
            match tick {
                0 => events.push(cast()),
                2 | 5 => events.extend([hit(0, 7), hit(1, 20)]),
                6 => events.push(SimEvent::Knockout {
                    artificer: ArtificerId(1),
                    at: Px { x: 0, y: 0 },
                }),
                _ => {}
            }
            held.push(Shown {
                tick,
                stats: TickStats::default(),
                events,
                callout: None,
            });
        }
        held
    }

    fn all(held: &mut Held) -> Vec<SimEvent> {
        held.release().flat_map(|t| t.events).collect()
    }

    #[test]
    fn walking_hits_keep_their_half_seconds_after_quiet_steps_are_dropped() {
        let mut held = Held::default();
        for tick in 1..=90 {
            let mut stats = TickStats::default();
            mark_walking_tick(&mut stats, sim::TurnPhase::Action, tick);
            let mut events = vec![];
            if [28, 32].contains(&tick) {
                let mut damage = hit(0, 5);
                if let SimEvent::Damage { ticked, .. } = &mut damage {
                    *ticked = true;
                }
                events.push(damage);
            }
            held.push(Shown {
                tick,
                stats,
                events,
                callout: None,
            });
        }
        let mut buckets = Vec::new();
        let mut bucket = 0;
        for s in held.release() {
            if s.stats.damage_tick {
                bucket = s.tick;
            }
            if !s.events.is_empty() {
                buckets.push((s.tick, bucket));
            }
        }
        assert_eq!(buckets, [(28, 1), (32, 31)]);
    }

    #[test]
    fn half_a_second_is_shown_in_full_and_only_once() {
        let mut h = held(30);
        let shown = all(&mut h);
        assert_eq!(shown.len(), 30 + 1 + 4 + 1);
        assert!(all(&mut h).is_empty(), "a second release has nothing left");
    }

    #[test]
    fn a_longer_freeze_keeps_the_cast_the_knockout_and_one_total_each() {
        let shown = all(&mut held(FREEZE_TICKS));
        let small = |e: &&SimEvent| matches!(e, SimEvent::SuddenDeath { .. });
        assert_eq!(shown.iter().filter(small).count(), RECENT_TICKS);
        let kept: Vec<_> = shown.iter().filter(|e| !small(e)).cloned().collect();
        assert_eq!(kept[0], cast());
        assert_eq!(kept[1..3], [hit(0, 14), hit(1, 40)]);
        assert!(matches!(kept[3], SimEvent::Knockout { .. }));
        assert_eq!(kept.len(), 4);
    }

    #[test]
    fn a_rejoined_match_shows_only_the_last_half_second() {
        let mut h = held(FREEZE_TICKS + 1);
        assert!(h.older.is_empty());
        assert_eq!(all(&mut h).len(), RECENT_TICKS);
        // A long one never keeps more than that either.
        let mut long = held(20_000);
        assert!(long.older.is_empty() && long.recent.len() == RECENT_TICKS);
        assert_eq!(all(&mut long).len(), RECENT_TICKS);
    }
}

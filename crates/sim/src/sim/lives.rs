//! Lives in Live Trial (`lives-spec.md` §2 "Live Trial", `live-and-wego-spec.md` §2.2).
//!
//! A knocked-out Artificer with a life left is **down**: off the field, untargetable and still in
//! play for the win check. After a [`DOWN_TICKS`] knockout spectacle its seat may pick where to
//! drop in with `Act::Respawn { x, y }` for [`RESPAWN_PICK_TICKS`]; the sim snaps the pick with
//! `respawn_snap` (operator ruling, 2026-12-20). When the window closes unpicked, the
//! deterministic fallback (the open spot farthest from enemies) places it. Either way it gets a
//! [`SPAWN_SHIELD_TICKS`] shield that any cast ends.
//! With no life left it is eliminated.
//!
//! With [`crate::LiveRules::Leader`] and three or more seats, whoever knocks out the leader takes
//! one of their lives ([`Sim::live_leads`]). It is the life the leader loses anyway.
//! Turn-Based, Simultaneous and open Sandbox are untouched:
//! everything here is gated on `LiveKind::LiveTrial` and lives in [`LiveState`].

use super::MAX_SEATS;
use super::Sim;
use super::actors::{Artificer, BLAST_SLOT, HOVER_FULL, NO_SEAT, TICK_KINDS};
use super::live::{LiveKind, MAX_INVULN_TICKS, MAX_LIVE_ACTORS};
use crate::{ARTIFICER_H, ARTIFICER_W, ArtificerId, STATUS_KINDS, SimEvent};

/// Lives per Artificer in a Live Trial by the standard rules. A trial's own are [`crate::LiveRules::lives`].
pub const LIVE_TRIAL_LIVES: u8 = crate::LiveRules::Standard.lives();
/// Knockout spectacle before the pick window opens (`lives-spec.md` §2: down 120 ticks).
pub const DOWN_TICKS: u16 = 120;
/// How long a down Artificer's seat may pick its spot before the fallback places it
/// (`lives-spec.md` §2: 480 ticks, 8 s).
pub const RESPAWN_PICK_TICKS: u16 = 480;
/// The whole time a knocked-out Artificer stays down when nobody picks.
pub const DOWN_TOTAL_TICKS: u16 = DOWN_TICKS + RESPAWN_PICK_TICKS;
/// Spawn shield after placement; casting ends it (`lives-spec.md` §2: `invuln = 120`).
pub const SPAWN_SHIELD_TICKS: u16 = MAX_INVULN_TICKS;

/// Seats from which knocking out the leader takes a life. A duel has no leader to chase.
pub const LEADER_SEATS: u8 = 3;
/// A knockout belongs to the last rival who hurt the victim within this many ticks before it.
pub const KNOCKOUT_CREDIT_TICKS: u32 = 5 * crate::TICKS_PER_SECOND;

/// What the HUD and bots need about one Artificer in Live Trial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveLife {
    /// Lives left, counting the current one; 0 = eliminated.
    pub lives: u8,
    /// Ticks until a down Artificer is placed by the fallback; 0 when standing or eliminated.
    /// The pick window is open while `1..=RESPAWN_PICK_TICKS`.
    pub down: u16,
    /// Remaining spawn-shield ticks.
    pub shield: u16,
}

/// HP and stains of shielded Artificers, captured after inputs apply (casts end the shield).
pub(super) struct ShieldSnapshot {
    held: [(u8, u16, [u8; STATUS_KINDS], [u16; TICK_KINDS]); MAX_LIVE_ACTORS],
    n: usize,
    events_from: usize,
}

impl Sim {
    fn is_live_trial(&self) -> bool {
        self.state
            .live
            .as_ref()
            .is_some_and(|l| l.kind == LiveKind::LiveTrial)
    }

    /// Live Trial lives of `artificer`, or `None` outside Live Trial.
    pub fn live_life(&self, artificer: ArtificerId) -> Option<LiveLife> {
        if !self.is_live_trial() {
            return None;
        }
        let _ = self.artificer_index(artificer.0)?;
        let a = self
            .state
            .live
            .as_ref()?
            .actors
            .get(usize::from(artificer.0))?;
        Some(LiveLife {
            lives: a.lives,
            down: a.down,
            shield: a.invuln,
        })
    }

    /// Whether `artificer` wears the crown: a rival with fewer lives who knocks them out takes one. They have the
    /// most lives, some rival has fewer, and at most half of those still in the trial are that far ahead: a crown on
    /// nearly everybody would say nothing. Always `false` outside [`crate::LiveRules::Leader`] and in duels.
    pub fn live_leads(&self, artificer: ArtificerId) -> bool {
        self.leader_rule() && self.leads(artificer.0, |w| self.live_lives_in_play(w))
    }

    fn leads(&self, id: u8, lives: impl Fn(&Artificer) -> u8) -> bool {
        let all = &self.state.artificers;
        let Some(me) = self.artificer_index(id).map(|i| &all[i]) else {
            return false;
        };
        let mine = lives(me);
        let count = |test: &dyn Fn(&Artificer) -> bool| all.iter().filter(|w| test(w)).count();
        mine > 0
            && count(&|w| lives(w) > mine) == 0
            && count(&|w| lives(w) == mine) * 2 <= count(&|w| lives(w) > 0)
            && count(&|w| w.team != me.team && (1..mine).contains(&lives(w))) > 0
    }

    fn leader_rule(&self) -> bool {
        self.is_live_trial()
            && self.state.config.live_rules.steals()
            && self.state.seats >= LEADER_SEATS
    }

    /// Lives of `w`; 0 once it is eliminated or its seat has left.
    fn live_lives_in_play(&self, w: &Artificer) -> u8 {
        let gone = w.seat == NO_SEAT || self.state.turn.removed & (1 << (w.seat & 7)) != 0;
        let live = self.state.live.as_ref().filter(|_| !gone);
        live.and_then(|l| l.actors.get(usize::from(w.id)))
            .map_or(0, |a| a.lives)
    }

    /// Remembers the last rival who hurt each Artificer. Runs after shields have undone what they stopped.
    pub(super) fn note_live_rivals(&mut self, events: &[SimEvent]) {
        if !self.leader_rule() {
            return;
        }
        for e in events {
            let &SimEvent::Damage {
                artificer,
                by: Some(by),
                amount: 1..,
                ..
            } = e
            else {
                continue;
            };
            let team = |seat: u8| {
                let mut all = self.state.artificers.iter();
                all.find(|w| w.seat == seat).map(|w| w.team)
            };
            let victim = self.artificer_index(artificer.0);
            let victim = victim.map(|i| self.state.artificers[i].team);
            if victim.is_some()
                && team(by.0).is_some_and(|t| Some(t) != victim)
                && let Some(live) = &mut self.state.live
                && let Some(a) = live.actors.get_mut(usize::from(artificer.0))
            {
                a.hurt = Some((by.0, self.state.tick));
            }
        }
    }

    /// `fresh` were knocked out this tick and have lost the life. Whoever led before the tick gives it to the
    /// rival who gets the credit, if that one had fewer lives then and is still in the match. Who leads and who
    /// has fewer is asked of the lives before the tick, for everybody: two leaders who knock each other out
    /// were level when they did, so neither takes anything.
    fn take_leaders_lives(&mut self, fresh: &[u8], out: &mut Vec<SimEvent>) {
        if !self.leader_rule() {
            return;
        }
        let before: Vec<(u8, u8)> = (self.state.artificers.iter())
            .map(|w| {
                (
                    w.id,
                    self.live_lives_in_play(w) + u8::from(fresh.contains(&w.id)),
                )
            })
            .collect();
        let before = |id: u8| before.iter().find(|b| b.0 == id).map_or(0, |b| b.1);
        let mut led: Vec<u8> = fresh.to_vec();
        led.retain(|&id| self.leads(id, |w| before(w.id)));
        let cap = self.state.config.live_rules.lives();
        for &id in fresh {
            let Some(i) = self.artificer_index(id) else {
                continue;
            };
            let at = self.state.artificers[i].centre();
            let Some(live) = &mut self.state.live else {
                return;
            };
            let Some(victim) = live.actors.get_mut(usize::from(id)) else {
                continue;
            };
            let Some((seat, tick)) = victim.hurt.take() else {
                continue;
            };
            if !led.contains(&id) || self.state.tick.wrapping_sub(tick) > KNOCKOUT_CREDIT_TICKS {
                continue;
            }
            let scorer = self.state.artificers.iter().filter(|w| w.seat == seat);
            let scorer = scorer
                .filter(|w| (1..cap).contains(&self.live_lives_in_play(w)))
                .map(|w| (before(w.id), w.id))
                .filter(|&(lives, _)| lives < before(id))
                .min();
            if let Some((_, scorer)) = scorer
                && let Some(live) = &mut self.state.live
            {
                live.actors[usize::from(scorer)].lives += 1;
                out.push(SimEvent::LifeTaken {
                    artificer: ArtificerId(scorer),
                    from: ArtificerId(id),
                    at,
                });
            }
        }
    }

    /// Ticks until Live Trial's Sudden Death begins; `None` outside Live Trial, without a
    /// calamity, or once it has begun.
    pub fn live_sudden_death_in(&self) -> Option<u32> {
        if !self.is_live_trial()
            || self.state.config.sudden_death.calamity.is_none()
            || self.state.turn.sudden_death
        {
            return None;
        }
        let start = self.live_warning_tick();
        Some(start.saturating_sub(self.state.tick))
    }

    /// Whether `artificer` is down with its pick window open: its seat's `Act::Respawn` would be
    /// taken now.
    pub fn live_pick_open(&self, artificer: ArtificerId) -> bool {
        self.live_life(artificer)
            .is_some_and(|l| (1..=RESPAWN_PICK_TICKS).contains(&l.down))
    }

    /// Whether `w` is down in Live Trial: knocked out with a life left, waiting for placement.
    pub(super) fn live_down(&self, w: &Artificer) -> bool {
        self.is_live_trial()
            && !w.alive
            && self
                .state
                .live
                .as_ref()
                .and_then(|l| l.actors.get(usize::from(w.id)))
                .is_some_and(|a| a.down > 0)
    }

    /// Gives every seated Artificer its lives at match start.
    pub(super) fn grant_live_lives(&mut self) {
        let lives = self.state.config.live_rules.lives();
        let Some(live) = &mut self.state.live else {
            return;
        };
        for w in &self.state.artificers {
            if w.seat != NO_SEAT
                && let Some(a) = live.actors.get_mut(usize::from(w.id))
            {
                a.lives = lives;
            }
        }
    }

    /// Drops from `snap` every Artificer whose own accepted cast ended its shield this tick
    /// (between [`Self::shield_capture`] and here only a cast changes `invuln`).
    pub(super) fn shield_release_casters(&mut self, snap: &mut ShieldSnapshot) {
        let Some(live) = &self.state.live else {
            return;
        };
        let mut kept = 0;
        for k in 0..snap.n {
            let (id, ..) = snap.held[k];
            if live
                .actors
                .get(usize::from(id))
                .is_some_and(|a| a.invuln > 0)
            {
                snap.held[kept] = snap.held[k];
                kept += 1;
            } else if let Some(w) = self.state.artificers.iter_mut().find(|w| w.id == id) {
                // A protected shove cannot absorb the hit after a cast ends the shield.
                w.dealt[BLAST_SLOT] = 0;
            }
        }
        snap.n = kept;
    }

    /// Captures shielded Artificers before anything this tick can hurt them. A shield with one
    /// tick left still protects for this whole tick.
    pub(super) fn shield_capture(&self, out: &[SimEvent]) -> ShieldSnapshot {
        let mut snap = ShieldSnapshot {
            held: [(0, 0, [0; STATUS_KINDS], [0; TICK_KINDS]); MAX_LIVE_ACTORS],
            n: 0,
            events_from: out.len(),
        };
        if let Some(live) = &self.state.live {
            for w in &self.state.artificers {
                if w.alive
                    && live
                        .actors
                        .get(usize::from(w.id))
                        .is_some_and(|a| a.invuln > 0)
                    && snap.n < MAX_LIVE_ACTORS
                {
                    snap.held[snap.n] = (w.id, w.hp, w.stains, w.dealt);
                    snap.n += 1;
                }
            }
        }
        snap
    }

    /// Undoes this tick's damage and new stains on shielded Artificers. Knockback still applies,
    /// and leaving the grid still rings out (`lives-spec.md` §2: damage is ignored).
    pub(super) fn shield_restore(&mut self, snap: &ShieldSnapshot, out: &mut Vec<SimEvent>) {
        if snap.n == 0 {
            return;
        }
        let held = &snap.held[..snap.n];
        let mut shielded = 0u16;
        for &(id, hp, stains, dealt) in held {
            if let Some(i) = self.artificer_index(id) {
                let w = &mut self.state.artificers[i];
                if w.alive {
                    w.hp = hp;
                    w.stains = stains;
                    // Timers already ran. Keep the shove only while still shielded,
                    // so the first unprotected reaction can hurt in full.
                    let protected = self
                        .state
                        .live
                        .as_ref()
                        .is_some_and(|live| live.actors[usize::from(id)].invuln > 0);
                    let blast = w.dealt[BLAST_SLOT];
                    w.dealt = dealt;
                    w.dealt[BLAST_SLOT] = if protected { blast } else { 0 };
                    shielded |= 1 << id;
                }
            }
        }
        if shielded == 0 || snap.events_from >= out.len() {
            return;
        }
        let mut tail = out.split_off(snap.events_from);
        tail.retain(|e| {
            !matches!(e, SimEvent::Damage { artificer, .. }
                if usize::from(artificer.0) < 16 && shielded & (1 << artificer.0) != 0)
        });
        out.append(&mut tail);
    }

    /// After deaths resolve: places the seats' picks, counts down and places by fallback the
    /// Artificers whose window closed, then takes a life from each fresh knockout. A seat that
    /// left is never placed again.
    ///
    /// `picks` holds this tick's `Act::Respawn` inputs as `(seat, x, y)`, in the tick's rotating
    /// seat order. Each is validated and placed in turn, so a pick sees the Artificers placed
    /// before it. It places that seat's first down Artificer (lowest id) whose pick window is
    /// open, at the snapped spot; a pick on the window's last tick beats the fallback. A pick
    /// outside the window, or with no valid spot within snap range, is rejected with
    /// `BadRespawn` and changes nothing.
    pub(super) fn step_live_lives(
        &mut self,
        picks: &[Option<(u8, u16, u16)>; MAX_SEATS],
        out: &mut Vec<SimEvent>,
    ) {
        if !self.is_live_trial() {
            return;
        }
        let removed = self.state.turn.removed;
        for &(seat, x, y) in picks.iter().flatten() {
            let target = self.state.live.as_ref().and_then(|live| {
                self.state.artificers.iter().find(|w| {
                    w.seat == seat
                        && !w.alive
                        && live
                            .actors
                            .get(usize::from(w.id))
                            .is_some_and(|a| (1..=RESPAWN_PICK_TICKS).contains(&a.down))
                })
            });
            let spot = target.and_then(|w| {
                self.respawn_snap_for(w.team, Some(w.id), x, y)
                    .map(|feet| (w.id, feet))
            });
            match spot {
                Some((id, feet)) if removed & (1 << (seat & 7)) == 0 => {
                    self.place_live_respawn(id, Some(feet), out);
                }
                _ => out.push(SimEvent::InputRejected {
                    seat: crate::SeatId(seat),
                    reason: crate::RejectReason::BadRespawn,
                }),
            }
        }
        let mut place: Vec<u8> = Vec::new();
        let mut fresh: Vec<u8> = Vec::new();
        if let Some(live) = &mut self.state.live {
            for w in &self.state.artificers {
                if w.seat == NO_SEAT || removed & (1 << (w.seat & 7)) != 0 || w.alive {
                    continue;
                }
                let Some(a) = live.actors.get_mut(usize::from(w.id)) else {
                    continue;
                };
                if a.down > 0 {
                    a.down -= 1;
                    if a.down == 0 {
                        place.push(w.id);
                    }
                } else if a.lives > 0 {
                    // A fresh knockout: `Knockout` / `RingOut` was emitted where it happened.
                    a.lives -= 1;
                    if a.lives > 0 {
                        a.down = DOWN_TOTAL_TICKS;
                    }
                    fresh.push(w.id);
                }
            }
        }
        if !fresh.is_empty() {
            self.take_leaders_lives(&fresh, out);
        }
        for id in place {
            self.place_live_respawn(id, None, out);
        }
    }

    /// Places a down Artificer at `picked` (feet, already snapped) or else at the fallback spot,
    /// with full HP and hover and a spawn shield. Cooldowns keep counting through the knockout,
    /// so dying never recharges a spell.
    fn place_live_respawn(&mut self, id: u8, picked: Option<(u16, u16)>, out: &mut Vec<SimEvent>) {
        // Sticky payloads on the old body never ride along to the new spot.
        self.detach_lost_hosts();
        let Some(i) = self.artificer_index(id) else {
            return;
        };
        let team = self.state.artificers[i].team;
        let feet = picked.unwrap_or_else(|| self.respawn_fallback_for(team, Some(id)));
        let px = i32::from(feet.0) - i32::from(ARTIFICER_W) / 2;
        let py = i32::from(feet.1) - (i32::from(ARTIFICER_H) - 1);
        let w = &mut self.state.artificers[i];
        w.leave_journey();
        w.x = px << 8;
        w.y = py << 8;
        w.vx = 0;
        w.vy = 0;
        w.hp = w.max_hp;
        w.hover = HOVER_FULL;
        w.stains = [0; STATUS_KINDS];
        w.grounded = false;
        w.hovering = false;
        w.alive = true;
        w.fall_top = py;
        w.stride = 0;
        w.dealt = Default::default();
        w.keg = 0;
        w.stuck = 0;
        w.reel = 0;
        w.reel_x = 0;
        w.reel_y = 0;
        // A button held through the knockout is not a new press.
        w.jump = super::actors::Jump {
            held: true,
            ..Default::default()
        };
        let centre = w.centre();
        if let Some(a) = self
            .state
            .live
            .as_mut()
            .and_then(|l| l.actors.get_mut(usize::from(id)))
        {
            a.global_recovery = 0;
            a.hover_off_ticks = 0;
            a.hover_rem = 0;
            a.invuln = SPAWN_SHIELD_TICKS;
            a.down = 0;
        }
        out.push(SimEvent::Respawned {
            artificer: ArtificerId(id),
            at: centre,
            fallback: picked.is_none(),
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{
        DOWN_TICKS, DOWN_TOTAL_TICKS, LIVE_TRIAL_LIVES, RESPAWN_PICK_TICKS, SPAWN_SHIELD_TICKS,
    };
    use crate::sim::status;
    use crate::{
        Act, ArtificerId, DamageCause, DamageKind, LiveRules, MatchInit, MatchMode, Needs, Outcome,
        RejectReason, RespawnSpot, SeatId, Sim, SimEvent, Tables, TeamId, TickInput,
    };

    fn live_duel() -> Sim {
        let tables = Arc::new(Tables::minimal());
        let mut init = MatchInit::duel(7, &tables);
        init.config.mode = MatchMode::Live;
        Sim::new(tables, &init).expect("live duel")
    }

    fn step(sim: &mut Sim, out: &mut Vec<SimEvent>) {
        out.clear();
        sim.tick_multi(&[TickInput::default(); 2], out);
    }

    fn knock_out(sim: &mut Sim, id: u8) {
        let i = sim.artificer_index(id).expect("artificer");
        sim.state.artificers[i].hp = 0;
    }

    #[test]
    fn knockout_downs_then_places_with_a_shield_until_lives_run_out() {
        let mut sim = live_duel();
        let mut out = Vec::new();
        let victim = sim.state.artificers[1].id;
        let life = |s: &Sim| s.live_life(ArtificerId(victim)).expect("live trial");
        assert_eq!(life(&sim).lives, LIVE_TRIAL_LIVES);

        for lost in 1..LIVE_TRIAL_LIVES {
            knock_out(&mut sim, victim);
            step(&mut sim, &mut out);
            assert!(out.iter().any(
                |e| matches!(e, SimEvent::Knockout { artificer, .. } if artificer.0 == victim)
            ));
            assert_eq!(life(&sim).lives, LIVE_TRIAL_LIVES - lost);
            assert_eq!(life(&sim).down, DOWN_TOTAL_TICKS);
            assert_eq!(sim.needs(), Needs::All, "a down Artificer is still in play");
            for _ in 1..DOWN_TOTAL_TICKS {
                step(&mut sim, &mut out);
                assert!(!out.iter().any(|e| matches!(e, SimEvent::Respawned { .. })));
            }
            step(&mut sim, &mut out);
            assert!(out.iter().any(|e| matches!(e, SimEvent::Respawned { artificer, fallback: true, .. } if artificer.0 == victim)));
            let w = sim.state.artificers[sim.artificer_index(victim).unwrap()];
            assert!(w.alive && w.hp == w.max_hp);
            assert_eq!(life(&sim).down, 0);
            assert_eq!(life(&sim).shield, SPAWN_SHIELD_TICKS);
            assert!(sim.check_actors_for_restore().is_ok());
        }

        knock_out(&mut sim, victim);
        step(&mut sim, &mut out);
        assert_eq!(life(&sim).lives, 0);
        assert!(out.iter().any(|e| matches!(
            e,
            SimEvent::MatchEnded {
                outcome: Outcome::Win(TeamId(0))
            }
        )));
    }

    /// One tick where `seat` sends `act` and every other seat idles.
    fn step_with(sim: &mut Sim, seat: usize, act: Act, out: &mut Vec<SimEvent>) {
        out.clear();
        let mut inputs = [TickInput::default(); 2];
        inputs[seat].act = Some(act);
        sim.tick_multi(&inputs, out);
    }

    fn rejected(out: &[SimEvent], seat: u8) -> bool {
        out.iter().any(|e| {
            matches!(e, SimEvent::InputRejected { seat: s, reason: RejectReason::BadRespawn }
                if *s == SeatId(seat))
        })
    }

    fn respawned(out: &[SimEvent], id: u8) -> Option<bool> {
        out.iter().find_map(|e| match e {
            SimEvent::Respawned {
                artificer,
                fallback,
                ..
            } if artificer.0 == id => Some(*fallback),
            _ => None,
        })
    }

    /// Knocks `id` out and steps until its pick window has just opened.
    fn down_until_pick(sim: &mut Sim, id: u8, out: &mut Vec<SimEvent>) {
        knock_out(sim, id);
        step(sim, out);
        for _ in 0..DOWN_TICKS {
            assert!(!sim.live_pick_open(ArtificerId(id)));
            step(sim, out);
        }
        assert!(sim.live_pick_open(ArtificerId(id)));
        assert_eq!(
            sim.live_life(ArtificerId(id)).unwrap().down,
            RESPAWN_PICK_TICKS
        );
    }

    /// A valid spot for `id` far from where the fallback would put it.
    fn other_spot(sim: &Sim, id: u8) -> RespawnSpot {
        let mut spots = Vec::new();
        sim.respawn_spots(ArtificerId(id), &mut spots);
        let fb = sim.respawn_fallback(ArtificerId(id));
        *spots
            .iter()
            .rev()
            .find(|s| (s.x, s.y) != fb)
            .expect("a second valid spot")
    }

    fn feet(sim: &Sim, id: u8) -> (u16, u16) {
        let w = sim.state.artificers[sim.artificer_index(id).unwrap()];
        let x = (w.x >> 8) + i32::from(crate::ARTIFICER_W) / 2;
        let y = (w.y >> 8) + i32::from(crate::ARTIFICER_H) - 1;
        (x as u16, y as u16)
    }

    #[test]
    fn a_pick_in_the_window_places_at_the_snapped_spot_with_a_shield() {
        let mut sim = live_duel();
        let mut out = Vec::new();
        let victim = sim.state.artificers[1].id;
        let seat = sim.state.artificers[1].seat;
        down_until_pick(&mut sim, victim, &mut out);
        let spot = other_spot(&sim, victim);
        let want = sim
            .respawn_snap(ArtificerId(victim), spot.x, spot.y)
            .unwrap();
        step_with(
            &mut sim,
            usize::from(seat),
            Act::Respawn {
                x: spot.x,
                y: spot.y,
            },
            &mut out,
        );
        assert_eq!(respawned(&out, victim), Some(false), "placed by the pick");
        assert!(!rejected(&out, seat));
        assert_eq!(feet(&sim, victim), want);
        assert_ne!(want, sim.respawn_fallback(ArtificerId(victim)));
        let life = sim.live_life(ArtificerId(victim)).unwrap();
        assert_eq!((life.down, life.shield), (0, SPAWN_SHIELD_TICKS));
        assert!(sim.check_actors_for_restore().is_ok());
        // Nothing else places it later.
        for _ in 0..DOWN_TOTAL_TICKS {
            step(&mut sim, &mut out);
            assert_eq!(respawned(&out, victim), None);
        }
    }

    #[test]
    fn picks_outside_the_window_or_off_any_valid_spot_are_rejected() {
        let mut sim = live_duel();
        let mut out = Vec::new();
        let victim = sim.state.artificers[1].id;
        let seat = sim.state.artificers[1].seat;
        let spot = other_spot(&sim, victim);
        let pick = Act::Respawn {
            x: spot.x,
            y: spot.y,
        };

        // A standing Artificer cannot pick.
        let before = sim.state_hash();
        step_with(&mut sim, usize::from(seat), pick, &mut out);
        assert!(rejected(&out, seat));
        assert_eq!(respawned(&out, victim), None);
        assert_ne!(before, sim.state_hash(), "the tick still ran");

        // During the 2 s knockout spectacle a pick is rejected and changes nothing.
        knock_out(&mut sim, victim);
        step(&mut sim, &mut out);
        for _ in 0..DOWN_TICKS {
            let down = sim.live_life(ArtificerId(victim)).unwrap().down;
            step_with(&mut sim, usize::from(seat), pick, &mut out);
            assert!(rejected(&out, seat));
            assert_eq!(respawned(&out, victim), None);
            assert_eq!(sim.live_life(ArtificerId(victim)).unwrap().down, down - 1);
        }
        assert!(sim.live_pick_open(ArtificerId(victim)));

        // Off the grid's valid band (rule 1): no spot within snap range, so the window goes on.
        step_with(
            &mut sim,
            usize::from(seat),
            Act::Respawn { x: 0, y: 0 },
            &mut out,
        );
        assert!(rejected(&out, seat));
        assert_eq!(respawned(&out, victim), None);
        assert_eq!(
            sim.live_life(ArtificerId(victim)).unwrap().down,
            RESPAWN_PICK_TICKS - 1
        );

        // Unpicked, the fallback places it when the window closes.
        let mut fell_back = None;
        for _ in 0..RESPAWN_PICK_TICKS {
            step(&mut sim, &mut out);
            if let Some(fb) = respawned(&out, victim) {
                fell_back = Some(fb);
                break;
            }
        }
        assert_eq!(fell_back, Some(true));
    }

    #[test]
    fn a_pick_on_the_last_window_tick_beats_the_fallback() {
        let mut sim = live_duel();
        let mut out = Vec::new();
        let victim = sim.state.artificers[1].id;
        let seat = sim.state.artificers[1].seat;
        down_until_pick(&mut sim, victim, &mut out);
        for _ in 1..RESPAWN_PICK_TICKS {
            step(&mut sim, &mut out);
        }
        assert_eq!(sim.live_life(ArtificerId(victim)).unwrap().down, 1);
        let spot = other_spot(&sim, victim);
        let mut timed_out = sim.clone();
        step_with(
            &mut sim,
            usize::from(seat),
            Act::Respawn {
                x: spot.x,
                y: spot.y,
            },
            &mut out,
        );
        assert_eq!(respawned(&out, victim), Some(false));
        step(&mut timed_out, &mut out);
        assert_eq!(
            respawned(&out, victim),
            Some(true),
            "without the pick the fallback places it"
        );
    }

    #[test]
    fn simultaneous_picks_of_one_spot_are_placed_in_turn_without_overlap() {
        for delay in [0u32, 60] {
            let mut sim = live_duel();
            let mut out = Vec::new();
            for _ in 0..delay {
                step(&mut sim, &mut out);
            }
            let ids = [sim.state.artificers[0].id, sim.state.artificers[1].id];
            knock_out(&mut sim, ids[0]);
            knock_out(&mut sim, ids[1]);
            step(&mut sim, &mut out);
            for _ in 0..DOWN_TICKS {
                step(&mut sim, &mut out);
            }
            assert!(ids.iter().all(|&id| sim.live_pick_open(ArtificerId(id))));
            // Both seats click the same open spot on the same tick.
            let spot = other_spot(&sim, ids[0]);
            let pick = Some(Act::Respawn {
                x: spot.x,
                y: spot.y,
            });
            let inputs = [TickInput {
                act: pick,
                ..TickInput::default()
            }; 2];
            let mut replay = sim.clone();
            // The input loop starts at seat `(tick / 60) % 2`.
            let first = (sim.state.tick / super::super::live::ROTATION_PERIOD_TICKS) % 2;
            let first_id = sim
                .state
                .artificers
                .iter()
                .find(|w| u32::from(w.seat) == first)
                .unwrap()
                .id;
            let want = sim.respawn_snap(ArtificerId(first_id), spot.x, spot.y);
            out.clear();
            sim.tick_multi(&inputs, &mut out);
            assert_eq!(
                respawned(&out, first_id),
                Some(false),
                "delay {delay}: first in order"
            );
            assert_eq!(Some(feet(&sim, first_id)), want);
            let first = ids.iter().position(|&i| i == first_id).unwrap();
            let second_id = ids[1 - first];
            match respawned(&out, second_id) {
                Some(false) => {
                    let (a, b) = (feet(&sim, first_id), feet(&sim, second_id));
                    assert!(
                        a.0.abs_diff(b.0) >= crate::ARTIFICER_W
                            || a.1.abs_diff(b.1) >= crate::ARTIFICER_H,
                        "delay {delay}: the second pick snapped clear of the first: {a:?} {b:?}"
                    );
                }
                None => assert!(rejected(
                    &out,
                    sim.state.artificers[sim.artificer_index(second_id).unwrap()].seat
                )),
                Some(true) => panic!("a pick is never a fallback"),
            }
            // Deterministic: the same inputs give the same world.
            let mut out2 = Vec::new();
            replay.tick_multi(&inputs, &mut out2);
            assert_eq!((replay.state_hash(), out2), (sim.state_hash(), out));
        }
    }

    #[test]
    fn a_restore_inside_the_pick_window_replays_the_pick_bit_for_bit() {
        let mut sim = live_duel();
        let mut out = Vec::new();
        let victim = sim.state.artificers[1].id;
        let seat = usize::from(sim.state.artificers[1].seat);
        down_until_pick(&mut sim, victim, &mut out);
        for _ in 0..90 {
            step(&mut sim, &mut out);
        }
        let mut copy = Sim::restore(sim.tables.clone(), &sim.snapshot()).expect("restores");
        assert_eq!(copy.state_hash(), sim.state_hash());
        let spot = other_spot(&sim, victim);
        let pick = Act::Respawn {
            x: spot.x,
            y: spot.y,
        };
        let mut out2 = Vec::new();
        step_with(&mut sim, seat, pick, &mut out);
        step_with(&mut copy, seat, pick, &mut out2);
        assert_eq!(respawned(&out, victim), Some(false));
        assert_eq!((out, copy.state_hash()), (out2, sim.state_hash()));
    }

    #[test]
    fn turn_based_rejects_a_pick() {
        let tables = Arc::new(Tables::minimal());
        let mut sim = Sim::new(tables.clone(), &MatchInit::duel(7, &tables)).unwrap();
        let mut out = Vec::new();
        for _ in 0..400 {
            if let Needs::Input(seat) = sim.needs() {
                out.clear();
                sim.tick(
                    TickInput {
                        act: Some(Act::Respawn { x: 100, y: 100 }),
                        ..TickInput::default()
                    },
                    &mut out,
                );
                if rejected(&out, seat.0) {
                    return;
                }
            } else {
                out.clear();
                sim.tick(TickInput::default(), &mut out);
            }
        }
        panic!("the turn-based pick was never rejected");
    }

    #[test]
    fn shield_undoes_damage_and_its_events_but_not_knockouts_from_ring_out() {
        let mut sim = live_duel();
        let id = sim.state.artificers[0].id;
        let i = sim.artificer_index(id).unwrap();
        sim.state.live.as_mut().unwrap().actors[usize::from(id)].invuln = 10;
        let tables = sim.tables.clone();
        let mut out = vec![SimEvent::WindChanged { wind: 0 }];
        let snap = sim.shield_capture(&out);
        let before = sim.state.artificers[i].hp;
        status::hurt(
            &tables,
            &mut sim.state.artificers[i],
            7,
            DamageKind::Blast,
            DamageCause::Blast,
            None,
            &mut out,
        );
        assert_eq!(sim.state.artificers[i].hp, before - 7);
        sim.shield_restore(&snap, &mut out);
        assert_eq!(sim.state.artificers[i].hp, before);
        assert_eq!(
            out.len(),
            1,
            "earlier events stay, the shielded hit is dropped"
        );

        // Unshielded: the same hit lands.
        sim.state.live.as_mut().unwrap().actors[usize::from(id)].invuln = 0;
        let snap = sim.shield_capture(&out);
        status::hurt(
            &tables,
            &mut sim.state.artificers[i],
            7,
            DamageKind::Blast,
            DamageCause::Blast,
            None,
            &mut out,
        );
        sim.shield_restore(&snap, &mut out);
        assert_eq!(sim.state.artificers[i].hp, before - 7);
        assert_eq!(out.len(), 2);

        // A shielded Artificer that leaves the grid this tick is not revived.
        sim.state.live.as_mut().unwrap().actors[usize::from(id)].invuln = 10;
        let snap = sim.shield_capture(&out);
        sim.state.artificers[i].alive = false;
        sim.state.artificers[i].hp = 0;
        sim.shield_restore(&snap, &mut out);
        assert!(!sim.state.artificers[i].alive);
    }

    #[test]
    fn lives_survive_snapshot_restore_mid_down_bit_for_bit() {
        let mut sim = live_duel();
        let mut out = Vec::new();
        let victim = sim.state.artificers[1].id;
        knock_out(&mut sim, victim);
        for _ in 0..40 {
            step(&mut sim, &mut out);
        }
        let bytes = sim.snapshot();
        let mut copy = Sim::restore(sim.tables.clone(), &bytes).expect("restores");
        assert_eq!(copy.state_hash(), sim.state_hash());
        let mut out2 = Vec::new();
        for _ in 0..200 {
            step(&mut sim, &mut out);
            step(&mut copy, &mut out2);
            assert_eq!(out, out2);
        }
        assert_eq!(copy.state_hash(), sim.state_hash());
    }

    #[test]
    fn turn_based_and_open_sandbox_carry_no_lives() {
        let tables = Arc::new(Tables::minimal());
        let duel = Sim::new(tables.clone(), &MatchInit::duel(7, &tables)).unwrap();
        assert!(duel.live_life(ArtificerId(0)).is_none());
        let mut init = MatchInit::duel(7, &tables);
        init.config.mode = MatchMode::Sandbox;
        let mut sandbox = Sim::new(tables, &init).unwrap();
        sandbox.enable_open_sandbox().unwrap();
        assert!(sandbox.live_life(ArtificerId(0)).is_none());
        assert!(
            sandbox
                .state
                .live
                .as_ref()
                .unwrap()
                .actors
                .iter()
                .all(|a| a.lives == 0 && a.down == 0)
        );
    }

    /// A trial for the crown with the given lives, a second in, so that nothing is left of the start.
    fn trial(lives: &[u8]) -> Sim {
        let tables = Arc::new(Tables::minimal());
        let mut init = MatchInit::duel(7, &tables);
        init.config.mode = MatchMode::Live;
        init.config.live_rules = LiveRules::Leader;
        let (w, h) = (init.level.w, init.level.h);
        for i in 2..lives.len() as u16 {
            let mut more = init.seats[0].clone();
            more.team = TeamId(i as u8);
            init.seats.push(more);
            init.level.spawns.push((w * i / 8, h / 2));
        }
        let mut sim = Sim::new(tables, &init).expect("a live trial");
        let mut out = Vec::new();
        for _ in 0..60 {
            step_all(&mut sim, &mut out);
        }
        assert!(
            (0..lives.len()).all(|i| life_of(&sim, i) == 3),
            "three to start with"
        );
        let live = sim.state.live.as_mut().unwrap();
        for (i, l) in lives.iter().enumerate() {
            live.actors[i].lives = *l;
        }
        sim
    }

    fn life_of(sim: &Sim, i: usize) -> u8 {
        sim.live_life(ArtificerId(i as u8)).unwrap().lives
    }

    fn step_all(sim: &mut Sim, out: &mut Vec<SimEvent>) {
        out.clear();
        let n = sim.state.artificers.len();
        sim.tick_multi(&vec![TickInput::default(); n], out);
    }

    fn lives(sim: &Sim) -> Vec<u8> {
        let all = sim.state.artificers.iter();
        all.map(|w| sim.live_life(ArtificerId(w.id)).unwrap().lives)
            .collect()
    }

    fn hit(sim: &mut Sim, victim: u8, by: u8) {
        let at = sim.state.artificers[usize::from(victim)].centre();
        sim.note_live_rivals(&[SimEvent::Damage {
            artificer: ArtificerId(victim),
            amount: 1,
            kind: DamageKind::Impact,
            at,
            cause: DamageCause::Hit,
            by: Some(SeatId(by)),
            ticked: false,
        }]);
    }

    fn taken(out: &[SimEvent]) -> Vec<(u8, u8)> {
        let pair = |e: &SimEvent| match e {
            SimEvent::LifeTaken {
                artificer, from, ..
            } => Some((artificer.0, from.0)),
            _ => None,
        };
        out.iter().filter_map(pair).collect()
    }

    /// The lives after `by` hits `victim`, who falls `wait` ticks later, and who took a life.
    fn knock(sim: &mut Sim, victim: u8, by: u8, wait: u32) -> (Vec<u8>, Vec<(u8, u8)>) {
        let mut out = Vec::new();
        hit(sim, victim, by);
        for _ in 0..wait {
            step_all(sim, &mut out);
        }
        knock_out(sim, victim);
        step_all(sim, &mut out);
        (lives(sim), taken(&out))
    }

    #[test]
    fn storm_barrage_and_full_tide_keep_the_same_leader_transfer() {
        for c in [crate::Calamity::LavaTide, crate::Calamity::AlchemicalStorm] {
            let mut sim = trial(&[3, 1, 2]);
            sim.state.config.sudden_death.calamity = Some(c);
            sim.state.turn.sudden_death = true;
            if c == crate::Calamity::LavaTide {
                sim.state.turn.tide = sim.state.h;
                assert!(sim.full_lava_tide());
            } else {
                use crate::tables::{CalamityProps, StormProps};
                let mat = crate::MatId(1);
                Arc::make_mut(&mut sim.tables)
                    .calamities
                    .push(CalamityProps::AlchemicalStorm(StormProps {
                        acid: mat,
                        oil: mat,
                        ember: mat,
                        current: mat,
                        fire: mat,
                        meteor: 0,
                        live_seconds: [60; 3],
                        crown_seconds: [42; 3],
                        bolt_radius: 14,
                        bolt_damage: 42,
                        rain_period: 9,
                        meteor_power: 150,
                        lethal_hits: 3,
                    }));
                sim.state.tick = sim.live_warning_tick() + 1 + u32::from(Sim::STORM_HEAT);
                assert_eq!(sim.storm_ticks(), Some(Sim::STORM_HEAT));
                sim.state.tick += u32::from(u16::MAX);
                let mut pulses = 0;
                for _ in 0..120 {
                    sim.state.tick += 1;
                    pulses += u8::from(sim.storm_ticks().unwrap() % 60 == 59);
                }
                assert_eq!(pulses, 2);
            }
            assert_eq!(knock(&mut sim, 0, 1, 0), (vec![2, 2, 2], vec![(1, 0)]));
        }
    }

    #[test]
    fn knocking_out_the_leader_takes_the_life_they_lose() {
        let knocked = |lives: &[u8], victim, by| knock(&mut trial(lives), victim, by, 0);
        assert_eq!(knocked(&[3, 1, 2], 0, 1), (vec![2, 2, 2], vec![(1, 0)]));
        // Two of four lead together, and either will do.
        let two = knocked(&[3, 1, 3, 2], 2, 1);
        assert_eq!(two, (vec![3, 2, 2, 2], vec![(1, 2)]));
        // Not the leader, not from as many, and nobody gets more than they start with.
        assert_eq!(knocked(&[3, 1, 2], 2, 1), (vec![3, 1, 1], vec![]));
        assert_eq!(knocked(&[3, 3, 3], 2, 1), (vec![3, 3, 2], vec![]));
        // Two of three are ahead: nobody wears a crown, and nothing is taken.
        assert_eq!(knocked(&[3, 2, 3], 2, 1), (vec![3, 2, 2], vec![]));
        assert_eq!(knocked(&[2, 0, 1], 0, 1).1, vec![], "nobody comes back");
    }

    /// Everybody in `falls` as (victim, by) goes down on the same tick.
    fn at_once(lives_before: &[u8], falls: &[(u8, u8)]) -> (Vec<u8>, Vec<(u8, u8)>) {
        let mut sim = trial(lives_before);
        let mut out = Vec::new();
        for &(victim, by) in falls {
            hit(&mut sim, victim, by);
        }
        for &(victim, _) in falls {
            knock_out(&mut sim, victim);
        }
        step_all(&mut sim, &mut out);
        (lives(&sim), taken(&out))
    }

    #[test]
    fn who_falls_on_the_same_tick_is_judged_by_the_lives_before_it() {
        // Two leaders knock each other out: they were level.
        let level = at_once(&[3, 3, 2, 1], &[(0, 1), (1, 0)]);
        assert_eq!(level, (vec![2, 2, 2, 1], vec![]));
        // One behind and the leader: only the one behind takes a life, whoever comes first.
        let trade = at_once(&[3, 2, 1, 1], &[(0, 1), (1, 0)]);
        assert_eq!(trade, (vec![2, 2, 1, 1], vec![(1, 0)]));
        let trade = at_once(&[2, 3, 1, 1], &[(0, 1), (1, 0)]);
        assert_eq!(trade, (vec![2, 2, 1, 1], vec![(0, 1)]));
        // On the last life the scorer is out, whatever they took with them.
        let last = at_once(&[3, 1, 2, 2], &[(0, 1), (1, 0)]);
        assert_eq!(last, (vec![2, 0, 2, 2], vec![]));
        // Both leaders at once, by the same rival: two lives, and never more than one starts with.
        let both = at_once(&[3, 3, 1, 1], &[(0, 2), (1, 2)]);
        assert_eq!(both, (vec![2, 2, 3, 1], vec![(2, 0), (2, 1)]));
        let full = at_once(&[3, 3, 2, 1], &[(0, 2), (1, 2)]);
        assert_eq!(full, (vec![2, 2, 3, 1], vec![(2, 0)]));
    }

    #[test]
    fn by_the_standard_rules_nobody_leads_and_no_life_moves() {
        let mut sim = trial(&[3, 1, 2]);
        sim.state.config.live_rules = LiveRules::Standard;
        assert!(!sim.live_leads(ArtificerId(0)));
        assert_eq!(knock(&mut sim, 0, 1, 0), (vec![2, 1, 2], vec![]));
        assert_eq!(
            MatchInit::duel(7, &Tables::minimal()).config.live_rules,
            LiveRules::Standard
        );
        assert_eq!(life_of(&live_duel(), 0), 4);
    }

    #[test]
    fn a_hit_counts_for_five_seconds_and_one_life() {
        let credit = super::KNOCKOUT_CREDIT_TICKS;
        let after = |wait| knock(&mut trial(&[3, 1, 2]), 0, 1, wait).1;
        assert_eq!(after(credit), vec![(1, 0)]);
        assert_eq!(after(credit + 1), vec![]);
        // The last rival counts, a hit of one's own in between does not.
        let mut sim = trial(&[3, 1, 2]);
        hit(&mut sim, 0, 1);
        hit(&mut sim, 0, 2);
        assert_eq!(knock(&mut sim, 0, 0, 0).1, vec![(2, 0)]);
        // Whoever dropped in again owes nothing for hits on the life before.
        let kept = sim.state.live.as_ref().unwrap().actors[0].hurt;
        assert_eq!(kept, None);
    }

    #[test]
    fn leaving_a_duel_or_a_team_mate_moves_no_life() {
        let mut duel = trial(&[3, 1]);
        assert!(!duel.live_leads(ArtificerId(0)));
        assert_eq!(knock(&mut duel, 0, 1, 0), (vec![2, 1], vec![]));

        let mut sim = trial(&[3, 1, 2]);
        sim.state.artificers[1].team = 0;
        assert_eq!(knock(&mut sim, 0, 1, 0).1, vec![], "a team mate");

        // Whoever left no longer leads and gets nothing.
        let mut sim = trial(&[3, 1, 2]);
        sim.state.turn.removed |= 1;
        assert!(!sim.live_leads(ArtificerId(0)) && sim.live_leads(ArtificerId(2)));
        assert_eq!(knock(&mut sim, 2, 1, 0).1, vec![(1, 2)]);
        let mut sim = trial(&[3, 1, 2]);
        sim.state.turn.removed |= 2;
        assert_eq!(knock(&mut sim, 0, 1, 0).1, vec![]);
    }

    /// At most half of those still in wear the crown, with any number of players.
    #[test]
    fn a_crown_says_who_is_ahead_of_the_rest() {
        let leads = |l: &[u8]| {
            let sim = trial(l);
            let crowned = (0..l.len()).filter(|i| sim.live_leads(ArtificerId(*i as u8)));
            crowned.collect::<Vec<_>>()
        };
        assert_eq!(leads(&[3, 3, 3]), []);
        assert_eq!(
            leads(&[3, 2, 3]),
            [],
            "one behind is no lead for the others"
        );
        assert_eq!(leads(&[1, 2, 1]), [1]);
        assert_eq!(leads(&[2, 2, 0]), [], "the third is out");
        assert_eq!(leads(&[2, 1, 0]), [0], "the last two");
        assert_eq!(leads(&[3, 2, 3, 2]), [0, 2]);
        assert_eq!(leads(&[3, 2, 3, 3]), []);
        assert_eq!(leads(&[3, 2, 2, 3, 1]), [0, 3]);
        assert_eq!(leads(&[3, 2, 2, 3, 1, 3]), [0, 3, 5]);
        assert_eq!(leads(&[3, 2, 0, 3, 1, 3]), [], "three of the five still in");
    }

    #[test]
    fn a_restored_trial_remembers_who_hit_the_leader() {
        let mut sim = trial(&[3, 1, 2]);
        hit(&mut sim, 0, 1);
        let mut other = Sim::restore(sim.tables.clone(), &sim.snapshot()).unwrap();
        assert_eq!(sim.state_hash(), other.state_hash());
        assert_eq!(knock(&mut other, 0, 0, 30).1, vec![(1, 0)]);
        for bad in [(3, 0), (1, u32::MAX)] {
            sim.state.live.as_mut().unwrap().actors[0].hurt = Some(bad);
            assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_err());
        }
        let mut sim = trial(&[4, 1, 2]);
        assert!(
            Sim::restore(sim.tables.clone(), &sim.snapshot()).is_err(),
            "more than anyone starts with"
        );
        sim.state.config.live_rules = LiveRules::Standard;
        assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_ok());
    }
}

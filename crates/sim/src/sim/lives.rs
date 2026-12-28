//! Lives in Live Trial (`lives-spec.md` §2 "Live Trial", `live-and-wego-spec.md` §2.2).
//!
//! A knocked-out Artificer with a life left is **down**: off the field, untargetable and still in
//! play for the win check. After a [`DOWN_TICKS`] knockout spectacle its seat may pick where to
//! drop in with `Act::Respawn { x, y }` for [`RESPAWN_PICK_TICKS`]; the sim snaps the pick with
//! `respawn_snap` (operator ruling, 2026-12-20). When the window closes unpicked, the
//! deterministic fallback (the open spot farthest from enemies) places it. Either way it gets a
//! [`SPAWN_SHIELD_TICKS`] shield that any cast ends.
//! With no life left it is eliminated. Turn-Based, Simultaneous and open Sandbox are untouched:
//! everything here is gated on `LiveKind::LiveTrial` and lives in [`LiveState`].

use super::MAX_SEATS;
use super::Sim;
use super::actors::{Artificer, BLAST_SLOT, HOVER_FULL, NO_SEAT, TICK_KINDS};
use super::live::{LiveKind, MAX_INVULN_TICKS, MAX_LIVE_ACTORS};
use crate::{ARTIFICER_H, ARTIFICER_W, ArtificerId, STATUS_KINDS, SimEvent};

/// Lives per Artificer in Live Trial until the lobby carries a Lives choice (`lives-spec.md` §0).
pub const LIVE_TRIAL_LIVES: u8 = 4;
/// Knockout spectacle before the pick window opens (`lives-spec.md` §2: down 120 ticks).
pub const DOWN_TICKS: u16 = 120;
/// How long a down Artificer's seat may pick its spot before the fallback places it
/// (`lives-spec.md` §2: 480 ticks, 8 s).
pub const RESPAWN_PICK_TICKS: u16 = 480;
/// The whole time a knocked-out Artificer stays down when nobody picks.
pub const DOWN_TOTAL_TICKS: u16 = DOWN_TICKS + RESPAWN_PICK_TICKS;
/// Spawn shield after placement; casting ends it (`lives-spec.md` §2: `invuln = 120`).
pub const SPAWN_SHIELD_TICKS: u16 = MAX_INVULN_TICKS;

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

    /// Ticks until Live Trial's Sudden Death begins; `None` outside Live Trial, without a
    /// calamity, or once it has begun.
    pub fn live_sudden_death_in(&self) -> Option<u32> {
        if !self.is_live_trial()
            || self.state.config.sudden_death.calamity.is_none()
            || self.state.turn.sudden_death
        {
            return None;
        }
        let (start, _) = super::live::live_sd_params(self.state.w);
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
        let Some(live) = &mut self.state.live else {
            return;
        };
        for w in &self.state.artificers {
            if w.seat != NO_SEAT
                && let Some(a) = live.actors.get_mut(usize::from(w.id))
            {
                a.lives = LIVE_TRIAL_LIVES;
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
        self.reward_knockouts(&fresh);
        for id in place {
            self.place_live_respawn(id, None, out);
        }
    }

    /// Experiment `exp/live-knockouts`. Bits: 1 a knockout gives a life back, up to the starting number; 2 it heals
    /// in full; 4 lava falls on whoever has the fewest knockouts at each step of the tide; 8 it takes a life from a
    /// victim who had more lives than the scorer; 16 the same for as many or more; 32 only from who had the most of all; 64 everybody starts
    /// with three lives, and never has more.
    pub fn set_live_rule(&mut self, rule: u8) {
        if let Some(live) = &mut self.state.live {
            live.rule = rule;
            if rule & 64 != 0 {
                for a in live.actors.iter_mut().filter(|a| a.lives > 0) {
                    a.lives = LIVE_TRIAL_LIVES - 1;
                }
            }
        }
    }

    pub fn live_knockouts(&self, artificer: ArtificerId) -> u8 {
        self.state
            .live
            .as_ref()
            .and_then(|l| l.actors.get(usize::from(artificer.0)))
            .map_or(0, |a| a.kos)
    }

    /// Remembers the last rival who hurt each Artificer.
    pub(super) fn credit_hits(&mut self, out: &[SimEvent]) {
        let tick = self.state.tick;
        let Some(live) = &mut self.state.live else {
            return;
        };
        for e in out {
            if let SimEvent::Damage {
                artificer,
                by: Some(by),
                amount,
                ..
            } = *e
                && amount > 0
                && by.0 != artificer.0
                && let Some(a) = live.actors.get_mut(usize::from(artificer.0))
            {
                a.hurt_by = Some(by.0);
                a.hurt_at = tick;
            }
        }
    }

    /// Live Trials seat one Artificer each, so a seat's number is its Artificer's.
    fn reward_knockouts(&mut self, fresh: &[u8]) {
        let tick = self.state.tick;
        // The most lives anybody had before this tick's knockouts.
        let most = self.state.live.as_ref().map_or(0, |l| {
            let had = |(i, a): (usize, &super::live::LiveActor)| {
                a.lives + u8::from(fresh.contains(&(i as u8)))
            };
            l.actors.iter().enumerate().map(had).max().unwrap_or(0)
        });
        for &id in fresh {
            let Some(live) = &mut self.state.live else {
                return;
            };
            let v = live.actors[usize::from(id)];
            live.actors[usize::from(id)].hurt_by = None;
            let Some(by) = v.hurt_by.filter(|_| tick - v.hurt_at <= 300) else {
                continue;
            };
            let rule = live.rule;
            let a = &mut live.actors[usize::from(by)];
            a.kos = a.kos.saturating_add(1);
            if a.lives == 0 {
                continue;
            }
            // The victim has already lost the life.
            let had = v.lives + 1;
            if rule & 1 != 0
                || rule & 8 != 0 && had > a.lives
                || rule & 16 != 0 && had >= a.lives
                || rule & 32 != 0 && had == most && had > a.lives
            {
                a.lives = (a.lives + 1).min(LIVE_TRIAL_LIVES - (rule >> 6 & 1));
            }
            if rule & 2 != 0
                && let Some(w) = self.state.artificers.iter_mut().find(|w| w.id == by)
                && w.standing()
            {
                w.hp = w.max_hp;
            }
        }
    }

    /// A blob of lava over the head of everyone in play with the fewest knockouts, unless all have the same.
    pub(super) fn rain_on_the_idle(&mut self) {
        let Some(live) = &self.state.live else { return };
        if live.rule & 4 == 0 {
            return;
        }
        let kos: Vec<(u8, (i32, i32), bool)> = self
            .state
            .artificers
            .iter()
            .filter(|w| live.actors[usize::from(w.id)].lives > 0)
            .map(|w| {
                let c = w.centre();
                (live.actors[usize::from(w.id)].kos, (c.x, c.y), w.alive)
            })
            .collect();
        let (Some(least), Some(most)) =
            (kos.iter().map(|k| k.0).min(), kos.iter().map(|k| k.0).max())
        else {
            return;
        };
        let Some(&crate::tables::CalamityProps::LavaTide { mat, .. }) =
            self.tables.calamity(crate::Calamity::LavaTide)
        else {
            return;
        };
        let key = super::ca::tick_key(self.state.seed, self.state.tick, 0x5241_494E);
        for (_, (cx, cy), _) in kos.iter().filter(|k| k.0 == least && least < most && k.2) {
            for y in cy - 44..cy - 32 {
                for x in cx - 10..cx + 10 {
                    if self.cell_mat(x, y) == Some(crate::MatId::AIR) {
                        let (x, y) = (x as u16, y as u16);
                        let lava = self.new_cell(mat, super::ca::cell_rng(key, x, y));
                        self.put(x, y, lava);
                    }
                }
            }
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
        Act, ArtificerId, DamageCause, DamageKind, MatchInit, MatchMode, Needs, Outcome,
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
}

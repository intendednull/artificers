//! Lives in Live Trial (`lives-spec.md` §2 "Live Trial", `live-and-wego-spec.md` §2.2).
//!
//! A knocked-out Artificer with a life left is **down**: off the field, untargetable and still in
//! play for the win check. After [`DOWN_TICKS`] it is placed by the deterministic fallback (the
//! open spot farthest from enemies) with a [`SPAWN_SHIELD_TICKS`] shield that any cast ends.
//! With no life left it is eliminated. Turn-Based, Simultaneous and open Sandbox are untouched:
//! everything here is gated on `LiveKind::LiveTrial` and lives in [`LiveState`].

use super::Sim;
use super::actors::{Artificer, HOVER_FULL, NO_SEAT};
use super::live::{LiveKind, MAX_INVULN_TICKS, MAX_LIVE_ACTORS};
use crate::{ARTIFICER_H, ARTIFICER_W, ArtificerId, STATUS_KINDS, SimEvent};

/// Lives per Artificer in Live Trial until the lobby carries a Lives choice (`lives-spec.md` §0).
pub const LIVE_TRIAL_LIVES: u8 = 4;
/// Knockout spectacle before placement (`lives-spec.md` §2: down 120 ticks).
pub const DOWN_TICKS: u16 = 120;
/// Spawn shield after placement; casting ends it (`lives-spec.md` §2: `invuln = 120`).
pub const SPAWN_SHIELD_TICKS: u16 = MAX_INVULN_TICKS;

/// What the HUD and bots need about one Artificer in Live Trial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveLife {
    /// Lives left, counting the current one; 0 = eliminated.
    pub lives: u8,
    /// Ticks until a down Artificer is placed again; 0 when standing or eliminated.
    pub down: u16,
    /// Remaining spawn-shield ticks.
    pub shield: u16,
}

/// HP and stains of shielded Artificers, captured after inputs apply (casts end the shield).
pub(super) struct ShieldSnapshot {
    held: [(u8, u16, [u8; STATUS_KINDS]); MAX_LIVE_ACTORS],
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
    pub(super) fn shield_release_casters(&self, snap: &mut ShieldSnapshot) {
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
            }
        }
        snap.n = kept;
    }

    /// Captures shielded Artificers before anything this tick can hurt them. A shield with one
    /// tick left still protects for this whole tick.
    pub(super) fn shield_capture(&self, out: &[SimEvent]) -> ShieldSnapshot {
        let mut snap = ShieldSnapshot {
            held: [(0, 0, [0; STATUS_KINDS]); MAX_LIVE_ACTORS],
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
                    snap.held[snap.n] = (w.id, w.hp, w.stains);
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
        for &(id, hp, stains) in held {
            if let Some(i) = self.artificer_index(id) {
                let w = &mut self.state.artificers[i];
                if w.alive {
                    w.hp = hp;
                    w.stains = stains;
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

    /// After deaths resolve: counts down and places down Artificers, then takes a life from each
    /// fresh knockout. A seat that left is never placed again.
    pub(super) fn step_live_lives(&mut self, out: &mut Vec<SimEvent>) {
        if !self.is_live_trial() {
            return;
        }
        let removed = self.state.turn.removed;
        let mut place: Vec<u8> = Vec::new();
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
                        a.down = DOWN_TICKS;
                    }
                }
            }
        }
        for id in place {
            self.place_live_respawn(id, out);
        }
    }

    /// Places a down Artificer at the fallback spot with full HP and hover and a spawn shield.
    /// Cooldowns keep counting through the knockout, so dying never recharges a spell.
    fn place_live_respawn(&mut self, id: u8, out: &mut Vec<SimEvent>) {
        // Sticky payloads on the old body never ride along to the new spot.
        self.detach_lost_hosts();
        let Some(i) = self.artificer_index(id) else {
            return;
        };
        let team = self.state.artificers[i].team;
        let feet = self.respawn_fallback_for(team, Some(id));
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
        w.contact_acc = 0;
        w.capped_contact = 0;
        w.stuck = 0;
        w.reel = 0;
        w.reel_x = 0;
        w.reel_y = 0;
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
        }
        out.push(SimEvent::Respawned {
            artificer: ArtificerId(id),
            at: centre,
            fallback: true,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{DOWN_TICKS, LIVE_TRIAL_LIVES, SPAWN_SHIELD_TICKS};
    use crate::sim::status;
    use crate::{
        ArtificerId, DamageCause, DamageKind, MatchInit, MatchMode, Needs, Outcome, Sim, SimEvent,
        Tables, TeamId, TickInput,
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
            assert_eq!(life(&sim).down, DOWN_TICKS);
            assert_eq!(sim.needs(), Needs::All, "a down Artificer is still in play");
            for _ in 1..DOWN_TICKS {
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

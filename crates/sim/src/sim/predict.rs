//! Where a player's own Artificer will be once the room has played its latest buttons
//! (`docs/handoff/tick-stamped-inputs.md` §2). For drawing only: it takes `&Sim`, so it cannot
//! change the state, the hash or anything the next tick reads.

use super::Sim;
use super::live::recharge_hover;
use crate::{ArtificerId, Facing, Fx, Px};

/// Most ticks one [`Sim::predict_walk`] call runs (one second). Later buttons are ignored.
pub const MAX_PREDICT_TICKS: usize = 60;

/// A predicted pose, in the units of [`crate::ArtificerView`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PredictedWalk {
    /// Centre of the hitbox, in pixels.
    pub pos: Px,
    pub vx: Fx,
    pub vy: Fx,
    pub facing: Facing,
    pub grounded: bool,
    pub hovering: bool,
    /// In the air from a jump, before any thrust.
    pub jumping: bool,
    /// Hover gauge, `0..=100`.
    pub hover: u8,
}

impl Sim {
    /// Walks `artificer` through one tick per entry of `buttons`, against the cells as they are
    /// now, by the same step the real tick uses. Damage, knockback, spells and other actors are
    /// left out. `None` outside real-time play, and while the Artificer is down or being reeled.
    pub fn predict_walk(&self, artificer: ArtificerId, buttons: &[u8]) -> Option<PredictedWalk> {
        let mut w = self.state.artificers[self.artificer_index(artificer.0)?];
        let live = self.state.live.as_ref()?;
        let mut timers = *live.actors.get(usize::from(w.id))?;
        if !w.standing() || w.reel > 0 {
            return None;
        }
        let hp = w.hp;
        let mut unheard = Vec::new();
        for &intent in buttons.iter().take(MAX_PREDICT_TICKS) {
            self.step_artificer(&self.tables, &mut w, intent, false, &mut unheard);
            // A hard landing hurts only when the room says so.
            w.hp = hp;
            recharge_hover(&mut w, &mut timers);
        }
        Some(PredictedWalk {
            pos: w.centre(),
            vx: w.vx,
            vy: w.vy,
            facing: if w.facing_left {
                Facing::Left
            } else {
                Facing::Right
            },
            grounded: w.grounded,
            hovering: w.hovering,
            jumping: w.jump.airborne,
            hover: u8::try_from(w.hover / 100).unwrap_or(100),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{MatchInit, MatchMode, Tables, TickInput, buttons};

    /// Prediction borrows the sim immutably: a `&mut Sim` version does not fit this type.
    const _: fn(&Sim, ArtificerId, &[u8]) -> Option<PredictedWalk> = Sim::predict_walk;

    /// Every field of both sims is equal, scratch and caches included. The pattern has no `..`,
    /// so a new field does not compile until someone decides how to compare it.
    fn assert_untouched(before: &Sim, after: &Sim) {
        let Sim {
            state,
            tables,
            mats,
            cw,
            chunk_hash,
            chunk_dirty,
            render_dirty,
            cur,
            awake,
            cur_woken,
            cur_slot,
            whole_rects,
            #[cfg(debug_assertions)]
            wakes,
            #[cfg(debug_assertions)]
            check_unwoken,
            scan,
            liquid_falls,
            flood,
            flood_seen,
            stats,
            line_flashes,
            ball_traces,
            warps,
            discharges,
            stands,
            emissions_left,
            #[cfg(feature = "profile")]
                prof_clock: _,
            #[cfg(feature = "profile")]
                prof_totals: _,
            #[cfg(feature = "profile")]
                spell_profile: _,
            #[cfg(feature = "profile")]
                prof_last: _,
            #[cfg(feature = "profile")]
                prof_ticks: _,
        } = before;
        assert!(*state == after.state, "state");
        assert!(Arc::ptr_eq(tables, &after.tables), "tables");
        assert!(Arc::ptr_eq(mats, &after.mats), "materials");
        assert_eq!(*cw, after.cw);
        assert_eq!(*chunk_hash, after.chunk_hash);
        assert_eq!(*chunk_dirty, after.chunk_dirty);
        assert_eq!(*render_dirty, after.render_dirty);
        assert_eq!(*emissions_left, after.emissions_left);
        assert_eq!(*stands, after.stands);
        assert_eq!(*discharges, after.discharges);
        assert_eq!(*awake, after.awake);
        assert_eq!(*cur_woken, after.cur_woken);
        assert_eq!(*cur_slot, after.cur_slot);
        assert_eq!(*whole_rects, after.whole_rects);
        #[cfg(debug_assertions)]
        assert_eq!((*wakes, *check_unwoken), (after.wakes, after.check_unwoken));
        assert_eq!(*flood, after.flood);
        assert_eq!(*flood_seen, after.flood_seen);
        assert_eq!(*liquid_falls, after.liquid_falls);
        assert_eq!(
            format!("{cur:?}{scan:?}{stats:?}{line_flashes:?}{ball_traces:?}{warps:?}"),
            format!(
                "{:?}{:?}{:?}{:?}{:?}{:?}",
                after.cur,
                after.scan,
                after.stats,
                after.line_flashes,
                after.ball_traces,
                after.warps
            )
        );
    }

    fn live() -> Sim {
        let t = Arc::new(Tables::minimal());
        let mut init = MatchInit::duel(771, &t);
        init.config.mode = MatchMode::Live;
        Sim::new(t, &init).unwrap()
    }

    /// Every button combination, held or changing every tick.
    fn plans() -> Vec<Vec<u8>> {
        let mut plans: Vec<Vec<u8>> = (0..32).map(|b| vec![b; 40]).collect();
        plans.push((0..200u8).collect());
        plans.push(Vec::new());
        plans
    }

    #[test]
    fn predicting_changes_no_field_of_the_sim() {
        let mut sim = live();
        let ids: Vec<ArtificerId> = sim.artificers().iter().map(|w| w.id).collect();
        let mut out = Vec::new();
        for tick in 0..240u32 {
            let b = [buttons::RIGHT, buttons::HOVER, buttons::LEFT][(tick / 30 % 3) as usize];
            let input = TickInput {
                buttons: b,
                ..TickInput::default()
            };
            sim.tick_multi(&[input; 2], &mut out);
            if tick % 8 != 0 {
                continue;
            }
            let before = sim.clone();
            for plan in plans() {
                for &id in &ids {
                    assert!(sim.predict_walk(id, &plan).is_some());
                }
            }
            assert_untouched(&before, &sim);
        }
    }

    #[test]
    fn there_is_no_prediction_when_the_player_does_not_steer() {
        let mut sim = live();
        let id = sim.artificers()[0].id;
        assert!(sim.predict_walk(id, &[0]).is_some());
        assert_eq!(sim.predict_walk(ArtificerId(200), &[0]), None);
        let i = sim.artificer_index(id.0).unwrap();
        sim.state.artificers[i].reel = 5;
        assert_eq!(sim.predict_walk(id, &[0]), None, "reeled in");
        sim.state.artificers[i].reel = 0;
        sim.state.artificers[i].hp = 0;
        assert_eq!(sim.predict_walk(id, &[0]), None, "knocked out");
        let t = Arc::new(Tables::minimal());
        let turns = Sim::new(t.clone(), &MatchInit::duel(1, &t)).unwrap();
        assert_eq!(turns.predict_walk(id, &[0]), None, "turn-based");
    }

    #[test]
    fn a_long_plan_is_cut_to_the_cap() {
        let sim = live();
        let id = sim.artificers()[0].id;
        let b = buttons::RIGHT;
        assert_eq!(
            sim.predict_walk(id, &[b; 1_000]),
            sim.predict_walk(id, &[b; MAX_PREDICT_TICKS])
        );
    }
}

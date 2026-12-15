//! Party Practice uses the regular HUD and tool bindings. Joining, stepping
//! out and resetting this room never touches the match session or its token.
use super::*;
use crate::hub_session::{HubConfig, HubLoadout};
use crate::workshop::{self, State, Workshop};

/// A small shipped level, never a party member's private canvas. Never
/// substitute a user's selected match map, even during join races.
fn arena() -> Option<&'static content::LevelData> {
    static MAP: OnceLock<Option<content::LevelData>> = OnceLock::new();
    MAP.get_or_init(|| {
        let (_, png) = content::builtin::LEVELS
            .iter()
            .find(|(id, _)| *id == "powder_mill")?;
        let level = content::LevelData::from_png(png).ok()?;
        (level.meta.spawns.len() == usize::from(proto::MAX_SEATS) && level.fits_open_session())
            .then_some(level)
    })
    .as_ref()
}

#[derive(Default)]
pub(super) struct Shared {
    pub world: Workshop,
    displayed: u64,
    state: State,
    pub editing: bool,
}

impl SandboxRuntime {
    pub(super) fn live_sim(&self) -> &Sim {
        self.shared.world.world().unwrap_or(&self.sim)
    }

    pub(super) fn spawn(&self, seq: u32) -> Option<(u16, u16)> {
        let pick = |len: usize| 1 + (seq as usize % len.saturating_sub(1).max(1));
        if self.shared.world.active()
            && let Some(level) = arena()
        {
            return level
                .meta
                .spawns
                .get(pick(level.meta.spawns.len()))
                .map(|&[x, y]| (x, y));
        }
        self.init
            .level
            .spawns
            .get(pick(self.init.level.spawns.len()))
            .copied()
    }

    // An open practice session always belongs to the committed book in
    // this seat. Saving from the editor updates only the local equipment.
    pub(super) fn apply_save(
        &mut self,
        start: &sim::MatchStart,
        skin: Option<&content::Skin>,
    ) -> bool {
        if self.shared.world.state() == State::Solo {
            return false;
        }
        let (Some(seat), [new]) = (self.init.seats.first_mut(), start.seats.as_slice()) else {
            return false;
        };
        seat.spellbook = new.spellbook.clone();
        self.shared.world.change_loadout(&seat.spellbook, skin);
        true
    }

    pub(super) fn turn_for_view(&self, sim: &Sim) -> sim::TurnView {
        let mut turn = sim.turn();
        if self.shared.world.active() {
            workshop::local_turn(&mut turn, &sim.artificers(), self.shared.world.seat());
        }
        turn
    }

    pub(super) fn sync(&mut self, view: &mut crate::scene::MatchView, seat: Option<SeatId>) {
        if let Some(session) = self.shared.world.session_mut().filter(|s| s.is_ready()) {
            if view.books != session.books() {
                view.books.clear();
                view.books.extend_from_slice(session.books());
            }
            let repaint = session.take_repaint();
            if let Some(sim) = session.sim_mut() {
                view.sync(sim, seat, repaint);
                if let Some(t) = &mut view.turn {
                    workshop::local_turn(t, &view.artificers, seat);
                }
            }
        } else {
            view.sync(&mut self.sim, seat, false);
        }
    }
}

impl Net {
    pub(crate) fn editing_practice(&mut self, editing: bool) {
        if let Some(sb) = &mut self.sandbox {
            sb.shared.editing = editing;
        }
    }

    pub(super) fn shared_practice_step(&mut self, human: &mut HumanFrame) -> bool {
        let Some(sb) = self.sandbox.as_mut() else {
            return false;
        };
        let shared = &mut sb.shared;
        shared.world.follow(proto::ActivityKind::Practice, |name| {
            let map = arena()?;
            Some(HubConfig {
                tables: self.tables.clone(),
                level_blob: map.to_blob().ok()?,
                name,
                loadout: HubLoadout {
                    book: sb.init.seats.first()?.spellbook.clone(),
                    skin: self.saved_skin.get(),
                },
                spawn_at: None,
                dummy_at: map.meta.spawns.get(1).map(|&[x, y]| (x, y)),
                no_cooldowns: sb.no_cooldowns,
            })
        });
        shared.world.crafting(shared.editing);
        let active = shared.world.active();
        if active && shared.displayed != 0 {
            let frozen = self.paused || shared.editing || shared.world.seat().is_none();
            if frozen {
                sb.queue.clear();
                human.stroke = None;
                human.power = None;
            }
            if let Some(session) = shared.world.session_mut() {
                session.set_no_cooldowns(sb.no_cooldowns);
                // Preserve ordering even on a drag that generated several brush stamps.
                for mut act in sb.queue.drain(..) {
                    if let Act::Cast { power, .. } = &mut act
                        && let Some(p) = human.power.take()
                    {
                        *power = p;
                    }
                    if session.queue_act(act)
                        && matches!(act, Act::Sandbox(sim::SandboxOp::Paint { .. }))
                    {
                        sb.paint_ops = sb.paint_ops.saturating_add(1);
                    }
                }
                if let Some((slot, stroke)) = human.stroke.take() {
                    session.queue_act(Act::CastStroke { slot, stroke });
                }
            }
            shared.world.step((!frozen).then_some(TickInput {
                buttons: human.buttons,
                aim: human.aim,
                act: None,
            }));
        } else {
            shared.world.step(None);
        }

        let state = shared.world.state();
        let changed = state != shared.state;
        shared.state = state;
        if !shared.world.active() {
            if shared.displayed != 0 {
                // A genuine disconnect, kick or stale room can never leave
                // another player's body on the screen as our local character.
                shared.displayed = 0;
                self.skins = vec![self.saved_skin.get()];
                if let Some(m) = &mut self.m {
                    m.names = vec!["Artificer".into()];
                }
                self.reset_sandbox_sim(None);
            }
            if changed && state != State::Solo {
                self.show_callout(state.label(), 1600);
            }
            return false;
        }
        let records = shared.world.records();
        let generation = shared.world.generation();
        let Some(session) = shared.world.session() else {
            return false;
        };
        if shared.displayed != generation || self.skins.as_slice() != session.skins() {
            shared.displayed = generation;
            self.generation = next_generation();
            self.records.clear();
            self.skins = session.skins().to_vec();
            sb.queue.clear();
            human.stroke = None;
            human.power = None;
        }
        if let Some(m) = &mut self.m
            && m.names != session.names()
        {
            m.names = session.names().to_vec();
        }
        let final_tick = session.live_tick().unwrap_or(0);
        let mut tick = final_tick.saturating_sub(records.len() as u32);
        for (stats, events) in records {
            tick = tick.saturating_add(1);
            self.record_casts(tick, &events);
            if self.records.len() < MAX_RECORDS {
                self.records.push((stats, events));
            }
        }
        if changed {
            self.show_callout(
                if state == State::Seated {
                    "Party Practice"
                } else {
                    state.label()
                },
                1600,
            );
        }
        true
    }

    pub(super) fn practice_turn(&self, sim: &Sim) -> sim::TurnView {
        self.sandbox
            .as_ref()
            .map_or_else(|| sim.turn(), |sb| sb.turn_for_view(sim))
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn visibility(hidden: bool, now: u64) {
    with_net(|n| {
        if let Some(sb) = &mut n.sandbox {
            sb.shared.world.visibility(hidden, now);
        }
    });
}

pub(crate) fn with_roster<R>(f: impl FnOnce(u64, &[String]) -> R) -> Option<R> {
    with_net(|n| {
        let w = &n.sandbox.as_ref()?.shared.world;
        let session = w.session().filter(|s| s.is_ready())?;
        Some(f(w.generation(), session.names()))
    })
    .flatten()
}

pub(crate) fn disconnect() {
    with_net(|n| {
        if let Some(sb) = &mut n.sandbox {
            sb.shared.world.disconnect();
        }
    });
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn report() -> Option<Value> {
    with_net(|n| n.sandbox.as_ref()?.shared.world.report()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practice_pins_a_shipped_six_seat_map() {
        let map = arena().expect("Powder Mill");
        let tables = &real_catalog().tables;
        assert!(crate::hub_net::HubMap::new(map.to_blob().unwrap(), tables).is_some());
    }

    #[test]
    fn a_spectator_does_not_control_the_first_artificer() {
        let sim = Sim::new_open_sandbox(
            real_catalog().tables.clone(),
            &MatchInit {
                seed: 3,
                config: crate::hub_net::sandbox_config(),
                level: arena().unwrap().to_sim(),
                seats: (0..2)
                    .map(|id| sim::SeatInit {
                        team: sim::TeamId(id),
                        artificers: 1,
                        spellbook: real_catalog().tables.default_spellbook.clone(),
                        tombstone: sim::TombstoneMask::SOLID,
                    })
                    .collect(),
            },
        )
        .unwrap();
        let mut view = sim.turn();
        let actors = sim.artificers();
        workshop::local_turn(&mut view, &actors, Some(SeatId(1)));
        assert_eq!(view.active_seat, Some(SeatId(1)));
        assert_eq!(view.active_artificer, Some(actors[1].id));
        workshop::local_turn(&mut view, &actors, None);
        assert!(view.active_seat.is_none() && view.active_artificer.is_none());
        assert_ne!(sim.turn(), view);
    }
}

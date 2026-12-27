//! Render a confirmed party world through the same dirty-rectangle mirror as
//! a match. While the party agrees on a room, the local Lab still works.
use super::{Lab, core};
use crate::game::SimClock;
use crate::hub_session::{HubConfig, HubLoadout};
use crate::input::LocalInput;
use crate::scene::{GameData, MatchView, WorldSource};
use crate::workshop::{self, Workshop};
use proto::ActivityKind;
use std::cell::RefCell;
use ui::model::Screen;

thread_local! {
    // Only this thread owns the browser transport. Unlike the match service
    // it never reads or updates the reconnect credential in sessionStorage.
    static LAB: RefCell<Workshop> = RefCell::new(Workshop::default());
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn visibility(hidden: bool, now: u64) {
    LAB.with(|s| s.borrow_mut().visibility(hidden, now));
}

pub(crate) fn disconnect() {
    LAB.with(|s| s.borrow_mut().disconnect());
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(super) fn report() -> Option<serde_json::Value> {
    LAB.with(|s| s.borrow().report())
        .or_else(crate::play::practice::report)
}

/// The names in the shared Lab's room, by seat. Other players chose them.
pub(super) fn with_names(f: impl FnOnce(&[String])) {
    LAB.with(|s| {
        if let Some(world) = s.borrow().session() {
            f(world.names());
        }
    });
}

impl Lab {
    pub(crate) fn shared_frame(
        &mut self,
        data: &GameData,
        source: &mut WorldSource,
        input: &mut LocalInput,
        clock: &mut SimClock,
    ) -> bool {
        self.state.connection = workshop::State::Solo;
        let showing = LAB.with(|slot| {
            let mut live = slot.borrow_mut();
            if self.ui_only || crate::play::match_running() || crate::replay::is_active() {
                live.disconnect();
                return false;
            }
            core::with(|core| {
                let model = &core.shell.model;
                if core.mode != crate::play::Mode::Real
                    || matches!(model.screen(), Screen::Match { .. } | Screen::Replay)
                {
                    live.disconnect();
                    return false;
                }
                let on_floor = model.screen() == Screen::Title;
                let movement = on_floor
                    && !model.feedback_active()
                    && model.modals().is_empty()
                    && model.pending().is_none();
                let feet = self
                    .state
                    .feet
                    .and_then(|(x, y)| Some((u16::try_from(x).ok()?, u16::try_from(y).ok()?)));
                live.follow(ActivityKind::Lab, |name| {
                    Some(HubConfig {
                        lab_walk: true,
                        tables: data.tables.clone(),
                        level_blob: self.level.to_blob().ok()?,
                        name,
                        loadout: HubLoadout {
                            book: model.lab_book().clone(),
                            skin: core.shell.storage.skin.get(),
                        },
                        spawn_at: feet,
                        dummy_at: None,
                        no_cooldowns: true,
                    })
                });
                if live.state() == workshop::State::Solo {
                    return false;
                }
                if on_floor {
                    // Never equip an editor preview. Leaving an editor is the
                    // only point where its committed loadout can change.
                    live.change_loadout(model.lab_book(), core.shell.storage.skin.get().as_ref());
                    if let Some(session) = live.session_mut() {
                        session.set_spawn_at(feet);
                        if model.lab_reset_generation() != self.last_request {
                            self.last_request = model.lab_reset_generation();
                            session.reset();
                        }
                    }
                }
                let was_active = live.active() && self.shared;
                let human = (movement && was_active).then(|| Lab::walking(input.take_tick_input()));
                live.step(human);
                self.state.connection = live.state();
                if !live.active() {
                    return false;
                }

                self.visible = true;
                self.shared = true;
                self.through_door = false;
                self.state.active = on_floor;
                self.state.lab_loaded = true;
                self.frozen = !movement;
                if !movement || !was_active || live.seat().is_none() {
                    input.buttons = 0;
                    input.pending_take();
                    input.charging = None;
                    input.slingshot_power = None;
                }
                let generation = live.generation();
                let local = live.seat();
                let Some(world) = live.session_mut() else {
                    return false;
                };
                let changed =
                    !matches!(source, WorldSource::Match(v) if v.generation == generation);
                let skins = world.skins();
                if changed || self.shared_skins != skins {
                    self.shared_skins.clear();
                    self.shared_skins.extend_from_slice(skins);
                    self.art_revision = self.art_revision.wrapping_add(1);
                }
                if changed {
                    let Some(sim) = world.sim() else {
                        return false;
                    };
                    *source = WorldSource::Match(Box::new(MatchView::new(
                        generation,
                        sim,
                        world.books().to_vec(),
                        local,
                    )));
                    clock.hold = 0.;
                    self.state.moved = false;
                    self.state.resets = self.state.resets.wrapping_add(1);
                }
                if let WorldSource::Match(view) = source {
                    if view.books != world.books() {
                        view.books.clear();
                        view.books.extend_from_slice(world.books());
                    }
                    let repaint = world.take_repaint();
                    let Some(sim) = world.sim_mut() else {
                        return false;
                    };
                    view.sync(sim, local, repaint);
                    if let Some(turn) = &mut view.turn {
                        workshop::local_turn(turn, &view.artificers, local);
                    }
                }
                let records = live.records();
                clock.ticks_last_frame = records.len() as u32;
                for (stats, events) in records {
                    clock.frame_events.extend_from_slice(&events);
                    clock.frame_ticks.push((stats, events));
                }
                true
            })
        });
        if !showing && self.shared {
            // Force a fresh local scene rather than retaining the old room
            // underneath a dialog after a leave, kick or connection loss.
            self.shared = false;
            self.shared_skins.clear();
            self.art_revision = self.art_revision.wrapping_add(1);
            self.state.lab_loaded = false;
            self.state.feet = None;
            self.state.nearest = None;
        }
        showing
    }
}

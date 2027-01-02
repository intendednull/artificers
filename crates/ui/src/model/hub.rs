//! The Lab is the home screen. Its simulation and spatial tests belong
//! to the client. The same actions work when only the UI is available.
use super::{Modal, NodeExt, UiModel, View};
use crate::{QaId, Role, UiEffect, UiNode, ids::*};

/// A small sign in the Lab that shows a newcomer one of its two best things.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sign {
    /// Somebody who knew the Lab before there were signs.
    #[default]
    Gone,
    Words,
    /// Once used, only its picture is left.
    Icon,
}

impl UiModel {
    /// Whether the player may still need to be shown what spare points are for.
    pub fn set_newcomer(&mut self, newcomer: bool) {
        if self.newcomer != newcomer {
            self.newcomer = newcomer;
            self.bump_view();
        }
    }

    /// The signs over the arch (Practice) and the anvil (Try combos). The device remembers them.
    pub fn set_lab_signs(&mut self, signs: [Sign; 2]) {
        if self.lab_signs != signs {
            self.lab_signs = signs;
            self.bump_view();
        }
    }

    pub fn lab_reset_generation(&self) -> u64 {
        self.lab_reset
    }

    /// A recipe being edited or tried in a comparison is never a loadout.
    /// Outside Spellcraft the selected book refers to a committed slot.
    pub fn lab_book(&self) -> &sim::Spellbook {
        self.codex
            .entries
            .get(self.forge.equipped())
            .map_or(&self.cat.tables.default_spellbook, |e| &e.book)
    }

    pub(super) fn lab_action(&mut self, id: &QaId) -> Vec<UiEffect> {
        for modal in [Modal::HubMenu, Modal::HubSimulator] {
            if self.modals.last() == Some(&modal) {
                self.close(modal);
            }
        }
        match id.as_str() {
            "station.hub.simulator" | "btn.hub.simulator" => self.open(Modal::HubSimulator),
            "btn.hub.menu" => self.open(Modal::HubMenu),
            "btn.party.open" => return self.party_click(id),
            "btn.hub.reset_lab" => self.lab_reset = self.lab_reset.wrapping_add(1),
            "station.hub.customize" => return self.title_click("btn.title.wardrobe"),
            "station.hub.crafting" => return self.title_click("btn.title.spellcraft"),
            "station.hub.worlds" => return self.title_click("btn.title.world_canvas"),
            "btn.hub.practice" => return self.title_click("btn.title.sandbox"),
            "btn.hub.combos" => {
                let mut effects = self.title_click("btn.title.spellcraft");
                effects.extend(self.forge_click(&BTN_CRAFT_COMBOS.id()));
                return effects;
            }
            // The doorway on the right, for whoever presses it instead of walking through.
            "station.hub.practice" => return self.title_click("btn.title.sandbox"),
            "btn.hub.back" => {}
            s => return self.title_click(s),
        }
        Vec::new()
    }

    pub(super) fn lab_stations(&self, v: &mut View) {
        let hint = if self.layout() == crate::LayoutMode::CompactTouch {
            "Tap"
        } else if self.keybinds().is_movement_key("KeyE") {
            "Click"
        } else {
            "E"
        };
        for (id, name) in [
            (STATION_HUB_CUSTOMIZE, "Arcane Mirror"),
            (STATION_HUB_CRAFTING, "Runic Anvil"),
            (STATION_HUB_SIMULATOR, "Runic Simulator"),
            (STATION_HUB_WORLDS, "World Table"),
            (STATION_HUB_PRACTICE, "Practice"),
        ] {
            v.put(id, UiNode::new(Role::Button, name).val(hint));
        }
        for (id, name, sign) in [
            (BTN_HUB_PRACTICE, "Practice", self.lab_signs[0]),
            (BTN_HUB_COMBOS, "Try combos", self.lab_signs[1]),
        ] {
            if sign != Sign::Gone {
                // Selected: the words are still written out.
                v.put(id, UiNode::new(Role::Button, name).sel(sign == Sign::Words));
            }
        }
    }

    pub(super) fn view_lab_panel(&self, v: &mut View, modal: Modal) {
        v.put(BTN_HUB_BACK, UiNode::new(Role::Button, "Back"));
        if modal == Modal::HubSimulator {
            self.party_pill(v);
            v.put(
                READOUT_SIM_LOADOUT,
                UiNode::new(Role::Readout, "Practice book").val(self.lab_book().name.clone()),
            );
            for (id, label) in [
                (BTN_TITLE_QUICK_DUEL, "Quick Duel"),
                (BTN_TITLE_SANDBOX, "Practice"),
                (BTN_TITLE_REPLAY_IMPORT, "Replays"),
                (BTN_HUB_MENU, "Lab options"),
                (BTN_TITLE_CREATE_ROOM, "Create Room"),
                (BTN_TITLE_JOIN_ROOM, "Join Room"),
            ] {
                v.put(id, UiNode::new(Role::Button, label));
            }
        } else {
            v.put(BTN_GLOBAL_MUTE, self.mute_node());
            for (id, label) in [
                (BTN_HUB_SIMULATOR, "Simulator"),
                (BADGE_TITLE_PROFILE_PREVIEW, "Profile"),
                (BTN_TITLE_SPELLCRAFT, "Spellcraft"),
                (BTN_TITLE_WARDROBE, "Wardrobe"),
                (BTN_TITLE_WORLD_CANVAS, "World Canvas"),
                (BTN_TITLE_SETTINGS, "Settings"),
                (BTN_HUB_RESET_LAB, "Reset Lab"),
            ] {
                v.put(id, UiNode::new(Role::Button, label));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayoutMode, UiAction, model::Screen, shell::HeadlessShell};
    #[test]
    fn lab_stations_and_fallback_open_the_same_editors_on_both_layouts() {
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            for (station, shortcut, target) in [
                (
                    STATION_HUB_CRAFTING,
                    BTN_TITLE_SPELLCRAFT,
                    Screen::Spellcraft,
                ),
                (
                    STATION_HUB_CUSTOMIZE,
                    BTN_TITLE_WARDROBE,
                    Screen::PixelWardrobe,
                ),
                (
                    STATION_HUB_WORLDS,
                    BTN_TITLE_WORLD_CANVAS,
                    Screen::WorldCanvas,
                ),
            ] {
                for (button, menu) in [(station, false), (shortcut, true)] {
                    let mut sh = HeadlessShell::stub();
                    sh.set_layout(layout);
                    if menu {
                        sh.act(UiAction::Key("Escape".into()));
                        assert_eq!(sh.snapshot().open_modals, [MODAL_HUB_MENU.id()]);
                    }
                    sh.act(UiAction::Click(button.id()));
                    assert_eq!(sh.model.screen(), target);
                    assert!(sh.snapshot().open_modals.is_empty());
                }
            }
        }
    }

    #[test]
    fn an_idle_lab_exposes_only_stations_and_a_duel_requires_the_simulator() {
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            let mut sh = HeadlessShell::stub();
            sh.set_layout(layout);
            let home = sh.snapshot();
            let controls: Vec<_> = home
                .nodes
                .iter()
                .filter(|(_, n)| {
                    n.enabled && matches!(n.role, Role::Button | Role::Toggle | Role::Tab)
                })
                .map(|(id, _)| id.as_str())
                .collect();
            assert_eq!(
                controls,
                [
                    "btn.feedback.open",
                    "station.hub.crafting",
                    "station.hub.customize",
                    "station.hub.practice",
                    "station.hub.simulator",
                    "station.hub.worlds"
                ]
            );
            assert!(!home.nodes[&BADGE_TITLE_PROFILE_PREVIEW.id()].enabled);
            sh.act(UiAction::Click(BTN_TITLE_QUICK_DUEL.id()));
            assert_eq!(sh.model.screen(), Screen::Title);
            sh.act(UiAction::Key("Escape".into()));
            assert!(!sh.snapshot().nodes.contains_key(&BTN_TITLE_QUICK_DUEL.id()));
            sh.act(UiAction::Click(BTN_HUB_SIMULATOR.id()));
            assert_eq!(sh.snapshot().open_modals, [MODAL_HUB_SIMULATOR.id()]);
            sh.act(UiAction::Key("Enter".into()));
            assert_eq!(sh.model.screen(), Screen::LobbyRoom);
        }
    }

    #[test]
    fn the_signs_lead_straight_to_practice_and_the_examples() {
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            for sign in [Sign::Words, Sign::Icon] {
                let lab = || {
                    let mut sh = HeadlessShell::stub();
                    sh.set_layout(layout);
                    assert!(!sh.snapshot().nodes.contains_key(&BTN_HUB_PRACTICE.id()));
                    sh.model.set_lab_signs([sign; 2]);
                    for id in [BTN_HUB_PRACTICE, BTN_HUB_COMBOS] {
                        let n = &sh.snapshot().nodes[&id.id()];
                        assert!(n.enabled && n.selected == (sign == Sign::Words));
                    }
                    sh
                };
                let mut sh = lab();
                sh.act(UiAction::Click(BTN_HUB_PRACTICE.id()));
                assert_eq!(sh.model.screen(), Screen::Match { sandbox: true });

                let mut sh = lab();
                let draft = sh.model.lab_book().clone();
                sh.act(UiAction::Click(BTN_HUB_COMBOS.id()));
                assert_eq!(sh.model.screen(), Screen::Spellcraft);
                assert!(sh.model.combo().is_some());
                sh.act(UiAction::Click(BTN_COMBO_BACK.id()));
                assert_eq!(sh.model.screen(), Screen::Spellcraft);
                assert!(sh.model.combo().is_none());
                assert_eq!(sh.model.lab_book(), &draft);
            }
        }
    }

    #[test]
    fn feedback_is_always_available_and_isolated_from_drafts() {
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            let mut sh = HeadlessShell::stub();
            sh.set_layout(layout);
            let id = BTN_FEEDBACK_OPEN.id();
            assert!(sh.snapshot().nodes[&id].enabled);
            let effect = sh.model.update(UiAction::Click(id.clone()));
            assert!(matches!(
                effect.as_slice(),
                [UiEffect::OpenFeedback] | [UiEffect::CopyToClipboard(_)]
            ));
            sh.act(UiAction::Key("Escape".into()));
            assert!(sh.snapshot().nodes[&id].enabled);
            assert_eq!(sh.model.update(UiAction::Click(id)), effect);
            assert_eq!(sh.snapshot().open_modals, [MODAL_HUB_MENU.id()]);
            sh.model.set_feedback_active(true);
            assert!(sh.model.update(UiAction::Key("F8".into())).is_empty());
            sh.model.set_feedback_active(false);
            sh.act(UiAction::Click(BTN_HUB_BACK.id()));
            sh.act(UiAction::Click(STATION_HUB_CRAFTING.id()));
            let before = sh.model.lab_book().clone();
            assert_eq!(sh.model.update(UiAction::Key("F8".into())), effect);
            assert_eq!(sh.model.lab_book(), &before);
            assert_eq!(sh.model.screen(), Screen::Spellcraft);
        }
    }

    #[test]
    fn joining_while_browsing_preserves_the_equipped_slot_until_save() {
        let mut sh = HeadlessShell::stub();
        sh.model.codex.entries[0].book.name = "Public".into();
        sh.model.codex.entries[1].book.name = "Not chosen".into();
        sh.act(UiAction::Click(STATION_HUB_CRAFTING.id()));
        sh.act(UiAction::Click(TAB_CRAFT_BOOK.at(1).unwrap()));
        assert_eq!(sh.model.forge_preview().0.name, "Not chosen");
        assert_eq!(sh.model.lab_book().name, "Public");
        sh.act(UiAction::Click(BTN_CRAFT_CANCEL.id()));
        assert_eq!(sh.model.lab_book().name, "Public");
        sh.act(UiAction::Click(STATION_HUB_CRAFTING.id()));
        sh.act(UiAction::Click(TAB_CRAFT_BOOK.at(1).unwrap()));
        sh.act(UiAction::Click(BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(sh.model.lab_book().name, "Not chosen");
    }

    #[test]
    fn lab_shortcuts_never_require_the_world_renderer() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Key("KeyW".into()));
        assert_eq!(sh.model.screen(), Screen::Title);
        sh.act(UiAction::Click(STATION_HUB_SIMULATOR.id()));
        assert!(sh.snapshot().nodes.contains_key(&BTN_TITLE_SANDBOX.id()));
        sh.act(UiAction::Key("Escape".into()));
        assert!(sh.snapshot().open_modals.is_empty());
        sh.act(UiAction::Key("Escape".into()));
        sh.act(UiAction::Click(BTN_HUB_RESET_LAB.id()));
        assert!(sh.snapshot().open_modals.is_empty());
        assert_eq!(sh.model.lab_reset_generation(), 1);
        sh.act(UiAction::Key("Enter".into()));
        assert_eq!(sh.snapshot().open_modals, [MODAL_HUB_SIMULATOR.id()]);
        sh.act(UiAction::Click(BTN_TITLE_QUICK_DUEL.id()));
        assert_eq!(sh.model.screen(), Screen::LobbyRoom);
    }
}

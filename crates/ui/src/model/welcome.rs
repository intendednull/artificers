//! A first visit is a local decision. An automatic reconnect is distinct
//! from accepting a new party invitation. No room codes reach this model.
use super::{Modal, NodeExt, Screen, UiModel, View, keys};
use crate::ids::*;
use crate::{Role, StorageOp, UiEffect, UiNode};

#[derive(Clone, Debug, Default)]
pub(super) struct Visit {
    name: String,
    new_guest: bool,
    invite: bool,
    accepted: bool,
}

pub fn usable_name(s: &str) -> bool {
    content::profile::valid_display_name(s) && proto::valid_party_name(s)
}

impl UiModel {
    /// Called once on real interactive boot, after restoring the profile.
    pub fn begin_visit(&mut self, named: bool, invite: bool) {
        if self.screen != Screen::Title || !self.modals.is_empty() || self.pending.is_some() {
            return;
        }
        self.visit = Visit {
            new_guest: !named,
            invite,
            ..Default::default()
        };
        if !named || invite {
            self.open(Modal::Welcome);
        }
        self.bump_view();
    }

    pub fn waiting_for_name(&self) -> bool {
        self.modals.contains(&Modal::Welcome)
    }

    pub fn accepted_invite(&self) -> bool {
        self.visit.accepted
    }

    pub(super) fn welcome_type(&mut self, text: &str) {
        self.visit.name = text
            .chars()
            .filter(|c| !c.is_control())
            .take(content::profile::DISPLAY_NAME_MAX)
            .collect();
    }

    pub(super) fn welcome_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let new_guest = self.visit.new_guest;
        if id == &BTN_WELCOME_SOLO.id() {
            self.visit.invite = false;
            if !new_guest {
                self.close(Modal::Welcome);
            }
            return Vec::new();
        }
        let name = if id == &BTN_WELCOME_GUEST.id() && new_guest {
            self.profile_name.clone()
        } else if id == &BTN_WELCOME_ENTER.id() {
            if new_guest {
                self.visit.name.trim().to_owned()
            } else {
                self.profile_name.clone()
            }
        } else {
            return Vec::new();
        };
        if !usable_name(&name) {
            return Vec::new();
        }
        self.visit.accepted = self.visit.invite;
        self.visit.name.clear();
        self.close(Modal::Welcome);
        if !new_guest {
            return Vec::new();
        }
        self.set_name(&name);
        vec![UiEffect::Storage(StorageOp::Save {
            key: keys::DISPLAY_NAME.into(),
            bytes: name.into_bytes(),
        })]
    }

    pub(super) fn view_welcome(&self, v: &mut View) {
        let first = self.visit.new_guest;
        let invite = self.visit.invite;
        let name = if first {
            self.visit.name.trim()
        } else {
            &self.profile_name
        };
        if first {
            v.put(
                INPUT_WELCOME_NAME,
                // The field already shows its limit inline. A floating hint would
                // cover the question while a player types their name.
                UiNode::new(Role::TextInput, "Player name").val(&self.visit.name),
            );
            v.put(
                BTN_WELCOME_GUEST,
                UiNode::new(
                    Role::Button,
                    if invite {
                        "Join as guest"
                    } else {
                        "Keep guest name"
                    },
                )
                .val(self.profile_name.clone()),
            );
        }
        v.put(
            BTN_WELCOME_ENTER,
            UiNode::new(
                Role::Button,
                if invite { "Join party" } else { "Enter Lab" },
            )
            .on(usable_name(name)),
        );
        if invite {
            v.put(BTN_WELCOME_SOLO, UiNode::new(Role::Button, "Play solo"));
        }
        let notice = if invite {
            "Party members see your name, equipped spellbook and saved outfit. A match can be recorded."
        } else if self.profile.session_without_backup() {
            "Edits last until you quit. Play at artificers.fly.dev to keep your spellbooks."
        } else {
            "Players see this name online and in saved replays. You can change it in Profile."
        };
        v.put(
            READOUT_WELCOME_NOTICE,
            UiNode::new(Role::Readout, "Display name")
                .val(notice)
                .sel(self.profile.session_only),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        LayoutMode, UiAction,
        shell::{HeadlessShell, Storage},
    };

    #[test]
    fn a_name_or_guest_is_an_explicit_choice_in_both_layouts() {
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            for guest in [true, false] {
                let mut s = HeadlessShell::stub();
                s.set_layout(layout);
                let fallback = s.model.profile_name().to_owned();
                s.model.begin_visit(false, false);
                assert!(s.model.waiting_for_name());
                assert!(
                    s.snapshot().nodes[&INPUT_WELCOME_NAME.id()]
                        .tooltip
                        .is_none()
                );
                s.act(UiAction::Click(BTN_TITLE_QUICK_DUEL.id()));
                assert!(s.model.waiting_for_name());
                for bad in ["", "   ", "\u{200b}", "bad\u{202e}text"] {
                    s.act(UiAction::Type {
                        id: INPUT_WELCOME_NAME.id(),
                        text: bad.into(),
                    });
                    assert!(!s.snapshot().nodes[&BTN_WELCOME_ENTER.id()].enabled);
                    s.act(UiAction::Key("Enter".into()));
                    assert!(s.model.waiting_for_name());
                    assert_eq!(s.storage.load(keys::DISPLAY_NAME), None);
                }
                s.act(UiAction::Type {
                    id: INPUT_WELCOME_NAME.id(),
                    text: "  Rowan  ".into(),
                });
                assert!(s.snapshot().nodes[&BTN_WELCOME_ENTER.id()].enabled);
                assert_eq!(s.storage.load(keys::DISPLAY_NAME), None);
                if guest {
                    s.act(UiAction::Click(BTN_WELCOME_GUEST.id()));
                } else {
                    s.act(UiAction::Key("Enter".into()));
                }
                let chosen = if guest { fallback.as_str() } else { "Rowan" };
                assert!(!s.model.waiting_for_name());
                assert_eq!(s.model.profile_name(), chosen);
                assert_eq!(
                    s.storage.load(keys::DISPLAY_NAME),
                    Some(chosen.as_bytes().to_vec())
                );
                s.model.begin_visit(true, false);
                assert!(!s.model.waiting_for_name());
                s.act(UiAction::Click(STATION_HUB_SIMULATOR.id()));
                s.act(UiAction::Click(BTN_TITLE_JOIN_ROOM.id()));
                assert!(
                    s.snapshot()
                        .nodes
                        .iter()
                        .any(|(id, n)| id.as_str().starts_with("input.join.")
                            && n.value.as_deref() == Some(chosen))
                );
            }
        }
    }

    #[test]
    fn invited_players_can_stay_solo_without_accepting_or_changing_the_profile() {
        for named in [false, true] {
            let mut s = HeadlessShell::stub();
            s.model.begin_visit(named, true);
            assert!(!s.model.accepted_invite());
            assert_eq!(
                s.snapshot().nodes.contains_key(&INPUT_WELCOME_NAME.id()),
                !named
            );
            assert!(
                s.snapshot().nodes[&READOUT_WELCOME_NOTICE.id()]
                    .value
                    .as_deref()
                    .unwrap()
                    .contains("spellbook")
            );
            s.act(UiAction::Key("Escape".into()));
            assert_eq!(s.storage.load(keys::DISPLAY_NAME), None);
            assert!(!s.model.accepted_invite());
            assert_eq!(s.model.waiting_for_name(), !named);
            if !named {
                s.act(UiAction::Click(BTN_WELCOME_GUEST.id()));
            }
            assert!(!s.model.accepted_invite());
            s.model.begin_visit(true, true);
            s.act(UiAction::Click(BTN_WELCOME_ENTER.id()));
            assert!(s.model.accepted_invite());
            assert!(!s.model.waiting_for_name());
        }
    }
}

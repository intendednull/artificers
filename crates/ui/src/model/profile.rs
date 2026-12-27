//! Title-only guest profile controls. The shell retains the actual import
//! until confirmation. No whole profile is copied into a view or action.
use super::*;
use crate::{ProfileEvent as Event, ProfileOp as Op};
use content::profile::DISPLAY_NAME_MAX;

#[derive(Clone, Debug, Default)]
enum Page {
    #[default]
    Home,
    Preview(String),
    Confirm,
    Recovery,
    ConfirmFresh,
    Library {
        entry: String,
        action: String,
    },
}

#[derive(Clone, Debug, Default)]
pub(super) struct Panel {
    seed: u32,
    pub(super) session_only: bool,
    pub(super) needs_update: bool,
    page: Page,
    name: String,
    state: String,
    counts: String,
    message: String,
    spare: bool,
    recoverable: bool,
    allow_fresh: bool,
    // None until the host reports whether it can export a backup.
    files: Option<bool>,
}

impl Panel {
    pub(super) fn new(seed: u32) -> Self {
        Self {
            seed,
            ..Self::default()
        }
    }

    pub(super) fn session_without_backup(&self) -> bool {
        self.session_only && self.files == Some(false)
    }

    pub(super) fn edit(&mut self, text: String) {
        self.name = text
            .chars()
            .filter(|c| !c.is_control())
            .take(DISPLAY_NAME_MAX)
            .collect();
        self.message.clear();
    }
}

impl UiModel {
    /// Host capability, never serialized. The browser can lose or regain
    /// write access while a workshop is already open.
    pub fn set_save_notice(&mut self, temporary: bool, needs_update: bool) {
        let next = temporary && needs_update;
        if self.profile.session_only != temporary || self.profile.needs_update != next {
            self.profile.session_only = temporary;
            self.profile.needs_update = next;
            self.bump_view();
        }
    }

    /// Name used by explicit party joins and invite links. Title badges can
    /// show storage status and are never a source of identity.
    pub fn profile_name(&self) -> &str {
        &self.profile_name
    }

    pub(super) fn set_name(&mut self, name: &str) {
        self.profile_name = name.to_owned();
        self.lobby.create_name = name.to_owned();
        self.lobby.join_name = name.to_owned();
        self.profile.name = name.to_owned();
    }

    /// A name typed outside the profile, such as in the party form, is the player's name from then
    /// on, also after a reload. The name they have already is not written again.
    pub(super) fn keep_name(&mut self, name: &str) -> Option<UiEffect> {
        if name == self.profile_name {
            return None;
        }
        if !super::usable_name(name) {
            // The party took it, the profile cannot hold it: for this visit only.
            self.profile_name = name.to_owned();
            return None;
        }
        self.set_name(name);
        Some(UiEffect::Storage(crate::StorageOp::Save {
            key: keys::DISPLAY_NAME.into(),
            bytes: name.as_bytes().to_vec(),
        }))
    }

    pub(super) fn profile_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let p = &mut self.profile;
        p.message.clear();
        let op = match id.as_str() {
            "tab.settings.profile" => {
                self.capturing = None;
                self.settings_tab = 4;
                p.name = self.profile_name.clone();
                p.page = Page::Home;
                return vec![
                    UiEffect::Profile(Op::Cancel),
                    UiEffect::Profile(Op::Inspect),
                ];
            }
            "btn.profile.save_name" => {
                let name = p.name.trim().to_owned();
                if !super::usable_name(&name) {
                    p.message = "Enter a name of up to 16 characters.".to_owned();
                    return vec![];
                }
                self.set_name(&name);
                return vec![
                    UiEffect::Storage(crate::StorageOp::Save {
                        key: keys::DISPLAY_NAME.into(),
                        bytes: name.into_bytes(),
                    }),
                    UiEffect::Profile(Op::Inspect),
                ];
            }
            "btn.profile.export" => Op::Export,
            "btn.profile.import" => Op::Pick,
            "btn.profile.recovery" => {
                p.page = Page::Recovery;
                return vec![];
            }
            "btn.profile.download_original" => Op::DownloadOriginal,
            "btn.profile.start_fresh" if p.allow_fresh => {
                p.page = Page::ConfirmFresh;
                return vec![];
            }
            "btn.profile.confirm_fresh" if p.allow_fresh => {
                p.page = Page::Home;
                Op::Recover
            }
            "btn.profile.library" => Op::Browse(0),
            "btn.profile.prev" => Op::Browse(-1),
            "btn.profile.next" => Op::Browse(1),
            "btn.profile.restore" => Op::Restore,
            "btn.profile.merge" => Op::Merge,
            "btn.profile.replace" => {
                p.page = Page::Confirm;
                return Vec::new();
            }
            "btn.profile.confirm_replace" => Op::Replace,
            "btn.profile.cancel" => {
                p.page = Page::Home;
                return vec![
                    UiEffect::Profile(Op::Cancel),
                    UiEffect::Profile(Op::Inspect),
                ];
            }
            _ => return Vec::new(),
        };
        if matches!(op, Op::Merge | Op::Replace | Op::Restore) {
            p.page = Page::Home;
        }
        vec![UiEffect::Profile(op)]
    }

    pub(super) fn profile_event(&mut self, event: Event) -> Vec<UiEffect> {
        let active = self.screen == Screen::Title
            && self.settings_tab == 4
            && self.modals.last() == Some(&Modal::Settings);
        match event {
            Event::Status {
                state,
                counts,
                spare,
                recoverable,
                allow_fresh,
                files,
            } => {
                self.profile.state = state;
                self.profile.counts = counts;
                self.profile.spare = spare;
                self.profile.recoverable = recoverable;
                self.profile.allow_fresh = allow_fresh;
                if !allow_fresh && matches!(self.profile.page, Page::ConfirmFresh) {
                    self.profile.page = Page::Recovery;
                }
                if !recoverable && matches!(self.profile.page, Page::Recovery | Page::ConfirmFresh)
                {
                    self.profile.page = Page::Home;
                }
                self.profile.files = Some(files);
            }
            Event::Notice(text) => {
                if active {
                    self.profile.message = text.clone();
                }
                self.toast(ids::TOAST_PROFILE_NOTICE, &text);
            }
            Event::Message(text) if active => self.profile.message = text,
            Event::Library { entry, action } if active => {
                self.profile.page = Page::Library { entry, action }
            }
            Event::Preview(summary) if active => self.profile.page = Page::Preview(summary),
            Event::Reload if active => {
                // Whole-profile replacement can *remove* creations. Restore the
                // untouched slots first, then replay the same loads as boot.
                let defaults = Self::new(self.cat.clone(), self.profile.seed);
                self.set_name(&defaults.profile_name);
                self.skin = defaults.skin;
                self.wardrobe = defaults.wardrobe;
                self.books = defaults.books;
                self.item_looks = defaults.item_looks;
                self.newer_art = defaults.newer_art;
                self.forge = defaults.forge;
                self.anvil = defaults.anvil;
                self.maps.clear();
                self.preferred_map = None;
                self.canvas = defaults.canvas;
                self.profile.page = Page::Home;
                let mut out = self.boot();
                out.push(UiEffect::ApplySettings);
                out.push(UiEffect::Profile(Op::Inspect));
                return out;
            }
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn view_profile(&self, v: &mut View) {
        let p = &self.profile;
        let button = |name: &str| UiNode::new(Role::Button, name);
        let (headline, details, help) = match &p.page {
            Page::Home => {
                v.put(
                    ids::INPUT_PROFILE_DISPLAY_NAME,
                    UiNode::new(Role::TextInput, "Player name")
                        .val(&p.name)
                        .tip("Your default player name in new rooms. Up to 16 characters."),
                );
                v.put(ids::BTN_PROFILE_SAVE_NAME, button("Save name"));
                if p.files == Some(true) {
                    v.put(ids::BTN_PROFILE_EXPORT, button("Save backup"));
                    v.put(ids::BTN_PROFILE_IMPORT, button("Open backup"));
                }
                if p.recoverable {
                    v.put(ids::BTN_PROFILE_RECOVERY, button("Recovery"));
                }
                if p.spare {
                    v.put(ids::BTN_PROFILE_LIBRARY, button("Extra copies"));
                }
                (
                    p.state.as_str(),
                    p.counts.as_str(),
                    if p.session_without_backup() {
                        "Play at artificers.fly.dev to keep your books between sessions."
                    } else {
                        "Backups include your name, art and epitaph. Keep them private."
                    },
                )
            }
            Page::Recovery => {
                v.put(
                    ids::BTN_PROFILE_DOWNLOAD_ORIGINAL,
                    button("Download original").sel(true),
                );
                v.put(ids::BTN_PROFILE_CANCEL, button("Cancel"));
                if p.allow_fresh {
                    v.put(ids::BTN_PROFILE_START_FRESH, button("Start fresh…"));
                    (
                        "Unreadable save",
                        "The original is still here.",
                        "You can keep a private copy before starting fresh.",
                    )
                } else {
                    (
                        "Reload to update",
                        "Your save is still here.",
                        "Another version wrote this save. This tab can download a private copy.",
                    )
                }
            }
            Page::ConfirmFresh => {
                v.put(ids::BTN_PROFILE_CONFIRM_FRESH, button("Replace original"));
                v.put(ids::BTN_PROFILE_CANCEL, button("Cancel").sel(true));
                (
                    "Replace the unreadable save?",
                    p.counts.as_str(),
                    "Only this session will remain on this device. This cannot be undone.",
                )
            }
            Page::Preview(report) => {
                v.put(ids::BTN_PROFILE_MERGE, button("Merge").sel(true));
                v.put(ids::BTN_PROFILE_REPLACE, button("Replace…"));
                v.put(ids::BTN_PROFILE_CANCEL, button("Cancel"));
                (
                    "Backup preview",
                    report.as_str(),
                    "Merge keeps both creations when edits differ. Players and replays see equipped art.",
                )
            }
            Page::Confirm => {
                v.put(ids::BTN_PROFILE_CONFIRM_REPLACE, button("Replace all"));
                v.put(ids::BTN_PROFILE_CANCEL, button("Cancel").sel(true));
                (
                    "Replace all local creations?",
                    "This clears the current books, outfits and maps.",
                    "This also replaces your profile name and saved settings.",
                )
            }
            Page::Library { entry, action } => {
                v.put(ids::BTN_PROFILE_PREV, button("Previous"));
                v.put(ids::BTN_PROFILE_NEXT, button("Next"));
                v.put(ids::BTN_PROFILE_RESTORE, button(action));
                v.put(ids::BTN_PROFILE_CANCEL, button("Back"));
                (
                    "Extra copies",
                    entry.as_str(),
                    "Swapping keeps your previous creation here. Players and replays see equipped art.",
                )
            }
        };
        v.put(
            ids::READOUT_PROFILE_SUMMARY,
            UiNode::new(Role::Readout, headline).val(details),
        );
        v.put(
            ids::READOUT_PROFILE_HELP,
            UiNode::new(
                Role::Readout,
                if p.message.is_empty() {
                    help
                } else {
                    &p.message
                },
            ),
        );
    }
}

#[cfg(test)]
mod warning_tests {
    use crate::{LayoutMode, UiAction, ids, shell::HeadlessShell};

    #[test]
    fn unavailable_storage_is_visible_before_editing_without_a_storage_write() {
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            for open in [
                ids::STATION_HUB_WORLDS,
                ids::STATION_HUB_CUSTOMIZE,
                ids::STATION_HUB_CRAFTING,
            ] {
                let mut shell = HeadlessShell::stub();
                shell.model.set_layout(layout);
                shell.model.set_name("Mica");
                shell.model.set_save_notice(true, true);
                assert_eq!(shell.model.profile_name(), "Mica");
                let locked = shell.snapshot();
                let badge = &locked.nodes[&ids::BADGE_TITLE_PROFILE_PREVIEW.id()];
                assert_eq!(badge.label, "Reload to update");
                assert!(badge.value.as_deref().unwrap().contains("Reload to update"));
                shell.model.set_save_notice(true, false);
                assert_eq!(shell.model.profile_name(), "Mica");
                let badge = ids::BADGE_TITLE_PROFILE_PREVIEW.id();
                let title = shell.snapshot();
                assert!(
                    title.nodes[&badge]
                        .value
                        .as_deref()
                        .unwrap()
                        .contains("Session only")
                );
                shell.model.set_save_notice(false, false);
                assert!(!shell.snapshot().nodes[&badge].selected);
                shell.model.set_save_notice(true, false);
                let effects = shell.model.update(UiAction::Click(open.id()));
                assert!(
                    !effects
                        .iter()
                        .any(|e| matches!(e, crate::UiEffect::Storage(_)))
                );
                let view = shell.snapshot();
                assert!(
                    view.nodes[&ids::TOAST_PROFILE_NOTICE.id()]
                        .label
                        .contains("Settings / Profile")
                );
                if layout == LayoutMode::CompactTouch && open != ids::STATION_HUB_CRAFTING {
                    let help = view.nodes[&ids::PANEL_MOBILE_EDITOR_GATE.id()]
                        .value
                        .as_ref()
                        .unwrap();
                    assert!(help.contains("Session only"));
                    if open == ids::STATION_HUB_CUSTOMIZE {
                        assert!(help.contains("replays"));
                    }
                }
            }
        }
    }
}

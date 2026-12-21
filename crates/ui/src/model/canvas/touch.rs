//! CompactTouch exposes the existing canvas a pane at a time. The entry
//! screen and the library only open drafts. Saving is always explicit.
use super::*;
use crate::ids::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pane {
    Tools,
    Matter,
    Stamps,
    World,
}

impl Pane {
    const SECTIONS: [(FixedId, &str, Self); 4] = [
        (TAB_CANVAS_TOOLS, "Tools", Self::Tools),
        (TAB_CANVAS_MATTER, "Matter", Self::Matter),
        (TAB_CANVAS_STAMPS, "Stamps", Self::Stamps),
        (TAB_CANVAS_WORLD, "World", Self::World),
    ];
    pub(super) fn for_id(id: &str) -> Option<Self> {
        if id == BTN_CANVAS_EDIT.0 {
            return Some(Self::Tools);
        }
        Self::SECTIONS
            .iter()
            .find(|(k, _, _)| k.0 == id)
            .map(|&(_, _, page)| page)
    }

    fn owner(id: &str) -> Option<Self> {
        if id.starts_with("tool.canvas.")
            || id.starts_with("btn.canvas.zoom.")
            || matches!(id, "toggle.canvas.mirror_x" | "slider.canvas.brush_size")
        {
            Some(Self::Tools)
        } else if id.starts_with("palette.canvas.mat.") {
            Some(Self::Matter)
        } else if id.starts_with("stamp.canvas.prefab.") {
            Some(Self::Stamps)
        } else if id.starts_with("select.canvas.") || id == INPUT_CANVAS_NAME.0 {
            Some(Self::World)
        } else {
            None
        }
    }
}

impl UiModel {
    pub(super) fn view_canvas_entry(&self, v: &mut View) {
        let draft = self.canvas.dirty || self.canvas.saved_slot.is_some() || self.canvas.physics;
        let message = if self.profile.needs_update {
            "Reload to update. Your save is safe. Export any new edits first."
        } else if self.profile.session_without_backup() {
            "Changes to your maps last until you quit."
        } else if self.profile.session_only {
            "Session only. Use Export to keep your map before closing or reloading."
        } else if draft {
            "Continue your map, or open another one. Undo restores the previous draft."
        } else {
            "Paint a map, open your saved work or start from a copy of an arena."
        };
        v.put(
            PANEL_MOBILE_EDITOR_GATE,
            UiNode::new(Role::Panel, "World Canvas").val(message),
        );
        for (id, label) in [
            (BTN_CANVAS_EXIT, "Back"),
            (BTN_CANVAS_LIBRARY, "Maps"),
            (BTN_CANVAS_EDIT, if draft { "Continue" } else { "Paint" }),
        ] {
            v.put(id, UiNode::new(Role::Button, label));
        }
    }

    pub(super) fn view_canvas_touch(&self, v: &mut View, pane: Pane) {
        let issues = self.canvas.expanded;
        for (id, name, tab) in Pane::SECTIONS {
            v.put(id, UiNode::new(Role::Tab, name).sel(!issues && tab == pane));
        }
        v.nodes.retain(|id, _| {
            let key = id.as_str();
            if key.starts_with("err.canvas.") {
                return issues;
            }
            if key == TOOL_CANVAS_ERASER.0 && pane == Pane::Matter {
                return !issues;
            }
            Pane::owner(key).is_none_or(|owner| !issues && owner == pane)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayoutMode, UiAction, shell::HeadlessShell};

    #[test]
    fn opening_a_copy_activates_paint_but_cancel_returns_to_the_phone_entry() {
        let mut sh = HeadlessShell::stub();
        sh.model.set_layout(LayoutMode::CompactTouch);
        sh.act(UiAction::Click(STATION_HUB_WORLDS.id()));
        sh.act(UiAction::Click(BTN_CANVAS_LIBRARY.id()));
        sh.act(UiAction::Click(BTN_CANVAS_LIBRARY_ITEM.at(0).unwrap()));
        sh.act(UiAction::Key("Escape".into()));
        assert!(
            sh.snapshot()
                .nodes
                .contains_key(&PANEL_MOBILE_EDITOR_GATE.id())
        );
        assert!(sh.model.saved_maps().is_empty());
        sh.act(UiAction::Click(BTN_CANVAS_LIBRARY.id()));
        sh.act(UiAction::Click(BTN_CANVAS_LIBRARY_ITEM.at(0).unwrap()));
        sh.act(UiAction::Click(BTN_CANVAS_LIBRARY_COPY.id()));
        let s = sh.snapshot();
        assert!(s.nodes[&TAB_CANVAS_TOOLS.id()].selected);
        assert!(s.nodes.contains_key(&CANVAS_CANVAS_LEVEL.id()));
        assert!(!s.nodes.contains_key(&PANEL_MOBILE_EDITOR_GATE.id()));
        assert!(sh.model.saved_maps().is_empty());
        sh.act(UiAction::Click(BTN_CANVAS_EXIT.id()));
        sh.act(UiAction::Click(BTN_DISCARD_CONFIRM.id()));
        assert!(sh.reload().model.saved_maps().is_empty());
        assert!(sh.model.leaks().is_empty());
    }

    #[test]
    fn hidden_controls_are_inert_and_layout_switches_never_commit_a_draft() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(STATION_HUB_WORLDS.id()));
        sh.act(UiAction::Type {
            id: INPUT_CANVAS_NAME.id(),
            text: "Bridge".into(),
        });
        sh.model.set_layout(LayoutMode::CompactTouch);
        assert_eq!(sh.snapshot().nodes[&BTN_CANVAS_EDIT.id()].label, "Continue");
        sh.act(UiAction::Click(BTN_CANVAS_EDIT.id()));
        let matter = PALETTE_CANVAS_MAT.at(3).unwrap();
        sh.act(UiAction::Click(matter.clone()));
        assert_eq!(sh.model.canvas.mat, 2);
        sh.act(UiAction::Click(TAB_CANVAS_MATTER.id()));
        sh.act(UiAction::Click(matter));
        assert_eq!(sh.model.canvas.mat, 3);
        sh.act(UiAction::Click(BTN_CANVAS_SAVE.id()));
        let s = sh.snapshot();
        assert!(s.nodes[&BADGE_CANVAS_VALIDATOR.id()].selected);
        assert!(
            s.nodes
                .contains_key(&ERR_CANVAS_RULE.named("spawns").unwrap())
        );
        assert!(!s.nodes.contains_key(&PALETTE_CANVAS_MAT.at(3).unwrap()));
        sh.act(UiAction::Click(TAB_CANVAS_WORLD.id()));
        assert_eq!(
            sh.snapshot().nodes[&INPUT_CANVAS_NAME.id()]
                .value
                .as_deref(),
            Some("Bridge")
        );
        sh.model.set_layout(LayoutMode::Desktop);
        assert!(sh.snapshot().nodes.contains_key(&TOOL_CANVAS_PENCIL.id()));
        assert!(sh.reload().model.saved_maps().is_empty());
    }
}

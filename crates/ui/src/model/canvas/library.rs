//! Open a saved blueprint for editing or take a separate copy. The
//! modal never writes a slot. Copy, New, Import and Undo across any of
//! these transitions all have an unbound destination.
use super::*;
use crate::ids::*;

#[derive(Clone, Debug, Default)]
pub(super) struct Selection {
    saved: bool,
    pick: Option<(usize, LevelDoc)>,
}

impl UiModel {
    pub(in crate::model) fn rename_canvas(&mut self, text: String) {
        if self.canvas.physics {
            return;
        }
        let next = docs::map_title(&text);
        if self.canvas.doc.name != next {
            self.canvas.doc.name = next;
            self.canvas.dirty = true;
        }
    }

    /// Documents for the two map dialogs. Starter thumbnails are always
    /// read-only. Only a player's own saved entries can be edited in place.
    pub fn canvas_shelf(&self) -> Vec<&LevelDoc> {
        match self.modals.last() {
            Some(Modal::CanvasSize) => self.size_preview().into_iter().collect(),
            Some(Modal::CanvasLibrary) if !self.canvas.library.saved => self
                .cat
                .arenas
                .iter()
                .map(|(_, doc)| doc)
                .take(content::builtin::LEVELS.len())
                .collect(),
            Some(Modal::CanvasLibrary | Modal::CanvasReplace) => self.maps.iter().take(8).collect(),
            _ => Vec::new(),
        }
    }

    pub(in crate::model) fn view_canvas_library(&self, v: &mut View) {
        let state = &self.canvas.library;
        v.put(
            TAB_CANVAS_ARENAS,
            UiNode::new(Role::Tab, "Arenas").sel(!state.saved),
        );
        v.put(
            TAB_CANVAS_SAVED,
            UiNode::new(Role::Tab, format!("My maps ({})", self.maps.len()))
                .on(!self.maps.is_empty())
                .sel(state.saved),
        );
        v.put(BTN_CANVAS_LIBRARY_NEW, UiNode::new(Role::Button, "New map"));
        v.put(
            BTN_CANVAS_LIBRARY_CANCEL,
            UiNode::new(Role::Button, "Cancel"),
        );
        let mut chosen = None;
        for (i, doc) in self.canvas_shelf().into_iter().enumerate() {
            let picked = state
                .pick
                .as_ref()
                .is_some_and(|(index, old)| i == *index && doc == old);
            if picked {
                chosen = Some(i);
            }
            v.fam(
                BTN_CANVAS_LIBRARY_ITEM,
                i,
                UiNode::new(
                    Role::Button,
                    format!("{} × {} · {} spawns", doc.w, doc.h, doc.spawns.len()),
                )
                .val(docs::map_title(&doc.name))
                .sel(picked),
            );
        }
        v.put(
            BTN_CANVAS_LIBRARY_COPY,
            UiNode::new(Role::Button, "Open a copy")
                .on(chosen.is_some())
                .tip("A separate blueprint. Save will use a new slot or ask which map to replace."),
        );
        v.put(
            BTN_CANVAS_RESIZE,
            UiNode::new(
                Role::Button,
                if chosen.is_some() {
                    "Resize copy"
                } else {
                    "Resize draft"
                },
            )
            .on(state.pick.is_none() || chosen.is_some())
            .tip("Make a copy at a different size. Your original keeps its own slot."),
        );
        if state.saved {
            v.put(
                BTN_CANVAS_LIBRARY_EDIT,
                UiNode::new(
                    Role::Button,
                    chosen.map_or_else(|| "Edit map".into(), |i| format!("Edit map {}", i + 1)),
                )
                .on(chosen.is_some())
                .tip("Saving updates this map. Use Open a copy to keep the original."),
            );
        }
    }

    pub(super) fn take_blueprint(&mut self, doc: LevelDoc, slot: Option<usize>) -> Vec<UiEffect> {
        let c = &mut self.canvas;
        let testing = c.physics;
        let dirty = c.dirty;
        c.physics = false;
        c.active_stroke = None;
        c.readout = None;
        c.expanded = false;
        c.replacement = None;
        c.saved_slot = slot;
        c.viewport = Default::default();
        c.library = Default::default();
        if self.layout == crate::LayoutMode::CompactTouch {
            c.pane = Some(touch::Pane::Tools);
        }
        let old = std::mem::replace(&mut c.doc, doc);
        let before = c.pre_test.take().unwrap_or(old);
        self.remember_step(HistoryStep {
            doc: before,
            changes_document: true,
        });
        // A prior unsaved draft can still be recovered with Undo.
        self.canvas.dirty = dirty || (slot.is_none() && self.canvas.doc.name != "Untitled Map");
        self.close(Modal::CanvasLibrary);
        if testing {
            vec![UiEffect::LevelPhysics { running: false }]
        } else {
            Vec::new()
        }
    }

    pub(in crate::model) fn canvas_library_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        if let Some(index) = id
            .as_str()
            .strip_prefix("btn.canvas.library.item.")
            .and_then(|s| s.parse::<usize>().ok())
        {
            self.canvas.library.pick = self
                .canvas_shelf()
                .get(index)
                .map(|doc| (index, (*doc).clone()));
        } else if *id == TAB_CANVAS_SAVED.id() || *id == TAB_CANVAS_ARENAS.id() {
            self.canvas.library = Selection {
                saved: *id == TAB_CANVAS_SAVED.id(),
                pick: None,
            };
        } else if *id == BTN_CANVAS_LIBRARY_CANCEL.id() {
            self.canvas.library = Default::default();
            self.close(Modal::CanvasLibrary);
        } else if *id == BTN_CANVAS_LIBRARY_NEW.id() {
            self.start_canvas_size(None);
        } else if *id == BTN_CANVAS_RESIZE.id() {
            let doc = if let Some((index, ref picked)) = self.canvas.library.pick {
                if !self
                    .canvas_shelf()
                    .get(index)
                    .is_some_and(|current| **current == *picked)
                {
                    return Vec::new();
                }
                picked
            } else {
                self.canvas.pre_test.as_ref().unwrap_or(&self.canvas.doc)
            };
            self.start_canvas_size(Some(doc.clone()));
        } else if (*id == BTN_CANVAS_LIBRARY_EDIT.id() || *id == BTN_CANVAS_LIBRARY_COPY.id())
            && let Some((index, mut doc)) = self.canvas.library.pick.take()
            && self
                .canvas_shelf()
                .get(index)
                .is_some_and(|current| **current == doc)
        {
            let target = if *id == BTN_CANVAS_LIBRARY_EDIT.id() && self.canvas.library.saved {
                Some(index)
            } else {
                doc.name = docs::map_title(&format!("Copy of {}", doc.name));
                None
            };
            return self.take_blueprint(doc, target);
        }
        Vec::new()
    }
}

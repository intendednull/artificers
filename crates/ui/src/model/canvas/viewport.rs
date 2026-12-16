//! A view of the same blueprint, including while testing physics. Pointer
//! positions are expressed in the canvas's original coordinate space.
//! Only paint operations project into the visible subrectangle. Pan uses
//! the total distance from the initial press to avoid per-event rounding.
use super::*;
use crate::ids::*;

const LAST_STEP: u8 = 4;

#[derive(Clone, Copy, Debug)]
struct Anchor {
    pointer: (i32, i32),
    corner: (i32, i32),
}

#[derive(Clone, Debug, Default)]
pub(super) struct ViewBox {
    step: u8,
    origin: (i32, i32),
    pub(super) pan: bool,
    drag: Option<Anchor>,
}

impl ViewBox {
    pub(super) fn resume_paint(&mut self) {
        self.pan = false;
        self.drag = None;
    }

    fn scale(&self) -> i32 {
        1 << self.step
    }

    fn position(&self, (x, y): (i32, i32)) -> (i32, i32) {
        (
            self.origin.0.saturating_add(x.div_euclid(self.scale())),
            self.origin.1.saturating_add(y.div_euclid(self.scale())),
        )
    }

    fn place(&mut self, (x, y): (i32, i32), doc: &LevelDoc) {
        let clamp = |v: i32, range: u16| {
            let size = i32::from(range);
            v.clamp(0, size - size / self.scale())
        };
        self.origin = (clamp(x, doc.w), clamp(y, doc.h));
    }

    fn zoom(&mut self, into: bool, pointer: (i32, i32), doc: &LevelDoc) {
        let next = if into {
            (self.step + 1).min(LAST_STEP)
        } else {
            self.step.saturating_sub(1)
        };
        if self.step == next {
            return;
        }
        if next == 0 {
            *self = Self::default();
            return;
        }
        let (x, y) = self.position(pointer);
        self.step = next;
        self.drag = None;
        self.place(
            (
                x.saturating_sub(pointer.0.div_euclid(self.scale())),
                y.saturating_sub(pointer.1.div_euclid(self.scale())),
            ),
            doc,
        );
    }

    fn move_to(&mut self, (x, y): (i32, i32), doc: &LevelDoc) {
        let Some(grab) = self.drag else {
            return;
        };
        self.place(
            (
                grab.corner
                    .0
                    .saturating_add(grab.pointer.0.saturating_sub(x) / self.scale()),
                grab.corner
                    .1
                    .saturating_add(grab.pointer.1.saturating_sub(y) / self.scale()),
            ),
            doc,
        );
    }

    fn move_view(&mut self, op: CanvasOp, doc: &LevelDoc) {
        match op {
            CanvasOp::StrokeStart { x, y } => {
                self.drag = Some(Anchor {
                    pointer: (x, y),
                    corner: self.origin,
                })
            }
            CanvasOp::StrokeMove { x, y } => self.move_to((x, y), doc),
            CanvasOp::StrokeEnd { x, y } => {
                self.move_to((x, y), doc);
                self.drag = None;
            }
            CanvasOp::DragPath(path) => {
                if let (Some(&first), Some(&last)) = (path.first(), path.last()) {
                    self.drag = Some(Anchor {
                        pointer: first,
                        corner: self.origin,
                    });
                    self.move_to(last, doc);
                }
                self.drag = None;
            }
            CanvasOp::ClickAt { .. } | CanvasOp::Paint { .. } => self.drag = None,
        }
    }

    pub(super) fn project(&mut self, op: CanvasOp, doc: &LevelDoc) -> Option<CanvasOp> {
        if self.pan {
            self.move_view(op, doc);
            return None;
        }
        if self.step == 0 {
            return Some(op);
        }
        let mut op = op;
        match &mut op {
            CanvasOp::DragPath(path) => {
                path.truncate(4096);
                for p in path.iter_mut() {
                    *p = self.position(*p);
                }
                path.dedup();
            }
            CanvasOp::ClickAt { x, y }
            | CanvasOp::Paint { x, y }
            | CanvasOp::StrokeStart { x, y }
            | CanvasOp::StrokeMove { x, y }
            | CanvasOp::StrokeEnd { x, y } => {
                (*x, *y) = self.position((*x, *y));
            }
        }
        Some(op)
    }
}

impl CanvasState {
    pub(super) fn view_control(&mut self, id: &QaId) -> bool {
        if *id == TOOL_CANVAS_PAN.id() {
            self.viewport.pan = !self.viewport.pan && self.viewport.step > 0;
            self.viewport.drag = None;
        } else if *id == BTN_CANVAS_ZOOM_FIT.id() {
            self.viewport = ViewBox::default();
        } else if *id == BTN_CANVAS_ZOOM_IN.id() || *id == BTN_CANVAS_ZOOM_OUT.id() {
            let centre = (i32::from(self.doc.w) / 2, i32::from(self.doc.h) / 2);
            self.viewport
                .zoom(*id == BTN_CANVAS_ZOOM_IN.id(), centre, &self.doc);
        } else {
            return false;
        }
        self.active_stroke = None;
        true
    }

    pub(super) fn view_controls(&self, v: &mut View, active: &mut String) {
        let view = &self.viewport;
        let enlarged = view.step > 0;
        for (id, label, on, tip) in [
            (
                BTN_CANVAS_ZOOM_IN,
                "+",
                view.step < LAST_STEP,
                "Zoom in, up to 16×. Wheel over the map to follow the pointer.",
            ),
            (BTN_CANVAS_ZOOM_OUT, "-", enlarged, "Zoom out one step."),
            (
                BTN_CANVAS_ZOOM_FIT,
                "Fit",
                enlarged,
                "See the entire map (0).",
            ),
        ] {
            v.put(id, UiNode::new(Role::Button, label).on(on).tip(tip));
        }
        v.put(
            TOOL_CANVAS_PAN,
            UiNode::new(Role::Tool, "Pan")
                .on(enlarged)
                .sel(view.pan)
                .tip("Drag to move the view (H). Choose a painting tool to resume."),
        );
        if view.pan {
            *active = format!(
                "Pan · {}× · {}, {}",
                view.scale(),
                view.origin.0,
                view.origin.1
            );
        } else if enlarged {
            *active = format!("{}× · {active}", view.scale());
        }
    }
}

impl UiModel {
    /// Left, top, width and height in source cells. Every legal map
    /// dimension, including the 432-pixel medium preset, divides by 16.
    pub fn level_view(&self) -> (u16, u16, u16, u16) {
        let c = &self.canvas;
        let v = &c.viewport;
        (
            v.origin.0 as u16,
            v.origin.1 as u16,
            c.doc.w >> v.step,
            c.doc.h >> v.step,
        )
    }

    /// Cursor-centred mouse wheel zoom. Never interrupt a stroke or a modal.
    pub fn zoom_canvas_at(&mut self, x: i32, y: i32, into: bool) {
        let c = &mut self.canvas;
        if self.screen != crate::model::Screen::WorldCanvas
            || !self.modals.is_empty()
            || c.active_stroke.is_some()
            || c.viewport.drag.is_some()
            || !(0..i32::from(c.doc.w)).contains(&x)
            || !(0..i32::from(c.doc.h)).contains(&y)
        {
            return;
        }
        c.viewport.zoom(into, (x, y), &c.doc);
        self.bump_view();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayoutMode, UiAction, shell::HeadlessShell};

    fn click(sh: &mut HeadlessShell, id: FixedId) {
        sh.act(UiAction::Click(id.id()));
    }
    fn board(sh: &mut HeadlessShell, op: CanvasOp) {
        sh.act(UiAction::Canvas {
            id: CANVAS_CANVAS_LEVEL.id(),
            op,
        });
    }

    #[test]
    fn zoom_keeps_the_pointer_on_the_same_cell_and_fits_every_legal_shape() {
        let mut sh = HeadlessShell::stub();
        click(&mut sh, STATION_HUB_WORLDS);
        for (w, h) in [(256, 512), (1024, 256), (512, 288), (768, 432), (1024, 576)] {
            let mut doc = LevelDoc::empty();
            doc.w = w;
            doc.h = h;
            doc.cells = std::sync::Arc::new(vec![0; usize::from(w) * usize::from(h)]);
            sh.model.canvas.doc = doc;
            for p in [(0, 0), (111, 75), (i32::from(w) - 1, i32::from(h) - 1)] {
                for zoom in [2, 4, 8, 16, 16] {
                    sh.model.zoom_canvas_at(p.0, p.1, true);
                    let (l, t, cw, ch) = sh.model.level_view();
                    assert_eq!((cw, ch), (w / zoom, h / zoom));
                    assert!(l + cw <= w && t + ch <= h);
                    assert_eq!(sh.model.canvas.viewport.position(p), p);
                }
                click(&mut sh, BTN_CANVAS_ZOOM_FIT);
                assert_eq!(sh.model.level_view(), (0, 0, w, h));
            }
        }
        assert_eq!(sh.model.canvas_undo_len(), 0);
    }

    #[test]
    fn pan_is_not_a_stroke_and_zoomed_paint_keeps_single_undo() {
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            let mut sh = HeadlessShell::stub();
            sh.model.set_layout(layout);
            click(&mut sh, STATION_HUB_WORLDS);
            if layout == LayoutMode::CompactTouch {
                click(&mut sh, BTN_CANVAS_EDIT);
            }
            let before = sh.model.level_doc().to_bytes();
            assert!(!sh.snapshot().nodes[&TOOL_CANVAS_PAN.id()].enabled);
            click(&mut sh, BTN_CANVAS_ZOOM_IN);
            assert_eq!(sh.model.level_view(), (128, 72, 256, 144));
            click(&mut sh, TOOL_CANVAS_PAN);
            board(&mut sh, CanvasOp::StrokeStart { x: 240, y: 144 });
            for x in 241..=380 {
                board(&mut sh, CanvasOp::StrokeMove { x, y: 144 });
            }
            board(&mut sh, CanvasOp::StrokeEnd { x: 400, y: 192 });
            assert_eq!(sh.model.level_view(), (48, 48, 256, 144));
            assert_eq!(sh.model.level_doc().to_bytes(), before);
            assert_eq!(sh.model.canvas_undo_len(), 0);
            assert!(!sh.model.canvas.dirty);
            click(&mut sh, TOOL_CANVAS_PENCIL);
            board(&mut sh, CanvasOp::StrokeStart { x: 100, y: 80 });
            sh.model.zoom_canvas_at(100, 80, true);
            assert_eq!(sh.model.level_view(), (48, 48, 256, 144));
            board(&mut sh, CanvasOp::StrokeMove { x: 120, y: 80 });
            board(&mut sh, CanvasOp::StrokeEnd { x: 140, y: 80 });
            assert_eq!(sh.model.canvas_undo_len(), 1);
            assert_eq!(sh.model.level_cell(98, 88), 2);
            assert_eq!(sh.model.level_cell(118, 88), 2);
            assert_eq!(sh.model.level_cell(140, 80), 0);
            click(&mut sh, BTN_CANVAS_UNDO);
            assert_eq!(sh.model.level_doc().to_bytes(), before);
            assert_eq!(sh.model.level_view(), (48, 48, 256, 144));
            click(&mut sh, BTN_CANVAS_ZOOM_OUT);
            assert_eq!(sh.model.level_view(), (0, 0, 512, 288));
        }
    }

    #[test]
    fn zoomed_line_uses_world_mirroring_and_a_new_document_always_fits() {
        let mut sh = HeadlessShell::stub();
        click(&mut sh, STATION_HUB_WORLDS);
        click(&mut sh, BTN_CANVAS_ZOOM_IN);
        click(&mut sh, TOOL_CANVAS_PAN);
        board(&mut sh, CanvasOp::DragPath(vec![(0, 0), (511, 287)]));
        assert_eq!(sh.model.level_view(), (0, 0, 256, 144));
        click(&mut sh, TOOL_CANVAS_LINE);
        click(&mut sh, TOGGLE_CANVAS_MIRROR_X);
        board(&mut sh, CanvasOp::DragPath(vec![(60, 160), (100, 160)]));
        assert_eq!(sh.model.level_cell(42, 80), 2);
        assert_eq!(sh.model.level_cell(511 - 42, 80), 2);
        assert_eq!(sh.model.level_cell(255 - 42, 80), 0);
        let old = sh.model.level_doc().clone();
        click(&mut sh, BTN_CANVAS_LIBRARY);
        sh.model.zoom_canvas_at(100, 80, false);
        assert_eq!(sh.model.level_view(), (0, 0, 256, 144));
        click(&mut sh, BTN_CANVAS_LIBRARY_NEW);
        click(&mut sh, BTN_CANVAS_SIZE_MEDIUM);
        click(&mut sh, BTN_CANVAS_SIZE_ACCEPT);
        assert_eq!(sh.model.level_view(), (0, 0, 768, 432));
        click(&mut sh, BTN_CANVAS_ZOOM_IN);
        click(&mut sh, BTN_CANVAS_UNDO);
        assert_eq!(sh.model.level_doc(), &old);
        assert_eq!(sh.model.level_view(), (0, 0, 512, 288));
        click(&mut sh, BTN_CANVAS_REDO);
        assert_eq!(sh.model.level_view(), (0, 0, 768, 432));
    }
}

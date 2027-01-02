//! `screen.world_canvas` (UA §3.6): the level painter. Tools edit the model's blueprint and
//! every stroke leaves as a `UiEffect::Painted`; the validator runs on the blueprint.

mod library;
mod size;
mod touch;
mod viewport;

use super::{DocKind, Modal, NodeExt, UiModel, View, opt};
use crate::docs::{self, LevelDoc};
use crate::ids::{self, QaId};
use crate::{CanvasOp, PaintedCell, Role, UiEffect, UiNode};

#[derive(Clone, Debug)]
struct Assessment {
    from: docs::LevelRevision,
    tables: std::sync::Weak<sim::Tables>,
    failures: Vec<docs::RuleFailure>,
    density: u32,
}

const HISTORY: usize = 30;
const BRUSH_MAX: u8 = 32;
/// Vertical surface-snap search range (canvas px) when placing a Spawn Pedestal (`Q5-4`).
const SPAWN_SNAP_DOWN: u16 = 24;
const SPAWN_SNAP_UP: u16 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasTool {
    Pencil,
    Line,
    Fill,
    Spray,
    Eraser,
    Spawn,
    /// Index into the `stamp.canvas.prefab.<name>` list.
    Stamp(u8),
}

const STAMPS: &[&str] = &[
    "gunpowder_keg",
    "oil_lantern",
    "acid_vat",
    "crystal_chandelier",
    "shroom_cluster",
];

/// Active rubber-band `Line` preview overlay while `Live Physics` runs (`physics == true`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelLinePreview {
    pub start: (i32, i32),
    pub end: (i32, i32),
    pub mat: u8,
    pub brush: u8,
    pub mirror: bool,
}

#[derive(Clone, Debug)]
enum ActiveLevelStroke {
    /// Freehand `Pencil`, `Eraser`, or `Spray` painted continuously per pointer segment.
    Freehand {
        tool: CanvasTool,
        last: (i32, i32),
        seed: u32,
        before: Option<LevelDoc>,
        undo_pushed: bool,
    },
    /// Live rubber-band `Line` preview directly on the blueprint (`physics == false`).
    Line {
        start: (i32, i32),
        last: (i32, i32),
        base_doc: LevelDoc,
        undo_pushed: bool,
    },
    /// Live rubber-band `Line` preview overlay while `Live Physics` runs (`physics == true`).
    PhysicsLine { start: (i32, i32), last: (i32, i32) },
    /// One-shot tool (`Fill`, `Spawn`, `Stamp`) already applied on `StrokeStart`.
    OneShot,
}

/// An import starts a distinct document. Keep the boundary on the
/// transition in *both* directions, even if one side is saved later.
#[derive(Clone, Debug)]
struct HistoryStep {
    doc: LevelDoc,
    changes_document: bool,
}

#[derive(Clone, Debug)]
pub struct CanvasState {
    pub doc: LevelDoc,
    /// A read-only snapshot can be requested several times in a frame.
    /// The cache is for presentation only. Saving always validates anew.
    checked: std::cell::RefCell<Option<std::sync::Arc<Assessment>>>,
    pub tool: CanvasTool,
    /// Active material id.
    pub mat: u8,
    pub brush: u8,
    pub mirror: bool,
    undo: Vec<HistoryStep>,
    redo: Vec<HistoryStep>,
    pub physics: bool,
    /// The authored blueprint from before the physics test, while one ran.
    pub(super) pre_test: Option<LevelDoc>,
    /// The validator breakdown is expanded (after a blocked save).
    expanded: bool,
    dirty: bool,
    /// Slot in the saved maps, once saved.
    saved_slot: Option<usize>,
    /// Hold the exact content the player saw when choosing a replacement.
    /// A changed target needs a new choice, even if its name is the same.
    replacement: Option<(usize, LevelDoc)>,
    library: library::Selection,
    sizing: Option<size::Draft>,
    pane: Option<touch::Pane>,
    viewport: viewport::ViewBox,
    strokes: u32,
    pub(super) readout: Option<String>,
    active_stroke: Option<ActiveLevelStroke>,
}

impl CanvasState {
    fn restore_step(&mut self, mut step: HistoryStep) -> HistoryStep {
        std::mem::swap(&mut self.doc, &mut step.doc);
        if step.changes_document {
            self.viewport = Default::default();
            self.saved_slot = None;
            self.replacement = None;
        }
        self.readout = None;
        self.dirty = true;
        step
    }

    pub fn new() -> CanvasState {
        CanvasState {
            doc: LevelDoc::empty(),
            checked: Default::default(),
            tool: CanvasTool::Pencil,
            mat: 2,
            brush: 4,
            mirror: false,
            undo: Vec::new(),
            redo: Vec::new(),
            physics: false,
            pre_test: None,
            expanded: false,
            dirty: false,
            saved_slot: None,
            replacement: None,
            library: Default::default(),
            sizing: None,
            pane: None,
            viewport: Default::default(),
            strokes: 0,
            readout: None,
            active_stroke: None,
        }
    }
}

impl Default for CanvasState {
    fn default() -> Self {
        CanvasState::new()
    }
}

fn line(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let (mut x, mut y) = a;
    let dx = (b.0 - a.0).abs();
    let dy = -(b.1 - a.1).abs();
    let sx = if a.0 < b.0 { 1 } else { -1 };
    let sy = if a.1 < b.1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut out = Vec::new();
    // Bounded: at most max(|dx|, |dy|) + 1 points.
    for _ in 0..=dx.max(-dy) {
        out.push((x, y));
        if (x, y) == b {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    out
}

impl UiModel {
    pub(super) fn canvas_options(&self, id: &QaId) -> Option<Vec<(String, bool)>> {
        let s = |v: &[&str]| v.iter().map(|o| ((*o).to_owned(), true)).collect();
        Some(match id.as_str() {
            "select.canvas.theme" => s(docs::THEMES),
            "select.canvas.gravity" => s(docs::GRAVITIES),
            "select.canvas.wind" => s(docs::WINDS),
            "slider.canvas.brush_size" => (1..=BRUSH_MAX).map(|n| (n.to_string(), true)).collect(),
            _ => return None,
        })
    }

    pub(super) fn canvas_select(&mut self, id: &QaId, option: &str) -> Vec<UiEffect> {
        let pos = |v: &[&str]| v.iter().position(|o| *o == option).unwrap_or(0) as u8;
        let c = &mut self.canvas;
        match id.as_str() {
            "select.canvas.theme" => c.doc.theme = pos(docs::THEMES),
            "select.canvas.gravity" => c.doc.gravity = pos(docs::GRAVITIES),
            "select.canvas.wind" => c.doc.wind = pos(docs::WINDS),
            "slider.canvas.brush_size" => {
                c.brush = option.parse::<u8>().unwrap_or(1).clamp(1, BRUSH_MAX);
                return Vec::new();
            }
            _ => return Vec::new(),
        }
        c.dirty = true;
        Vec::new()
    }

    pub(super) fn canvas_key(&self, key: &str) -> Option<QaId> {
        Some(
            match key {
                "Equal" | "NumpadAdd" => ids::BTN_CANVAS_ZOOM_IN,
                "Minus" | "NumpadSubtract" => ids::BTN_CANVAS_ZOOM_OUT,
                "Digit0" => ids::BTN_CANVAS_ZOOM_FIT,
                "KeyH" => ids::TOOL_CANVAS_PAN,
                "KeyB" => ids::TOOL_CANVAS_PENCIL,
                "KeyL" => ids::TOOL_CANVAS_LINE,
                "KeyG" => ids::TOOL_CANVAS_FILL,
                "KeyS" => ids::TOOL_CANVAS_SPRAY,
                "KeyE" => ids::TOOL_CANVAS_ERASER,
                "KeyV" => ids::TOOL_CANVAS_SPAWN,
                "KeyX" => ids::TOGGLE_CANVAS_MIRROR_X,
                "Space" => ids::BTN_CANVAS_TEST_PHYSICS,
                "Ctrl+KeyZ" => ids::BTN_CANVAS_UNDO,
                "Ctrl+KeyY" => ids::BTN_CANVAS_REDO,
                "Shift+KeyR" => ids::BTN_CANVAS_RESET_BLUEPRINT,
                "Ctrl+KeyS" => ids::BTN_CANVAS_SAVE,
                _ => return None,
            }
            .id(),
        )
    }

    /// `[` / `]` brush size keys.
    pub(super) fn canvas_bracket(&mut self, grow: bool) {
        let b = &mut self.canvas.brush;
        *b = if grow {
            (*b + 1).min(BRUSH_MAX)
        } else {
            b.saturating_sub(1).max(1)
        };
    }

    pub(super) fn canvas_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        let c = &mut self.canvas;
        if c.view_control(id) {
            return Vec::new();
        }
        if s.starts_with("tool.canvas.")
            || s.starts_with("palette.canvas.mat.")
            || s.starts_with("stamp.canvas.prefab.")
        {
            c.viewport.resume_paint();
        }
        if let Some(pane) = touch::Pane::for_id(s) {
            c.pane = Some(pane);
            c.expanded = false;
            c.active_stroke = None;
            return Vec::new();
        }
        if let Some(m) = s
            .strip_prefix("palette.canvas.mat.")
            .and_then(|m| m.parse::<u8>().ok())
        {
            c.mat = m;
            if matches!(
                c.tool,
                CanvasTool::Eraser | CanvasTool::Spawn | CanvasTool::Stamp(_)
            ) {
                c.tool = CanvasTool::Pencil;
            }
            return Vec::new();
        }
        if let Some(name) = s.strip_prefix("stamp.canvas.prefab.") {
            if let Some(i) = STAMPS.iter().position(|x| *x == name) {
                c.tool = CanvasTool::Stamp(i as u8);
            }
            return Vec::new();
        }
        match s {
            "tool.canvas.pencil" => {
                c.active_stroke = None;
                c.tool = CanvasTool::Pencil;
            }
            "tool.canvas.line" => {
                c.active_stroke = None;
                c.tool = CanvasTool::Line;
            }
            "tool.canvas.fill" => {
                c.active_stroke = None;
                c.tool = CanvasTool::Fill;
            }
            "tool.canvas.spray" => {
                c.active_stroke = None;
                c.tool = CanvasTool::Spray;
            }
            "tool.canvas.eraser" => {
                c.active_stroke = None;
                c.tool = CanvasTool::Eraser;
            }
            "tool.canvas.spawn" => {
                c.active_stroke = None;
                c.tool = CanvasTool::Spawn;
            }
            "toggle.canvas.mirror_x" => c.mirror = !c.mirror,
            "btn.canvas.undo" => {
                c.active_stroke = None;
                if let Some(prev) = c.undo.pop() {
                    let inverse = c.restore_step(prev);
                    c.redo.push(inverse);
                }
            }
            "btn.canvas.redo" => {
                c.active_stroke = None;
                if let Some(next) = c.redo.pop() {
                    let inverse = c.restore_step(next);
                    c.undo.push(inverse);
                }
            }
            "btn.canvas.test_physics" => {
                c.active_stroke = None;
                c.physics = !c.physics;
                if c.physics {
                    if c.pre_test.is_none() {
                        c.pre_test = Some(c.doc.clone());
                    }
                } else {
                    if let Some(doc) = c.pre_test.take() {
                        c.doc = doc;
                    }
                    c.readout = None;
                }
                return vec![UiEffect::LevelPhysics { running: c.physics }];
            }
            "btn.canvas.reset_blueprint" => {
                c.active_stroke = None;
                let mut out = Vec::new();
                if c.physics {
                    c.physics = false;
                    out.push(UiEffect::LevelPhysics { running: false });
                }
                if let Some(doc) = c.pre_test.take() {
                    c.doc = doc;
                }
                c.readout = None;
                return out;
            }
            "badge.canvas.validator" => c.expanded = !c.expanded,
            "btn.canvas.library" => {
                c.library = Default::default();
                self.open(Modal::CanvasLibrary);
            }
            "btn.canvas.save" => return self.canvas_save(),
            "btn.canvas.export" => {
                let doc = c.pre_test.as_ref().unwrap_or(&c.doc);
                if let Ok(code) = doc.to_level_data().to_share_code() {
                    self.open_share(code);
                } else {
                    self.toast(
                        ids::TOAST_PROFILE_NOTICE,
                        "This map cannot be exported. Your draft is unchanged.",
                    );
                }
            }
            "btn.canvas.import" => self.open_import(DocKind::Level),
            "btn.canvas.exit" => {
                if c.dirty {
                    self.open(Modal::ConfirmDiscard);
                } else {
                    return self.canvas_discard_and_leave();
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn canvas_discard_and_leave(&mut self) -> Vec<UiEffect> {
        let mut out = self.canvas_discard();
        out.extend(self.leave_editor());
        out
    }

    /// Closes the editor document (UI-6): physics off, history dropped.
    pub(super) fn canvas_discard(&mut self) -> Vec<UiEffect> {
        let running = self.canvas.physics;
        self.canvas = super::CanvasState::new();
        if running {
            vec![UiEffect::LevelPhysics { running: false }]
        } else {
            Vec::new()
        }
    }

    fn canvas_save(&mut self) -> Vec<UiEffect> {
        self.canvas_save_to(self.canvas.saved_slot)
    }

    fn canvas_save_to(&mut self, destination: Option<usize>) -> Vec<UiEffect> {
        let c = &mut self.canvas;
        let mut doc = c.pre_test.clone().unwrap_or_else(|| c.doc.clone());
        doc.name = if doc.name.trim().is_empty() {
            "Untitled Map".into()
        } else {
            doc.name.trim().to_owned()
        };
        // Do this before binding a slot. A map which only passes the
        // terrain/spawn rules can still fail to enter the profile.
        if !doc.editable(&self.cat.tables) || doc.to_level_blob().is_none() {
            self.toast(
                ids::TOAST_PROFILE_NOTICE,
                "Unsupported map. No saved map was changed.",
            );
            return Vec::new();
        }
        let fails = doc.validate_tables(&self.cat.tables);
        if let Some(first) = fails.first() {
            c.expanded = true;
            if let Some(id) = ids::ERR_CANVAS_RULE.named(first.rule) {
                self.reject_derived(id);
            }
            return Vec::new();
        }
        let slot = match destination {
            Some(s) if s < self.maps.len() => {
                if doc.name == "Untitled Map" {
                    doc.name = self.maps[s].name.clone();
                }
                self.maps[s] = doc.clone();
                s
            }
            _ => {
                if self.maps.len() >= 8 {
                    c.replacement = None;
                    self.open(Modal::CanvasReplace);
                    return Vec::new();
                }
                if doc.name == "Untitled Map" {
                    doc.name = format!("Custom Map {}", self.maps.len() + 1);
                }
                self.maps.push(doc.clone());
                self.maps.len() - 1
            }
        };
        c.doc.name = doc.name.clone();
        if let Some(pre) = &mut c.pre_test {
            pre.name = doc.name.clone();
        }
        c.saved_slot = Some(slot);
        c.dirty = false;
        c.expanded = false;
        self.preferred_map = Some(slot);
        vec![UiEffect::Storage(crate::StorageOp::Save {
            key: format!("{}{slot}", super::keys::MAP_PREFIX),
            bytes: doc.to_bytes(),
        })]
    }

    pub(super) fn view_canvas_replace(&self, v: &mut View) {
        for (slot, doc) in self.maps.iter().take(8).enumerate() {
            v.fam(
                ids::BTN_CANVAS_REPLACE_SLOT,
                slot,
                UiNode::new(Role::Button, format!("Map {}", slot + 1))
                    .val(doc.name.clone())
                    .sel(
                        self.canvas
                            .replacement
                            .as_ref()
                            .is_some_and(|(s, d)| *s == slot && d == doc),
                    ),
            );
        }
        let choice = self
            .canvas
            .replacement
            .as_ref()
            .filter(|(slot, doc)| self.maps.get(*slot) == Some(doc));
        let label = choice.map_or_else(
            || "Replace map".into(),
            |(slot, _)| format!("Replace map {}", slot + 1),
        );
        v.put(
            ids::BTN_CANVAS_REPLACE_CONFIRM,
            UiNode::new(Role::Button, label)
                .on(choice.is_some())
                .tip("Save the current blueprint over the selected map. This cannot be undone."),
        );
        v.put(
            ids::BTN_CANVAS_REPLACE_CANCEL,
            UiNode::new(Role::Button, "Keep editing")
                .tip("Go back without replacing a map. Export to keep a separate copy."),
        );
    }

    pub(super) fn canvas_replace_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        if let Some(n) = id
            .as_str()
            .strip_prefix("btn.canvas.replace.slot.")
            .and_then(|s| s.parse::<usize>().ok())
        {
            self.canvas.replacement = self.maps.get(n).map(|doc| (n, doc.clone()));
        } else if *id == ids::BTN_CANVAS_REPLACE_CANCEL.id() {
            self.canvas.replacement = None;
            self.close(Modal::CanvasReplace);
        } else if *id == ids::BTN_CANVAS_REPLACE_CONFIRM.id()
            && let Some((n, old)) = self.canvas.replacement.take()
            && self.maps.get(n) == Some(&old)
        {
            self.close(Modal::CanvasReplace);
            return self.canvas_save_to(Some(n));
        }
        Vec::new()
    }

    pub(super) fn canvas_import(&mut self, text: &str) -> bool {
        let Some(doc) = LevelDoc::from_map_code(text, &self.cat.tables) else {
            return false;
        };
        let c = &mut self.canvas;
        c.active_stroke = None;
        if let Some(orig) = c.pre_test.take() {
            c.doc = orig;
        }
        c.physics = false;
        c.readout = None;
        c.viewport = Default::default();
        // An import is a new map even when the previous document has
        // already been saved. It has no authority to replace that slot.
        c.saved_slot = None;
        c.replacement = None;
        let before = std::mem::replace(&mut c.doc, doc);
        self.remember_step(HistoryStep {
            doc: before,
            changes_document: true,
        });
        true
    }

    /// Active rubber-band `Line` preview overlay while `Live Physics` runs (`physics == true`).
    pub fn level_line_preview(&self) -> Option<LevelLinePreview> {
        if !self.canvas.physics {
            return None;
        }
        match self.canvas.active_stroke {
            Some(ActiveLevelStroke::PhysicsLine { start, last }) => Some(LevelLinePreview {
                start,
                end: last,
                mat: self.canvas.mat,
                brush: self.canvas.brush,
                mirror: self.canvas.mirror,
            }),
            _ => None,
        }
    }

    /// Rasterizes the active `Live Physics` rubber-band `Line` preview into `(mat, cells)` using
    /// the exact same brush radius and mirror geometry as committed strokes.
    pub fn level_line_preview_cells(&self) -> Option<(u8, Vec<(u16, u16)>)> {
        let preview = self.level_line_preview()?;
        let (w, h) = (self.canvas.doc.w, self.canvas.doc.h);
        let wi = i32::from(w);
        let r = i32::from(preview.brush) / 2;
        let path = line(preview.start, preview.end);
        let mut out = Vec::new();
        for &(px, py) in &path {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx * dx + dy * dy > r * r + r {
                        continue;
                    }
                    let (x, y) = (px + dx, py + dy);
                    if let (Ok(ux), Ok(uy)) = (u16::try_from(x), u16::try_from(y))
                        && ux < w
                        && uy < h
                    {
                        out.push((ux, uy));
                    }
                    if preview.mirror {
                        let mx = wi - 1 - x;
                        if let (Ok(ux), Ok(uy)) = (u16::try_from(mx), u16::try_from(y))
                            && ux < w
                            && uy < h
                        {
                            out.push((ux, uy));
                        }
                    }
                }
            }
        }
        Some((preview.mat, out))
    }

    /// Number of undo snapshots currently stored on the World Canvas stack.
    pub fn canvas_undo_len(&self) -> usize {
        self.canvas.undo.len()
    }

    fn push_canvas_undo(&mut self, before: LevelDoc) {
        self.remember_step(HistoryStep {
            doc: before,
            changes_document: false,
        });
    }

    fn remember_step(&mut self, step: HistoryStep) {
        let c = &mut self.canvas;
        c.undo.push(step);
        if c.undo.len() > HISTORY {
            c.undo.remove(0);
        }
        c.redo.clear();
        c.dirty = true;
        c.readout = None;
    }

    pub(super) fn level_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        let Some(op) = self.canvas.viewport.project(op, &self.canvas.doc) else {
            return Vec::new();
        };
        match op {
            CanvasOp::StrokeStart { x, y } => return self.level_stroke_start(x, y),
            CanvasOp::StrokeMove { x, y } => return self.level_stroke_move(x, y),
            CanvasOp::StrokeEnd { x, y } => return self.level_stroke_end(x, y),
            _ => {}
        }
        self.canvas.active_stroke = None;
        let pts = match op {
            CanvasOp::Paint { x, y } | CanvasOp::ClickAt { x, y } => vec![(x, y)],
            CanvasOp::DragPath(p) => p.into_iter().take(4096).collect(),
            CanvasOp::StrokeStart { .. }
            | CanvasOp::StrokeMove { .. }
            | CanvasOp::StrokeEnd { .. } => unreachable!(),
        };
        let Some(&last) = pts.last() else {
            return Vec::new();
        };
        let before = self.canvas.doc.clone();
        let mut changed: Vec<PaintedCell> = Vec::new();
        let c = &mut self.canvas;
        c.strokes = c.strokes.wrapping_add(1);
        let w = i32::from(c.doc.w);
        let mirror = move |x: i32| w - 1 - x;
        let mut spawns_changed = false;
        match c.tool {
            CanvasTool::Fill => {
                let mut targets = vec![last];
                if c.mirror {
                    targets.push((mirror(last.0), last.1));
                }
                for (x, y) in targets {
                    flood(&mut c.doc, x, y, c.mat, &mut changed);
                }
            }
            CanvasTool::Spawn => {
                let mut targets = vec![last];
                if c.mirror && mirror(last.0) != last.0 {
                    targets.push((mirror(last.0), last.1));
                }
                let tables = &self.cat.tables;
                for (x, y) in targets {
                    let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
                        continue;
                    };
                    if x >= c.doc.w || y >= c.doc.h {
                        continue;
                    }
                    // Click an existing pedestal (within 4 px) to delete it.
                    if let Some(i) = c
                        .doc
                        .spawns
                        .iter()
                        .position(|&(sx, sy)| sx.abs_diff(x) <= 4 && sy.abs_diff(y) <= 4)
                    {
                        c.doc.spawns.remove(i);
                        spawns_changed = true;
                        continue;
                    }
                    // Smart vertical surface snap (Q5-4): snap clicks near a terrain surface onto
                    // the top of safe footing rather than requiring a 1 px sweet spot.
                    let snapped_y = snap_spawn_y(&c.doc, x, y, tables);
                    if let Some(i) =
                        c.doc.spawns.iter().position(|&(sx, sy)| {
                            sx.abs_diff(x) <= 4 && sy.abs_diff(snapped_y) <= 4
                        })
                    {
                        c.doc.spawns.remove(i);
                        spawns_changed = true;
                    } else if c.doc.spawns.len() < 6 {
                        c.doc.spawns.push((x, snapped_y));
                        spawns_changed = true;
                    }
                }
            }
            CanvasTool::Stamp(i) => {
                let shape = stamp_shape(i);
                let mut targets = vec![last];
                if c.mirror {
                    targets.push((mirror(last.0), last.1));
                }
                for (x, y) in targets {
                    for &(dx, dy, mat_name) in &shape {
                        let mat = self.cat.mat(mat_name).map_or(c.mat, |m| m.0);
                        put(&mut c.doc, x + dx, y + dy, mat, &mut changed);
                    }
                }
            }
            tool => {
                let path: Vec<(i32, i32)> = if tool == CanvasTool::Line {
                    line(pts[0], last)
                } else {
                    pts.windows(2)
                        .flat_map(|w| line(w[0], w[1]))
                        .chain(std::iter::once(pts[0]))
                        .collect()
                };
                paint_brush_points(
                    &mut c.doc,
                    tool,
                    c.mat,
                    c.brush,
                    c.mirror,
                    c.strokes,
                    &path,
                    &mut changed,
                );
            }
        }
        if changed.is_empty() && !spawns_changed {
            return Vec::new();
        }
        if !self.canvas.physics {
            self.push_canvas_undo(before);
        }
        vec![UiEffect::Painted {
            canvas: ids::CANVAS_CANVAS_LEVEL.id(),
            cells: changed,
        }]
    }

    fn level_stroke_start(&mut self, x: i32, y: i32) -> Vec<UiEffect> {
        self.canvas.active_stroke = None;
        let tool = self.canvas.tool;
        match tool {
            CanvasTool::Fill | CanvasTool::Spawn | CanvasTool::Stamp(_) => {
                let eff = self.level_op(CanvasOp::ClickAt { x, y });
                self.canvas.active_stroke = Some(ActiveLevelStroke::OneShot);
                eff
            }
            CanvasTool::Line => {
                if self.canvas.physics {
                    self.canvas.active_stroke = Some(ActiveLevelStroke::PhysicsLine {
                        start: (x, y),
                        last: (x, y),
                    });
                    return Vec::new();
                }
                let base_doc = self.canvas.doc.clone();
                let mut changed = Vec::new();
                let c = &mut self.canvas;
                c.strokes = c.strokes.wrapping_add(1);
                let path = line((x, y), (x, y));
                paint_brush_points(
                    &mut c.doc,
                    CanvasTool::Line,
                    c.mat,
                    c.brush,
                    c.mirror,
                    c.strokes,
                    &path,
                    &mut changed,
                );
                let undo_pushed = !changed.is_empty();
                if undo_pushed {
                    self.push_canvas_undo(base_doc.clone());
                }
                self.canvas.active_stroke = Some(ActiveLevelStroke::Line {
                    start: (x, y),
                    last: (x, y),
                    base_doc,
                    undo_pushed,
                });
                if changed.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_CANVAS_LEVEL.id(),
                        cells: changed,
                    }]
                }
            }
            CanvasTool::Pencil | CanvasTool::Eraser | CanvasTool::Spray => {
                let before = (!self.canvas.physics).then(|| self.canvas.doc.clone());
                let mut changed = Vec::new();
                let c = &mut self.canvas;
                c.strokes = c.strokes.wrapping_add(1);
                let seed = c.strokes;
                paint_brush_points(
                    &mut c.doc,
                    tool,
                    c.mat,
                    c.brush,
                    c.mirror,
                    seed,
                    &[(x, y)],
                    &mut changed,
                );
                let mut undo_pushed = false;
                let mut saved_before = before;
                if !changed.is_empty()
                    && !self.canvas.physics
                    && let Some(b) = saved_before.take()
                {
                    self.push_canvas_undo(b);
                    undo_pushed = true;
                }
                self.canvas.active_stroke = Some(ActiveLevelStroke::Freehand {
                    tool,
                    last: (x, y),
                    seed,
                    before: saved_before,
                    undo_pushed,
                });
                if changed.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_CANVAS_LEVEL.id(),
                        cells: changed,
                    }]
                }
            }
        }
    }

    fn level_stroke_move(&mut self, x: i32, y: i32) -> Vec<UiEffect> {
        let Some(stroke) = self.canvas.active_stroke.take() else {
            return self.level_stroke_start(x, y);
        };
        match stroke {
            ActiveLevelStroke::OneShot => {
                self.canvas.active_stroke = Some(ActiveLevelStroke::OneShot);
                Vec::new()
            }
            ActiveLevelStroke::PhysicsLine { start, .. } => {
                self.canvas.active_stroke = Some(ActiveLevelStroke::PhysicsLine {
                    start,
                    last: (x, y),
                });
                Vec::new()
            }
            ActiveLevelStroke::Line {
                start,
                last,
                base_doc,
                mut undo_pushed,
            } => {
                if (x, y) == last {
                    self.canvas.active_stroke = Some(ActiveLevelStroke::Line {
                        start,
                        last,
                        base_doc,
                        undo_pushed,
                    });
                    return Vec::new();
                }
                self.canvas.doc = base_doc.clone();
                let mut changed = Vec::new();
                let c = &mut self.canvas;
                let path = line(start, (x, y));
                paint_brush_points(
                    &mut c.doc,
                    CanvasTool::Line,
                    c.mat,
                    c.brush,
                    c.mirror,
                    c.strokes,
                    &path,
                    &mut changed,
                );
                if !changed.is_empty() && !undo_pushed && !self.canvas.physics {
                    self.push_canvas_undo(base_doc.clone());
                    undo_pushed = true;
                }
                self.canvas.active_stroke = Some(ActiveLevelStroke::Line {
                    start,
                    last: (x, y),
                    base_doc,
                    undo_pushed,
                });
                if changed.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_CANVAS_LEVEL.id(),
                        cells: changed,
                    }]
                }
            }
            ActiveLevelStroke::Freehand {
                tool,
                last,
                seed,
                mut before,
                mut undo_pushed,
            } => {
                if (x, y) == last {
                    self.canvas.active_stroke = Some(ActiveLevelStroke::Freehand {
                        tool,
                        last,
                        seed,
                        before,
                        undo_pushed,
                    });
                    return Vec::new();
                }
                let path = line(last, (x, y));
                let mut changed = Vec::new();
                let c = &mut self.canvas;
                paint_brush_points(
                    &mut c.doc,
                    tool,
                    c.mat,
                    c.brush,
                    c.mirror,
                    seed,
                    &path,
                    &mut changed,
                );
                if !changed.is_empty()
                    && !undo_pushed
                    && !self.canvas.physics
                    && let Some(b) = before.take()
                {
                    self.push_canvas_undo(b);
                    undo_pushed = true;
                }
                self.canvas.active_stroke = Some(ActiveLevelStroke::Freehand {
                    tool,
                    last: (x, y),
                    seed,
                    before,
                    undo_pushed,
                });
                if changed.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_CANVAS_LEVEL.id(),
                        cells: changed,
                    }]
                }
            }
        }
    }

    fn level_stroke_end(&mut self, x: i32, y: i32) -> Vec<UiEffect> {
        let Some(stroke) = self.canvas.active_stroke.take() else {
            return Vec::new();
        };
        match stroke {
            ActiveLevelStroke::OneShot => Vec::new(),
            ActiveLevelStroke::PhysicsLine { start, .. } => {
                let mut changed = Vec::new();
                let c = &mut self.canvas;
                c.strokes = c.strokes.wrapping_add(1);
                let path = line(start, (x, y));
                paint_brush_points(
                    &mut c.doc,
                    CanvasTool::Line,
                    c.mat,
                    c.brush,
                    c.mirror,
                    c.strokes,
                    &path,
                    &mut changed,
                );
                if changed.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_CANVAS_LEVEL.id(),
                        cells: changed,
                    }]
                }
            }
            ActiveLevelStroke::Line {
                start,
                last,
                base_doc,
                mut undo_pushed,
            } => {
                let mut changed = Vec::new();
                if (x, y) != last {
                    self.canvas.doc = base_doc.clone();
                    let c = &mut self.canvas;
                    let path = line(start, (x, y));
                    paint_brush_points(
                        &mut c.doc,
                        CanvasTool::Line,
                        c.mat,
                        c.brush,
                        c.mirror,
                        c.strokes,
                        &path,
                        &mut changed,
                    );
                    if !changed.is_empty() && !undo_pushed && !self.canvas.physics {
                        self.push_canvas_undo(base_doc.clone());
                        undo_pushed = true;
                    }
                }
                if undo_pushed && self.canvas.doc.cells == base_doc.cells {
                    self.canvas.undo.pop();
                }
                if changed.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_CANVAS_LEVEL.id(),
                        cells: changed,
                    }]
                }
            }
            ActiveLevelStroke::Freehand {
                tool,
                last,
                seed,
                mut before,
                undo_pushed,
            } => {
                if (x, y) == last {
                    return Vec::new();
                }
                let path = line(last, (x, y));
                let mut changed = Vec::new();
                let c = &mut self.canvas;
                paint_brush_points(
                    &mut c.doc,
                    tool,
                    c.mat,
                    c.brush,
                    c.mirror,
                    seed,
                    &path,
                    &mut changed,
                );
                if !changed.is_empty()
                    && !undo_pushed
                    && !self.canvas.physics
                    && let Some(b) = before.take()
                {
                    self.push_canvas_undo(b);
                }
                if changed.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_CANVAS_LEVEL.id(),
                        cells: changed,
                    }]
                }
            }
        }
    }

    fn canvas_assessment(&self) -> std::sync::Arc<Assessment> {
        use std::sync::Arc;
        let doc = self.canvas.pre_test.as_ref().unwrap_or(&self.canvas.doc);
        let tables = &self.cat.tables;
        if let Some(cached) = self.canvas.checked.borrow().as_ref()
            && cached.tables.as_ptr() == Arc::as_ptr(tables)
            && cached.from.matches(doc)
        {
            return Arc::clone(cached);
        }
        let result = Arc::new(Assessment {
            from: doc.revision(),
            tables: Arc::downgrade(tables),
            failures: doc.validate_tables(tables),
            density: doc.density_pct_tables(tables),
        });
        self.canvas.checked.replace(Some(Arc::clone(&result)));
        result
    }

    /// Nobody has painted, changed, opened or tried to save anything yet.
    fn canvas_untouched(&self) -> bool {
        let c = &self.canvas;
        false && !c.dirty && !c.expanded && c.saved_slot.is_none() && c.active_stroke.is_none()
    }

    pub(super) fn canvas_errors(&self, v: &mut View) {
        // An empty page is no mistake. The line at the top already says what a map needs.
        if self.canvas_untouched() {
            return;
        }
        for f in &self.canvas_assessment().failures {
            if let Some(id) = ids::ERR_CANVAS_RULE.named(f.rule) {
                v.error(id, &f.message);
            }
        }
    }

    pub(super) fn view_canvas(&self, v: &mut View) {
        let c = &self.canvas;
        if self.layout == crate::LayoutMode::CompactTouch && c.pane.is_none() {
            self.view_canvas_entry(v);
            return;
        }
        v.put(
            ids::BTN_CANVAS_LIBRARY,
            UiNode::new(Role::Button, "Maps")
                .tip("Open a saved map, or try a copy of a starter arena."),
        );
        v.put(
            ids::INPUT_CANVAS_NAME,
            UiNode::new(Role::TextInput, "Map name")
                .val(c.doc.name.clone())
                .on(!c.physics)
                .tip("Map names travel with exports and are visible when hosting."),
        );
        let tools = [
            (
                ids::TOOL_CANVAS_PENCIL,
                CanvasTool::Pencil,
                "Pencil",
                "Freehand paint the selected material (B).",
            ),
            (
                ids::TOOL_CANVAS_LINE,
                CanvasTool::Line,
                "Line",
                "Draw straight terrain ledges and bridges (L).",
            ),
            (
                ids::TOOL_CANVAS_FILL,
                CanvasTool::Fill,
                "Fill",
                "Flood-fill a connected region with the selected material (G).",
            ),
            (
                ids::TOOL_CANVAS_SPRAY,
                CanvasTool::Spray,
                "Spray",
                "Scatter textured powder, foliage, or debris (S).",
            ),
            (
                ids::TOOL_CANVAS_ERASER,
                CanvasTool::Eraser,
                "Eraser",
                "Carve open Air through painted terrain (E).",
            ),
            (
                ids::TOOL_CANVAS_SPAWN,
                CanvasTool::Spawn,
                "Spawn Pedestal",
                "Place or remove Artificer spawn pedestals (V). Needs 2–6 on solid footing.",
            ),
        ];
        let mut active = String::new();
        for (id, t, label, tip) in tools {
            if c.tool == t {
                active = match t {
                    CanvasTool::Eraser => "Eraser · Air".into(),
                    CanvasTool::Spawn if c.physics => "Spawn · Preview only".into(),
                    CanvasTool::Spawn if !self.level_spawn_hints().is_empty() => {
                        "Spawn · Try the cyan markers".into()
                    }
                    CanvasTool::Spawn => "Spawn · Use flat ground with headroom".into(),
                    _ => {
                        let mat = self
                            .cat
                            .tables
                            .mat(sim::MatId(c.mat))
                            .map_or("?", |p| crate::keywords::material_display(&p.name));
                        format!("{label} · {mat}")
                    }
                };
            }
            v.put(
                id,
                UiNode::new(Role::Tool, label)
                    .sel(c.tool == t && !c.viewport.pan)
                    .tip(tip),
            );
        }
        v.put(
            ids::SLIDER_CANVAS_BRUSH_SIZE,
            UiNode::new(Role::Slider, "Brush Size")
                .val(c.brush.to_string())
                .tip("Adjust stroke radius ([ / ] keys)."),
        );
        v.put(
            ids::TOGGLE_CANVAS_MIRROR_X,
            UiNode::new(Role::Toggle, "Mirror X")
                .sel(c.mirror)
                .tip("Mirror strokes horizontally across the arena center (X)."),
        );
        let n = self.cat.material_count().min(28);
        for m in 1..n {
            let props = self.cat.tables.mat(sim::MatId(m));
            let name = props.map_or(String::new(), |p| {
                crate::keywords::material_display(&p.name).to_owned()
            });
            let mut swatch = UiNode::new(Role::Swatch, name).sel(c.mat == m);
            if let Some(p) = props {
                swatch.tooltip = Some(material_tooltip(p));
            }
            v.fam(ids::PALETTE_CANVAS_MAT, usize::from(m), swatch);
        }
        for (i, name) in STAMPS.iter().enumerate() {
            let title = crate::human_id(name);
            if c.tool == CanvasTool::Stamp(i as u8) {
                active = format!("Stamp · {title}");
            }
            let tip = match *name {
                "gunpowder_keg" => "Stamp a wooden keg packed with explosive Gunpowder.",
                "oil_lantern" => "Stamp a metal lantern filled with flammable Oil.",
                "acid_vat" => "Stamp a metal vat brimming with corrosive Acid.",
                "crystal_chandelier" => "Stamp a hanging fragile Ice/Crystal chandelier.",
                "shroom_cluster" => "Stamp a cluster of sticky Slime/Shroom terrain.",
                _ => "Stamp a prebuilt terrain hazard onto the arena.",
            };
            v.named(
                ids::STAMP_CANVAS_PREFAB,
                name,
                UiNode::new(Role::Tool, title)
                    .sel(c.tool == CanvasTool::Stamp(i as u8) && !c.viewport.pan)
                    .tip(tip),
            );
        }
        v.put(
            ids::BTN_CANVAS_UNDO,
            UiNode::new(Role::Button, "Undo").on(!c.undo.is_empty()),
        );
        v.put(
            ids::BTN_CANVAS_REDO,
            UiNode::new(Role::Button, "Redo").on(!c.redo.is_empty()),
        );
        v.put(
            ids::BTN_CANVAS_TEST_PHYSICS,
            UiNode::new(Role::Toggle, "Live Physics")
                .sel(c.physics)
                .val(if c.physics { "running" } else { "paused" })
                .tip("Preview falling-sand physics and reactions live (Space)."),
        );
        v.put(
            ids::BTN_CANVAS_RESET_BLUEPRINT,
            UiNode::new(Role::Button, "Reset Blueprint").on(c.pre_test.is_some()),
        );
        let report = self.canvas_assessment();
        let fails = &report.failures;
        let status = validator_status(fails);
        v.put(
            ids::BADGE_CANVAS_VALIDATOR,
            UiNode::new(Role::Badge, "Validator")
                .sel(c.expanded)
                .val(status)
                .err(
                    (!fails.is_empty() && !self.canvas_untouched())
                        .then(|| "map invalid".to_owned()),
                )
                .tip("Checks spawn count, headroom, safe footing, and 12–72% terrain density."),
        );
        self.canvas_errors(v);
        v.put(
            ids::SELECT_CANVAS_THEME,
            UiNode::new(Role::Select, "Theme").val(opt(docs::THEMES, c.doc.theme)),
        );
        v.put(
            ids::SELECT_CANVAS_GRAVITY,
            UiNode::new(Role::Select, "Gravity").val(opt(docs::GRAVITIES, c.doc.gravity)),
        );
        v.put(
            ids::SELECT_CANVAS_WIND,
            UiNode::new(Role::Select, "Wind").val(opt(docs::WINDS, c.doc.wind)),
        );
        v.put(
            ids::BTN_CANVAS_SAVE,
            UiNode::new(
                Role::Button,
                c.saved_slot
                    .map_or_else(|| "Save".into(), |slot| format!("Save map {}", slot + 1)),
            ),
        );
        v.put(ids::BTN_CANVAS_EXPORT, UiNode::new(Role::Button, "Export"));
        v.put(ids::BTN_CANVAS_IMPORT, UiNode::new(Role::Button, "Import"));
        v.put(ids::BTN_CANVAS_EXIT, UiNode::new(Role::Button, "Exit"));
        c.view_controls(v, &mut active);
        let readout = c.readout.clone().unwrap_or_else(|| {
            format!(
                "density {}% · spawns {}",
                report.density,
                c.doc.spawns.len()
            )
        });
        v.put(
            ids::CANVAS_CANVAS_LEVEL,
            UiNode::new(Role::Canvas, format!("Level {}×{}", c.doc.w, c.doc.h))
                .val(format!("{active} · {readout}")),
        );
        if self.layout == crate::LayoutMode::CompactTouch
            && let Some(pane) = c.pane
        {
            self.view_canvas_touch(v, pane);
        }
    }

    /// Suggest the first pair of pedestals without touching the blueprint. Probe a few
    /// columns per side, keeping mirrored suggestions at exactly the same height so either
    /// marker can be clicked without snapping its partner to a different surface.
    pub fn level_spawn_hints(&self) -> Vec<(u16, u16)> {
        let c = &self.canvas;
        let doc = &c.doc;
        if c.viewport.pan
            || c.tool != CanvasTool::Spawn
            || c.physics
            || doc.spawns.len() >= 2
            || (c.mirror && !doc.spawns.is_empty())
        {
            return Vec::new();
        }
        let safe = |x, y| {
            doc.get(x, y) == 0
                && doc.get(x, y + 1) != 0
                && doc.has_safe_footing(x, y, &self.cat.tables)
                && doc.has_clear_headroom(x, y)
        };
        let mut hints = Vec::new();
        for right in [false, true] {
            if right && c.mirror {
                break; // The left-side search already checked both halves.
            }
            if doc.spawns.iter().any(|&(x, _)| (x >= doc.w / 2) == right) {
                continue;
            }
            for offset in [doc.w / 4, doc.w / 3, doc.w / 6] {
                let opposite = doc.w.saturating_sub(offset + 1);
                let x = if right { opposite } else { offset };
                if let Some(y) = (docs::SPAWN_CLEAR_H - 1..doc.h.saturating_sub(1))
                    .find(|&y| safe(x, y) && (!c.mirror || safe(opposite, y)))
                {
                    hints.push((x, y));
                    if c.mirror {
                        hints.push((opposite, y));
                        return hints;
                    }
                    break;
                }
            }
        }
        hints
    }

    /// Cell material at a point of the blueprint, for suite assertions.
    pub fn level_cell(&self, x: u16, y: u16) -> u8 {
        self.canvas.doc.get(x, y)
    }
}

/// Plain-English summary for `badge.canvas.validator` instead of raw rule slugs.
fn validator_status(fails: &[docs::RuleFailure]) -> String {
    if fails.is_empty() {
        return "pass".to_owned();
    }
    let rules: Vec<&str> = fails.iter().map(|f| f.rule).collect();
    if rules == ["spawns", "terrain_density"] {
        return "Needs 2+ spawns & terrain".to_owned();
    }
    rules
        .into_iter()
        .map(|r| match r {
            "spawns" => "Needs 2+ spawns",
            "terrain_density" => "Needs 12–72% terrain",
            "safe_footing" => "Place spawns on solid footing",
            "spawn_clearance" => "Needs spawn headroom",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Builds a two-tier tooltip for a World Canvas material swatch.
fn material_tooltip(p: &sim::tables::MatProps) -> crate::Tooltip {
    use sim::Phase;
    use sim::tables::MatTags;
    let phase = match p.phase {
        Phase::Solid => "Solid",
        Phase::Powder => "Powder",
        Phase::Liquid => "Liquid",
        Phase::Gas => "Gas",
        Phase::Energy => "Energy",
    };
    let pretty = crate::keywords::material_title(&p.name);
    let title = if pretty.is_empty() {
        p.name.clone()
    } else {
        pretty.to_owned()
    };
    let mut chips = vec![phase.to_owned()];
    if p.hardness == 255 {
        chips.push("Indestructible".to_owned());
    } else if p.hardness >= 120 {
        chips.push("Blast-resistant".to_owned());
    }
    if p.tags.contains(MatTags::EXPLOSIVE) {
        chips.push("Explosive".to_owned());
    }
    if p.tags.contains(MatTags::FLAMMABLE) {
        chips.push("Flammable".to_owned());
    }
    if p.tags.contains(MatTags::IGNITER) {
        chips.push("Igniter".to_owned());
    }
    if p.tags.contains(MatTags::CONDUCTIVE) {
        chips.push("Conductive".to_owned());
    }
    if p.tags.contains(MatTags::CORROSIVE) {
        chips.push("Corrosive".to_owned());
    }
    if p.tags.contains(MatTags::SLIPPERY) {
        chips.push("Slippery".to_owned());
    }
    if p.tags.contains(MatTags::BOUNCY) {
        chips.push("Bouncy".to_owned());
    }
    if p.tags.contains(MatTags::HAZARD) {
        chips.push("Hazard".to_owned());
    }
    let mut keywords = vec![phase.to_owned()];
    match p.name.as_str() {
        "Water" => keywords.push("Wet".to_owned()),
        "Oil" => keywords.push("Oiled".to_owned()),
        "Acid" => keywords.push("Acid".to_owned()),
        "Fire" | "Lava" | "Ember" | "Brimstone" => keywords.push("Burning".to_owned()),
        "Ice" | "Snow" => keywords.push("Frozen".to_owned()),
        "Electricity" => keywords.push("Shocked".to_owned()),
        _ => {}
    }
    crate::Tooltip {
        title,
        summary: crate::keywords::material_summary(&p.name).to_owned(),
        chips,
        keywords,
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_brush_points(
    doc: &mut LevelDoc,
    tool: CanvasTool,
    mat: u8,
    brush: u8,
    mirror_x: bool,
    seed: u32,
    path: &[(i32, i32)],
    changed: &mut Vec<PaintedCell>,
) {
    let w = i32::from(doc.w);
    let mirror = move |x: i32| w - 1 - x;
    let v = if tool == CanvasTool::Eraser { 0 } else { mat };
    let r = i32::from(brush) / 2;
    for &(px, py) in path {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy > r * r + r {
                    continue;
                }
                let (x, y) = (px + dx, py + dy);
                if tool == CanvasTool::Spray
                    && !sim::rng::rng(
                        u64::from(seed),
                        0,
                        x.clamp(0, 0xFFFF) as u16,
                        y.clamp(0, 0xFFFF) as u16,
                        0,
                    )
                    .is_multiple_of(3)
                {
                    continue;
                }
                put(doc, x, y, v, changed);
                if mirror_x {
                    put(doc, mirror(x), y, v, changed);
                }
            }
        }
    }
}

fn put(doc: &mut LevelDoc, x: i32, y: i32, v: u8, changed: &mut Vec<PaintedCell>) {
    let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
        return;
    };
    if doc.set(x, y, v) {
        changed.push(PaintedCell { x, y, v });
    }
}

fn flood(doc: &mut LevelDoc, x: i32, y: i32, v: u8, changed: &mut Vec<PaintedCell>) {
    let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
        return;
    };
    if x >= doc.w || y >= doc.h {
        return;
    }
    let target = doc.get(x, y);
    if target == v {
        return;
    }
    let mut stack = vec![(x, y)];
    // Each cell is pushed at most four times; the grid bounds the work.
    while let Some((x, y)) = stack.pop() {
        if doc.get(x, y) != target || !doc.set(x, y, v) {
            continue;
        }
        changed.push(PaintedCell { x, y, v });
        if x > 0 {
            stack.push((x - 1, y));
        }
        if x + 1 < doc.w {
            stack.push((x + 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if y + 1 < doc.h {
            stack.push((x, y + 1));
        }
    }
}

/// Parses an ASCII prefab grid into `(dx, dy, material name)` offsets.
/// `bottom_aligned` places the bottom row at `dy = 0` (floor props); otherwise vertically centred.
fn parse_stamp(
    rows: &[&str],
    bottom_aligned: bool,
    mat_of: impl Fn(u8) -> Option<&'static str>,
) -> Vec<(i32, i32, &'static str)> {
    let h = rows.len() as i32;
    let w = rows.first().map_or(0, |r| r.len()) as i32;
    let ox = w / 2;
    let oy = if bottom_aligned { h - 1 } else { h / 2 };
    let mut out = Vec::new();
    for (dy, row) in rows.iter().enumerate() {
        for (dx, ch) in row.bytes().enumerate() {
            if let Some(mat) = mat_of(ch) {
                out.push((dx as i32 - ox, dy as i32 - oy, mat));
            }
        }
    }
    out
}

/// Prefab shapes as `(dx, dy, material name)` (MM-5: full-scale reactive structures with accurate
/// materials and physics-stable casings until breached or ignited).
pub fn stamp_shape(i: u8) -> Vec<(i32, i32, &'static str)> {
    match i {
        // 0: Gunpowder Keg (16×16) — iron-hooped Wood barrel packed with Gunpowder.
        0 => parse_stamp(
            &[
                "..WWWWWWWWWWWW..",
                ".WWWWWWWWWWWWWW.",
                ".WWGGGGGGGGGGWW.",
                "MMMMMMMMMMMMMMMM",
                "WWGGGGGGGGGGGGWW",
                "WWGGGGGGGGGGGGWW",
                "WWGGGGGGGGGGGGWW",
                "WWGGGGGGGGGGGGWW",
                "WWGGGGGGGGGGGGWW",
                "WWGGGGGGGGGGGGWW",
                "WWGGGGGGGGGGGGWW",
                "WWGGGGGGGGGGGGWW",
                "MMMMMMMMMMMMMMMM",
                ".WWGGGGGGGGGGWW.",
                ".WWWWWWWWWWWWWW.",
                "..WWWWWWWWWWWW..",
            ],
            true,
            |b| match b {
                b'W' => Some("Wood"),
                b'M' => Some("Metal"),
                b'G' => Some("Gunpowder"),
                _ => None,
            },
        ),
        // 1: Oil Lantern (14×20) — hanging Metal frame with fragile Crystal globe filled with Oil.
        1 => parse_stamp(
            &[
                "......MM......",
                ".....M..M.....",
                "......MM......",
                ".....MMMM.....",
                "...MMMMMMMM...",
                "..MMMMMMMMMM..",
                ".CCCCCCCCCCCC.",
                ".CCOOOOOOOOCC.",
                "CCOOOOOOOOOOCC",
                "CCOOOOOOOOOOCC",
                "CCOOOOOOOOOOCC",
                "CCOOOOOOOOOOCC",
                "CCOOOOOOOOOOCC",
                "CCOOOOOOOOOOCC",
                "CCOOOOOOOOOOCC",
                ".CCOOOOOOOOCC.",
                ".CCCCCCCCCCCC.",
                "..MMMMMMMMMM..",
                "...MMMMMMMM...",
                ".....MMMM.....",
            ],
            false,
            |b| match b {
                b'M' => Some("Metal"),
                b'C' => Some("Crystal"),
                b'O' => Some("Oil"),
                _ => None,
            },
        ),
        // 2: Acid Vat (22×16) — Metal-framed tank with an acid-proof Crystal liner holding Acid.
        // Crystal separates Acid from Metal by 3 cells so it stays stable until shattered, then
        // spilling Acid reacts with the outer Metal ribs into ToxicGas!
        2 => parse_stamp(
            &[
                "..MM..............MM..",
                ".MMCCCCCCCCCCCCCCCCMM.",
                "..CCCCCCCCCCCCCCCCCC..",
                ".MCCCAAAAAAAAAAAAACCM.",
                ".MCCCAAAAAAAAAAAAACCM.",
                "MMCCCAAAAAAAAAAAAACCMM",
                ".MCCCAAAAAAAAAAAAACCM.",
                ".MCCCAAAAAAAAAAAAACCM.",
                ".MCCCAAAAAAAAAAAAACCM.",
                "MMCCCAAAAAAAAAAAAACCMM",
                ".MCCCAAAAAAAAAAAAACCM.",
                ".MCCCAAAAAAAAAAAAACCM.",
                "..CCCCCCCCCCCCCCCCCC..",
                ".MMCCCCCCCCCCCCCCCCMM.",
                ".MM................MM.",
                "MMM................MMM",
            ],
            true,
            |b| match b {
                b'M' => Some("Metal"),
                b'C' => Some("Crystal"),
                b'A' => Some("Acid"),
                _ => None,
            },
        ),
        // 3: Crystal Chandelier (22×18) — Metal chain/crossbar with tiered purple Crystal prisms.
        3 => parse_stamp(
            &[
                "..........MM..........",
                "..........MM..........",
                "..........MM..........",
                ".........MMMM.........",
                "........CCCCCC........",
                "......CC..MM..CC......",
                "....CC...MMMM...CC....",
                "..CC..CCCCCCCCCC..CC..",
                ".MMMMMMMMMMMMMMMMMMMM.",
                "CCCCCCCCCCCCCCCCCCCCCC",
                ".CC..CCC..CC..CCC..CC.",
                ".CC..CCC..CC..CCC..CC.",
                "..C...CC..CC..CC...C..",
                "......CC..CC..CC......",
                ".......C..CC..C.......",
                "..........CC..........",
                "..........CC..........",
                "..........C...........",
            ],
            false,
            |b| match b {
                b'M' => Some("Metal"),
                b'C' => Some("Crystal"),
                _ => None,
            },
        ),
        // 4: Shroom Cluster (20×14) — triple BouncyShroom fungal domes on Wood stalks & Dirt base.
        _ => parse_stamp(
            &[
                ".......BBBBBB.......",
                ".....BBBBBBBBBB.....",
                "....BBBBBBBBBBBB....",
                "....BBBBBBBBBBBB....",
                ".BBBB..WWWWWW..BBBB.",
                "BBBBBB..WWWW..BBBBBB",
                "BBBBBB..WWWW..BBBBBB",
                ".BBBB...WWWW...BBBB.",
                "..WW....WWWW....WW..",
                "..WW....WWWW....WW..",
                "..WW...WWWWWW...WW..",
                ".DDDD..WWWWWW..DDDD.",
                "DDDDDDDDDDDDDDDDDDDD",
                ".DDDDDDDDDDDDDDDDDD.",
            ],
            true,
            |b| match b {
                b'B' => Some("BouncyShroom"),
                b'W' => Some("Wood"),
                b'D' => Some("Dirt"),
                _ => None,
            },
        ),
    }
}

/// Snaps a Spawn Pedestal click `(x, y)` vertically onto the nearest solid terrain surface
/// (`Q5-4`): searches downward up to [`SPAWN_SNAP_DOWN`] px when clicked in air (stopping before
/// entering solid terrain) and upward up to [`SPAWN_SNAP_UP`] px when clicked inside terrain.
/// Prefers a surface with full 8 px safe footing and 16×22 headroom; falls back to the nearest
/// safe surface column, or returns `y` unchanged when far from terrain (mid-air clicks).
fn snap_spawn_y(doc: &LevelDoc, x: u16, y: u16, tables: &sim::Tables) -> u16 {
    if doc.h < 2 {
        return y;
    }
    let max_y = doc.h - 2;
    if doc.get(x, y) == 0 {
        // Clicked in air: scan downward through contiguous air up to SPAWN_SNAP_DOWN.
        let end = y.saturating_add(SPAWN_SNAP_DOWN).min(max_y);
        let mut fallback: Option<u16> = None;
        for cy in y..=end {
            if doc.get(x, cy) != 0 {
                break;
            }
            if doc.has_safe_footing(x, cy, tables) && doc.has_clear_headroom(x, cy) {
                return cy;
            }
            if fallback.is_none() && doc.is_safe_footing_cell(x, cy + 1, tables) {
                fallback = Some(cy);
            }
        }
        return fallback.unwrap_or(y);
    }
    // Clicked inside non-air terrain: scan upward up to SPAWN_SNAP_UP to emerge onto the surface.
    let start = y.saturating_sub(SPAWN_SNAP_UP);
    let mut fallback: Option<u16> = None;
    for cy in (start..y).rev() {
        if cy > max_y || doc.get(x, cy) != 0 {
            continue;
        }
        if doc.has_safe_footing(x, cy, tables) && doc.has_clear_headroom(x, cy) {
            return cy;
        }
        if fallback.is_none() && doc.is_safe_footing_cell(x, cy + 1, tables) {
            fallback = Some(cy);
        }
    }
    fallback.unwrap_or(y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::docs::LevelDoc;
    use crate::{CanvasOp, UiAction, UiModel, ids};
    use std::sync::Arc;

    fn saved_map_fixture(count: usize) -> crate::shell::HeadlessShell {
        let mut sh = crate::shell::HeadlessShell::stub();
        let stone = sh.model.catalog().mat("Stone").unwrap();
        for i in 0..count {
            sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
            let mut doc = LevelDoc::starter(stone, (i % 3) as u8);
            doc.name = format!("Island {}", i + 1);
            sh.model.canvas.doc = doc;
            sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
            assert_eq!(sh.model.maps.len(), i + 1);
            sh.act(UiAction::Click(ids::BTN_CANVAS_EXIT.id()));
        }
        sh
    }

    #[test]
    fn opening_a_starter_never_inherits_a_saved_slot_even_with_a_full_shelf() {
        for count in [0, 3, 8] {
            let mut sh = saved_map_fixture(count);
            let old = sh.model.maps.clone();
            sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
            if count > 0 {
                sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY.id()));
                sh.act(UiAction::Click(ids::TAB_CANVAS_SAVED.id()));
                sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_ITEM.at(0).unwrap()));
                sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_EDIT.id()));
                assert_eq!(sh.model.canvas.saved_slot, Some(0));
            }
            let prior = sh.model.canvas.doc.clone();
            sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY.id()));
            assert!(
                !sh.snapshot()
                    .nodes
                    .contains_key(&ids::BTN_CANVAS_LIBRARY_EDIT.id())
            );
            let arena = sh.model.canvas_shelf()[1].clone();
            sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_ITEM.at(1).unwrap()));
            sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_COPY.id()));
            assert_eq!(sh.model.canvas.doc.cells, arena.cells);
            assert_eq!(sh.model.canvas.doc.spawns, arena.spawns);
            assert_eq!(sh.model.canvas.saved_slot, None);
            assert!(sh.model.canvas.dirty);
            assert_eq!(sh.reload().model.maps, old);
            sh.act(UiAction::Click(ids::BTN_CANVAS_UNDO.id()));
            assert_eq!(sh.model.canvas.doc, prior);
            assert_eq!(sh.model.canvas.saved_slot, None);
            sh.act(UiAction::Click(ids::BTN_CANVAS_REDO.id()));
            sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
            if count == 8 {
                assert_eq!(sh.model.modals(), &[Modal::CanvasReplace]);
                assert_eq!(sh.reload().model.maps, old);
            } else {
                assert_eq!(sh.model.canvas.saved_slot, Some(count));
                assert_eq!(sh.reload().model.maps[..count], old);
            }
            assert_eq!(sh.model.catalog().arenas[1].1, arena);
        }
    }

    #[test]
    fn saved_map_edit_is_explicit_and_a_copy_is_independent() {
        let mut sh = saved_map_fixture(4);
        let mut old = sh.model.maps.clone();
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        for (op, expected) in [
            (ids::BTN_CANVAS_LIBRARY_EDIT, 2),
            (ids::BTN_CANVAS_LIBRARY_COPY, 4),
        ] {
            sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY.id()));
            sh.act(UiAction::Click(ids::TAB_CANVAS_SAVED.id()));
            assert!(!sh.snapshot().nodes[&op.id()].enabled);
            sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_ITEM.at(2).unwrap()));
            sh.act(UiAction::Click(op.id()));
            let title = format!("Dawn\n{expected}{}", "月".repeat(36));
            sh.act(UiAction::Type {
                id: ids::INPUT_CANVAS_NAME.id(),
                text: title,
            });
            assert_eq!(
                sh.model.canvas.doc.name,
                format!("Dawn{expected}{}", "月".repeat(27))
            );
            assert_eq!(sh.reload().model.maps, old);
            sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
            assert_eq!(sh.model.canvas.saved_slot, Some(expected));
            if expected == old.len() {
                old.push(sh.model.canvas.doc.clone());
            } else {
                old[expected] = sh.model.canvas.doc.clone();
            }
            assert_eq!(sh.reload().model.maps, old);
        }
    }

    #[test]
    fn library_cancellation_and_a_changed_source_leave_the_live_draft_intact() {
        let mut sh = saved_map_fixture(1);
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_CANVAS_NAME.id(),
            text: "Unfinished bridge".into(),
        });
        let draft = sh.model.canvas.doc.clone();
        sh.act(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY.id()));
        sh.act(UiAction::Click(ids::TAB_CANVAS_SAVED.id()));
        sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_ITEM.at(0).unwrap()));
        sh.model.maps[0].gravity = 1;
        for key in [ids::BTN_CANVAS_LIBRARY_EDIT, ids::BTN_CANVAS_LIBRARY_COPY] {
            assert!(!sh.snapshot().nodes[&key.id()].enabled);
            sh.act(UiAction::Click(key.id()));
        }
        sh.act(UiAction::Key("Escape".into()));
        assert_eq!(sh.model.canvas.pre_test.as_ref(), Some(&draft));
        assert!(sh.model.canvas.physics && sh.model.canvas.dirty);
        sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY.id()));
        sh.act(UiAction::Click(ids::BTN_CANVAS_LIBRARY_NEW.id()));
        sh.act(UiAction::Click(ids::BTN_CANVAS_SIZE_ACCEPT.id()));
        assert_eq!(sh.model.canvas.doc, LevelDoc::empty());
        assert!(!sh.model.canvas.physics);
        assert!(sh.model.canvas.dirty);
        sh.act(UiAction::Click(ids::BTN_CANVAS_UNDO.id()));
        assert_eq!(sh.model.canvas.doc, draft);
    }

    #[test]
    fn ninth_map_never_rotates_slots_or_writes_over_the_last_one() {
        let mut sh = saved_map_fixture(8);
        let old = sh.model.maps.clone();
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let mut extra = old[3].clone();
        extra.name = "New island".into();
        sh.model.canvas.doc = extra;
        sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
        let before = old.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
        let now = sh
            .model
            .maps
            .iter()
            .map(|d| d.name.clone())
            .collect::<Vec<_>>();
        let later = sh
            .reload()
            .model
            .maps
            .iter()
            .map(|d| d.name.clone())
            .collect::<Vec<_>>();
        assert_eq!((&now, &later), (&before, &before));
    }

    #[test]
    fn map_destination_requires_one_intentional_choice_and_survives_reload() {
        let mut sh = saved_map_fixture(8);
        let mut old = sh.model.maps.clone();
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let mut extra = old[2].clone();
        extra.name = "New island".into();
        sh.model.canvas.doc = extra.clone();
        sh.model.canvas.dirty = true;
        let yes = ids::BTN_CANVAS_REPLACE_CONFIRM.id();
        let pick = ids::BTN_CANVAS_REPLACE_SLOT.at(4).unwrap();
        for cancel in [
            UiAction::Click(ids::BTN_CANVAS_REPLACE_CANCEL.id()),
            UiAction::Key("Escape".into()),
        ] {
            sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
            assert_eq!(sh.model.modals(), &[Modal::CanvasReplace]);
            assert!(!sh.snapshot().nodes[&yes].enabled);
            sh.act(UiAction::Click(yes.clone()));
            for _ in 0..2 {
                sh.act(UiAction::Click(pick.clone()));
            }
            assert!(sh.snapshot().nodes[&yes].enabled);
            assert_eq!(sh.reload().model.maps, old);
            sh.act(cancel);
            assert!(sh.model.modals().is_empty());
            assert!(sh.model.canvas.dirty);
            assert_eq!(sh.model.canvas.doc, extra);
            assert_eq!(sh.model.maps, old);
        }
        sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
        sh.act(UiAction::Click(pick));
        sh.act(UiAction::Click(yes));
        old[4] = extra;
        assert_eq!(sh.model.preferred_map, Some(4));
        assert_eq!(sh.model.canvas.saved_slot, Some(4));
        assert_eq!(sh.model.maps, old);
        assert_eq!(sh.reload().model.maps, old);
        assert!(sh.model.modals().is_empty());
        assert!(!sh.model.canvas.dirty);
    }

    #[test]
    fn a_changed_map_cannot_be_replaced_on_an_old_confirmation() {
        let mut sh = saved_map_fixture(8);
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        sh.model.canvas.doc = sh.model.maps[3].clone();
        sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
        sh.act(UiAction::Click(ids::BTN_CANVAS_REPLACE_SLOT.at(0).unwrap()));
        let yes = ids::BTN_CANVAS_REPLACE_CONFIRM.id();
        assert!(sh.snapshot().nodes[&yes].enabled);
        // The label is unchanged but the underlying blueprint has changed.
        sh.model.maps[0].wind = (sh.model.maps[0].wind + 1) % 3;
        let latest = sh.model.maps[0].clone();
        assert!(!sh.snapshot().nodes[&yes].enabled);
        sh.act(UiAction::Click(yes));
        assert_eq!(sh.model.maps[0], latest);
        assert_eq!(sh.model.modals(), &[Modal::CanvasReplace]);
    }

    #[test]
    fn saves_after_crossing_an_import_never_reuse_the_other_documents_slot() {
        for initial in [1, 7] {
            let mut sh = saved_map_fixture(initial);
            let click = |sh: &mut crate::shell::HeadlessShell, id: ids::FixedId| {
                sh.act(UiAction::Click(id.id()))
            };
            click(&mut sh, ids::STATION_HUB_WORLDS);
            let mut x = sh.model.maps[0].clone();
            x.name = "X island".into();
            sh.model.canvas.doc = x.clone();
            click(&mut sh, ids::BTN_CANVAS_SAVE);
            let mut y = x.clone();
            y.name = "Y island".into();
            y.wind = (x.wind + 1) % 3;
            assert!(
                sh.model
                    .canvas_import(&docs::share_code(docs::LEGACY_LEVEL_CODE, &y.to_bytes()))
            );
            click(&mut sh, ids::BTN_CANVAS_SAVE);
            let saved = 2;
            if initial == 7 {
                sh.act(UiAction::Click(ids::BTN_CANVAS_REPLACE_SLOT.at(2).unwrap()));
                click(&mut sh, ids::BTN_CANVAS_REPLACE_CONFIRM);
            }
            assert_eq!(sh.model.maps[saved], y);
            assert_eq!(sh.model.canvas.saved_slot, Some(saved));
            click(&mut sh, ids::BTN_CANVAS_UNDO);
            assert_eq!(sh.model.level_doc(), &x);
            click(&mut sh, ids::BTN_CANVAS_SAVE);
            assert_eq!(
                sh.reload().model.maps[saved].name,
                y.name,
                "Undo then Save overwrote imported map Y"
            );
            if initial == 7 {
                assert_eq!(sh.model.modals(), &[Modal::CanvasReplace]);
                click(&mut sh, ids::BTN_CANVAS_REPLACE_CANCEL);
            } else {
                assert_eq!(sh.model.maps[3], x);
            }
            click(&mut sh, ids::BTN_CANVAS_REDO);
            assert_eq!(sh.model.level_doc(), &y);
            assert_eq!(sh.model.canvas.saved_slot, None);
            click(&mut sh, ids::BTN_CANVAS_SAVE);
            if initial == 7 {
                assert_eq!(sh.model.modals(), &[Modal::CanvasReplace]);
            } else {
                assert_eq!(sh.model.maps[3], x);
                assert_eq!(sh.model.maps[4], y);
            }
        }
    }

    #[test]
    fn map_code_never_replaces_the_draft_with_an_unstorable_grid() {
        let mut sh = saved_map_fixture(1);
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let original = sh.model.maps[0].clone();
        sh.model.canvas.doc = original.clone();
        sh.model.canvas.saved_slot = Some(0);
        let mut short = original.clone();
        short.h -= 1;
        std::sync::Arc::make_mut(&mut short.cells)
            .truncate(usize::from(short.w) * usize::from(short.h));
        // All four play rules pass: losing one bottom row is invisible
        // to them. The profile and room codecs also require alignment.
        assert!(short.validate_tables(&sh.model.catalog().tables).is_empty());
        assert!(short.to_level_blob().is_none());
        let mut unknown = original.clone();
        unknown.set(0, 0, sh.model.catalog().material_count());
        let mut bad_spawn = original.clone();
        bad_spawn.spawns[0].0 = bad_spawn.w;
        let mut extended = original.clone();
        extended.spawns.resize(7, (0, 0));
        for doc in [short, unknown, bad_spawn, extended] {
            let mut codes = vec![docs::share_code("bsl1", &doc.to_bytes())];
            if let Ok(code) = doc.to_level_data().to_share_code() {
                codes.push(code);
            }
            for code in codes {
                assert!(
                    !sh.model.canvas_import(&code),
                    "accepted {} for {}×{}",
                    &code[..4],
                    doc.w,
                    doc.h
                );
                assert_eq!(sh.model.level_doc(), &original);
                assert_eq!(sh.model.canvas.saved_slot, Some(0));
                assert_eq!(sh.model.canvas_undo_len(), 0);
            }
        }
    }

    #[test]
    fn save_cannot_claim_an_unencodable_or_unknown_map_was_stored() {
        let mut sh = saved_map_fixture(2);
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let old = sh.model.maps.clone();
        let mut odd = LevelDoc::empty();
        odd.w = 300;
        odd.h = 200;
        odd.cells = Arc::new(
            (0..60_000)
                .map(|i| if i >= 45_000 { 2 } else { 0 })
                .collect(),
        );
        odd.spawns = vec![(60, 149), (240, 149)];
        let mut alien = old[1].clone();
        alien.set(0, 0, 255);
        let mut missing = old[1].clone();
        missing.set(0, 0, sh.model.catalog().material_count());
        for draft in [odd, alien, missing] {
            assert!(draft.validate_tables(&sh.model.catalog().tables).is_empty());
            assert!(
                !sh.model
                    .canvas_import(&docs::share_code("bsl1", &draft.to_bytes()))
            );
            for slot in [None, Some(1)] {
                sh.model.canvas.doc = draft.clone();
                sh.model.canvas.saved_slot = slot;
                sh.model.canvas.dirty = true;
                let effects = sh.model.update(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
                assert!(!effects.iter().any(|e| matches!(e, UiEffect::Storage(_))));
                assert_eq!(sh.model.canvas.saved_slot, slot);
                assert!(sh.model.canvas.dirty);
                assert_eq!(sh.model.canvas.doc, draft);
                assert_eq!(sh.model.maps, old);
                assert!(
                    sh.snapshot().nodes[&ids::TOAST_PROFILE_NOTICE.id()]
                        .label
                        .contains("No saved map")
                );
            }
        }
    }

    #[test]
    fn map_code_rejection_preserves_the_running_preview_and_clears_stale_paste() {
        let mut sh = saved_map_fixture(1);
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let original = sh.model.maps[0].clone();
        sh.model.canvas.doc = original.clone();
        sh.act(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        sh.act(UiAction::Click(ids::BTN_CANVAS_IMPORT.id()));
        let input = ids::INPUT_IMPORT_CODE.id();
        sh.act(UiAction::Type {
            id: input.clone(),
            text: original.to_level_data().to_share_code().unwrap(),
        });
        sh.act(UiAction::Type {
            id: input.clone(),
            text: " ".repeat(docs::MAX_LEVEL_CODE_BYTES + 1),
        });
        let s = sh.snapshot();
        assert_eq!(s.nodes[&input].value.as_deref(), Some(""));
        assert!(!s.nodes[&ids::BTN_IMPORT_CONFIRM.id()].enabled);
        assert!(s.nodes.contains_key(&ids::ERR_CANVAS_IMPORT_FAILED.id()));
        sh.act(UiAction::Type {
            id: input,
            text: "arl1.0123".into(),
        });
        sh.act(UiAction::Click(ids::BTN_IMPORT_CONFIRM.id()));
        assert_eq!(sh.model.modals(), &[Modal::ImportCode]);
        assert!(sh.model.canvas.physics);
        assert_eq!(sh.model.canvas.pre_test.as_ref(), Some(&original));
        assert_eq!(sh.model.canvas_undo_len(), 0);
        assert_eq!(sh.reload().model.maps, [original]);
    }

    #[test]
    fn map_code_round_trips_live_legacy_and_current_exports_even_during_preview() {
        let mut sh = saved_map_fixture(1);
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let original = sh.model.maps[0].clone();
        let legacy = docs::share_code("bsl1", &original.to_bytes());
        assert!(sh.model.canvas_import(&legacy));
        sh.act(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        sh.model.canvas.doc.set(0, 0, 1);
        sh.act(UiAction::Click(ids::BTN_CANVAS_EXPORT.id()));
        let code = sh.model.share.clone();
        assert!(code.starts_with("arl1."));
        assert_eq!(code, original.to_level_data().to_share_code().unwrap());
        assert!(sh.model.canvas_import(&code));
        assert_eq!(sh.model.level_doc(), &original);
        assert!(!sh.model.canvas.physics);
        assert!(sh.model.canvas.saved_slot.is_none());
        assert_eq!(sh.reload().model.maps, [original]);
        // Exchanging a partial workshop draft is allowed. Only saving
        // for play needs all spawn and terrain rules to pass.
        let blank = LevelDoc::empty();
        assert!(
            sh.model
                .canvas_import(&blank.to_level_data().to_share_code().unwrap())
        );
        assert_eq!(sh.model.level_doc(), &blank);
    }

    #[test]
    fn imported_map_has_a_fresh_destination() {
        let mut sh = saved_map_fixture(1);
        let first = sh.model.maps[0].clone();
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let mut second = first.clone();
        second.name = "Second island".into();
        sh.model.canvas.doc = second.clone();
        sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
        let mut third = first.clone();
        third.name = "Imported island".into();
        assert!(sh.model.canvas_import(&docs::share_code(
            docs::LEGACY_LEVEL_CODE,
            &third.to_bytes()
        )));
        sh.act(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
        assert_eq!(sh.model.maps.len(), 3);
        assert_eq!(sh.reload().model.maps, [first, second, third]);
    }

    #[test]
    fn canvas_cache_follows_edits_spawns_history_and_preview_without_copying_the_grid() {
        let mut sh = saved_map_fixture(1);
        sh.act(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let m = &mut sh.model;
        m.canvas.doc = m.maps[0].clone();
        let home = m.canvas_assessment();
        assert!(home.failures.is_empty());
        assert_eq!(home.density, m.canvas.doc.density_pct_tables(&m.cat.tables));
        assert!(Arc::ptr_eq(&home, &m.canvas_assessment()));
        let shared = Arc::strong_count(&m.canvas.doc.cells);
        m.view();
        assert_eq!(Arc::strong_count(&m.canvas.doc.cells), shared);
        let before = m.canvas.doc.clone();
        // Equal sums of spawn positions must never disguise a change.
        m.canvas.doc.spawns[0].1 -= 7;
        m.canvas.doc.spawns[1].1 += 7;
        assert!(!home.from.matches(&m.canvas.doc));
        let shifted = m.canvas_assessment();
        assert!(!shifted.failures.is_empty());
        assert_eq!(
            shifted.failures,
            m.canvas.doc.validate_tables(&m.cat.tables)
        );
        m.push_canvas_undo(before);
        m.update(UiAction::Click(ids::BTN_CANVAS_UNDO.id()));
        assert!(m.canvas_assessment().failures.is_empty());
        m.update(UiAction::Click(ids::BTN_CANVAS_REDO.id()));
        assert_eq!(m.canvas_assessment().failures, shifted.failures);
        m.update(UiAction::Click(ids::BTN_CANVAS_UNDO.id()));
        let fixed = m.canvas_assessment();
        let (x, y) = m.canvas.doc.spawns[0];
        let stone = m.cat.mat("Stone").unwrap().0;
        m.update(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        m.canvas.doc.set(x, y, stone);
        assert!(Arc::ptr_eq(&m.canvas_assessment(), &fixed));
        m.update(UiAction::Click(ids::BTN_CANVAS_RESET_BLUEPRINT.id()));
        assert!(m.canvas_assessment().failures.is_empty());
        m.canvas.doc.set(x, y, stone);
        let blocked = m.canvas_assessment();
        assert!(!blocked.failures.is_empty());
        assert_eq!(
            blocked.failures,
            m.canvas.doc.validate_tables(&m.cat.tables)
        );
        let fx = m.update(UiAction::Click(ids::BTN_CANVAS_SAVE.id()));
        assert!(!fx.iter().any(|e| matches!(e, UiEffect::Storage(_))));
    }

    #[test]
    fn canvas_key_changes_on_single_owner_edits_metadata_and_resizes() {
        let mut d = LevelDoc::empty();
        let original = d.revision();
        let inner = d.cells.as_ptr();
        d.set(11, 17, 2);
        assert!(!original.matches(&d));
        assert_eq!(
            d.cells.as_ptr(),
            inner,
            "the pixel buffer can be moved, not copied"
        );
        let revision = d.revision();
        let mut copy = d.clone();
        assert!(revision.matches(&copy));
        copy.gravity = 1;
        assert!(!revision.matches(&copy));
        copy = d.clone();
        copy.name.push('2');
        assert!(!revision.matches(&copy));
        copy = d.clone();
        copy.w /= 2;
        assert!(!revision.matches(&copy));
        copy = d.clone();
        copy.set(13, 13, 3);
        assert!(revision.matches(&d));
        assert!(!revision.matches(&copy));
    }

    #[test]
    fn bresenham_endpoints() {
        let l = line((0, 0), (5, 2));
        assert_eq!(l.first(), Some(&(0, 0)));
        assert_eq!(l.last(), Some(&(5, 2)));
        assert_eq!(l.len(), 6);
        assert_eq!(line((3, 3), (3, 3)), vec![(3, 3)]);
    }

    #[test]
    fn material_swatches_and_stamps_avoid_unspaced_pascal_case() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.update(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let s = m.view();
        for (id, n) in &s.nodes {
            if id.as_str().starts_with("palette.canvas.mat.")
                || id.as_str().starts_with("stamp.canvas.prefab.")
            {
                let has_internal_camel = n
                    .label
                    .as_bytes()
                    .windows(2)
                    .any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase());
                assert!(
                    !has_internal_camel,
                    "unspaced PascalCase label on {id}: {:?}",
                    n.label
                );
            }
        }
        assert_eq!(
            s.nodes[&ids::STAMP_CANVAS_PREFAB.named("shroom_cluster").unwrap()].label,
            "Shroom Cluster"
        );
    }

    fn bbox(cells: &[(i32, i32, &str)]) -> (i32, i32) {
        let min_x = cells.iter().map(|c| c.0).min().unwrap();
        let max_x = cells.iter().map(|c| c.0).max().unwrap();
        let min_y = cells.iter().map(|c| c.1).min().unwrap();
        let max_y = cells.iter().map(|c| c.1).max().unwrap();
        (max_x - min_x + 1, max_y - min_y + 1)
    }

    #[test]
    fn prefab_stamps_have_impactful_scale_and_accurate_materials() {
        let expected: &[(u8, &str, i32, i32, &str, usize)] = &[
            (0, "gunpowder_keg", 16, 16, "Gunpowder", 80),
            (1, "oil_lantern", 14, 20, "Oil", 60),
            (2, "acid_vat", 22, 16, "Acid", 80),
            (3, "crystal_chandelier", 22, 18, "Crystal", 60),
            (4, "shroom_cluster", 20, 14, "BouncyShroom", 50),
        ];
        for &(idx, name, want_w, want_h, sig_mat, min_sig) in expected {
            let cells = stamp_shape(idx);
            let (w, h) = bbox(&cells);
            assert_eq!((w, h), (want_w, want_h), "{name} bounding box");
            let sig_count = cells.iter().filter(|c| c.2 == sig_mat).count();
            assert!(
                sig_count >= min_sig,
                "{name} should contain >= {min_sig} {sig_mat} cells, got {sig_count}"
            );
        }

        // MM-5: Crystal Chandelier must NEVER paint Ice!
        let chandelier = stamp_shape(3);
        assert!(
            chandelier.iter().all(|c| c.2 != "Ice"),
            "crystal_chandelier must use Crystal, never Ice"
        );
        assert!(
            chandelier.iter().any(|c| c.2 == "Crystal"),
            "crystal_chandelier must contain Crystal"
        );

        // MM-5: Shroom Cluster must use BouncyShroom, not Slime!
        let shrooms = stamp_shape(4);
        assert!(
            shrooms.iter().all(|c| c.2 != "Slime"),
            "shroom_cluster must use BouncyShroom, not Slime"
        );

        // Acid Vat stability invariant: Acid must never be 8-adjacent to Metal (Acid corrodes
        // Metal into ToxicGas), separated by an acid-proof Crystal liner.
        let vat = stamp_shape(2);
        let acid: Vec<(i32, i32)> = vat
            .iter()
            .filter(|c| c.2 == "Acid")
            .map(|c| (c.0, c.1))
            .collect();
        let metal: Vec<(i32, i32)> = vat
            .iter()
            .filter(|c| c.2 == "Metal")
            .map(|c| (c.0, c.1))
            .collect();
        for &(ax, ay) in &acid {
            for &(mx, my) in &metal {
                assert!(
                    (ax - mx).abs().max((ay - my).abs()) > 1,
                    "acid at ({ax},{ay}) must not touch metal at ({mx},{my})"
                );
            }
        }
    }

    #[test]
    fn live_physics_toggle_off_and_reset_restore_blueprint_byte_for_byte() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::Paint { x: 100, y: 80 },
        });
        let snapshot = m.level_doc().to_bytes();

        // Toggle Live Physics ON, paint an ephemeral stroke, then toggle Live Physics OFF.
        let eff_on = m.update(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert!(m.level_physics_running());
        assert!(eff_on.contains(&UiEffect::LevelPhysics { running: true }));
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::Paint { x: 200, y: 120 },
        });
        assert_ne!(m.level_doc().to_bytes(), snapshot);

        let eff_off = m.update(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert!(!m.level_physics_running());
        assert!(eff_off.contains(&UiEffect::LevelPhysics { running: false }));
        assert_eq!(
            m.level_doc().to_bytes(),
            snapshot,
            "toggling Live Physics OFF must restore exact pre-physics blueprint"
        );

        // Toggle ON again, paint ephemeral stroke, then click Reset Blueprint.
        m.update(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::Paint { x: 220, y: 120 },
        });
        let eff_reset = m.update(UiAction::Click(ids::BTN_CANVAS_RESET_BLUEPRINT.id()));
        assert!(!m.level_physics_running());
        assert!(eff_reset.contains(&UiEffect::LevelPhysics { running: false }));
        assert_eq!(
            m.level_doc().to_bytes(),
            snapshot,
            "Reset Blueprint must restore exact pre-physics blueprint"
        );
    }

    #[test]
    fn spawn_hints_are_safe_clickable_and_never_painted() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.update(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        m.update(UiAction::Click(ids::TOOL_CANVAS_SPAWN.id()));
        let stone = m.cat.mat("Stone").unwrap().0;
        let lava = m.cat.mat("Lava").unwrap().0;
        for x in 379..387 {
            m.canvas.doc.set(x, 224, stone);
        }
        for x in 124..132 {
            m.canvas.doc.set(x, 224, lava);
        }
        assert_eq!(m.level_spawn_hints(), [(383, 223)]);
        m.update(UiAction::Click(ids::TOGGLE_CANVAS_MIRROR_X.id()));
        assert!(m.level_spawn_hints().is_empty(), "unsafe mirrored footing");

        for x in 124..132 {
            m.canvas.doc.set(x, 224, stone);
        }
        m.canvas.doc.set(385, 205, stone);
        assert!(m.level_spawn_hints().is_empty(), "blocked headroom");
        m.canvas.doc.set(385, 205, 0);
        let before = m.level_doc().to_bytes();
        let pair = m.level_spawn_hints();
        assert_eq!(pair, [(128, 223), (383, 223)]);
        assert_eq!(m.level_doc().to_bytes(), before);
        m.update(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert!(m.level_spawn_hints().is_empty());
        m.update(UiAction::Click(ids::BTN_CANVAS_TEST_PHYSICS.id()));
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::ClickAt { x: 128, y: 223 },
        });
        assert_eq!(m.level_doc().spawns, pair);
        assert!(m.level_spawn_hints().is_empty());
        m.update(UiAction::Click(ids::BTN_CANVAS_UNDO.id()));
        assert_eq!(m.level_doc().to_bytes(), before);
        assert_eq!(m.level_spawn_hints(), pair);
    }

    #[test]
    fn spawn_pedestal_snaps_vertically_to_surface_and_preserves_midair() {
        let cat = Catalog::stub();
        let stone = cat.mat("Stone").unwrap().0;
        let lava = cat.mat("Lava").unwrap().0;
        let mut doc = LevelDoc::empty();
        // Flat stone floor starting at y = 224.
        for y in 224..doc.h {
            for x in 0..doc.w {
                doc.set(x, y, stone);
            }
        }
        // Lava pit at x = 280..320 on top of floor.
        for x in 280..320 {
            doc.set(x, 224, lava);
        }

        // Exact surface click stays at y = 223.
        assert_eq!(snap_spawn_y(&doc, 100, 223, &cat.tables), 223);
        // 1 px, 10 px, and 24 px above floor all snap cleanly onto y = 223.
        assert_eq!(snap_spawn_y(&doc, 100, 222, &cat.tables), 223);
        assert_eq!(snap_spawn_y(&doc, 100, 213, &cat.tables), 223);
        assert_eq!(snap_spawn_y(&doc, 100, 199, &cat.tables), 223);
        // Clicking inside the stone floor (up to 20 px deep) emerges onto y = 223.
        assert_eq!(snap_spawn_y(&doc, 100, 224, &cat.tables), 223);
        assert_eq!(snap_spawn_y(&doc, 100, 235, &cat.tables), 223);
        assert_eq!(snap_spawn_y(&doc, 100, 243, &cat.tables), 223);
        // Clicking far in mid-air (> 24 px above floor) stays un-snapped so validator flags it.
        assert_eq!(snap_spawn_y(&doc, 256, 10, &cat.tables), 10);
        // Clicking above Lava does NOT snap onto hazardous footing.
        assert_eq!(snap_spawn_y(&doc, 300, 215, &cat.tables), 215);

        // Two snapped spawns pass full canonical validation.
        doc.spawns
            .push((100, snap_spawn_y(&doc, 100, 212, &cat.tables)));
        doc.spawns
            .push((411, snap_spawn_y(&doc, 411, 232, &cat.tables)));
        assert_eq!(doc.validate_tables(&cat.tables), vec![]);
    }

    #[test]
    fn live_drag_paint_mutates_world_canvas_before_release_with_single_undo() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        m.update(UiAction::Click(ids::TOOL_CANVAS_PENCIL.id()));
        m.update(UiAction::Select {
            id: ids::SLIDER_CANVAS_BRUSH_SIZE.id(),
            option: "8".to_owned(),
        });
        let blank = m.level_doc().to_bytes();
        assert_eq!(m.canvas_undo_len(), 0);

        // Press and drag across 4 segments WITHOUT sending StrokeEnd (mouse still held down).
        let eff_start = m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::StrokeStart { x: 40, y: 120 },
        });
        assert!(!eff_start.is_empty(), "StrokeStart must emit Painted live");
        assert_ne!(
            m.level_cell(40, 120),
            0,
            "StrokeStart must visibly paint immediately before release"
        );
        for &(x, y) in &[(70, 120), (110, 120), (150, 120), (190, 120)] {
            let eff = m.update(UiAction::Canvas {
                id: ids::CANVAS_CANVAS_LEVEL.id(),
                op: CanvasOp::StrokeMove { x, y },
            });
            assert!(
                !eff.is_empty(),
                "StrokeMove ({x},{y}) must emit Painted live"
            );
        }
        // Interpolated midpoint AND endpoint must already be painted BEFORE StrokeEnd!
        assert_ne!(
            m.level_cell(90, 120),
            0,
            "interpolated midpoint painted live"
        );
        assert_ne!(
            m.level_cell(190, 120),
            0,
            "drag tip painted live before release"
        );
        assert_eq!(
            m.canvas_undo_len(),
            1,
            "entire continuous drag must push exactly 1 Undo snapshot"
        );

        // Release finishes cleanly without pushing a second Undo entry.
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::StrokeEnd { x: 190, y: 120 },
        });
        assert_eq!(m.canvas_undo_len(), 1);

        // A single Undo reverts the entire continuous drag cleanly.
        m.update(UiAction::Click(ids::BTN_CANVAS_UNDO.id()));
        assert_eq!(
            m.level_doc().to_bytes(),
            blank,
            "single Undo must revert entire continuous drag"
        );
        assert_eq!(m.canvas_undo_len(), 0);
    }

    #[test]
    fn live_line_drag_previews_without_trails_and_single_undo_reverts() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        m.update(UiAction::Click(ids::TOOL_CANVAS_LINE.id()));
        m.update(UiAction::Select {
            id: ids::SLIDER_CANVAS_BRUSH_SIZE.id(),
            option: "6".to_owned(),
        });
        let blank = m.level_doc().to_bytes();

        // Start line at (50, 50), drag horizontally to (140, 50), then swing vertically to (50, 140).
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::StrokeStart { x: 50, y: 50 },
        });
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::StrokeMove { x: 140, y: 50 },
        });
        assert_ne!(
            m.level_cell(100, 50),
            0,
            "horizontal line preview visible before release"
        );

        // Swing to vertical WITHOUT releasing: horizontal trail must disappear, vertical line appears!
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::StrokeMove { x: 50, y: 140 },
        });
        assert_eq!(
            m.level_cell(100, 50),
            0,
            "previous rubber-band line position must leave zero trails"
        );
        assert_ne!(
            m.level_cell(50, 100),
            0,
            "updated rubber-band line must be visible before release"
        );
        assert_eq!(m.canvas_undo_len(), 1);

        let before_release = m.level_doc().to_bytes();
        m.update(UiAction::Canvas {
            id: ids::CANVAS_CANVAS_LEVEL.id(),
            op: CanvasOp::StrokeEnd { x: 50, y: 140 },
        });
        assert_eq!(
            m.level_doc().to_bytes(),
            before_release,
            "committed line must match live preview pixel-for-pixel"
        );
        assert_eq!(m.canvas_undo_len(), 1);

        m.update(UiAction::Click(ids::BTN_CANVAS_UNDO.id()));
        assert_eq!(m.level_doc().to_bytes(), blank);
    }
}

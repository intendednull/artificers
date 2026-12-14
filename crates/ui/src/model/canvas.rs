//! `screen.world_canvas` (UA §3.6): the level painter. Tools edit the model's blueprint and
//! every stroke leaves as a `UiEffect::Painted`; the validator runs on the blueprint.

use super::{DocKind, Modal, NodeExt, UiModel, View, opt};
use crate::docs::{self, LevelDoc};
use crate::ids::{self, QaId};
use crate::{CanvasOp, PaintedCell, Role, UiEffect, UiNode};

const HISTORY: usize = 30;
const BRUSH_MAX: u8 = 32;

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

#[derive(Clone, Debug)]
pub struct CanvasState {
    pub doc: LevelDoc,
    pub tool: CanvasTool,
    /// Active material id.
    pub mat: u8,
    pub brush: u8,
    pub mirror: bool,
    undo: Vec<LevelDoc>,
    redo: Vec<LevelDoc>,
    pub physics: bool,
    /// The authored blueprint from before the physics test, while one ran.
    pre_test: Option<LevelDoc>,
    /// The validator breakdown is expanded (after a blocked save).
    expanded: bool,
    dirty: bool,
    /// Slot in the saved maps, once saved.
    saved_slot: Option<usize>,
    strokes: u32,
    pub(super) readout: Option<String>,
}

impl CanvasState {
    pub fn new() -> CanvasState {
        CanvasState {
            doc: LevelDoc::empty(),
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
            strokes: 0,
            readout: None,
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
            "tool.canvas.pencil" => c.tool = CanvasTool::Pencil,
            "tool.canvas.line" => c.tool = CanvasTool::Line,
            "tool.canvas.fill" => c.tool = CanvasTool::Fill,
            "tool.canvas.spray" => c.tool = CanvasTool::Spray,
            "tool.canvas.eraser" => c.tool = CanvasTool::Eraser,
            "tool.canvas.spawn" => c.tool = CanvasTool::Spawn,
            "toggle.canvas.mirror_x" => c.mirror = !c.mirror,
            "btn.canvas.undo" => {
                if let Some(prev) = c.undo.pop() {
                    c.redo.push(std::mem::replace(&mut c.doc, prev));
                    c.dirty = true;
                }
            }
            "btn.canvas.redo" => {
                if let Some(next) = c.redo.pop() {
                    c.undo.push(std::mem::replace(&mut c.doc, next));
                    c.dirty = true;
                }
            }
            "btn.canvas.test_physics" => {
                c.physics = !c.physics;
                if c.physics && c.pre_test.is_none() {
                    c.pre_test = Some(c.doc.clone());
                }
                return vec![UiEffect::LevelPhysics { running: c.physics }];
            }
            "btn.canvas.reset_blueprint" => {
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
            "btn.canvas.save" => return self.canvas_save(),
            "btn.canvas.export" => {
                let doc = c.pre_test.as_ref().unwrap_or(&c.doc);
                let code = docs::share_code(docs::LEVEL_CODE, &doc.to_bytes());
                self.open_share(code);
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
        let c = &mut self.canvas;
        let doc = c.pre_test.clone().unwrap_or_else(|| c.doc.clone());
        let fails = doc.validate(&self.cat.hazards);
        if let Some(first) = fails.first() {
            c.expanded = true;
            if let Some(id) = ids::ERR_CANVAS_RULE.named(first.rule) {
                self.reject_derived(id);
            }
            return Vec::new();
        }
        let slot = match c.saved_slot {
            Some(s) if s < self.maps.len() => {
                self.maps[s] = doc.clone();
                s
            }
            _ => {
                if self.maps.len() >= 8 {
                    self.maps.remove(0);
                }
                let mut d = doc.clone();
                if d.name == "Untitled Map" {
                    d.name = format!("Custom Map {}", self.maps.len() + 1);
                }
                self.maps.push(d);
                self.maps.len() - 1
            }
        };
        c.saved_slot = Some(slot);
        c.dirty = false;
        c.expanded = false;
        vec![UiEffect::Storage(crate::StorageOp::Save {
            key: format!("{}{slot}", super::keys::MAP_PREFIX),
            bytes: doc.to_bytes(),
        })]
    }

    pub(super) fn canvas_import(&mut self, text: &str) -> bool {
        let Some(doc) =
            docs::parse_share_code(docs::LEVEL_CODE, text).and_then(|b| LevelDoc::from_bytes(&b))
        else {
            return false;
        };
        let c = &mut self.canvas;
        c.undo.push(std::mem::replace(&mut c.doc, doc));
        c.redo.clear();
        c.dirty = true;
        true
    }

    pub(super) fn level_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        let pts = match op {
            CanvasOp::Paint { x, y } | CanvasOp::ClickAt { x, y } => vec![(x, y)],
            CanvasOp::DragPath(p) => p.into_iter().take(4096).collect(),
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
                    } else if c.doc.spawns.len() < 6 {
                        c.doc.spawns.push((x, y));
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
                let v = if tool == CanvasTool::Eraser { 0 } else { c.mat };
                let r = i32::from(c.brush) / 2;
                let seed = c.strokes;
                for &(px, py) in &path {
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
                            put(&mut c.doc, x, y, v, &mut changed);
                            if c.mirror {
                                put(&mut c.doc, mirror(x), y, v, &mut changed);
                            }
                        }
                    }
                }
            }
        }
        if changed.is_empty() && !spawns_changed {
            return Vec::new();
        }
        let c = &mut self.canvas;
        c.undo.push(before);
        if c.undo.len() > HISTORY {
            c.undo.remove(0);
        }
        c.redo.clear();
        c.dirty = true;
        c.readout = None;
        vec![UiEffect::Painted {
            canvas: ids::CANVAS_CANVAS_LEVEL.id(),
            cells: changed,
        }]
    }

    pub(super) fn canvas_errors(&self, v: &mut View) {
        let doc = self.canvas.pre_test.as_ref().unwrap_or(&self.canvas.doc);
        for f in doc.validate(&self.cat.hazards) {
            if let Some(id) = ids::ERR_CANVAS_RULE.named(f.rule) {
                v.error(id, &f.message);
            }
        }
    }

    pub(super) fn view_canvas(&self, v: &mut View) {
        if self.layout == crate::LayoutMode::CompactTouch {
            v.put(
                ids::PANEL_MOBILE_EDITOR_GATE,
                UiNode::new(Role::Panel, "World Canvas")
                    .val("Editors work best on desktop or tablet."),
            );
            v.put(ids::BTN_CANVAS_EXIT, UiNode::new(Role::Button, "Back"));
            return;
        }
        let c = &self.canvas;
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
        for (id, t, label, tip) in tools {
            v.put(id, UiNode::new(Role::Tool, label).sel(c.tool == t).tip(tip));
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
                    .sel(c.tool == CanvasTool::Stamp(i as u8))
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
        let doc = c.pre_test.as_ref().unwrap_or(&c.doc);
        let fails = doc.validate(&self.cat.hazards);
        let status = validator_status(&fails);
        v.put(
            ids::BADGE_CANVAS_VALIDATOR,
            UiNode::new(Role::Badge, "Validator")
                .sel(c.expanded)
                .val(status)
                .err((!fails.is_empty()).then(|| "map invalid".to_owned()))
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
        v.put(ids::BTN_CANVAS_SAVE, UiNode::new(Role::Button, "Save"));
        v.put(ids::BTN_CANVAS_EXPORT, UiNode::new(Role::Button, "Export"));
        v.put(ids::BTN_CANVAS_IMPORT, UiNode::new(Role::Button, "Import"));
        v.put(ids::BTN_CANVAS_EXIT, UiNode::new(Role::Button, "Exit"));
        let readout = c.readout.clone().unwrap_or_else(|| {
            format!(
                "density {}% · spawns {}",
                c.doc.density_pct(),
                c.doc.spawns.len()
            )
        });
        v.put(
            ids::CANVAS_CANVAS_LEVEL,
            UiNode::new(Role::Canvas, format!("Level {}×{}", c.doc.w, c.doc.h)).val(readout),
        );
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

/// Prefab shapes as `(dx, dy, material name)`.
fn stamp_shape(i: u8) -> Vec<(i32, i32, &'static str)> {
    let rect = |w: i32, h: i32, fill: &'static str, rim: &'static str| {
        let mut v = Vec::new();
        for dy in 0..h {
            for dx in 0..w {
                let edge = dx == 0 || dy == 0 || dx == w - 1 || dy == h - 1;
                v.push((dx - w / 2, dy - h + 1, if edge { rim } else { fill }));
            }
        }
        v
    };
    match i {
        0 => rect(6, 6, "Gunpowder", "Wood"),
        1 => rect(3, 5, "Oil", "Metal"),
        2 => rect(10, 6, "Acid", "Metal"),
        3 => rect(9, 4, "Ice", "Ice"),
        _ => rect(5, 3, "Slime", "Slime"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::line;
    use crate::{Catalog, UiAction, UiModel, ids};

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
        m.update(UiAction::Click(ids::BTN_TITLE_WORLD_CANVAS.id()));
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
}

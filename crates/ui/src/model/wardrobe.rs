//! `screen.pixel_wardrobe` (UA §3.7): per-layer pixel grids, curated palette, presets,
//! epitaph and the anti-camouflage validator.

use super::{DocKind, NodeExt, Screen, UiModel, View};
use crate::docs::{self, SkinDoc};
use crate::ids::{self, QaId};
use crate::{CanvasOp, PaintedCell, Role, UiEffect, UiNode};

const PREVIEW_BGS: &[&str] = &["Dark Slate", "Glowing Lava", "Bright Ice"];
const WARDROBE_HISTORY: usize = 30;

#[derive(Clone, Debug)]
struct ActiveWardrobeStroke {
    layer: usize,
    last: (i32, i32),
    before: Option<SkinDoc>,
    undo_pushed: bool,
}

/// Type freely before putting a new colour on the grid. Changing a swatch
/// already in use needs an explicit pick and is undoable as one action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InkDraft {
    Fresh(usize, [u8; 3]),
    Replace([u8; 3]),
}

fn hex_label([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shelf {
    Palette,
    Inks,
    Outfits,
}

#[derive(Clone, Debug)]
pub struct WardrobeState {
    // Touch starts in a view-only portrait. Only the explicit edit action
    // exposes the grid, including for players entering from a room.
    shelf: Option<Shelf>,
    pub doc: SkinDoc,
    /// Index into [`docs::SKIN_LAYERS`].
    pub layer: u8,
    /// Paint value: 0 transparent, `1..=24` palette, 25 to 31 custom inks.
    pub colour: u8,
    hex: String,
    ink: Option<InkDraft>,
    preview_bg: u8,
    /// The preset last applied, until the next edit.
    preset: Option<String>,
    /// The assembled preview faces left (tap the preview to turn).
    pub facing_left: bool,
    undo: Vec<SkinDoc>,
    redo: Vec<SkinDoc>,
    active_stroke: Option<ActiveWardrobeStroke>,
}

impl WardrobeState {
    pub fn new(doc: SkinDoc) -> WardrobeState {
        WardrobeState {
            shelf: None,
            doc,
            layer: 1,
            colour: 1,
            hex: String::new(),
            ink: None,
            preview_bg: 0,
            preset: None,
            facing_left: false,
            undo: Vec::new(),
            redo: Vec::new(),
            active_stroke: None,
        }
    }

    fn prepare(&mut self, [r, g, b, a]: [u8; 4]) {
        self.ink = None;
        if a == 0 {
            self.colour = 0;
            return;
        }
        let rgb = [r, g, b];
        let used = self.doc.used_inks();
        if let Some(i) = self
            .doc
            .custom
            .iter()
            .enumerate()
            .position(|(i, c)| used[i] && *c == rgb)
        {
            self.colour = docs::CUSTOM_COLOUR + i as u8;
        } else if let Some(i) = used.iter().position(|used| !used) {
            self.ink = Some(InkDraft::Fresh(i, rgb));
            self.colour = docs::CUSTOM_COLOUR + i as u8;
        } else {
            self.ink = Some(InkDraft::Replace(rgb));
        }
    }

    fn restore_ink(&mut self) {
        self.ink = None;
        if let Some(i) = self
            .colour
            .checked_sub(docs::CUSTOM_COLOUR)
            .map(usize::from)
        {
            if self.doc.used_inks().get(i) == Some(&true) {
                self.hex = hex_label(self.doc.custom[i]);
            } else if let Some(rgba) = parse_hex(&self.hex) {
                self.prepare(rgba);
            } else {
                self.colour = 1;
            }
        }
    }
}

/// `#rrggbb` or `#rrggbbaa` (the `#` optional).
fn parse_hex(s: &str) -> Option<[u8; 4]> {
    let h = s.trim().trim_start_matches('#');
    if !(h.len() == 6 || h.len() == 8) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([
        byte(0)?,
        byte(2)?,
        byte(4)?,
        if h.len() == 8 { byte(6)? } else { 255 },
    ])
}

impl UiModel {
    pub(super) fn open_wardrobe(&mut self, back: Screen) -> Vec<UiEffect> {
        self.screen = Screen::PixelWardrobe;
        self.return_to = back;
        self.wardrobe = WardrobeState::new(self.skin.clone());
        Vec::new()
    }

    pub(super) fn wardrobe_type(&mut self, id: &QaId, text: String) {
        let w = &mut self.wardrobe;
        match id.as_str() {
            "input.wardrobe.hex" => {
                w.active_stroke = None;
                if let Some(rgba) = parse_hex(&text) {
                    w.prepare(rgba);
                } else if w.ink.take().is_some() {
                    w.colour = 1;
                }
                w.hex = text.chars().take(9).collect();
            }
            "input.wardrobe.epitaph" => {
                w.doc.epitaph = content::skin::sanitize_epitaph(&text);
            }
            _ => {}
        }
    }

    pub(super) fn wardrobe_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        let w = &mut self.wardrobe;
        if let Some(name) = s.strip_prefix("tab.wardrobe.slot.") {
            if let Some(i) = docs::SKIN_LAYERS.iter().position(|l| *l == name) {
                w.active_stroke = None;
                w.layer = i as u8;
            }
        } else if let Some(name) = s.strip_prefix("list.wardrobe.preset.") {
            if let Some((_, skin)) = self.cat.skins.iter().find(|(n, _)| n == name) {
                w.active_stroke = None;
                let before = w.doc.clone();
                if w.undo.len() >= WARDROBE_HISTORY {
                    w.undo.remove(0);
                }
                w.undo.push(before);
                w.redo.clear();
                // Presets only use the fixed palette. Keep custom paint and
                // the epitaph independent of the four outfit layers.
                w.doc.layers.clone_from(&skin.layers);
                w.restore_ink();
                w.preset = Some(name.to_owned());
            }
        } else if let Some(i) = s
            .strip_prefix("palette.wardrobe.color.")
            .and_then(|i| i.parse::<u8>().ok())
        {
            w.colour = i + 1;
            w.ink = None;
        } else if let Some(i) = s
            .strip_prefix("palette.wardrobe.custom.")
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&i| i < content::CUSTOM_SLOTS)
        {
            w.active_stroke = None;
            if let Some(InkDraft::Replace(rgb)) = w.ink {
                let before = w.doc.clone();
                w.doc.custom[i] = rgb;
                Self::wardrobe_push_undo(w, before);
            }
            if !matches!(w.ink, Some(InkDraft::Fresh(slot, _)) if slot == i) {
                w.hex = hex_label(w.doc.custom[i]);
                w.ink = None;
            }
            w.colour = docs::CUSTOM_COLOUR + i as u8;
        } else {
            match s {
                "btn.wardrobe.edit" | "tab.wardrobe.palette" => w.shelf = Some(Shelf::Palette),
                "tab.wardrobe.inks" => w.shelf = Some(Shelf::Inks),
                "tab.wardrobe.outfits" => w.shelf = Some(Shelf::Outfits),
                "btn.wardrobe.cancel" => return self.cancel_wardrobe(),
                "toggle.wardrobe.preview_bg" => {
                    w.preview_bg = (w.preview_bg + 1) % PREVIEW_BGS.len() as u8
                }
                "btn.wardrobe.eraser" => {
                    w.ink = None;
                    w.colour = 0;
                    w.active_stroke = None;
                }
                "btn.wardrobe.undo" => {
                    self.wardrobe_undo();
                }
                "btn.wardrobe.redo" => {
                    self.wardrobe_redo();
                }
                "btn.wardrobe.export" => {
                    let code = docs::share_code(docs::SKIN_CODE, &w.doc.to_bytes());
                    self.open_share(code);
                }
                "btn.wardrobe.import" => self.open_import(DocKind::Skin),
                "btn.wardrobe.save_back" => return self.wardrobe_save_back(),
                _ => {}
            }
        }
        Vec::new()
    }

    pub(super) fn editing_wardrobe_on_touch(&self) -> bool {
        self.layout == crate::LayoutMode::CompactTouch && self.wardrobe.shelf.is_some()
    }

    fn cancel_wardrobe(&mut self) -> Vec<UiEffect> {
        self.wardrobe.active_stroke = None;
        if self.wardrobe.doc != self.skin {
            self.open(super::Modal::ConfirmDiscard);
            return vec![];
        }
        self.leave_editor()
    }

    fn wardrobe_save_back(&mut self) -> Vec<UiEffect> {
        // The preview button says Back. Even after a layout change it
        // must never implicitly save, share, or discard a pending edit.
        if self.layout == crate::LayoutMode::CompactTouch && self.wardrobe.shelf.is_none() {
            return self.cancel_wardrobe();
        }
        if !self.wardrobe.doc.is_valid() {
            self.reject_derived(ids::ERR_WARDROBE_TOO_TRANSPARENT.id());
            return Vec::new();
        }
        self.skin = self.wardrobe.doc.clone();
        let bytes = self.skin.to_bytes();
        let mut out = Vec::new();
        if self.return_to == Screen::LobbyRoom
            && let Some(seat) = self.room.as_ref().and_then(|r| r.seat)
        {
            out.push(UiEffect::Lobby(proto::LobbyOp::SetSkin {
                seat,
                skin: Some(sim::BlobHash::of(&bytes)),
                tombstone: self.skin.tombstone_mask(),
            }));
        }
        out.insert(
            0,
            UiEffect::Storage(crate::StorageOp::Save {
                key: super::keys::SKIN.into(),
                bytes,
            }),
        );
        out.extend(self.leave_editor());
        out
    }

    pub(super) fn wardrobe_import(&mut self, text: &str) -> bool {
        match SkinDoc::from_code(text) {
            Some(s) => {
                let w = &mut self.wardrobe;
                w.active_stroke = None;
                let before = std::mem::replace(&mut w.doc, s);
                if w.undo.len() >= WARDROBE_HISTORY {
                    w.undo.remove(0);
                }
                w.undo.push(before);
                w.redo.clear();
                w.preset = None;
                w.ink = None;
                w.colour = 1;
                w.hex.clear();
                true
            }
            None => false,
        }
    }

    /// A tap (click, paint or finished drag) on `canvas.wardrobe.preview` turns the Artificer
    /// around; live-stroke events never do, so a drag can't flip it back and forth.
    pub(super) fn wardrobe_turn(&mut self, op: &CanvasOp) -> Vec<UiEffect> {
        let tap = matches!(
            op,
            CanvasOp::ClickAt { .. } | CanvasOp::Paint { .. } | CanvasOp::DragPath(_)
        );
        if tap && self.screen == Screen::PixelWardrobe {
            self.wardrobe.facing_left = !self.wardrobe.facing_left;
        }
        Vec::new()
    }

    /// The assembled Artificer: hat, robe and Focus together, live as you paint.
    fn view_wardrobe_preview(&self, v: &mut View) {
        let w = &self.wardrobe;
        v.put(
            ids::CANVAS_WARDROBE_PREVIEW,
            UiNode::new(Role::Canvas, "Your Artificer").val(if w.facing_left {
                "facing left"
            } else {
                "facing right"
            }),
        );
    }

    pub(super) fn wardrobe_undo(&mut self) -> bool {
        let w = &mut self.wardrobe;
        w.active_stroke = None;
        let Some(prev) = w.undo.pop() else {
            return false;
        };
        if w.redo.len() >= WARDROBE_HISTORY {
            w.redo.remove(0);
        }
        w.redo.push(std::mem::replace(&mut w.doc, prev));
        w.preset = None;
        w.restore_ink();
        true
    }

    pub(super) fn wardrobe_redo(&mut self) -> bool {
        let w = &mut self.wardrobe;
        w.active_stroke = None;
        let Some(next) = w.redo.pop() else {
            return false;
        };
        if w.undo.len() >= WARDROBE_HISTORY {
            w.undo.remove(0);
        }
        w.undo.push(std::mem::replace(&mut w.doc, next));
        w.preset = None;
        w.restore_ink();
        true
    }

    /// Number of undo snapshots currently stored on the Pixel Wardrobe stack.
    pub fn wardrobe_undo_len(&self) -> usize {
        self.wardrobe.undo.len()
    }

    fn wardrobe_paint_pts(w: &mut WardrobeState, l: usize, pts: &[(i32, i32)]) -> Vec<PaintedCell> {
        if matches!(w.ink, Some(InkDraft::Replace(_))) {
            return Vec::new();
        }
        let (lw, lh) = docs::SKIN_SIZES[l];
        let mut cells = Vec::new();
        for &(x, y) in pts {
            let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
                continue;
            };
            if x >= lw || y >= lh {
                continue;
            }
            let i = usize::from(y) * usize::from(lw) + usize::from(x);
            if let Some(px) = w.doc.layers[l].get_mut(i)
                && *px != w.colour
            {
                *px = w.colour;
                cells.push(PaintedCell { x, y, v: w.colour });
            }
        }
        if !cells.is_empty()
            && let Some(InkDraft::Fresh(slot, rgb)) = w.ink.take()
        {
            w.doc.custom[slot] = rgb;
        }
        cells
    }

    fn wardrobe_push_undo(w: &mut WardrobeState, before: SkinDoc) {
        if w.undo.len() >= WARDROBE_HISTORY {
            w.undo.remove(0);
        }
        w.undo.push(before);
        w.redo.clear();
        w.preset = None;
    }

    pub(super) fn wardrobe_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        let w = &mut self.wardrobe;
        let l = usize::from(w.layer.min(3));
        match op {
            CanvasOp::StrokeStart { x, y } => {
                w.active_stroke = None;
                let before = w.doc.clone();
                let cells = Self::wardrobe_paint_pts(w, l, &[(x, y)]);
                let undo_pushed = !cells.is_empty();
                let saved_before = if undo_pushed {
                    Self::wardrobe_push_undo(w, before);
                    None
                } else {
                    Some(before)
                };
                w.active_stroke = Some(ActiveWardrobeStroke {
                    layer: l,
                    last: (x, y),
                    before: saved_before,
                    undo_pushed,
                });
                return if cells.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_WARDROBE_GRID.id(),
                        cells,
                    }]
                };
            }
            CanvasOp::StrokeMove { x, y } => {
                let Some(mut stroke) = w.active_stroke.take() else {
                    return self.wardrobe_op(CanvasOp::StrokeStart { x, y });
                };
                if stroke.layer != l {
                    return self.wardrobe_op(CanvasOp::StrokeStart { x, y });
                }
                if (x, y) == stroke.last {
                    w.active_stroke = Some(stroke);
                    return Vec::new();
                }
                let seg = interpolate_segment(stroke.last, (x, y));
                let cells = Self::wardrobe_paint_pts(w, l, &seg);
                if !cells.is_empty()
                    && !stroke.undo_pushed
                    && let Some(b) = stroke.before.take()
                {
                    Self::wardrobe_push_undo(w, b);
                    stroke.undo_pushed = true;
                }
                stroke.last = (x, y);
                w.active_stroke = Some(stroke);
                return if cells.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_WARDROBE_GRID.id(),
                        cells,
                    }]
                };
            }
            CanvasOp::StrokeEnd { x, y } => {
                let Some(mut stroke) = w.active_stroke.take() else {
                    return Vec::new();
                };
                if stroke.layer != l || (x, y) == stroke.last {
                    return Vec::new();
                }
                let seg = interpolate_segment(stroke.last, (x, y));
                let cells = Self::wardrobe_paint_pts(w, l, &seg);
                if !cells.is_empty()
                    && !stroke.undo_pushed
                    && let Some(b) = stroke.before.take()
                {
                    Self::wardrobe_push_undo(w, b);
                }
                return if cells.is_empty() {
                    Vec::new()
                } else {
                    vec![UiEffect::Painted {
                        canvas: ids::CANVAS_WARDROBE_GRID.id(),
                        cells,
                    }]
                };
            }
            _ => {}
        }
        w.active_stroke = None;
        let pts: Vec<(i32, i32)> = match op {
            CanvasOp::Paint { x, y } | CanvasOp::ClickAt { x, y } => vec![(x, y)],
            CanvasOp::DragPath(p) => {
                let p: Vec<(i32, i32)> = p.into_iter().take(1024).collect();
                if p.len() < 2 {
                    p
                } else {
                    // Every pixel on the polyline; segments are short on a ≤16 px grid.
                    p.windows(2)
                        .flat_map(|s| interpolate_segment(s[0], s[1]))
                        .collect()
                }
            }
            CanvasOp::StrokeStart { .. }
            | CanvasOp::StrokeMove { .. }
            | CanvasOp::StrokeEnd { .. } => unreachable!(),
        };
        let before = w.doc.clone();
        let cells = Self::wardrobe_paint_pts(w, l, &pts);
        if cells.is_empty() {
            return Vec::new();
        }
        Self::wardrobe_push_undo(w, before);
        vec![UiEffect::Painted {
            canvas: ids::CANVAS_WARDROBE_GRID.id(),
            cells,
        }]
    }

    pub(super) fn view_wardrobe(&self, v: &mut View) {
        if self.layout == crate::LayoutMode::CompactTouch && self.wardrobe.shelf.is_none() {
            v.put(
                ids::BTN_WARDROBE_EDIT,
                UiNode::new(Role::Button, "Edit outfit"),
            );
            v.put(
                ids::PANEL_MOBILE_EDITOR_GATE,
                UiNode::new(Role::Panel, "Pixel Wardrobe")
                    .val(if self.profile.needs_update {
                         "Reload to update. Export new edits first. Room players can see your art and save it in replays."
                    }else if self.profile.session_without_backup() {
                         "Outfit changes last until you quit. Room players can see your art and save it in replays."
                    }else if self.profile.session_only {
                         "Session only. Export your outfit to keep it. Room players can see your art and save it in replays."
                    }else{
                         "Pick a look or paint your own. Saved art is visible to room players and in their replays."
                    }),
            );
            self.view_wardrobe_preview(v);
            v.put(
                ids::BTN_WARDROBE_SAVE_BACK,
                UiNode::new(Role::Button, "Back"),
            );
            return;
        }
        let w = &self.wardrobe;
        for (i, name) in docs::SKIN_LAYERS.iter().enumerate() {
            let (lw, lh) = docs::SKIN_SIZES[i];
            v.named(
                ids::TAB_WARDROBE_SLOT,
                name,
                UiNode::new(Role::Tab, *name)
                    .sel(usize::from(w.layer) == i)
                    .val(format!("{lw}×{lh}")),
            );
        }
        for (i, (name, _)) in self.cat.skins.iter().enumerate() {
            let label = docs::SKIN_PRESET_LABELS
                .get(i)
                .copied()
                .unwrap_or(name.as_str());
            v.named(
                ids::LIST_WARDROBE_PRESET,
                name,
                UiNode::new(Role::Card, label).sel(w.preset.as_deref() == Some(name)),
            );
        }
        self.view_wardrobe_preview(v);
        let l = usize::from(w.layer.min(3));
        let (lw, lh) = docs::SKIN_SIZES[l];
        let filled = w.doc.layers[l].iter().filter(|&&p| w.doc.opaque(p)).count();
        let replacing = matches!(w.ink, Some(InkDraft::Replace(_)));
        v.put(
            ids::CANVAS_WARDROBE_GRID,
            UiNode::new(Role::Canvas, format!("{} {lw}×{lh}", docs::SKIN_LAYERS[l]))
                .on(!replacing)
                .val(format!("{filled}/{} px", usize::from(lw) * usize::from(lh))),
        );
        for i in 0..usize::from(docs::PALETTE_LEN) {
            v.fam(
                ids::PALETTE_WARDROBE_COLOR,
                i,
                UiNode::new(Role::Swatch, format!("Color {}", i + 1))
                    .sel(!replacing && usize::from(w.colour) == i + 1),
            );
        }
        let used = w.doc.used_inks();
        let status = if let Some(InkDraft::Replace(rgb)) = w.ink {
            format!(
                "Choose a swatch to replace with {}. Undo restores it.",
                hex_label(rgb)
            )
        } else if let Some(InkDraft::Fresh(_, rgb)) = w.ink {
            format!("Paint to keep {}.", hex_label(rgb))
        } else if !used.contains(&true) {
            "Type a hex colour, then paint.".to_owned()
        } else {
            format!("{} of 7 in use", used.iter().filter(|&&s| s).count())
        };
        v.put(
            ids::READOUT_WARDROBE_INKS,
            UiNode::new(Role::Readout, "Custom").val(status),
        );
        for (i, (&present, &rgb)) in used.iter().zip(&w.doc.custom).enumerate() {
            let current = match w.ink {
                Some(InkDraft::Fresh(slot, rgb)) if slot == i => Some(rgb),
                _ => present.then_some(rgb),
            };
            let colour = current.map(hex_label).unwrap_or_default();
            let action = if replacing { "Replace" } else { "Paint with" };
            let label = if current.is_some() {
                format!("{action} {colour}")
            } else {
                "Unused ink".into()
            };
            v.fam(
                ids::PALETTE_WARDROBE_CUSTOM,
                i,
                UiNode::new(Role::Swatch, label)
                    .val(colour)
                    .on(current.is_some())
                    .sel(
                        !replacing && usize::from(w.colour) == usize::from(docs::CUSTOM_COLOUR) + i,
                    ),
            );
        }
        v.put(
            ids::INPUT_WARDROBE_HEX,
            UiNode::new(Role::TextInput, "Custom Hex").val(w.hex.clone())
                .tip("Type #ff8844 or another RGB colour. Each new ink gets a free swatch. End with 00 to erase."),
        );
        v.put(
            ids::INPUT_WARDROBE_EPITAPH,
            UiNode::new(Role::TextInput, "Epitaph").val(w.doc.epitaph.clone()),
        );
        v.put(
            ids::TOGGLE_WARDROBE_PREVIEW_BG,
            UiNode::new(Role::Toggle, "Preview Background")
                .sel(w.preview_bg != 0)
                .val(PREVIEW_BGS[usize::from(w.preview_bg) % PREVIEW_BGS.len()]),
        );
        // Use the exact match threshold. Opaque pixels outside the body never count.
        let count = w.doc.core_pixels();
        let minimum = content::skin::CORE_MIN_OPAQUE;
        let ok = count >= minimum;
        v.put(
            ids::BADGE_WARDROBE_VALIDATOR,
            UiNode::new(Role::Badge, "Visibility")
                .val(if ok {
                    "pass".to_owned()
                } else {
                    format!("{count}/{minimum}")
                })
                .err((!ok).then(|| "too sparse".to_owned())),
        );
        if !ok {
            v.error(
                ids::ERR_WARDROBE_TOO_TRANSPARENT,
                &format!(
                    "{}Paint over {} gold {} on the robe with any colour.",
                    if l == 1 { "" } else { "Select Robe. " },
                    minimum - count,
                    if minimum - count == 1 { "dot" } else { "dots" }
                ),
            );
        }
        v.put(
            ids::BTN_WARDROBE_ERASER,
            UiNode::new(Role::Button, "Eraser")
                .sel(!replacing && w.colour == 0)
                .tip("Erase pixels. Choose a colour to paint again."),
        );
        v.put(
            ids::BTN_WARDROBE_UNDO,
            UiNode::new(Role::Button, "Undo")
                .on(!w.undo.is_empty())
                .tip("Undo the last stroke or preset (Ctrl+Z)."),
        );
        v.put(
            ids::BTN_WARDROBE_REDO,
            UiNode::new(Role::Button, "Redo")
                .on(!w.redo.is_empty())
                .tip("Restore the last undo (Ctrl+Y)."),
        );
        v.put(
            ids::BTN_WARDROBE_EXPORT,
            UiNode::new(Role::Button, "Export"),
        );
        v.put(
            ids::BTN_WARDROBE_IMPORT,
            UiNode::new(Role::Button, "Import"),
        );
        v.put(
            ids::BTN_WARDROBE_CANCEL,
            UiNode::new(Role::Button, "Cancel").tip("Leave without saving or sharing changes. Esc"),
        );
        let save_label = if self.editing_wardrobe_on_touch() {
            "Save"
        } else {
            "Save & Back"
        };
        v.put(
            ids::BTN_WARDROBE_SAVE_BACK,
            UiNode::new(Role::Button, save_label).tip(
                "Joining a room shares saved art with its players and their replays. Your epitaph stays local unless you export it.",
            ),
        );
        if self.layout == crate::LayoutMode::CompactTouch
            && let Some(page) = w.shelf
        {
            for (key, label, tab) in [
                (ids::TAB_WARDROBE_PALETTE, "Colours", Shelf::Palette),
                (ids::TAB_WARDROBE_INKS, "Custom", Shelf::Inks),
                (ids::TAB_WARDROBE_OUTFITS, "Outfits", Shelf::Outfits),
            ] {
                v.put(key, UiNode::new(Role::Tab, label).sel(page == tab));
            }
            v.nodes.retain(|id, _| {
                let s = id.as_str();
                if s.starts_with("palette.wardrobe.color.") {
                    return page == Shelf::Palette;
                }
                if s.starts_with("palette.wardrobe.custom.")
                    || matches!(s, "input.wardrobe.hex" | "readout.wardrobe.inks")
                {
                    return page == Shelf::Inks;
                }
                if s.starts_with("list.wardrobe.preset.")
                    || matches!(s, "input.wardrobe.epitaph" | "toggle.wardrobe.preview_bg")
                {
                    return page == Shelf::Outfits;
                }
                true
            });
        }
    }
}

fn interpolate_segment(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
    (0..=n)
        .map(|k| (a.0 + (b.0 - a.0) * k / n, a.1 + (b.1 - a.1) * k / n))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::parse_hex;
    use crate::{CanvasOp, Catalog, LayoutMode, UiAction, UiModel, ids};

    fn preview_value(m: &UiModel) -> Option<String> {
        m.view()
            .nodes
            .get(&ids::CANVAS_WARDROBE_PREVIEW.id())
            .and_then(|n| n.value.clone())
    }

    #[test]
    fn assembled_preview_shows_on_desktop_and_mobile_and_turns_on_tap() {
        for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.set_layout(layout);
            assert_eq!(preview_value(&m), None, "{layout:?}: only in the wardrobe");
            m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
            assert_eq!(
                preview_value(&m).as_deref(),
                Some("facing right"),
                "{layout:?}"
            );
            m.update(UiAction::Canvas {
                id: ids::CANVAS_WARDROBE_PREVIEW.id(),
                op: CanvasOp::ClickAt { x: 3, y: 4 },
            });
            assert_eq!(
                preview_value(&m).as_deref(),
                Some("facing left"),
                "{layout:?}"
            );
            // Turning is a view choice: the skin is untouched and still saves.
            assert_eq!(m.skin_doc(), &m.wardrobe.doc);
            m.update(UiAction::Canvas {
                id: ids::CANVAS_WARDROBE_PREVIEW.id(),
                op: CanvasOp::DragPath(vec![(0, 0), (5, 5)]),
            });
            assert_eq!(
                preview_value(&m).as_deref(),
                Some("facing right"),
                "{layout:?}"
            );
            for op in [
                CanvasOp::StrokeStart { x: 1, y: 1 },
                CanvasOp::StrokeMove { x: 2, y: 2 },
                CanvasOp::StrokeEnd { x: 3, y: 3 },
            ] {
                m.update(UiAction::Canvas {
                    id: ids::CANVAS_WARDROBE_PREVIEW.id(),
                    op,
                });
            }
            assert_eq!(
                preview_value(&m).as_deref(),
                Some("facing right"),
                "{layout:?}: live-stroke events never turn it"
            );
        }
    }

    #[test]
    fn mobile_preview_back_does_not_save_or_equip_artwork() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.set_layout(LayoutMode::CompactTouch);
        m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
        m.update(UiAction::Canvas {
            id: ids::CANVAS_WARDROBE_PREVIEW.id(),
            op: CanvasOp::ClickAt { x: 3, y: 7 },
        });
        let effects = m.update(UiAction::Click(ids::BTN_WARDROBE_SAVE_BACK.id()));
        assert!(
            effects
                .iter()
                .all(|e| !matches!(e, crate::UiEffect::Storage(_) | crate::UiEffect::Lobby(_)))
        );
        assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());
    }

    #[test]
    fn escape_or_back_never_equips_an_outfit_even_after_switching_layout() {
        use crate::UiEffect;
        for (initial, exit) in [
            (LayoutMode::Desktop, LayoutMode::Desktop),
            (LayoutMode::Desktop, LayoutMode::CompactTouch),
            (LayoutMode::CompactTouch, LayoutMode::Desktop),
            (LayoutMode::CompactTouch, LayoutMode::CompactTouch),
        ] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
            let original = m.saved_skin_doc().clone();
            m.set_layout(initial);
            m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
            // An unchanged visit must not turn into an opt-in either.
            let effects = m.update(UiAction::Key("Escape".into()));
            assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());
            assert!(
                effects
                    .iter()
                    .all(|e| !matches!(e, UiEffect::Storage(_) | UiEffect::Lobby(_)))
            );
            m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
            if initial == LayoutMode::CompactTouch {
                m.update(UiAction::Click(ids::BTN_WARDROBE_EDIT.id()));
            }
            m.wardrobe.doc.epitaph = "Still a draft".into();
            m.set_layout(exit);
            let effects = m.update(UiAction::Key("Escape".into()));
            assert_eq!(m.modals(), &[crate::model::Modal::ConfirmDiscard]);
            assert!(
                effects
                    .iter()
                    .all(|e| !matches!(e, UiEffect::Storage(_) | UiEffect::Lobby(_)))
            );
            assert_eq!(m.saved_skin_doc(), &original);
            m.update(UiAction::Click(ids::BTN_DISCARD_CANCEL.id()));
            assert_eq!(m.skin_doc().epitaph, "Still a draft");
            m.update(UiAction::Key("Escape".into()));
            let effects = m.update(UiAction::Click(ids::BTN_DISCARD_CONFIRM.id()));
            assert_eq!(m.saved_skin_doc(), &original);
            assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());
            assert!(
                effects
                    .iter()
                    .all(|e| !matches!(e, UiEffect::Storage(_) | UiEffect::Lobby(_)))
            );
        }
    }

    #[test]
    fn touch_edits_require_explicit_save_and_invalid_drafts_stay_open() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
        m.set_layout(LayoutMode::CompactTouch);
        m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
        assert!(!m.view().nodes.contains_key(&ids::CANVAS_WARDROBE_GRID.id()));
        m.update(UiAction::Click(ids::BTN_WARDROBE_EDIT.id()));
        assert!(m.view().nodes.contains_key(&ids::CANVAS_WARDROBE_GRID.id()));
        let saved = m.saved_skin_doc().clone();
        m.wardrobe.doc.layers[0].fill(0);
        m.wardrobe.doc.layers[1].fill(0);
        let save = m.update(UiAction::Click(ids::BTN_WARDROBE_SAVE_BACK.id()));
        assert!(
            save.iter()
                .all(|e| !matches!(e, crate::UiEffect::Storage(_) | crate::UiEffect::Lobby(_)))
        );
        assert!(!m.skin_doc().is_valid());
        assert!(
            m.view()
                .nodes
                .contains_key(&ids::ERR_WARDROBE_TOO_TRANSPARENT.id())
        );
        assert_eq!(m.saved_skin_doc(), &saved);
        m.update(UiAction::Key("Escape".to_owned()));
        assert_eq!(m.modals(), &[crate::model::Modal::ConfirmDiscard]);
        m.update(UiAction::Click(ids::BTN_DISCARD_CONFIRM.id()));
        assert_eq!(m.saved_skin_doc(), &saved);
        assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());
    }

    #[test]
    fn preview_id_is_owed_on_both_layouts() {
        assert_eq!(ids::CANVAS_WARDROBE_PREVIEW.scope(), crate::Scope::Both);
        assert_eq!(ids::CANVAS_WARDROBE_GRID.scope(), crate::Scope::Both);
    }

    #[test]
    fn hex_parses() {
        assert_eq!(parse_hex("#ff0080"), Some([255, 0, 128, 255]));
        assert_eq!(parse_hex("00000000"), Some([0, 0, 0, 0]));
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("#gg0000"), None);
    }

    #[test]
    fn custom_inks_preserve_earlier_layers_and_replace_only_on_an_explicit_pick() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
        let hex = |text: String| UiAction::Type {
            id: ids::INPUT_WARDROBE_HEX.id(),
            text,
        };
        let touch = |x| UiAction::Canvas {
            id: ids::CANVAS_WARDROBE_GRID.id(),
            op: CanvasOp::ClickAt { x, y: 0 },
        };
        for i in 0..7u8 {
            let name = crate::docs::SKIN_LAYERS[usize::from(i % 4)];
            m.update(UiAction::Click(ids::TAB_WARDROBE_SLOT.named(name).unwrap()));
            let before = m.skin_doc().to_bytes();
            m.update(hex(format!("#33{i:02x}aa")));
            assert_eq!(
                m.skin_doc().to_bytes(),
                before,
                "typing alone cannot alter art"
            );
            m.update(touch(i32::from(i)));
            assert_eq!(
                m.skin_doc().layers[usize::from(i % 4)][usize::from(i)],
                25 + i
            );
            assert_eq!(m.skin_doc().custom[usize::from(i)], [51, i, 170]);
            assert_eq!(m.skin_doc().custom[0], [51, 0, 170]);
        }
        let full = m.skin_doc().clone();
        let share = crate::docs::share_code(crate::docs::SKIN_CODE, &full.to_bytes());
        assert_eq!(crate::docs::SkinDoc::from_code(&share), Some(full.clone()));
        let canonical = content::Skin::from_share_code(&share).unwrap();
        assert_eq!(canonical, full.match_skin().unwrap());
        assert_eq!(canonical.custom, full.custom);
        m.update(hex("#3303aa".into()));
        assert_eq!(m.wardrobe.colour, 28);
        assert!(m.view().nodes[&ids::CANVAS_WARDROBE_GRID.id()].enabled);
        m.update(hex("#88aa22".into()));
        assert!(!m.view().nodes[&ids::CANVAS_WARDROBE_GRID.id()].enabled);
        m.update(touch(0));
        assert_eq!(&full, m.skin_doc());
        m.update(UiAction::Click(ids::PALETTE_WARDROBE_CUSTOM.at(3).unwrap()));
        let mut changed = full.clone();
        changed.custom[3] = [136, 170, 34];
        assert_eq!(m.skin_doc(), &changed);
        m.update(UiAction::Click(ids::BTN_WARDROBE_UNDO.id()));
        assert_eq!(&full, m.skin_doc());
        m.update(UiAction::Click(ids::BTN_WARDROBE_REDO.id()));
        assert_eq!(&changed, m.skin_doc());
        assert!(m.wardrobe_import(&share));
        assert_eq!(&full, m.skin_doc());
    }

    #[test]
    fn custom_ink_hole_is_reusable_after_its_last_pixel_is_erased() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
        let tap = |x| UiAction::Canvas {
            id: ids::CANVAS_WARDROBE_GRID.id(),
            op: CanvasOp::ClickAt { x, y: 4 },
        };
        let colour = |s: &str| UiAction::Type {
            id: ids::INPUT_WARDROBE_HEX.id(),
            text: s.to_owned(),
        };
        m.update(colour("#000000"));
        m.update(tap(2));
        m.update(tap(3));
        m.update(UiAction::Click(ids::BTN_WARDROBE_ERASER.id()));
        m.update(tap(2));
        m.update(colour("#aa2233"));
        m.update(tap(4));
        assert_eq!(m.skin_doc().layers[1][52], 26);
        m.update(UiAction::Click(ids::BTN_WARDROBE_ERASER.id()));
        m.update(tap(3));
        m.update(colour("#777777"));
        m.update(tap(2));
        assert_eq!(m.skin_doc().layers[1][50], 25);
        assert_eq!(m.skin_doc().custom[0], [119; 3]);
        assert_eq!(m.skin_doc().custom[1], [0xaa, 0x22, 0x33]);
        m.update(UiAction::Click(ids::BTN_WARDROBE_UNDO.id()));
        m.update(UiAction::Click(ids::BTN_WARDROBE_UNDO.id()));
        assert_eq!(m.skin_doc().layers[1][51], 25);
        assert_eq!(m.skin_doc().custom[0], [0; 3]);
    }

    #[test]
    fn eraser_and_presets_leave_custom_paint_intact() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
        let hex = |s: &str| UiAction::Type {
            id: ids::INPUT_WARDROBE_HEX.id(),
            text: s.to_owned(),
        };
        let paint = |x| UiAction::Canvas {
            id: ids::CANVAS_WARDROBE_GRID.id(),
            op: CanvasOp::ClickAt { x, y: 4 },
        };
        m.update(hex("#aabbcc"));
        m.update(UiAction::Click(
            ids::LIST_WARDROBE_PRESET.named("cinder_friar").unwrap(),
        ));
        m.update(paint(4));
        m.update(hex("#00000000"));
        m.update(paint(5));
        let art = m.skin_doc().match_skin().unwrap();
        assert_eq!(art.custom[0], [0xaa, 0xbb, 0xcc]);
        assert_eq!(&art.robe[52..54], &[crate::docs::CUSTOM_COLOUR, 0]);
        m.update(UiAction::Click(ids::BTN_WARDROBE_UNDO.id()));
        assert_ne!(m.skin_doc().layers[1][53], 0);
        m.update(UiAction::Click(ids::BTN_WARDROBE_REDO.id()));
        assert_eq!(m.skin_doc().match_skin().unwrap(), art);
    }

    #[test]
    fn live_drag_paint_mutates_wardrobe_before_release_with_single_undo() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
        m.update(UiAction::Click(ids::PALETTE_WARDROBE_COLOR.at(5).unwrap()));
        let before = m.skin_doc().clone();
        assert_eq!(m.wardrobe_undo_len(), 0);

        // Press and drag across the robe 12×12 grid WITHOUT releasing (no StrokeEnd yet).
        let eff_start = m.update(UiAction::Canvas {
            id: ids::CANVAS_WARDROBE_GRID.id(),
            op: CanvasOp::StrokeStart { x: 1, y: 1 },
        });
        assert!(!eff_start.is_empty(), "StrokeStart must paint live");
        let eff_move = m.update(UiAction::Canvas {
            id: ids::CANVAS_WARDROBE_GRID.id(),
            op: CanvasOp::StrokeMove { x: 5, y: 1 },
        });
        assert!(!eff_move.is_empty(), "StrokeMove must paint live");
        // Verify interpolated pixels mutated BEFORE StrokeEnd!
        for x in 1..=5usize {
            assert_eq!(
                m.skin_doc().layers[1][12 + x],
                6,
                "pixel ({x}, 1) must already be painted before mouse release"
            );
        }
        assert_eq!(
            m.wardrobe_undo_len(),
            1,
            "continuous drag must push exactly 1 Undo snapshot"
        );

        m.update(UiAction::Canvas {
            id: ids::CANVAS_WARDROBE_GRID.id(),
            op: CanvasOp::StrokeEnd { x: 5, y: 1 },
        });
        assert_eq!(m.wardrobe_undo_len(), 1);

        // A single Ctrl+Z reverts the entire continuous drag cleanly.
        m.update(UiAction::Key("Ctrl+KeyZ".into()));
        assert_eq!(
            m.skin_doc(),
            &before,
            "single Undo must revert entire continuous Wardrobe drag"
        );
        assert_eq!(m.wardrobe_undo_len(), 0);
    }
}

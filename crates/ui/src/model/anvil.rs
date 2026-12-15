//! `modal.anvil` (`Items-2`, `items-spec.md` §2 & §5): 16×16 custom crafted-item / spell icon
//! pixel painter UI model built directly on top of `Items-1-codec` (`content::items` &
//! `content::pixel`).
//!
//! Pure, deterministic, integer-only, panic-free on any untrusted share code or input.
//!
//! - Pixel encoding (`Codec-1`): `0` transparent, `1..=24` frozen [`CURATED_PALETTE`],
//!   `25..=31` seven custom RGB slots (`CustomPalette`).
//! - Validation (`items-spec.md` §0 & §2): `16×16` (`256` bytes), each `0..=31`, at least `16`
//!   opaque pixels (`ITEM_MIN_OPAQUE`).
//! - Standalone item-art share code (`artificer-spec.md` §12 prefix family): `ari1.<lowercase hex>`
//!   wrapping `[ITEM_ART_FORMAT = 1] ++ postcard(ItemArt)`. Legacy `bs*` codes (including `bsi1.`)
//!   are rejected cleanly as [`ItemArtCodeError::OldCode`].
//! - Per-custom-book persistence: stored as `Items-1-codec` Format 1 cosmetic looks blobs
//!   (`encode_looks_blob` / `decode_looks_blob`) under storage keys `looks.0`..`looks.2`.

use content::items::{
    ITEM_HEIGHT, ITEM_MIN_OPAQUE, ITEM_PIXEL_COUNT, ITEM_WIDTH, ItemKind, ItemLook, ItemLooks,
    decode_spellbook_doc_code_lenient, validate_item_look,
};
use content::pixel::{
    CURATED_PALETTE, CURATED_PALETTE_LEN, CUSTOM_SLOT_START, CUSTOM_SLOTS, CustomPalette,
    MAX_PIXEL_INDEX, ShareCodeError, TRANSPARENT, count_opaque, decode_hex_share_code,
    decode_postcard_exact, encode_hex_share_code, encode_postcard, validate_min_opaque,
};
use serde::{Deserialize, Serialize};

mod inks;
pub use inks::used_inks;
pub(super) use inks::used_palette;

use super::forge::BookSel;
use super::{DocKind, Modal, NodeExt, UiModel, View};
use crate::ids::{self, QaId};
use crate::{CanvasOp, PaintedCell, Role, UiEffect, UiNode};

/// Wire format byte for standalone 16×16 Anvil item-art share codes.
pub const ITEM_ART_FORMAT: u8 = 1;
/// Artificers share-code prefix for standalone 16×16 item art (`artificer-spec.md` §12).
pub const ITEM_ART_CODE_PREFIX: &str = "ari1";
/// Maximum decoded byte length for a standalone `ItemArt` payload.
pub const ITEM_ART_MAX_BYTES: usize = 512;
/// Maximum raw UTF-8 length accepted when parsing an `ari1.` share code.
pub const ITEM_ART_MAX_CODE_LEN: usize = 2048;
/// Undo/redo history depth cap.
const HISTORY_CAP: usize = 64;

/// Default custom RGB palette accents when a book has all-zero custom slots.
pub const DEFAULT_CUSTOM_PALETTE: CustomPalette = [
    [0xFF, 0x6B, 0x4A], // 25: molten coral
    [0xFF, 0xA8, 0x26], // 26: forge amber
    [0x4D, 0xF0, 0xA0], // 27: alchemical mint
    [0x5E, 0xB8, 0xFF], // 28: storm azure
    [0xD8, 0x6C, 0xFF], // 29: astral violet
    [0xFF, 0x5C, 0xA8], // 30: rune rose
    [0xF5, 0xE6, 0xB3], // 31: gilded ivory
];

/// Self-contained 16×16 item art payload for standalone `ari1.<hex>` share codes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemArt {
    /// Built-in [`ItemKind`] discriminant (`0..=11`).
    pub kind: u8,
    /// Seven custom RGB slots addressed by pixel indices `25..=31`.
    pub custom: CustomPalette,
    /// `16×16` row-major indexed pixels (`256` bytes, `0..=31`, `>= 16` opaque).
    pub pixels: Vec<u8>,
}

impl ItemArt {
    /// Validates `kind` (`0..=11`), `16×16` dimensions, `0..=31` pixel indices, and `>= 16` opaque.
    pub fn validate(&self) -> Result<(), ItemArtCodeError> {
        let look = ItemLook {
            kind: self.kind,
            pixels: Some(self.pixels.clone()),
        };
        validate_item_look(0, &look).map_err(|_| ItemArtCodeError::InvalidArt)?;
        validate_min_opaque(
            ITEM_WIDTH as u16,
            ITEM_HEIGHT as u16,
            &self.pixels,
            ITEM_MIN_OPAQUE,
        )
        .map_err(|_| ItemArtCodeError::InvalidArt)?;
        Ok(())
    }

    /// Converts into an [`ItemLook`] validated by `Items-1-codec`.
    pub fn to_item_look(&self) -> Result<ItemLook, ItemArtCodeError> {
        let kind = ItemKind::from_u8(self.kind).ok_or(ItemArtCodeError::InvalidArt)?;
        ItemLook::from_pixels(kind, self.pixels.clone()).map_err(|_| ItemArtCodeError::InvalidArt)
    }
}

/// Why an `ari1.` item-art share code failed to encode or decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemArtCodeError {
    /// Retired legacy `bs*` prefix (`bsi1.`, `bsb1.`, ...).
    OldCode,
    /// Wrong prefix, bad hex, size limit exceeded, unknown format tag, or corrupt postcard.
    Malformed,
    /// Decoded wire structure, but invalid `ItemKind`, bad pixel index `>= 32`, or `< 16` opaque.
    InvalidArt,
}

/// Encodes a validated 16×16 [`ItemArt`] as an `ari1.<lowercase hex>` share code.
pub fn encode_item_art_code(art: &ItemArt) -> Result<String, ItemArtCodeError> {
    art.validate()?;
    let body =
        encode_postcard(art, ITEM_ART_MAX_BYTES - 1).map_err(|_| ItemArtCodeError::Malformed)?;
    let mut framed = Vec::with_capacity(1 + body.len());
    framed.push(ITEM_ART_FORMAT);
    framed.extend_from_slice(&body);
    Ok(encode_hex_share_code(ITEM_ART_CODE_PREFIX, &framed))
}

/// Strictly decodes and validates an `ari1.<hex>` share code (whitespace ignored, case-insensitive).
/// Refuses legacy `bs*` codes with [`ItemArtCodeError::OldCode`] and never panics on any input.
pub fn decode_item_art_code(code: &str) -> Result<ItemArt, ItemArtCodeError> {
    if code.len() > ITEM_ART_MAX_CODE_LEN {
        return Err(ItemArtCodeError::Malformed);
    }
    let bytes = decode_hex_share_code(ITEM_ART_CODE_PREFIX, code, ITEM_ART_MAX_BYTES).map_err(
        |e| match e {
            ShareCodeError::OldCode => ItemArtCodeError::OldCode,
            ShareCodeError::Malformed => ItemArtCodeError::Malformed,
        },
    )?;
    let (&format, body) = bytes.split_first().ok_or(ItemArtCodeError::Malformed)?;
    if format != ITEM_ART_FORMAT {
        return Err(ItemArtCodeError::Malformed);
    }
    let art: ItemArt = decode_postcard_exact(body, ITEM_ART_MAX_BYTES - 1)
        .map_err(|_| ItemArtCodeError::Malformed)?;
    art.validate()?;
    Ok(art)
}

/// Active painting tool in the 16×16 Anvil painter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnvilTool {
    Pencil,
    Eraser,
    Fill,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AnvilSnapshot {
    kind: ItemKind,
    pixels: [u8; ITEM_PIXEL_COUNT],
    custom: CustomPalette,
}

#[derive(Clone, Debug)]
struct ActiveAnvilStroke {
    tool: AnvilTool,
    last: (i32, i32),
    before: Option<AnvilSnapshot>,
    undo_pushed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shelf {
    Palette,
    Inks,
    Shapes,
}

/// State of the 16×16 Anvil Item Painter modal.
#[derive(Clone, Debug)]
pub struct AnvilState {
    pub kind: ItemKind,
    pub pixels: [u8; ITEM_PIXEL_COUNT],
    pub custom: CustomPalette,
    pub tool: AnvilTool,
    /// Selected opaque palette index (`1..=24` curated, `25..=31` custom).
    pub color: u8,
    /// Active custom palette slot (`0..7`) edited by `input.anvil.hex`.
    pub custom_slot: u8,
    pub hex: String,
    pub mirror_x: bool,
    pub slot: u8,
    pub book_sel: BookSel,
    pub preset: Option<&'static str>,
    pub rev: u32,
    undo: Vec<AnvilSnapshot>,
    redo: Vec<AnvilSnapshot>,
    active_stroke: Option<ActiveAnvilStroke>,
    shelf: Shelf,
}

impl Default for AnvilState {
    fn default() -> Self {
        let kind = ItemKind::SignetRing;
        let custom = DEFAULT_CUSTOM_PALETTE;
        Self {
            kind,
            pixels: *kind.template_pixels(),
            custom,
            tool: AnvilTool::Pencil,
            color: 16, // Forge Ember
            custom_slot: 0,
            hex: fmt_hex(custom[0]),
            mirror_x: false,
            slot: 0,
            book_sel: BookSel::Custom(0),
            preset: None,
            rev: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            active_stroke: None,
            shelf: Shelf::Palette,
        }
    }
}

impl AnvilState {
    /// Creates an editor session loaded from `look` and `custom`.
    pub fn from_slot(book_sel: BookSel, slot: u8, looks: &ItemLooks) -> Self {
        let clamped_slot = slot.min((sim::SLOTS - 1) as u8);
        let look = &looks.items[usize::from(clamped_slot)];
        let kind = look
            .item_kind()
            .or_else(|| ItemKind::default_for_slot(clamped_slot))
            .unwrap_or(ItemKind::SignetRing);
        let mut pixels = *kind.template_pixels();
        if let Some(px) = look.effective_pixels()
            && px.len() == ITEM_PIXEL_COUNT
        {
            pixels.copy_from_slice(px);
        }
        // Black is a valid ink, even when it is the only one used.
        let custom = if looks.custom == [[0; 3]; CUSTOM_SLOTS]
            && !looks.items.iter().any(|look| inks::item_inks(look) != 0)
        {
            DEFAULT_CUSTOM_PALETTE
        } else {
            looks.custom
        };
        Self {
            kind,
            pixels,
            custom,
            tool: AnvilTool::Pencil,
            color: 16,
            custom_slot: 0,
            hex: fmt_hex(custom[0]),
            mirror_x: false,
            slot: clamped_slot,
            book_sel,
            preset: None,
            rev: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            active_stroke: None,
            shelf: Shelf::Palette,
        }
    }

    /// Number of non-transparent (`!= 0`) pixels in the 16×16 grid.
    pub fn opaque_count(&self) -> usize {
        count_opaque(&self.pixels)
    }

    /// True when the sprite meets the `>= 16` opaque pixels rule (`items-spec.md` §0 & §2).
    pub fn is_valid(&self) -> bool {
        self.opaque_count() >= ITEM_MIN_OPAQUE
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Returns the pixel index (`0..=31`) at `(x, y)`, or `None` if out of bounds.
    pub fn get(&self, x: usize, y: usize) -> Option<u8> {
        if x < ITEM_WIDTH && y < ITEM_HEIGHT {
            Some(self.pixels[y * ITEM_WIDTH + x])
        } else {
            None
        }
    }

    fn snapshot(&self) -> AnvilSnapshot {
        AnvilSnapshot {
            kind: self.kind,
            pixels: self.pixels,
            custom: self.custom,
        }
    }

    fn push_undo_snapshot(&mut self, snap: AnvilSnapshot) {
        if self.undo.len() >= HISTORY_CAP {
            self.undo.remove(0);
        }
        self.undo.push(snap);
        self.redo.clear();
    }

    fn push_undo(&mut self) {
        let snap = self.snapshot();
        self.push_undo_snapshot(snap);
    }

    fn paint_points_raw(&mut self, tool: AnvilTool, pts: &[(i32, i32)]) -> Vec<PaintedCell> {
        let value = if tool == AnvilTool::Eraser {
            TRANSPARENT
        } else {
            self.color.clamp(1, MAX_PIXEL_INDEX)
        };
        let mut changed = Vec::new();
        for &(x, y) in pts {
            let (Ok(ux), Ok(uy)) = (usize::try_from(x), usize::try_from(y)) else {
                continue;
            };
            if ux >= ITEM_WIDTH || uy >= ITEM_HEIGHT {
                continue;
            }
            let idx = uy * ITEM_WIDTH + ux;
            if self.pixels[idx] != value {
                self.pixels[idx] = value;
                changed.push(PaintedCell {
                    x: ux as u16,
                    y: uy as u16,
                    v: value,
                });
            }
            if self.mirror_x {
                let mx = ITEM_WIDTH - 1 - ux;
                if mx != ux {
                    let midx = uy * ITEM_WIDTH + mx;
                    if self.pixels[midx] != value {
                        self.pixels[midx] = value;
                        changed.push(PaintedCell {
                            x: mx as u16,
                            y: uy as u16,
                            v: value,
                        });
                    }
                }
            }
        }
        changed
    }

    /// Starts a live continuous stroke on pointer press (paints immediately and captures at most
    /// one Undo snapshot for the entire drag).
    pub fn stroke_start(&mut self, x: i32, y: i32) -> Vec<PaintedCell> {
        self.active_stroke = None;
        let tool = self.tool;
        if tool == AnvilTool::Fill {
            let changed = self.apply_stroke(&[(x, y)]);
            self.active_stroke = Some(ActiveAnvilStroke {
                tool,
                last: (x, y),
                before: None,
                undo_pushed: true,
            });
            return changed;
        }
        let before = self.snapshot();
        let changed = self.paint_points_raw(tool, &[(x, y)]);
        let undo_pushed = !changed.is_empty();
        let saved_before = if undo_pushed {
            self.push_undo_snapshot(before);
            self.preset = None;
            self.bump_rev();
            None
        } else {
            Some(before)
        };
        self.active_stroke = Some(ActiveAnvilStroke {
            tool,
            last: (x, y),
            before: saved_before,
            undo_pushed,
        });
        changed
    }

    /// Continues a live stroke as the pointer drags to `(x, y)` without pushing another Undo entry.
    pub fn stroke_move(&mut self, x: i32, y: i32) -> Vec<PaintedCell> {
        let Some(mut stroke) = self.active_stroke.take() else {
            return self.stroke_start(x, y);
        };
        if stroke.tool == AnvilTool::Fill {
            self.active_stroke = Some(stroke);
            return Vec::new();
        }
        if (x, y) == stroke.last {
            self.active_stroke = Some(stroke);
            return Vec::new();
        }
        let seg = interpolate_anvil_segment(stroke.last, (x, y));
        let changed = self.paint_points_raw(stroke.tool, &seg);
        if !changed.is_empty() {
            if !stroke.undo_pushed
                && let Some(b) = stroke.before.take()
            {
                self.push_undo_snapshot(b);
                stroke.undo_pushed = true;
            }
            self.preset = None;
            self.bump_rev();
        }
        stroke.last = (x, y);
        self.active_stroke = Some(stroke);
        changed
    }

    /// Finalizes a live stroke on pointer release.
    pub fn stroke_end(&mut self, x: i32, y: i32) -> Vec<PaintedCell> {
        let Some(mut stroke) = self.active_stroke.take() else {
            return Vec::new();
        };
        if stroke.tool == AnvilTool::Fill || (x, y) == stroke.last {
            return Vec::new();
        }
        let seg = interpolate_anvil_segment(stroke.last, (x, y));
        let changed = self.paint_points_raw(stroke.tool, &seg);
        if !changed.is_empty() {
            if !stroke.undo_pushed
                && let Some(b) = stroke.before.take()
            {
                self.push_undo_snapshot(b);
            }
            self.preset = None;
            self.bump_rev();
        }
        changed
    }

    fn bump_rev(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// Exports the current 16×16 canvas as an [`ItemArt`] struct.
    pub fn to_item_art(&self) -> ItemArt {
        ItemArt {
            kind: self.kind.as_u8(),
            custom: used_palette(self.custom, used_inks(&self.pixels)),
            pixels: self.pixels.to_vec(),
        }
    }

    /// Applies an [`AnvilTool`] action across one or more canvas coordinates.
    /// Returns every modified cell `(x, y, new_index)`.
    pub fn apply_stroke(&mut self, pts: &[(i32, i32)]) -> Vec<PaintedCell> {
        self.active_stroke = None;
        match self.tool {
            AnvilTool::Pencil | AnvilTool::Eraser => {
                let value = if self.tool == AnvilTool::Eraser {
                    TRANSPARENT
                } else {
                    self.color.clamp(1, MAX_PIXEL_INDEX)
                };
                let mut targets: Vec<(usize, usize)> = Vec::new();
                for &(x, y) in pts {
                    let (Ok(ux), Ok(uy)) = (usize::try_from(x), usize::try_from(y)) else {
                        continue;
                    };
                    if ux >= ITEM_WIDTH || uy >= ITEM_HEIGHT {
                        continue;
                    }
                    targets.push((ux, uy));
                    if self.mirror_x {
                        let mx = ITEM_WIDTH - 1 - ux;
                        if mx != ux {
                            targets.push((mx, uy));
                        }
                    }
                }
                let will_change = targets
                    .iter()
                    .any(|&(x, y)| self.pixels[y * ITEM_WIDTH + x] != value);
                if !will_change {
                    return Vec::new();
                }
                self.push_undo();
                let mut changed = Vec::new();
                for (x, y) in targets {
                    let idx = y * ITEM_WIDTH + x;
                    if self.pixels[idx] != value {
                        self.pixels[idx] = value;
                        changed.push(PaintedCell {
                            x: x as u16,
                            y: y as u16,
                            v: value,
                        });
                    }
                }
                if !changed.is_empty() {
                    self.preset = None;
                    self.bump_rev();
                }
                changed
            }
            AnvilTool::Fill => {
                let Some(&(x, y)) = pts.last() else {
                    return Vec::new();
                };
                let (Ok(ux), Ok(uy)) = (usize::try_from(x), usize::try_from(y)) else {
                    return Vec::new();
                };
                if ux >= ITEM_WIDTH || uy >= ITEM_HEIGHT {
                    return Vec::new();
                }
                let fill_val = self.color.clamp(1, MAX_PIXEL_INDEX);
                let start_val = self.pixels[uy * ITEM_WIDTH + ux];
                if start_val == fill_val {
                    return Vec::new();
                }
                self.push_undo();
                let mut changed = Vec::new();
                flood_fill_into(&mut self.pixels, ux, uy, start_val, fill_val, &mut changed);
                if self.mirror_x {
                    let mx = ITEM_WIDTH - 1 - ux;
                    if mx != ux && self.pixels[uy * ITEM_WIDTH + mx] == start_val {
                        flood_fill_into(
                            &mut self.pixels,
                            mx,
                            uy,
                            start_val,
                            fill_val,
                            &mut changed,
                        );
                    }
                }
                if !changed.is_empty() {
                    self.preset = None;
                    self.bump_rev();
                }
                changed
            }
        }
    }

    /// Undoes the last edit, returning `true` if state changed.
    pub fn undo(&mut self) -> bool {
        self.active_stroke = None;
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        if self.redo.len() >= HISTORY_CAP {
            self.redo.remove(0);
        }
        self.redo.push(self.snapshot());
        self.kind = prev.kind;
        self.pixels = prev.pixels;
        self.custom = prev.custom;
        self.hex = fmt_hex(self.custom[usize::from(self.custom_slot).min(CUSTOM_SLOTS - 1)]);
        self.preset = None;
        self.bump_rev();
        true
    }

    /// Redoes the last undone edit, returning `true` if state changed.
    pub fn redo(&mut self) -> bool {
        self.active_stroke = None;
        let Some(next) = self.redo.pop() else {
            return false;
        };
        if self.undo.len() >= HISTORY_CAP {
            self.undo.remove(0);
        }
        self.undo.push(self.snapshot());
        self.kind = next.kind;
        self.pixels = next.pixels;
        self.custom = next.custom;
        self.hex = fmt_hex(self.custom[usize::from(self.custom_slot).min(CUSTOM_SLOTS - 1)]);
        self.preset = None;
        self.bump_rev();
        true
    }

    /// Clears all 256 pixels to transparent (`0`). Returns `true` if any pixel was opaque.
    pub fn clear(&mut self) -> bool {
        self.active_stroke = None;
        if self.opaque_count() == 0 {
            return false;
        }
        self.push_undo();
        self.pixels.fill(TRANSPARENT);
        self.preset = None;
        self.bump_rev();
        true
    }

    /// Loads one of the 12 built-in [`ItemKind`] templates onto the 16×16 canvas.
    pub fn load_template(&mut self, kind: ItemKind) {
        self.active_stroke = None;
        let tpl = *kind.template_pixels();
        if self.kind == kind && self.pixels == tpl && self.preset.is_none() {
            return;
        }
        self.push_undo();
        self.kind = kind;
        self.pixels = tpl;
        self.preset = None;
        self.bump_rev();
    }

    /// Loads one of the 5 curated starter presets by id.
    pub fn load_preset(&mut self, id: &str) -> bool {
        self.active_stroke = None;
        let Some(preset) = STARTER_PRESETS.iter().find(|p| p.id == id) else {
            return false;
        };
        self.push_undo();
        self.kind = preset.kind;
        self.pixels = preset.pixels;
        self.preset = Some(preset.id);
        self.bump_rev();
        true
    }

    /// Loads an imported validated [`ItemArt`] onto the canvas (preserving undo).
    pub fn apply_imported(&mut self, art: ItemArt) -> Result<(), ItemArtCodeError> {
        self.active_stroke = None;
        art.validate()?;
        let kind = ItemKind::from_u8(art.kind).ok_or(ItemArtCodeError::InvalidArt)?;
        if art.pixels.len() != ITEM_PIXEL_COUNT {
            return Err(ItemArtCodeError::InvalidArt);
        }
        self.push_undo();
        self.kind = kind;
        let used = used_inks(&art.pixels);
        for (i, color) in art.custom.into_iter().enumerate() {
            if used & (1 << i) != 0 {
                self.custom[i] = color;
            }
        }
        self.pixels.copy_from_slice(&art.pixels);
        self.hex = fmt_hex(self.custom[usize::from(self.custom_slot).min(CUSTOM_SLOTS - 1)]);
        self.preset = None;
        self.bump_rev();
        Ok(())
    }
}

/// Iterative bounded 4-connected flood fill on a 16×16 grid.
fn flood_fill_into(
    pixels: &mut [u8; ITEM_PIXEL_COUNT],
    start_x: usize,
    start_y: usize,
    target: u8,
    replacement: u8,
    changed: &mut Vec<PaintedCell>,
) {
    if target == replacement {
        return;
    }
    let start_idx = start_y * ITEM_WIDTH + start_x;
    if pixels[start_idx] != target {
        return;
    }
    let mut stack: Vec<(usize, usize)> = Vec::with_capacity(ITEM_PIXEL_COUNT);
    stack.push((start_x, start_y));
    while let Some((x, y)) = stack.pop() {
        let idx = y * ITEM_WIDTH + x;
        if pixels[idx] != target {
            continue;
        }
        pixels[idx] = replacement;
        changed.push(PaintedCell {
            x: x as u16,
            y: y as u16,
            v: replacement,
        });
        if x > 0 {
            stack.push((x - 1, y));
        }
        if x + 1 < ITEM_WIDTH {
            stack.push((x + 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if y + 1 < ITEM_HEIGHT {
            stack.push((x, y + 1));
        }
    }
}

fn fmt_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Parses `#RRGGBB` or `RRGGBB` into RGB bytes.
pub fn parse_rgb_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

fn interpolate_anvil_segment(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
    (0..=n)
        .map(|k| (a.0 + (b.0 - a.0) * k / n, a.1 + (b.1 - a.1) * k / n))
        .collect()
}

/// Interpolates a canvas drag polyline into discrete grid coordinates.
fn rasterize_drag(op: CanvasOp) -> Vec<(i32, i32)> {
    match op {
        CanvasOp::ClickAt { x, y }
        | CanvasOp::Paint { x, y }
        | CanvasOp::StrokeStart { x, y }
        | CanvasOp::StrokeMove { x, y }
        | CanvasOp::StrokeEnd { x, y } => vec![(x, y)],
        CanvasOp::DragPath(p) => {
            let p: Vec<(i32, i32)> = p.into_iter().take(1024).collect();
            if p.len() < 2 {
                p
            } else {
                p.windows(2)
                    .flat_map(|s| interpolate_anvil_segment(s[0], s[1]))
                    .collect()
            }
        }
    }
}

// ------------------------------------------------------------------------------- starter presets
//
// Original 16×16 Artificers pixel art over `CURATED_PALETTE` (0..=24, MIT OR Apache-2.0 with the
// repository; AGENTS rule 10).

pub struct StarterPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: ItemKind,
    pub pixels: [u8; ITEM_PIXEL_COUNT],
}

const fn glyph(ch: u8) -> u8 {
    match ch {
        b'.' => 0,
        b'k' => 1,
        b's' => 2,
        b'i' => 3,
        b'm' => 4,
        b'h' => 5,
        b'p' => 6,
        b'w' => 7,
        b'b' => 8,
        b'g' => 9,
        b't' => 10,
        b'u' => 11,
        b'l' => 12,
        b'r' => 13,
        b'd' => 14,
        b'a' => 15,
        b'f' => 16,
        b'y' => 17,
        b'e' => 18,
        b'v' => 19,
        b'c' => 20,
        b'z' => 21,
        b'n' => 22,
        b'x' => 23,
        b'q' => 24,
        _ => panic!("invalid preset glyph"),
    }
}

const fn parse_preset(rows: [&[u8; ITEM_WIDTH]; ITEM_HEIGHT]) -> [u8; ITEM_PIXEL_COUNT] {
    let mut out = [0u8; ITEM_PIXEL_COUNT];
    let mut y = 0;
    while y < ITEM_HEIGHT {
        let mut x = 0;
        while x < ITEM_WIDTH {
            out[y * ITEM_WIDTH + x] = glyph(rows[y][x]);
            x += 1;
        }
        y += 1;
    }
    out
}

pub const STARTER_PRESETS: [StarterPreset; 5] = [
    StarterPreset {
        id: "rune_flame",
        label: "Rune Flame",
        kind: ItemKind::Talisman,
        pixels: parse_preset([
            b".......k........",
            b"......kfk.......",
            b".....kfyk.......",
            b"....kfyyfk......",
            b"...krfwyfrk.....",
            b"..krfywwyfrk....",
            b"..krfyyyyfrk....",
            b".krffyywyffrk...",
            b".krfyywwyyfrk...",
            b"..krfyyyyfrk....",
            b"..krrffffrrk....",
            b"...kbbggbbk.....",
            b"..kggbttbggk....",
            b"..kbtccccbtk....",
            b"...kbbbbbbk.....",
            b"....kkkkkk......",
        ]),
    },
    StarterPreset {
        id: "storm_core",
        label: "Storm Core",
        kind: ItemKind::Amulet,
        pixels: parse_preset([
            b".....kkkkkk.....",
            b"...kkzcccczkk...",
            b"..kzcwwccwwczk..",
            b".kzcwcczzccwczk.",
            b".kzczcwwwwczczk.",
            b"kzcncwccccwcnczk",
            b"kccncwcyycwcnczk",
            b"kcwncwcyycwcnwck",
            b"kcwncwccccwcnwck",
            b"kccncwwccwwcnczk",
            b"kzcnczwwwwzcnczk",
            b".kzczcccccczczk.",
            b".kzcwcczzccwczk.",
            b"..kzcwwccwwczk..",
            b"...kkzcccczkk...",
            b".....kkkkkk.....",
        ]),
    },
    StarterPreset {
        id: "acid_flask",
        label: "Acid Flask",
        kind: ItemKind::Lantern,
        pixels: parse_preset([
            b".....kkkkkk.....",
            b".....kbbbbk.....",
            b".....kggggk.....",
            b"......kttk......",
            b"......khhk......",
            b".....khwwhk.....",
            b"....khp..phk....",
            b"...khpeeeephk...",
            b"..khpeeeeeephk..",
            b"..kheewveeeehk..",
            b"..kheevveevhhk..",
            b"..khveeeeeevhk..",
            b"..khvveeeevvhk..",
            b"...khvvvvvvhk...",
            b"....khhhhhhk....",
            b".....kkkkkk.....",
        ]),
    },
    StarterPreset {
        id: "meteor_rock",
        label: "Meteor Rock",
        kind: ItemKind::Gauntlet,
        pixels: parse_preset([
            b"..........kkk...",
            b"........kkffyk..",
            b"......kkffyywk..",
            b".....krrffyyk...",
            b"....kmmkrrfk....",
            b"...kmiimkfk.....",
            b"..kmihhimk......",
            b".kmihsshiimk....",
            b".kmihsfshiimk...",
            b".kmisffysimk....",
            b".kmiissfsimk....",
            b"..kmiisssimk....",
            b"..kmmisssmmk....",
            b"...kmmmmmmk.....",
            b"....kkkkkk......",
            b"................",
        ]),
    },
    StarterPreset {
        id: "obsidian_pillar",
        label: "Obsidian Pillar",
        kind: ItemKind::Buckler,
        pixels: parse_preset([
            b"....kkkkkkkk....",
            b"...kssssssssk...",
            b"...ksiiiiiisk...",
            b"...ksicccicsk...",
            b"...ksicwwcisk...",
            b"...ksiaaaaisk...",
            b"...ksisxxsisk...",
            b"...ksixwwxisk...",
            b"...ksisxxsisk...",
            b"...ksiaaaaisk...",
            b"...ksicccicsk...",
            b"...ksiisssisk...",
            b"..kbbssssssbbk..",
            b"..kggbbbbbbggk..",
            b"..kttttttttttk..",
            b"..kkkkkkkkkkkk..",
        ]),
    },
];

// ---------------------------------------------------------------------------- UiModel integration

fn slot_display_name(slot: u8) -> String {
    format!("Spell {}", slot + 1)
}

impl UiModel {
    /// Active Anvil editor state (read by the client texture & view layer).
    pub fn anvil_state(&self) -> &AnvilState {
        &self.anvil
    }

    /// Saved crafted-item looks for custom spellbook slots `0..3`.
    pub fn custom_item_looks(&self) -> &[ItemLooks; 3] {
        &self.item_looks
    }

    /// Active [`ItemLooks`] for `sel` (custom or preset preview looks).
    pub fn looks_for_book(&self, sel: BookSel) -> &ItemLooks {
        match sel {
            BookSel::Custom(i) => {
                let i = usize::from(i).min(2);
                self.forge.staged_looks[i]
                    .as_ref()
                    .unwrap_or(&self.item_looks[i])
            }
            BookSel::Preset(i) => &self.preset_looks[usize::from(i).min(5)],
        }
    }

    /// Cosmetics stay local to this editor or the book actually equipped by
    /// the owner. Matching names alone never associate art with a foreign book.
    pub fn visible_item_art(&self) -> Option<&ItemLooks> {
        let active = self.forge.sel;
        let sel = match self.screen() {
            super::Screen::Spellcraft if self.combo().is_none() => active,
            super::Screen::Match { sandbox: true } => active,
            super::Screen::Match { sandbox: false } => {
                let room = self.room.as_ref()?;
                let seat = room.seat?;
                if self.hud_seat() != Some(seat) {
                    return None;
                }
                let book = room
                    .lobby
                    .seats
                    .get(usize::from(seat.0))?
                    .spellbook
                    .as_ref()?;
                if book == self.forge_preview().0 {
                    active
                } else if let Some(i) = self.books.iter().position(|b| b == book) {
                    BookSel::Custom(i as u8)
                } else {
                    BookSel::Preset(self.cat.presets.iter().position(|b| b == book)? as u8)
                }
            }
            _ => return None,
        };
        let looks = self.looks_for_book(sel);
        (!looks.is_default()).then_some(looks)
    }

    pub(super) fn newer_icon(&self, sel: BookSel, slot: u8) -> bool {
        let BookSel::Custom(i) = sel else {
            return false;
        };
        slot < sim::SLOTS as u8
            && self
                .newer_art
                .get(usize::from(i))
                .is_some_and(|mask| mask & (1 << slot) != 0)
    }

    /// Entry button on `screen.spellcraft` (`btn.craft.paint_item`).
    pub(super) fn view_anvil_entry(&self, v: &mut View) {
        let slot = self.forge.spell.min((sim::SLOTS - 1) as u8);
        let looks = self.looks_for_book(self.forge.sel);
        let look = &looks.items[usize::from(slot)];
        let kind_name = look.item_kind().map_or("Item", ItemKind::display_name);
        let painted = look.pixels.is_some();
        v.put(
            ids::BTN_CRAFT_PAINT_ITEM,
            UiNode::new(Role::Button, "Paint Icon")
                .val(if self.newer_icon(self.forge.sel,slot) {
                    "Newer art hidden".to_string()
                } else if painted {
                    format!("{kind_name} (Custom)")
                } else {
                    kind_name.to_owned()
                })
                .tip_full(
                    "Item Anvil (16×16 Painter)",
                    "Paint a custom 16×16 pixel icon for this spell slot, pick a Runic Artifice template or starter preset, and share via ari1. codes.",
                    ["16×16 pixels", "24 curated + 7 custom colors"],
                    ["Anvil", "Cosmetic"],
                ),
        );
    }

    /// Opens `modal.anvil` for the active Spellcraft book & spell slot.
    pub(super) fn open_anvil(&mut self) -> Vec<UiEffect> {
        let sel = self.forge.sel;
        let slot = self.forge.spell.min((sim::SLOTS - 1) as u8);
        let looks = self.looks_for_book(sel).clone();
        self.anvil = AnvilState::from_slot(sel, slot, &looks);
        self.errs.remove(&ids::ERR_ANVIL_IMPORT_FAILED.id());
        self.open(Modal::Anvil);
        Vec::new()
    }

    pub(super) fn anvil_options(&self, id: &QaId) -> Option<Vec<(String, bool)>> {
        (id.as_str() == "select.anvil.template").then(|| {
            ItemKind::ALL
                .iter()
                .map(|k| (k.display_name().to_owned(), true))
                .collect()
        })
    }

    pub(super) fn anvil_select(&mut self, id: &QaId, option: &str) -> Vec<UiEffect> {
        if id.as_str() != "select.anvil.template" {
            return Vec::new();
        }
        if let Some(kind) = ItemKind::ALL
            .iter()
            .copied()
            .find(|k| k.display_name() == option)
        {
            self.anvil.load_template(kind);
        }
        Vec::new()
    }

    pub(super) fn anvil_type(&mut self, id: &QaId, text: String) {
        if id.as_str() != "input.anvil.hex" {
            return;
        }
        let cleaned: String = text.chars().take(7).collect();
        if let Some(rgb) = parse_rgb_hex(&cleaned) {
            let slot = usize::from(self.anvil.custom_slot).min(CUSTOM_SLOTS - 1);
            if self.anvil.custom[slot] != rgb {
                self.anvil.push_undo();
                self.anvil.custom[slot] = rgb;
                self.anvil.bump_rev();
            }
            self.anvil.color = CUSTOM_SLOT_START + slot as u8;
            if self.anvil.tool == AnvilTool::Eraser {
                self.anvil.tool = AnvilTool::Pencil;
            }
        }
        self.anvil.hex = cleaned;
    }

    pub(super) fn anvil_key(&self, key: &str) -> Option<QaId> {
        match key {
            "Ctrl+KeyZ" => Some(ids::BTN_ANVIL_UNDO.id()),
            "Ctrl+KeyY" | "Ctrl+Shift+KeyZ" => Some(ids::BTN_ANVIL_REDO.id()),
            "KeyB" => Some(ids::TOOL_ANVIL_PENCIL.id()),
            "KeyE" => Some(ids::TOOL_ANVIL_ERASER.id()),
            "KeyG" => Some(ids::TOOL_ANVIL_FILL.id()),
            "KeyX" => Some(ids::TOGGLE_ANVIL_MIRROR_X.id()),
            _ => None,
        }
    }

    pub(super) fn anvil_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        if let Some(i) = s
            .strip_prefix("palette.anvil.color.")
            .and_then(|n| n.parse::<u8>().ok())
            && usize::from(i) < CURATED_PALETTE_LEN
        {
            self.anvil.color = i + 1;
            if self.anvil.tool == AnvilTool::Eraser {
                self.anvil.tool = AnvilTool::Pencil;
            }
            return Vec::new();
        }
        if let Some(i) = s
            .strip_prefix("palette.anvil.custom.")
            .and_then(|n| n.parse::<u8>().ok())
            && usize::from(i) < CUSTOM_SLOTS
        {
            self.anvil.custom_slot = i;
            self.anvil.color = CUSTOM_SLOT_START + i;
            self.anvil.hex = fmt_hex(self.anvil.custom[usize::from(i)]);
            if self.anvil.tool == AnvilTool::Eraser {
                self.anvil.tool = AnvilTool::Pencil;
            }
            return Vec::new();
        }
        if let Some(name) = s.strip_prefix("list.anvil.preset.") {
            self.anvil.load_preset(name);
            return Vec::new();
        }
        match s {
            "tab.anvil.palette" => self.anvil.shelf = Shelf::Palette,
            "tab.anvil.inks" => self.anvil.shelf = Shelf::Inks,
            "tab.anvil.shapes" => self.anvil.shelf = Shelf::Shapes,
            "tool.anvil.pencil" => self.anvil.tool = AnvilTool::Pencil,
            "tool.anvil.eraser" => self.anvil.tool = AnvilTool::Eraser,
            "tool.anvil.fill" => self.anvil.tool = AnvilTool::Fill,
            "toggle.anvil.mirror_x" => self.anvil.mirror_x = !self.anvil.mirror_x,
            "btn.anvil.undo" => {
                self.anvil.undo();
            }
            "btn.anvil.redo" => {
                self.anvil.redo();
            }
            "btn.anvil.clear" => {
                self.anvil.clear();
            }
            "btn.anvil.export" => {
                if !self.anvil.is_valid() {
                    self.reject_derived(ids::ERR_ANVIL_TOO_TRANSPARENT.id());
                    return Vec::new();
                }
                if let Ok(code) = encode_item_art_code(&self.anvil.to_item_art()) {
                    if matches!(self.return_to, super::Screen::Match { .. }) {
                        self.close(Modal::Anvil);
                    }
                    self.open_share(code);
                }
            }
            "btn.anvil.import" => {
                if matches!(self.return_to, super::Screen::Match { .. }) {
                    self.close(Modal::Anvil);
                }
                self.open_import(DocKind::ItemArt);
            }
            "btn.anvil.save" => return self.anvil_save(),
            "btn.anvil.cancel" => {
                self.close(Modal::Anvil);
            }
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn anvil_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        let cells = match op {
            CanvasOp::StrokeStart { x, y } => self.anvil.stroke_start(x, y),
            CanvasOp::StrokeMove { x, y } => self.anvil.stroke_move(x, y),
            CanvasOp::StrokeEnd { x, y } => self.anvil.stroke_end(x, y),
            other => {
                let pts = rasterize_drag(other);
                self.anvil.apply_stroke(&pts)
            }
        };
        if cells.is_empty() {
            Vec::new()
        } else {
            vec![UiEffect::Painted {
                canvas: ids::CANVAS_ANVIL_GRID.id(),
                cells,
            }]
        }
    }

    pub(super) fn anvil_import(&mut self, text: &str) -> Result<(), ItemArtCodeError> {
        match decode_item_art_code(text) {
            Ok(art) => self.anvil.apply_imported(art),
            Err(ItemArtCodeError::OldCode) => Err(ItemArtCodeError::OldCode),
            Err(_) => {
                // Also accept Format 3 spellbook codes (`arb3.`) by importing the matching slot's look.
                let report = decode_spellbook_doc_code_lenient(text, &self.cat.tables)
                    .map_err(|_| ItemArtCodeError::Malformed)?;
                let looks = report.doc.looks.ok_or(ItemArtCodeError::Malformed)?;
                let slot = usize::from(self.anvil.slot).min(sim::SLOTS - 1);
                let look = &looks.items[slot];
                let px = look
                    .effective_pixels()
                    .ok_or(ItemArtCodeError::InvalidArt)?
                    .to_vec();
                let art = ItemArt {
                    kind: look.kind,
                    custom: looks.custom,
                    pixels: px,
                };
                self.anvil.apply_imported(art)
            }
        }
    }

    fn anvil_save(&mut self) -> Vec<UiEffect> {
        if !self.anvil.is_valid() {
            self.reject_derived(ids::ERR_ANVIL_TOO_TRANSPARENT.id());
            return Vec::new();
        }
        let slot = usize::from(self.anvil.slot).min(sim::SLOTS - 1);
        let kind = self.anvil.kind;
        let is_exact_template = self.anvil.pixels == *kind.template_pixels();
        let Some(plan) = self.anvil_plan() else {
            self.toast(
                ids::TOAST_PROFILE_NOTICE,
                "Seven inks per book. Use a palette color or export this icon.",
            );
            return Vec::new();
        };
        let mut look = if is_exact_template {
            ItemLook::template(kind)
        } else {
            match ItemLook::from_pixels(kind, self.anvil.pixels.to_vec()) {
                Ok(l) => l,
                Err(_) => {
                    self.reject_derived(ids::ERR_ANVIL_TOO_TRANSPARENT.id());
                    return Vec::new();
                }
            }
        };
        plan.apply(&mut look);
        let mut effects = Vec::new();
        self.forge.item_changed();
        match self.anvil.book_sel {
            BookSel::Custom(i) => {
                let idx = usize::from(i).min(2);
                if let Some(draft) = &mut self.forge.staged_looks[idx] {
                    draft.custom = plan.palette;
                    draft.items[slot] = look;
                    self.close(Modal::Anvil);
                    return effects;
                }
                self.item_looks[idx].custom = plan.palette;
                if look != ItemLook::template(ItemKind::SLOT_DEFAULTS[slot]) {
                    self.newer_art[idx] &= !(1 << slot);
                }
                self.item_looks[idx].items[slot] = look;
                if let Ok(bytes) = self.item_looks[idx].to_blob() {
                    effects.push(UiEffect::Storage(crate::StorageOp::Save {
                        key: format!("{}{idx}", super::keys::LOOKS_PREFIX),
                        bytes,
                    }));
                }
            }
            BookSel::Preset(i) => {
                let idx = usize::from(i).min(5);
                self.preset_looks[idx].custom = plan.palette;
                self.preset_looks[idx].items[slot] = look;
            }
        }
        self.close(Modal::Anvil);
        effects
    }

    pub(super) fn view_anvil(&self, v: &mut View) {
        let a = &self.anvil;
        let opaque = a.opaque_count();
        let valid = opaque >= ITEM_MIN_OPAQUE;
        let full = valid && self.anvil_plan().is_none();

        v.put(
            ids::CANVAS_ANVIL_GRID,
            UiNode::new(Role::Canvas, "Anvil Grid 16×16")
                .val(format!("{opaque}/256 px · r{}", a.rev)),
        );
        v.put(
            ids::TOOL_ANVIL_PENCIL,
            UiNode::new(Role::Tab, "Pencil")
                .sel(a.tool == AnvilTool::Pencil)
                .tip("Paint single pixels (B)"),
        );
        v.put(
            ids::TOOL_ANVIL_ERASER,
            UiNode::new(Role::Tab, "Eraser")
                .sel(a.tool == AnvilTool::Eraser)
                .tip("Erase pixels to transparent (E)"),
        );
        v.put(
            ids::TOOL_ANVIL_FILL,
            UiNode::new(Role::Tab, "Fill")
                .sel(a.tool == AnvilTool::Fill)
                .tip("Flood fill contiguous region (G)"),
        );
        v.put(
            ids::TOGGLE_ANVIL_MIRROR_X,
            UiNode::new(Role::Toggle, "Mirror X")
                .sel(a.mirror_x)
                .val(if a.mirror_x { "on" } else { "off" })
                .tip("Mirror strokes horizontally across center (X)"),
        );
        v.put(
            ids::BTN_ANVIL_UNDO,
            UiNode::new(Role::Button, "Undo")
                .on(a.can_undo())
                .val(a.undo.len().to_string())
                .tip("Undo last stroke (Ctrl+Z)"),
        );
        v.put(
            ids::BTN_ANVIL_REDO,
            UiNode::new(Role::Button, "Redo")
                .on(a.can_redo())
                .val(a.redo.len().to_string())
                .tip("Redo undone stroke (Ctrl+Y)"),
        );
        v.put(
            ids::BTN_ANVIL_CLEAR,
            UiNode::new(Role::Button, "Clear")
                .on(opaque > 0)
                .tip("Clear the 16×16 canvas to transparent"),
        );
        v.put(
            ids::SELECT_ANVIL_TEMPLATE,
            UiNode::new(Role::Select, "Template")
                .val(a.kind.display_name().to_owned())
                .tip("Load one of the 12 built-in Runic Artifice item templates"),
        );
        for preset in &STARTER_PRESETS {
            v.named(
                ids::LIST_ANVIL_PRESET,
                preset.id,
                UiNode::new(Role::Card, preset.label).sel(a.preset == Some(preset.id)),
            );
        }
        for (i, &rgb) in CURATED_PALETTE.iter().enumerate() {
            v.fam(
                ids::PALETTE_ANVIL_COLOR,
                i,
                UiNode::new(Role::Swatch, format!("Color {}", i + 1))
                    .sel(usize::from(a.color) == i + 1)
                    .val(fmt_hex(rgb)),
            );
        }
        for (i, &rgb) in a.custom.iter().enumerate() {
            v.fam(
                ids::PALETTE_ANVIL_CUSTOM,
                i,
                UiNode::new(Role::Swatch, format!("Custom {}", i + 1))
                    .sel(usize::from(a.color) == usize::from(CUSTOM_SLOT_START) + i)
                    .val(fmt_hex(rgb)),
            );
        }
        v.put(
            ids::INPUT_ANVIL_HEX,
            UiNode::new(Role::TextInput, format!("Custom {} Hex", a.custom_slot + 1))
                .val(a.hex.clone()),
        );
        v.put(
            ids::BADGE_ANVIL_VALIDATOR,
            UiNode::new(
                Role::Badge,
                if full {
                    "7 inks per book"
                } else if valid {
                    "Icon ready"
                } else {
                    "Keep painting"
                },
            )
            .val(if full {
                "Use a palette color".to_owned()
            } else if valid {
                format!("pass · {opaque}/256 px")
            } else {
                format!("fail: {opaque}/{ITEM_MIN_OPAQUE} px")
            })
            .err(if full {
                Some("Use a palette color".to_owned())
            } else {
                (!valid).then(|| "too transparent".to_owned())
            }),
        );
        if !valid {
            v.error(
                ids::ERR_ANVIL_TOO_TRANSPARENT,
                &format!(
                    "Draw at least {ITEM_MIN_OPAQUE} opaque pixels ({opaque}/{ITEM_MIN_OPAQUE})"
                ),
            );
        }
        v.put(
            ids::BTN_ANVIL_EXPORT,
            UiNode::new(Role::Button, "Export").on(valid),
        );
        v.put(ids::BTN_ANVIL_IMPORT, UiNode::new(Role::Button, "Import"));
        v.put(ids::BTN_ANVIL_CANCEL, UiNode::new(Role::Button, "Cancel"));
        if self.layout == crate::LayoutMode::CompactTouch {
            for (id, label, pane) in [
                (ids::TAB_ANVIL_PALETTE, "Colours", Shelf::Palette),
                (ids::TAB_ANVIL_INKS, "Custom", Shelf::Inks),
                (ids::TAB_ANVIL_SHAPES, "Shapes", Shelf::Shapes),
            ] {
                v.put(id, UiNode::new(Role::Tab, label).sel(a.shelf == pane));
            }
            v.nodes.retain(|id, _| {
                let key = id.as_str();
                if key.starts_with("palette.anvil.color.") {
                    return a.shelf == Shelf::Palette;
                }
                if key.starts_with("palette.anvil.custom.") || key == "input.anvil.hex" {
                    return a.shelf == Shelf::Inks;
                }
                if key.starts_with("list.anvil.preset.") || key == "select.anvil.template" {
                    return a.shelf == Shelf::Shapes;
                }
                true
            });
        }
        v.put(
            ids::BTN_ANVIL_SAVE,
            UiNode::new(
                Role::Button,
                if self.newer_icon(a.book_sel, a.slot) {
                    if a.kind == ItemKind::SLOT_DEFAULTS[usize::from(a.slot)]
                        && a.pixels == *a.kind.template_pixels()
                    {
                        "Keep newer art".into()
                    } else {
                        "Replace newer art".into()
                    }
                } else {
                    match a.book_sel {
                        BookSel::Preset(_) => "Use on preset".to_owned(),
                        BookSel::Custom(i)
                            if self.forge.staged_looks[usize::from(i).min(2)].is_some() =>
                        {
                            "Apply to draft".to_owned()
                        }
                        _ => format!("Save {} Icon", slot_display_name(a.slot)),
                    }
                },
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use content::items::{
        ItemKind, ItemLook, ItemLooks, SpellbookDoc, decode_spellbook_doc_code,
        encode_spellbook_doc_code,
    };

    use super::*;
    use crate::shell::HeadlessShell;
    use crate::{Catalog, LayoutMode, UiAction};

    #[test]
    fn starter_presets_are_valid_curated_16x16_and_distinct() {
        for p in &STARTER_PRESETS {
            assert_eq!(p.pixels.len(), ITEM_PIXEL_COUNT, "{}", p.id);
            let opaque = validate_min_opaque(
                ITEM_WIDTH as u16,
                ITEM_HEIGHT as u16,
                &p.pixels,
                ITEM_MIN_OPAQUE,
            )
            .expect(p.id);
            assert!(
                opaque >= 32,
                "{} should be clearly legible ({opaque} px)",
                p.id
            );
            assert!(
                p.pixels
                    .iter()
                    .all(|&c| usize::from(c) <= CURATED_PALETTE_LEN),
                "{} must use only curated indices 0..=24",
                p.id
            );
        }
        for (i, a) in STARTER_PRESETS.iter().enumerate() {
            for b in &STARTER_PRESETS[i + 1..] {
                assert_ne!(a.pixels, b.pixels, "{} vs {}", a.id, b.id);
            }
        }
    }

    #[test]
    fn pencil_eraser_fill_mirror_x_clear_and_undo_redo() {
        let mut st = AnvilState::default();
        assert!(st.clear());
        assert_eq!(st.opaque_count(), 0);
        assert!(!st.is_valid());
        assert!(st.can_undo());

        // Pencil + Mirror X paints symmetric pixels in one stroke.
        st.tool = AnvilTool::Pencil;
        st.color = 20; // runic cyan
        st.mirror_x = true;
        let painted = st.apply_stroke(&[(2, 3), (3, 3)]);
        assert_eq!(painted.len(), 4);
        assert_eq!(st.get(2, 3), Some(20));
        assert_eq!(st.get(13, 3), Some(20));
        assert_eq!(st.get(3, 3), Some(20));
        assert_eq!(st.get(12, 3), Some(20));

        // Eraser + Mirror X removes both sides.
        st.tool = AnvilTool::Eraser;
        let erased = st.apply_stroke(&[(2, 3)]);
        assert_eq!(erased.len(), 2);
        assert_eq!(st.get(2, 3), Some(0));
        assert_eq!(st.get(13, 3), Some(0));
        assert_eq!(st.get(3, 3), Some(20));
        assert_eq!(st.get(12, 3), Some(20));

        // Undo restores erased pixels; Redo re-erases them.
        assert!(st.undo());
        assert_eq!(st.get(2, 3), Some(20));
        assert_eq!(st.get(13, 3), Some(20));
        assert!(st.can_redo());
        assert!(st.redo());
        assert_eq!(st.get(2, 3), Some(0));
        assert_eq!(st.get(13, 3), Some(0));

        // Flood fill enclosed 4×4 box.
        st.mirror_x = false;
        st.clear();
        st.tool = AnvilTool::Pencil;
        st.color = 1;
        let mut border = Vec::new();
        for x in 4..=9 {
            border.push((x, 4));
            border.push((x, 9));
        }
        for y in 4..=9 {
            border.push((4, y));
            border.push((9, y));
        }
        st.apply_stroke(&border);
        st.tool = AnvilTool::Fill;
        st.color = 17;
        let filled = st.apply_stroke(&[(6, 6)]);
        // Inside is 4×4 = 16 pixels.
        assert_eq!(filled.len(), 16);
        assert_eq!(st.get(5, 5), Some(17));
        assert_eq!(st.get(8, 8), Some(17));
        assert_eq!(st.get(0, 0), Some(0), "fill must not leak outside border");

        // Undo reverts entire flood fill atomically.
        assert!(st.undo());
        assert_eq!(st.get(6, 6), Some(0));
        assert!(st.redo());
        assert_eq!(st.get(6, 6), Some(17));
    }

    #[test]
    fn ari1_share_code_byte_identical_round_trip_and_corruption_rejection() {
        let mut st = AnvilState::default();
        st.load_preset("storm_core");
        st.custom[2] = [0x12, 0x34, 0x56];
        st.color = CUSTOM_SLOT_START + 2; // 27
        st.tool = AnvilTool::Pencil;
        st.apply_stroke(&[(0, 0), (15, 15)]);

        let art = st.to_item_art();
        let code = encode_item_art_code(&art).expect("valid art encodes");
        assert!(code.starts_with("ari1."), "{code}");
        assert!(code.len() < ITEM_ART_MAX_CODE_LEN);

        // Case-insensitive + whitespace-tolerant decode -> byte-identical round-trip.
        let spaced = format!("  {}\n{}  ", code[..12].to_uppercase(), &code[12..]);
        let back = decode_item_art_code(&spaced).expect("round-trips");
        assert_eq!(back, art);
        assert_eq!(encode_item_art_code(&back).unwrap(), code);

        // Legacy `bs*` prefixes refused cleanly with OldCode.
        for old in ["bsi1.0100", "BSI1.deadbeef", "bsb1.0200", "bss1.aabb"] {
            assert_eq!(
                decode_item_art_code(old),
                Err(ItemArtCodeError::OldCode),
                "{old}"
            );
        }

        // Malformed / corrupt / trailing / wrong-format / oversized codes rejected without panics.
        let mut trailing = code.clone();
        trailing.push_str("00");
        let bad_format = format!("ari1.02{}", &code[7..]);
        let oversized = format!("ari1.{}", "00".repeat(ITEM_ART_MAX_CODE_LEN));
        for bad in [
            "",
            "   ",
            "ari1.",
            "ari1.0",
            "ari1.zzzz",
            "arb2.0200",
            "not-a-code",
            &trailing,
            &bad_format,
            &oversized,
        ] {
            assert!(decode_item_art_code(bad).is_err(), "must reject {bad}");
        }

        // Invalid pixel index (>= 32), too few opaque pixels (< 16), and unknown kind (>= 12).
        let mut bad_px = art.clone();
        bad_px.pixels[10] = 32;
        assert_eq!(
            encode_item_art_code(&bad_px),
            Err(ItemArtCodeError::InvalidArt)
        );

        let mut too_sparse = art.clone();
        too_sparse.pixels = vec![0; ITEM_PIXEL_COUNT];
        for i in 0..15 {
            too_sparse.pixels[i] = 5;
        }
        assert_eq!(
            encode_item_art_code(&too_sparse),
            Err(ItemArtCodeError::InvalidArt)
        );

        let mut bad_kind = art.clone();
        bad_kind.kind = 99;
        assert_eq!(
            encode_item_art_code(&bad_kind),
            Err(ItemArtCodeError::InvalidArt)
        );
    }

    fn painted_ink(rgb: [u8; 3]) -> ItemArt {
        let mut custom = [[21, 15, 97]; CUSTOM_SLOTS];
        custom[0] = rgb;
        ItemArt {
            kind: 4,
            pixels: vec![25; ITEM_PIXEL_COUNT],
            custom,
        }
    }

    #[test]
    fn importing_an_icon_keeps_other_inks_including_black_after_reload() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let blue = [41, 79, 196];
        for (slot, color) in [[0; 3], blue].into_iter().enumerate() {
            sh.act(UiAction::Click(
                ids::TAB_CRAFT_SPELL.at(slot as u16).unwrap(),
            ));
            sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
            let code = encode_item_art_code(&painted_ink(color)).unwrap();
            let before = sh.model.anvil.clone();
            sh.model.anvil_import(&code).unwrap();
            assert_eq!(sh.model.anvil.custom[1..], before.custom[1..]);
            let exposed = sh.model.anvil.to_item_art();
            assert_eq!(exposed.custom[0], color);
            assert!(exposed.custom[1..].iter().all(|c| *c == [0; 3]));
            sh.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        }
        let mut again = HeadlessShell::stub();
        again.storage = sh.storage;
        again.boot();
        let looks = &again.model.custom_item_looks()[0];
        assert_eq!(looks.resolve_pixel(0, 3, 6), Some([0; 3]));
        assert_eq!(looks.resolve_pixel(1, 3, 6), Some(blue));
        let mut black = looks.clone();
        black.custom = [[0; 3]; CUSTOM_SLOTS];
        let paint = AnvilState::from_slot(BookSel::Custom(0), 0, &black);
        assert_eq!(paint.custom[0], [0; 3]);
    }

    #[test]
    fn no_free_ink_keeps_the_draft_exportable_with_no_write() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let looks = &mut sh.model.item_looks[0];
        looks.custom = DEFAULT_CUSTOM_PALETTE;
        looks.items[1].pixels = Some((0..256).map(|i| 25 + (i % 7) as u8).collect());
        let old = looks.clone();
        sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        sh.model
            .anvil
            .apply_imported(painted_ink([15, 190, 68]))
            .unwrap();
        let snap = sh.snapshot();
        assert!(
            snap.nodes[&ids::BADGE_ANVIL_VALIDATOR.id()]
                .error_text
                .is_some()
        );
        assert!(snap.nodes[&ids::BTN_ANVIL_EXPORT.id()].enabled);
        sh.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        assert_eq!(sh.snapshot().open_modals, [ids::MODAL_ANVIL.id()]);
        assert_eq!(sh.model.item_looks[0], old);
        assert!(!sh.storage.0.contains_key("looks.0"));
        sh.act(UiAction::Click(ids::BTN_ANVIL_UNDO.id()));
        assert!(
            sh.snapshot().nodes[&ids::BADGE_ANVIL_VALIDATOR.id()]
                .error_text
                .is_none()
        );
    }

    #[test]
    fn hidden_ink_survives_a_repaint_and_a_whole_book_paste() {
        let mut sh = HeadlessShell::stub();
        let original = [123, 18, 245];
        let changed = [12, 77, 129];
        sh.model.item_looks[0].custom[0] = original;
        sh.model.newer_art[0] = 1 << 6;
        let mut pins = vec![0; 3 * sim::SLOTS];
        pins[6] = 1;
        sh.act(UiAction::Loaded {
            key: super::super::keys::NEWER_INKS.into(),
            bytes: Some(pins),
        });
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_ANVIL_HEX.id(),
            text: fmt_hex(changed),
        });
        sh.act(UiAction::Canvas {
            id: ids::CANVAS_ANVIL_GRID.id(),
            op: CanvasOp::ClickAt { x: 1, y: 1 },
        });
        sh.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        let saved = &sh.model.custom_item_looks()[0];
        assert_eq!(saved.custom[0], original);
        assert_eq!(saved.resolve_pixel(0, 1, 1), Some(changed));
        let mut looks = ItemLooks::default_templates();
        looks.custom[0] = changed;
        looks.items[3].pixels = Some(vec![25; ITEM_PIXEL_COUNT]);
        let doc = SpellbookDoc::with_looks(sh.model.custom_books()[0].clone(), looks);
        let code = encode_spellbook_doc_code(&doc).unwrap();
        sh.model.forge_import(&code).unwrap();
        sh.act(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        let saved = &sh.model.custom_item_looks()[0];
        assert_eq!(saved.custom[0], original);
        assert_eq!(saved.resolve_pixel(3, 1, 1), Some(changed));
        assert!(sh.model.newer_icon(BookSel::Custom(0), 6));
    }

    #[test]
    fn newer_template_is_marked_only_on_its_slot_until_repainted() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Loaded {
            key: crate::model::keys::NEWER_ART.into(),
            bytes: Some(vec![2, 0, 0]),
        });
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        assert!(!sh.model.newer_icon(BookSel::Custom(0), 0));
        assert!(!sh.model.newer_icon(BookSel::Preset(0), 1));
        sh.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(1).unwrap()));
        assert_eq!(
            sh.snapshot().nodes[&ids::BTN_CRAFT_PAINT_ITEM.id()]
                .value
                .as_deref(),
            Some("Newer art hidden")
        );
        sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        assert!(
            sh.snapshot().nodes[&ids::MODAL_ANVIL.id()]
                .label
                .contains("Newer art hidden")
        );
        assert_eq!(
            sh.snapshot().nodes[&ids::BTN_ANVIL_SAVE.id()].label,
            "Keep newer art"
        );
        sh.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        assert!(sh.model.newer_icon(BookSel::Custom(0), 1));
        sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        sh.act(UiAction::Select {
            id: ids::SELECT_ANVIL_TEMPLATE.id(),
            option: ItemKind::Brooch.display_name().to_owned(),
        });
        assert_eq!(
            sh.snapshot().nodes[&ids::BTN_ANVIL_SAVE.id()].label,
            "Replace newer art"
        );
        sh.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        assert!(!sh.model.newer_icon(BookSel::Custom(0), 1));
    }

    #[test]
    fn touch_shelves_and_layout_switch_keep_draft_only_until_save() {
        let mut sh = HeadlessShell::stub();
        sh.set_layout(LayoutMode::CompactTouch);
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        sh.act(UiAction::Click(ids::TAB_ANVIL_SHAPES.id()));
        sh.act(UiAction::Click(
            ids::LIST_ANVIL_PRESET.named("acid_flask").unwrap(),
        ));
        sh.act(UiAction::Click(ids::TAB_ANVIL_INKS.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_ANVIL_HEX.id(),
            text: "#164FC8".into(),
        });
        sh.act(UiAction::Canvas {
            id: ids::CANVAS_ANVIL_GRID.id(),
            op: CanvasOp::ClickAt { x: 15, y: 0 },
        });
        let before = sh.model.anvil.snapshot();
        sh.set_layout(LayoutMode::Desktop);
        assert!(
            sh.snapshot()
                .nodes
                .contains_key(&ids::SELECT_ANVIL_TEMPLATE.id())
        );
        assert!(!sh.snapshot().nodes.contains_key(&ids::TAB_ANVIL_INKS.id()));
        sh.set_layout(LayoutMode::CompactTouch);
        assert!(sh.snapshot().nodes[&ids::TAB_ANVIL_INKS.id()].selected);
        assert!(
            !sh.snapshot()
                .nodes
                .contains_key(&ids::SELECT_ANVIL_TEMPLATE.id())
        );
        assert_eq!(before, sh.model.anvil.snapshot());
        sh.act(UiAction::Click(ids::BTN_ANVIL_CANCEL.id()));
        assert!(sh.model.custom_item_looks()[0].is_default());
        assert!(!sh.storage.0.contains_key("looks.0"));
        sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        assert!(sh.snapshot().nodes[&ids::TAB_ANVIL_PALETTE.id()].selected);
        assert!(!sh.model.anvil.can_undo());
    }

    #[test]
    fn anvil_modal_workflow_persists_looks_and_round_trips_spellbook_v3() {
        let mut sh = HeadlessShell::stub();
        sh.set_layout(LayoutMode::Desktop);

        // Open Spellcraft -> open Anvil painter.
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        assert!(
            sh.snapshot()
                .nodes
                .contains_key(&ids::BTN_CRAFT_PAINT_ITEM.id())
        );
        sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        assert_eq!(sh.snapshot().open_modals, vec![ids::MODAL_ANVIL.id()]);

        // Clear -> validator fails, Export disabled, Save rejects with visible UI-3 error.
        sh.act(UiAction::Click(ids::BTN_ANVIL_CLEAR.id()));
        let snap = sh.snapshot();
        assert!(!snap.nodes[&ids::BTN_ANVIL_EXPORT.id()].enabled);
        assert!(
            snap.nodes
                .contains_key(&ids::ERR_ANVIL_TOO_TRANSPARENT.id())
        );
        sh.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        assert_eq!(
            sh.model.last_rejection(),
            Some(&ids::ERR_ANVIL_TOO_TRANSPARENT.id())
        );
        assert_eq!(sh.snapshot().open_modals, vec![ids::MODAL_ANVIL.id()]);

        // Load starter preset, edit custom hex, paint pixel, export -> import round-trip.
        sh.act(UiAction::Click(
            ids::LIST_ANVIL_PRESET.named("rune_flame").unwrap(),
        ));
        sh.act(UiAction::Type {
            id: ids::INPUT_ANVIL_HEX.id(),
            text: "#12AB34".into(),
        });
        sh.act(UiAction::Canvas {
            id: ids::CANVAS_ANVIL_GRID.id(),
            op: CanvasOp::ClickAt { x: 1, y: 1 },
        });
        assert_eq!(sh.model.anvil_state().custom[0], [0x12, 0xAB, 0x34]);
        assert_eq!(sh.model.anvil_state().get(1, 1), Some(25));

        sh.act(UiAction::Click(ids::BTN_ANVIL_EXPORT.id()));
        assert_eq!(
            sh.snapshot().open_modals,
            vec![ids::MODAL_ANVIL.id(), ids::MODAL_SHARE_CODE.id()]
        );
        let exported = sh.snapshot().nodes[&ids::READOUT_SHARE_CODE.id()]
            .value
            .clone()
            .unwrap();
        assert!(exported.starts_with("ari1."));
        sh.act(UiAction::Click(ids::BTN_SHARE_CLOSE.id()));

        // Switch template, then import exported code back and verify pixel restoration.
        sh.act(UiAction::Select {
            id: ids::SELECT_ANVIL_TEMPLATE.id(),
            option: "Mask".into(),
        });
        assert_eq!(sh.model.anvil_state().kind, ItemKind::Mask);
        sh.act(UiAction::Click(ids::BTN_ANVIL_IMPORT.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_IMPORT_CODE.id(),
            text: exported,
        });
        sh.act(UiAction::Click(ids::BTN_IMPORT_CONFIRM.id()));
        assert_eq!(sh.snapshot().open_modals, vec![ids::MODAL_ANVIL.id()]);
        assert_eq!(sh.model.anvil_state().get(1, 1), Some(25));

        // Save icon -> closes modal and persists `looks.0`.
        sh.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        assert!(sh.snapshot().open_modals.is_empty());
        assert!(sh.storage.0.contains_key("looks.0"));
        assert_eq!(
            sh.model.custom_item_looks()[0].resolve_pixel(0, 1, 1),
            Some([0x12, 0xAB, 0x34])
        );

        // Verify full Format 3 SpellbookDoc (`arb3.`) round-trip with saved ItemLooks!
        let cat = Arc::new(Catalog::stub());
        let doc = SpellbookDoc::with_looks(
            sh.model.custom_books()[0].clone(),
            sh.model.custom_item_looks()[0].clone(),
        );
        let arb3 = encode_spellbook_doc_code(&doc).expect("encodes arb3");
        assert!(arb3.starts_with("arb3."));
        let decoded = decode_spellbook_doc_code(&arb3, &cat.tables).expect("decodes arb3");
        assert_eq!(decoded, doc);

        // Verify ItemLook contract helper round-trips.
        let look = ItemLook::from_pixels(
            sh.model.anvil_state().kind,
            sh.model.anvil_state().pixels.to_vec(),
        )
        .unwrap();
        assert_eq!(look.effective_pixels().unwrap().len(), 256);

        // Verify reload restores persisted `looks.0`.
        let mut reloaded = HeadlessShell::stub();
        reloaded.storage = sh.storage.clone();
        reloaded.boot();
        assert_eq!(
            reloaded.model.custom_item_looks()[0],
            sh.model.custom_item_looks()[0]
        );
        assert_ne!(
            reloaded.model.custom_item_looks()[0],
            ItemLooks::default_templates()
        );
    }

    #[test]
    fn live_drag_paint_mutates_anvil_before_release_with_single_undo() {
        let mut sh = HeadlessShell::stub();
        sh.boot();
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        sh.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        sh.act(UiAction::Click(ids::BTN_ANVIL_CLEAR.id()));
        let cleared_pixels = sh.model.anvil_state().pixels;
        let undo_before = sh.model.anvil_state().undo.len();
        let rev_before = sh.model.anvil_state().rev;

        sh.act(UiAction::Click(ids::TOOL_ANVIL_PENCIL.id()));
        sh.act(UiAction::Click(ids::PALETTE_ANVIL_COLOR.at(19).unwrap())); // index 20

        // Drag across row y=4 from x=2 to x=7 WITHOUT StrokeEnd.
        sh.act(UiAction::Canvas {
            id: ids::CANVAS_ANVIL_GRID.id(),
            op: CanvasOp::StrokeStart { x: 2, y: 4 },
        });
        assert_eq!(sh.model.anvil_state().get(2, 4), Some(20));
        sh.act(UiAction::Canvas {
            id: ids::CANVAS_ANVIL_GRID.id(),
            op: CanvasOp::StrokeMove { x: 7, y: 4 },
        });
        for x in 2..=7 {
            assert_eq!(
                sh.model.anvil_state().get(x, 4),
                Some(20),
                "Anvil pixel ({x},4) must visibly mutate before mouse release"
            );
        }
        assert!(sh.model.anvil_state().rev > rev_before);
        assert_eq!(
            sh.model.anvil_state().undo.len(),
            undo_before + 1,
            "entire continuous Anvil drag must push exactly 1 Undo snapshot"
        );

        sh.act(UiAction::Canvas {
            id: ids::CANVAS_ANVIL_GRID.id(),
            op: CanvasOp::StrokeEnd { x: 7, y: 4 },
        });
        assert_eq!(sh.model.anvil_state().undo.len(), undo_before + 1);

        // Single Undo reverts the entire continuous drag cleanly back to cleared state.
        sh.act(UiAction::Click(ids::BTN_ANVIL_UNDO.id()));
        assert_eq!(sh.model.anvil_state().pixels, cleared_pixels);
        assert_eq!(sh.model.anvil_state().undo.len(), undo_before);
    }
}

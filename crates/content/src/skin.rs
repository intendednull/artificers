//! Skin and tombstone codec and validator (`profiles-spec.md` §1, `artificer-spec.md` §12, CD §4.4, UA §3.7).
//!
//! A Format 2 skin is four indexed bitmaps over the shared 5-bit palette (`crate::pixel`), plus
//! 7 custom RGB slots and a ≤ 32-char epitaph:
//! - `0`: transparent
//! - `1..=24`: frozen curated 24-colour Wardrobe palette ([`CURATED_PALETTE`])
//! - `25..=31`: 7 custom RGB slots (`custom: [[u8; 3]; 7]`)
//!
//! Layers (fixed sizes): `Hat` `16×10`, `Robe` `12×12`, `Focus` `10×4`, `Tombstone` `12×14`.
//!
//! - **Canonical form** (hashed into [`BlobHash`], stored in profiles, sent as a blob):
//!   `[SKIN_FORMAT = 2] ++ postcard { layers: [Vec<u8>; 4], custom: [[u8; 3]; 7], epitaph: String }`.
//! - **Share code**: `ars2.<lowercase hex of canonical bytes>` (whitespace ignored, hex
//!   case-insensitive). Legacy `bs*` codes (`bss1.`, `bss2.`, …) are refused with
//!   [`SkinCodecError::OldCode`].
//! - **PNG cartridge**: 32×32 8-bit indexed sheet, 32-entry palette (`0` transparent, `1..=24`
//!   curated, `25..=31` custom); slots at hat `(0,0)` 16×10, tombstone `(0,10)` 12×14,
//!   robe `(16,0)` 12×12, focus `(16,12)` 10×4; chunk `arSk` = JSON `{"format":2,"epitaph":"…"}`.
//!   External PNGs with foreign palettes allocate free custom slots and snap any remainder to the
//!   nearest palette entry (`profiles-spec.md` §1).
//!
//! **Composite** for the fill rule: on the 16×20 Artificer canvas the hat sits at `(0,0)` and the
//! robe at `(2,8)` (centred, its bottom on row 19), hat drawn over robe. The **core region** is
//! the 8×12 block at `x 4..12, y 6..18` (head and torso, around the 8×14 hitbox); at least 40 %
//! of it (`39` of `96` pixels) must be opaque. The Focus is held and rotates, so it is not in the
//! composite.

use serde::{Deserialize, Serialize};

pub use crate::pixel::{
    CURATED_PALETTE, CURATED_PALETTE_LEN, CUSTOM_SLOT_START, CUSTOM_SLOTS, CustomPalette,
    MAX_PIXEL_INDEX, PALETTE_TOTAL, resolve_pixel,
};
use crate::pixel::{
    ShareCodeError, count_opaque_rect, decode_hex_share_code, decode_postcard_exact,
    encode_hex_share_code, encode_postcard, full_palette, map_rgb_to_palette, validate_grid,
};
use crate::pngx;
use sim::{BlobHash, TombstoneMask};

/// Current canonical skin format byte (`profiles-spec.md` §1).
pub const SKIN_FORMAT: u8 = 2;
/// Artificers skin share-code prefix (`artificer-spec.md` §12).
pub const SKIN_CODE_PREFIX: &str = "ars2";
/// Maximum epitaph length in Unicode scalar values (chars).
pub const EPITAPH_MAX: usize = 32;
/// Longest accepted skin share code, in raw UTF-8 bytes (allows whitespace wrapping).
pub const SKIN_CODE_MAX: usize = 4096;
/// Largest canonical Format 2 skin blob (worst-case valid skin is 671 bytes).
pub const SKIN_BLOB_MAX: usize = 1024;

/// A cosmetic layer slot and its fixed dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    Hat,
    Robe,
    Focus,
    Tombstone,
}

impl Slot {
    pub const ALL: [Slot; 4] = [Slot::Hat, Slot::Robe, Slot::Focus, Slot::Tombstone];

    pub const fn size(self) -> (u8, u8) {
        match self {
            Slot::Hat => (16, 10),
            Slot::Robe => (12, 12),
            Slot::Focus => (10, 4),
            Slot::Tombstone => (TombstoneMask::W as u8, TombstoneMask::H as u8),
        }
    }

    pub const fn pixels(self) -> usize {
        let (w, h) = self.size();
        w as usize * h as usize
    }

    /// Top-left on the 32×32 PNG sheet.
    const fn sheet_origin(self) -> (usize, usize) {
        match self {
            Slot::Hat => (0, 0),
            Slot::Tombstone => (0, 10),
            Slot::Robe => (16, 0),
            Slot::Focus => (16, 12),
        }
    }
}

/// A decoded Format 2 skin. Each layer bitmap is row-major, one palette index (`0..=31`) per pixel.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Skin {
    pub hat: Vec<u8>,
    pub robe: Vec<u8>,
    pub focus: Vec<u8>,
    pub tombstone: Vec<u8>,
    /// Seven custom RGB colours addressed by pixel indices `25..=31`.
    pub custom: CustomPalette,
    pub epitaph: String,
}

/// Why skin bytes or share code could not be decoded. Maps to `err.wardrobe.import_failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinCodecError {
    /// Not valid `ars2.` hex/postcard/PNG, wrong format byte, wrong bitmap sizes, a pixel index
    /// ≥ 32, trailing postcard bytes, or an epitaph over 32 chars or with control characters.
    Malformed,
    /// A retired legacy `bs*` share code (e.g. `bss1.` / `bss2.`); refused without conversion.
    OldCode,
}

impl SkinCodecError {
    pub const fn ui_id(self) -> &'static str {
        "err.wardrobe.import_failed"
    }
}

/// The wardrobe rule (CD §4.4). Maps to `err.wardrobe.too_transparent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinRule {
    /// Fewer than 40 % of the core 8×12 region's pixels are opaque.
    TooTransparent { opaque: u8 },
}

impl SkinRule {
    pub const fn ui_id(self) -> &'static str {
        "err.wardrobe.too_transparent"
    }
}

/// Core region on the 16×20 composite: `x 4..12, y 6..18`.
pub const CORE: (u8, u8, u8, u8) = (4, 6, 8, 12);
/// Minimum opaque core pixels: `⌈40 % × 96⌉`.
pub const CORE_MIN_OPAQUE: u8 = 39;

#[derive(Serialize)]
struct SkinWireRef<'a> {
    layers: [&'a [u8]; 4],
    custom: &'a CustomPalette,
    epitaph: &'a str,
}

#[derive(Deserialize)]
struct SkinWire {
    layers: [Vec<u8>; 4],
    custom: CustomPalette,
    epitaph: String,
}

/// Returns `true` when `s` is at most [`EPITAPH_MAX`] chars with no control characters.
pub fn epitaph_ok(s: &str) -> bool {
    s.chars().count() <= EPITAPH_MAX && !s.chars().any(char::is_control)
}

/// Strips control characters and truncates to [`EPITAPH_MAX`] Unicode scalar values.
pub fn sanitize_epitaph(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(EPITAPH_MAX)
        .collect()
}

impl Skin {
    /// A blank skin (all layers transparent, custom slots black, empty epitaph).
    pub fn blank() -> Skin {
        Skin {
            hat: vec![0; Slot::Hat.pixels()],
            robe: vec![0; Slot::Robe.pixels()],
            focus: vec![0; Slot::Focus.pixels()],
            tombstone: vec![0; Slot::Tombstone.pixels()],
            custom: [[0; 3]; CUSTOM_SLOTS],
            epitaph: String::new(),
        }
    }

    /// A blank skin pre-populated with `custom` RGB slots.
    pub fn with_custom(custom: CustomPalette) -> Skin {
        let mut s = Self::blank();
        s.custom = custom;
        s
    }

    /// Builds a validated [`Skin`] from `[Hat, Robe, Focus, Tombstone]` layer buffers.
    pub fn from_layers(
        layers: [Vec<u8>; 4],
        custom: CustomPalette,
        epitaph: String,
    ) -> Result<Skin, SkinCodecError> {
        let [hat, robe, focus, tombstone] = layers;
        let skin = Skin {
            hat,
            robe,
            focus,
            tombstone,
            custom,
            epitaph,
        };
        if !skin.well_formed() {
            return Err(SkinCodecError::Malformed);
        }
        Ok(skin)
    }

    pub fn slot(&self, s: Slot) -> &[u8] {
        match s {
            Slot::Hat => &self.hat,
            Slot::Robe => &self.robe,
            Slot::Focus => &self.focus,
            Slot::Tombstone => &self.tombstone,
        }
    }

    pub fn slot_mut(&mut self, s: Slot) -> &mut Vec<u8> {
        match s {
            Slot::Hat => &mut self.hat,
            Slot::Robe => &mut self.robe,
            Slot::Focus => &mut self.focus,
            Slot::Tombstone => &mut self.tombstone,
        }
    }

    /// Layer slices in canonical `[Hat, Robe, Focus, Tombstone]` order.
    pub fn layers(&self) -> [&[u8]; 4] {
        [&self.hat, &self.robe, &self.focus, &self.tombstone]
    }

    /// Resolves pixel `(x, y)` of layer `s` to RGB, or `None` if transparent or out of bounds.
    pub fn resolve_pixel(&self, s: Slot, x: u8, y: u8) -> Option<[u8; 3]> {
        let (w, h) = s.size();
        if x >= w || y >= h {
            return None;
        }
        let idx = *self
            .slot(s)
            .get(usize::from(y) * usize::from(w) + usize::from(x))?;
        resolve_pixel(idx, &self.custom)
    }

    /// Structural validity: exact layer lengths, all pixels `0..=31`, valid epitaph.
    pub fn well_formed(&self) -> bool {
        Slot::ALL.iter().all(|&s| {
            let (w, h) = s.size();
            validate_grid(u16::from(w), u16::from(h), self.slot(s)).is_ok()
        }) && epitaph_ok(&self.epitaph)
    }

    /// The canonical Format 2 bytes (`[2] ++ postcard { layers, custom, epitaph }`),
    /// which are hashed into [`BlobHash`] and stored in profiles.
    pub fn to_canonical(&self) -> Result<Vec<u8>, SkinCodecError> {
        if !self.well_formed() {
            return Err(SkinCodecError::Malformed);
        }
        let body = encode_postcard(
            &SkinWireRef {
                layers: self.layers(),
                custom: &self.custom,
                epitaph: &self.epitaph,
            },
            SKIN_BLOB_MAX - 1,
        )
        .map_err(|_| SkinCodecError::Malformed)?;
        let mut out = Vec::with_capacity(1 + body.len());
        out.push(SKIN_FORMAT);
        out.extend_from_slice(&body);
        Ok(out)
    }

    /// Alias for [`Skin::to_canonical`].
    pub fn to_bytes(&self) -> Result<Vec<u8>, SkinCodecError> {
        self.to_canonical()
    }

    pub fn blob_hash(&self) -> Result<BlobHash, SkinCodecError> {
        Ok(BlobHash::of(&self.to_canonical()?))
    }

    /// Decodes canonical Format 2 bytes. Strict: rejects unknown format bytes, oversized payloads,
    /// trailing postcard bytes, bad dimensions, pixel indices ≥ 32, and invalid epitaphs.
    pub fn from_canonical(bytes: &[u8]) -> Result<Skin, SkinCodecError> {
        if bytes.len() > SKIN_BLOB_MAX {
            return Err(SkinCodecError::Malformed);
        }
        let (&format, body) = bytes.split_first().ok_or(SkinCodecError::Malformed)?;
        if format != SKIN_FORMAT {
            return Err(SkinCodecError::Malformed);
        }
        let wire: SkinWire = decode_postcard_exact(body, SKIN_BLOB_MAX - 1)
            .map_err(|_| SkinCodecError::Malformed)?;
        Skin::from_layers(wire.layers, wire.custom, wire.epitaph)
    }

    /// Alias for [`Skin::from_canonical`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Skin, SkinCodecError> {
        Self::from_canonical(bytes)
    }

    /// Encodes as a Artificers skin share code (`ars2.<lowercase hex>`).
    pub fn to_share_code(&self) -> Result<String, SkinCodecError> {
        Ok(encode_hex_share_code(
            SKIN_CODE_PREFIX,
            &self.to_canonical()?,
        ))
    }

    /// Alias for [`Skin::to_share_code`].
    pub fn to_code(&self) -> Result<String, SkinCodecError> {
        self.to_share_code()
    }

    /// Decodes an `ars2.` share code (whitespace ignored, case-insensitive). Refuses legacy `bs*`
    /// codes with [`SkinCodecError::OldCode`].
    pub fn from_share_code(code: &str) -> Result<Skin, SkinCodecError> {
        if code.len() > SKIN_CODE_MAX {
            return Err(SkinCodecError::Malformed);
        }
        let bytes =
            decode_hex_share_code(SKIN_CODE_PREFIX, code, SKIN_BLOB_MAX).map_err(|e| match e {
                ShareCodeError::OldCode => SkinCodecError::OldCode,
                ShareCodeError::Malformed => SkinCodecError::Malformed,
            })?;
        Skin::from_canonical(&bytes)
    }

    /// Alias for [`Skin::from_share_code`].
    pub fn from_code(code: &str) -> Result<Skin, SkinCodecError> {
        Self::from_share_code(code)
    }

    /// The 32×32 indexed PNG cartridge with 32-entry palette and `arSk` format-2 metadata chunk.
    pub fn to_png(&self) -> Result<Vec<u8>, SkinCodecError> {
        if !self.well_formed() {
            return Err(SkinCodecError::Malformed);
        }
        let mut px = vec![0u8; 32 * 32];
        for s in Slot::ALL {
            let (w, h) = s.size();
            let (ox, oy) = s.sheet_origin();
            for y in 0..usize::from(h) {
                for x in 0..usize::from(w) {
                    px[(oy + y) * 32 + ox + x] = self.slot(s)[y * usize::from(w) + x];
                }
            }
        }
        let meta = serde_json::to_vec(&SkinMetaJson {
            format: SKIN_FORMAT,
            epitaph: self.epitaph.clone(),
        })
        .map_err(|_| SkinCodecError::Malformed)?;
        let img = pngx::Indexed {
            w: 32,
            h: 32,
            px,
            palette: full_palette(&self.custom).to_vec(),
        };
        pngx::encode(&img, *b"arSk", &meta).ok_or(SkinCodecError::Malformed)
    }

    /// Reads a 32×32 indexed PNG cartridge (`arSk` format 2).
    ///
    /// A PNG exported by Artificers (exact 32-entry palette matching [`CURATED_PALETTE`] at
    /// `1..=24` and slot pixels `0..=31`) round-trips losslessly. Any other indexed palette maps
    /// each opaque pixel by exact curated match, custom slot allocation (up to 7), or nearest RGB
    /// snap (`profiles-spec.md` §1).
    pub fn from_png(bytes: &[u8]) -> Result<Skin, SkinCodecError> {
        let (img, meta) = pngx::decode(bytes, *b"arSk", 32, 32).ok_or(SkinCodecError::Malformed)?;
        let meta: SkinMetaJson = meta
            .and_then(|m| serde_json::from_slice(&m).ok())
            .ok_or(SkinCodecError::Malformed)?;
        if img.w != 32 || img.h != 32 || meta.format != SKIN_FORMAT || !epitaph_ok(&meta.epitaph) {
            return Err(SkinCodecError::Malformed);
        }

        let native_palette = img.palette.len() == PALETTE_TOTAL
            && img.palette[1..=CURATED_PALETTE_LEN] == CURATED_PALETTE
            && Slot::ALL.iter().all(|&s| {
                let (w, h) = s.size();
                let (ox, oy) = s.sheet_origin();
                (0..usize::from(h)).all(|y| {
                    (0..usize::from(w)).all(|x| img.px[(oy + y) * 32 + ox + x] <= MAX_PIXEL_INDEX)
                })
            });

        let mut skin = Skin::blank();
        skin.epitaph = meta.epitaph;

        if native_palette {
            skin.custom
                .copy_from_slice(&img.palette[usize::from(CUSTOM_SLOT_START)..PALETTE_TOTAL]);
            for s in Slot::ALL {
                let (w, h) = s.size();
                let (ox, oy) = s.sheet_origin();
                let dst = skin.slot_mut(s);
                for y in 0..usize::from(h) {
                    for x in 0..usize::from(w) {
                        dst[y * usize::from(w) + x] = img.px[(oy + y) * 32 + ox + x];
                    }
                }
            }
        } else {
            let mut custom = [[0u8; 3]; CUSTOM_SLOTS];
            let mut used_custom = 0u8;
            for s in Slot::ALL {
                let (w, h) = s.size();
                let (ox, oy) = s.sheet_origin();
                let dst = skin.slot_mut(s);
                for y in 0..usize::from(h) {
                    for x in 0..usize::from(w) {
                        let raw = img.px[(oy + y) * 32 + ox + x];
                        if raw == 0 {
                            dst[y * usize::from(w) + x] = 0;
                        } else {
                            let rgb = *img
                                .palette
                                .get(usize::from(raw))
                                .ok_or(SkinCodecError::Malformed)?;
                            dst[y * usize::from(w) + x] =
                                map_rgb_to_palette(rgb, &mut custom, &mut used_custom);
                        }
                    }
                }
            }
            skin.custom = custom;
        }

        if !skin.well_formed() {
            return Err(SkinCodecError::Malformed);
        }
        Ok(skin)
    }

    /// Is pixel `(x, y)` of the 16×20 composite (hat over robe) opaque?
    pub fn composite_opaque(&self, x: u8, y: u8) -> bool {
        let get = |s: Slot, ox: u8, oy: u8| {
            let (w, h) = s.size();
            let (Some(sx), Some(sy)) = (x.checked_sub(ox), y.checked_sub(oy)) else {
                return false;
            };
            sx < w
                && sy < h
                && self
                    .slot(s)
                    .get(usize::from(sy) * usize::from(w) + usize::from(sx))
                    .is_some_and(|&i| i != 0)
        };
        get(Slot::Hat, 0, 0) || get(Slot::Robe, 2, 8)
    }

    /// Opaque pixels in the core region (`4..12 × 6..18` on the 16×20 composite).
    pub fn core_opaque(&self) -> u8 {
        let mut mask = [0u8; 16 * 20];
        for y in 0..20u8 {
            for x in 0..16u8 {
                if self.composite_opaque(x, y) {
                    mask[usize::from(y) * 16 + usize::from(x)] = 1;
                }
            }
        }
        let (x0, y0, w, h) = CORE;
        count_opaque_rect(
            16,
            20,
            &mask,
            u16::from(x0),
            u16::from(y0),
            u16::from(w),
            u16::from(h),
        )
        .unwrap_or(0) as u8
    }

    /// The wardrobe anti-camouflage rule (CD §4.4): at least 40% (39/96) of the core must be opaque.
    pub fn validate(&self) -> Result<(), SkinRule> {
        let opaque = self.core_opaque();
        if opaque < CORE_MIN_OPAQUE {
            return Err(SkinRule::TooTransparent { opaque });
        }
        Ok(())
    }

    /// The mask the seat owner sends in `LobbyOp::SetSkin` (tech §4.4): bit set where the
    /// tombstone pixel is opaque; row-major, MSB first.
    pub fn tombstone_mask(&self) -> TombstoneMask {
        let mut bytes = [0u8; 21];
        for (i, &p) in self.tombstone.iter().enumerate().take(168) {
            if p != 0 {
                bytes[i / 8] |= 0x80 >> (i % 8);
            }
        }
        TombstoneMask(bytes)
    }
}

#[derive(Serialize, Deserialize)]
struct SkinMetaJson {
    format: u8,
    epitaph: String,
}

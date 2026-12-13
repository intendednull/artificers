//! Skin and tombstone codec and validator (tech §3.6, CD §4.4, UA §3.7).
//!
//! A skin is four 4-bit indexed bitmaps over one 16-colour palette, plus a ≤ 32-char epitaph.
//! Index 0 is transparent in every bitmap (its palette colour is ignored).
//!
//! - **Canonical form** (hashed into [`BlobHash`], sent as a blob):
//!   `postcard{format, palette, hat, robe, wand, tombstone, epitaph}` with bitmaps packed two
//!   pixels per byte, high nibble first.
//! - **Share code**: `base64url(deflate(canonical))`.
//! - **PNG cartridge**: 32×32 8-bit indexed sheet, the 16-colour palette, index 0 transparent;
//!   slots at hat (0,0) 16×10, tombstone (0,10) 12×14, robe (16,0) 12×12, spell (16,12) 10×4;
//!   chunk `spSk` = JSON `{"format":1,"epitaph":"…"}`. Pixels outside the slots are ignored.
//!
//! **Composite** for the fill rule: on the 16×20 artificer canvas the hat sits at (0,0) and the
//! robe at (2,8) (centred, its bottom on row 19), hat drawn over robe. The **core region** is
//! the 8×12 block at x 4..12, y 6..18 (head and torso, around the 8×14 hitbox); at least 40 % of
//! it (39 of 96 pixels) must be opaque. The spell is held and rotates, so it is not in the
//! composite. Bounds are enforced by construction (fixed-size bitmaps).

use serde::{Deserialize, Serialize};

use crate::pngx;
use crate::share::{b64_decode, b64_encode, deflate, from_postcard_exact, inflate, to_postcard};
use sim::{BlobHash, TombstoneMask};

pub const SKIN_FORMAT: u8 = 1;
pub const EPITAPH_MAX: usize = 32;
pub const PALETTE_LEN: usize = 16;
/// Longest accepted skin share code, in characters.
pub const SKIN_CODE_MAX: usize = 2048;
/// Largest canonical skin blob.
pub const SKIN_BLOB_MAX: usize = 1024;

/// A cosmetic slot and its size.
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

/// A decoded skin. Each bitmap is row-major, one palette index (`0..16`) per pixel.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Skin {
    pub palette: [[u8; 3]; PALETTE_LEN],
    pub hat: Vec<u8>,
    pub robe: Vec<u8>,
    pub focus: Vec<u8>,
    pub tombstone: Vec<u8>,
    pub epitaph: String,
}

/// Why skin bytes could not be decoded. Maps to `err.wardrobe.import_failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinCodecError {
    /// Not base64url/deflate/postcard/PNG, wrong format, wrong bitmap sizes, an index ≥ 16, or
    /// an epitaph over 32 chars or with control characters.
    Malformed,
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

/// Core region on the 16×20 composite: x 4..12, y 6..18.
pub const CORE: (u8, u8, u8, u8) = (4, 6, 8, 12);
/// Minimum opaque core pixels: ⌈40 % × 96⌉.
pub const CORE_MIN_OPAQUE: u8 = 39;

#[derive(Serialize, Deserialize)]
struct SkinWire {
    format: u8,
    palette: [[u8; 3]; PALETTE_LEN],
    hat: Vec<u8>,
    robe: Vec<u8>,
    focus: Vec<u8>,
    tombstone: Vec<u8>,
    epitaph: String,
}

fn pack(px: &[u8]) -> Vec<u8> {
    px.chunks(2)
        .map(|p| (p[0] << 4) | p.get(1).copied().unwrap_or(0))
        .collect()
}

fn unpack(bytes: &[u8], n: usize) -> Option<Vec<u8>> {
    if bytes.len() != n.div_ceil(2) {
        return None;
    }
    let mut px: Vec<u8> = bytes.iter().flat_map(|b| [b >> 4, b & 0x0F]).collect();
    // An odd pixel count leaves a padding nibble that must be zero (one encoding per skin).
    if px.len() > n && px.pop() != Some(0) {
        return None;
    }
    Some(px)
}

fn epitaph_ok(s: &str) -> bool {
    s.chars().count() <= EPITAPH_MAX && !s.chars().any(char::is_control)
}

impl Skin {
    /// A blank skin (everything transparent) with `palette`.
    pub fn blank(palette: [[u8; 3]; PALETTE_LEN]) -> Skin {
        Skin {
            palette,
            hat: vec![0; Slot::Hat.pixels()],
            robe: vec![0; Slot::Robe.pixels()],
            focus: vec![0; Slot::Focus.pixels()],
            tombstone: vec![0; Slot::Tombstone.pixels()],
            epitaph: String::new(),
        }
    }

    pub fn slot(&self, s: Slot) -> &[u8] {
        match s {
            Slot::Hat => &self.hat,
            Slot::Robe => &self.robe,
            Slot::Focus => &self.focus,
            Slot::Tombstone => &self.tombstone,
        }
    }

    fn slot_mut(&mut self, s: Slot) -> &mut Vec<u8> {
        match s {
            Slot::Hat => &mut self.hat,
            Slot::Robe => &mut self.robe,
            Slot::Focus => &mut self.focus,
            Slot::Tombstone => &mut self.tombstone,
        }
    }

    fn well_formed(&self) -> bool {
        Slot::ALL.iter().all(|&s| {
            let px = self.slot(s);
            px.len() == s.pixels() && px.iter().all(|&i| usize::from(i) < PALETTE_LEN)
        }) && epitaph_ok(&self.epitaph)
    }

    /// The canonical bytes (the [`BlobHash`] input).
    pub fn to_canonical(&self) -> Result<Vec<u8>, SkinCodecError> {
        if !self.well_formed() {
            return Err(SkinCodecError::Malformed);
        }
        Ok(to_postcard(&SkinWire {
            format: SKIN_FORMAT,
            palette: self.palette,
            hat: pack(&self.hat),
            robe: pack(&self.robe),
            focus: pack(&self.focus),
            tombstone: pack(&self.tombstone),
            epitaph: self.epitaph.clone(),
        }))
    }

    pub fn blob_hash(&self) -> Result<BlobHash, SkinCodecError> {
        Ok(BlobHash::of(&self.to_canonical()?))
    }

    pub fn from_canonical(bytes: &[u8]) -> Result<Skin, SkinCodecError> {
        if bytes.len() > SKIN_BLOB_MAX {
            return Err(SkinCodecError::Malformed);
        }
        let w: SkinWire = from_postcard_exact(bytes).ok_or(SkinCodecError::Malformed)?;
        if w.format != SKIN_FORMAT {
            return Err(SkinCodecError::Malformed);
        }
        let skin = Skin {
            palette: w.palette,
            hat: unpack(&w.hat, Slot::Hat.pixels()).ok_or(SkinCodecError::Malformed)?,
            robe: unpack(&w.robe, Slot::Robe.pixels()).ok_or(SkinCodecError::Malformed)?,
            focus: unpack(&w.focus, Slot::Focus.pixels()).ok_or(SkinCodecError::Malformed)?,
            tombstone: unpack(&w.tombstone, Slot::Tombstone.pixels())
                .ok_or(SkinCodecError::Malformed)?,
            epitaph: w.epitaph,
        };
        if !skin.well_formed() {
            return Err(SkinCodecError::Malformed);
        }
        Ok(skin)
    }

    pub fn to_share_code(&self) -> Result<String, SkinCodecError> {
        Ok(b64_encode(&deflate(&self.to_canonical()?)))
    }

    pub fn from_share_code(code: &str) -> Result<Skin, SkinCodecError> {
        let packed = b64_decode(code, SKIN_CODE_MAX).ok_or(SkinCodecError::Malformed)?;
        let bytes = inflate(&packed, SKIN_BLOB_MAX).ok_or(SkinCodecError::Malformed)?;
        Skin::from_canonical(&bytes)
    }

    /// The 32×32 PNG sheet.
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
            palette: self.palette.to_vec(),
        };
        pngx::encode(&img, *b"spSk", &meta).ok_or(SkinCodecError::Malformed)
    }

    pub fn from_png(bytes: &[u8]) -> Result<Skin, SkinCodecError> {
        let (img, meta) = pngx::decode(bytes, *b"spSk", 32, 32).ok_or(SkinCodecError::Malformed)?;
        let meta: SkinMetaJson = meta
            .and_then(|m| serde_json::from_slice(&m).ok())
            .ok_or(SkinCodecError::Malformed)?;
        if img.w != 32 || img.h != 32 || meta.format != SKIN_FORMAT {
            return Err(SkinCodecError::Malformed);
        }
        let mut palette = [[0u8; 3]; PALETTE_LEN];
        for (slot, c) in palette.iter_mut().zip(&img.palette) {
            *slot = *c;
        }
        let mut skin = Skin::blank(palette);
        skin.epitaph = meta.epitaph;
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

    /// Opaque pixels in the core region.
    pub fn core_opaque(&self) -> u8 {
        let (x0, y0, w, h) = CORE;
        let mut n = 0u8;
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                n += u8::from(self.composite_opaque(x, y));
            }
        }
        n
    }

    /// The wardrobe rule (CD §4.4).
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

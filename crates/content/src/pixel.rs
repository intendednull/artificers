//! Reusable `w×h` indexed-pixel grid codec, palette, validator, and bounded wire helpers
//! (`profiles-spec.md` §1, `items-spec.md` §1–§2, `artificer-spec.md` §12).
//!
//! Shared by Format 2 [`crate::skin::Skin`] layers and future `16×16` Crafted Items (`Items-1`):
//! - `0`: transparent
//! - `1..=24`: frozen curated 24-colour Artificers Wardrobe palette ([`CURATED_PALETTE`])
//! - `25..=31`: 7 custom RGB slots (`[[u8; 3]; 7]`) stored alongside the skin or item set
//! - `32..=255`: invalid (rejected everywhere)
//!
//! Pure, deterministic, integer-only, panic-free on untrusted input.

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Transparent pixel value.
pub const TRANSPARENT: u8 = 0;
/// Number of frozen curated palette colours (pixel indices `1..=24`).
pub const CURATED_PALETTE_LEN: usize = 24;
/// First custom RGB slot pixel index (`25..=31`).
pub const CUSTOM_SLOT_START: u8 = 25;
/// Number of custom RGB slots stored with a skin or item look set.
pub const CUSTOM_SLOTS: usize = 7;
/// Highest valid pixel index (`31`: 5-bit indexed pixels `0..=31`).
pub const MAX_PIXEL_INDEX: u8 = 31;
/// Total valid palette entries including transparent (`0..32`).
pub const PALETTE_TOTAL: usize = 32;

/// Seven custom RGB slots addressed by pixel indices `25..=31`.
pub type CustomPalette = [[u8; 3]; CUSTOM_SLOTS];

/// Frozen 24-colour curated Artificers Wardrobe palette (indices `1..=24`, `profiles-spec.md` §1).
///
/// Indices are frozen and append-only like module ids (`profiles-spec.md` §2.5): colours may be
/// visually retuned later without breaking stored skins or items, never reordered or removed.
pub const CURATED_PALETTE: [[u8; 3]; CURATED_PALETTE_LEN] = [
    [0x09, 0x0A, 0x0F], // 1:  #090A0F
    [0x1A, 0x1E, 0x2B], // 2:  #1A1E2B
    [0x2B, 0x30, 0x42], // 3:  #2B3042
    [0x52, 0x58, 0x6E], // 4:  #52586E
    [0x8F, 0x95, 0xA8], // 5:  #8F95A8
    [0xE6, 0xDE, 0xC8], // 6:  #E6DEC8
    [0xF2, 0xF7, 0xFC], // 7:  #F2F7FC
    [0xB8, 0x93, 0x52], // 8:  #B89352
    [0xE4, 0xC0, 0x7A], // 9:  #E4C07A
    [0x7A, 0x5C, 0x32], // 10: #7A5C32
    [0x47, 0x2D, 0x1C], // 11: #472D1C
    [0x63, 0x40, 0x28], // 12: #634028
    [0xC9, 0x36, 0x36], // 13: #C93636
    [0x7A, 0x1F, 0x5C], // 14: #7A1F5C
    [0xC9, 0x38, 0x98], // 15: #C93898
    [0xF0, 0x64, 0x18], // 16: #F06418
    [0xFF, 0xD0, 0x59], // 17: #FFD059
    [0x84, 0xE8, 0x4B], // 18: #84E84B
    [0x3B, 0x6B, 0x2E], // 19: #3B6B2E
    [0x46, 0xE0, 0xD8], // 20: #46E0D8
    [0x28, 0x5D, 0x8A], // 21: #285D8A
    [0x1A, 0x3B, 0x5C], // 22: #1A3B5C
    [0xBA, 0x8C, 0xE0], // 23: #BA8CE0
    [0x38, 0x28, 0x4D], // 24: #38284D
];

/// Canonical `#RRGGBB` strings matching [`CURATED_PALETTE`] in index order (`1..=24`).
pub const CURATED_PALETTE_HEX: [&str; CURATED_PALETTE_LEN] = [
    "#090A0F", "#1A1E2B", "#2B3042", "#52586E", "#8F95A8", "#E6DEC8", "#F2F7FC", "#B89352",
    "#E4C07A", "#7A5C32", "#472D1C", "#634028", "#C93636", "#7A1F5C", "#C93898", "#F06418",
    "#FFD059", "#84E84B", "#3B6B2E", "#46E0D8", "#285D8A", "#1A3B5C", "#BA8CE0", "#38284D",
];

/// Why an indexed-pixel grid or wire representation failed validation or decoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelError {
    /// Grid dimensions are zero, out of bounds, or overflow.
    BadDimensions { w: u16, h: u16 },
    /// Pixel buffer length does not equal `w * h`.
    LengthMismatch { expected: usize, actual: usize },
    /// A pixel carries an out-of-range palette index (`>= 32`).
    InvalidIndex { offset: usize, value: u8 },
    /// Fewer opaque pixels than the caller's minimum threshold.
    TooTransparent { opaque: usize, min_opaque: usize },
    /// Wire/compressed payload is oversized, truncated, corrupt, or has trailing bytes.
    Malformed,
}

/// Why a `<prefix>.<hex>` share code failed to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareCodeError {
    /// Missing/wrong prefix, non-hex characters, odd nibble count, empty payload, or oversized.
    Malformed,
    /// Retired legacy `bs*` prefix (`bss1.`, `bss2.`, `bsl1.`, `bsb1.`, `bsp1-`, …); refused
    /// without conversion (`artificer-spec.md` §12).
    OldCode,
}

/// Returns `true` when `index` is within `0..=31`.
pub const fn is_valid_pixel(index: u8) -> bool {
    index <= MAX_PIXEL_INDEX
}

/// Resolves a pixel index to its RGB colour, or `None` for transparent (`0`) or invalid (`>= 32`).
pub const fn resolve_pixel(index: u8, custom: &CustomPalette) -> Option<[u8; 3]> {
    match index {
        TRANSPARENT => None,
        1..=24 => Some(CURATED_PALETTE[(index - 1) as usize]),
        25..=31 => Some(custom[(index - CUSTOM_SLOT_START) as usize]),
        _ => None,
    }
}

/// Builds the full 32-entry RGB palette (`0` = black/transparent, `1..=24` = curated, `25..=31` = `custom`).
pub fn full_palette(custom: &CustomPalette) -> [[u8; 3]; PALETTE_TOTAL] {
    let mut out = [[0u8; 3]; PALETTE_TOTAL];
    out[1..=CURATED_PALETTE_LEN].copy_from_slice(&CURATED_PALETTE);
    out[usize::from(CUSTOM_SLOT_START)..PALETTE_TOTAL].copy_from_slice(custom);
    out
}

/// Maps an opaque RGB colour into `1..=31` (`profiles-spec.md` §1 PNG import rule):
/// 1. Exact match in [`CURATED_PALETTE`] (`1..=24`).
/// 2. Exact match in already-allocated `custom[..used_custom]` (`25..=31`).
/// 3. Allocates the next free slot in `custom` if `used_custom < 7`.
/// 4. Otherwise snaps deterministically to the nearest RGB entry in `1..=31` (integer squared
///    Euclidean distance, lowest index breaks ties).
pub fn map_rgb_to_palette(rgb: [u8; 3], custom: &mut CustomPalette, used_custom: &mut u8) -> u8 {
    for (i, &c) in CURATED_PALETTE.iter().enumerate() {
        if c == rgb {
            return (i + 1) as u8;
        }
    }
    let used = usize::from((*used_custom).min(CUSTOM_SLOTS as u8));
    for (i, &c) in custom[..used].iter().enumerate() {
        if c == rgb {
            return CUSTOM_SLOT_START + i as u8;
        }
    }
    if used < CUSTOM_SLOTS {
        custom[used] = rgb;
        *used_custom = (used + 1) as u8;
        return CUSTOM_SLOT_START + used as u8;
    }
    let dist_sq = |a: [u8; 3], b: [u8; 3]| -> u32 {
        let dr = i32::from(a[0]) - i32::from(b[0]);
        let dg = i32::from(a[1]) - i32::from(b[1]);
        let db = i32::from(a[2]) - i32::from(b[2]);
        (dr * dr + dg * dg + db * db) as u32
    };
    let mut best_idx = 1u8;
    let mut best_d = u32::MAX;
    for (i, &c) in CURATED_PALETTE.iter().enumerate() {
        let d = dist_sq(rgb, c);
        if d < best_d {
            best_d = d;
            best_idx = (i + 1) as u8;
        }
    }
    for (i, &c) in custom.iter().enumerate() {
        let d = dist_sq(rgb, c);
        if d < best_d {
            best_d = d;
            best_idx = CUSTOM_SLOT_START + i as u8;
        }
    }
    best_idx
}

/// Computes `w * h`, rejecting zero dimensions or overflow.
pub fn expected_len(w: u16, h: u16) -> Result<usize, PixelError> {
    if w == 0 || h == 0 {
        return Err(PixelError::BadDimensions { w, h });
    }
    usize::from(w)
        .checked_mul(usize::from(h))
        .ok_or(PixelError::BadDimensions { w, h })
}

/// Validates that `pixels` is a well-formed `w×h` grid with every byte in `0..=31`.
pub fn validate_grid(w: u16, h: u16, pixels: &[u8]) -> Result<(), PixelError> {
    let expected = expected_len(w, h)?;
    if pixels.len() != expected {
        return Err(PixelError::LengthMismatch {
            expected,
            actual: pixels.len(),
        });
    }
    if let Some((offset, &value)) = pixels
        .iter()
        .enumerate()
        .find(|&(_, &p)| !is_valid_pixel(p))
    {
        return Err(PixelError::InvalidIndex { offset, value });
    }
    Ok(())
}

/// Counts non-transparent (`!= 0`) pixels in `pixels`.
pub fn count_opaque(pixels: &[u8]) -> usize {
    pixels.iter().filter(|&&p| p != TRANSPARENT).count()
}

/// Counts non-transparent (`!= 0`) pixels within rectangle `[x0..x0+rw) × [y0..y0+rh)` of a `w×h` grid.
pub fn count_opaque_rect(
    w: u16,
    h: u16,
    pixels: &[u8],
    x0: u16,
    y0: u16,
    rw: u16,
    rh: u16,
) -> Result<usize, PixelError> {
    validate_grid(w, h, pixels)?;
    let x1 = x0
        .checked_add(rw)
        .ok_or(PixelError::BadDimensions { w: rw, h: rh })?;
    let y1 = y0
        .checked_add(rh)
        .ok_or(PixelError::BadDimensions { w: rw, h: rh })?;
    if x1 > w || y1 > h {
        return Err(PixelError::BadDimensions { w: rw, h: rh });
    }
    let stride = usize::from(w);
    let mut n = 0usize;
    for y in usize::from(y0)..usize::from(y1) {
        let row = &pixels[y * stride + usize::from(x0)..y * stride + usize::from(x1)];
        n += count_opaque(row);
    }
    Ok(n)
}

/// Validates a `w×h` grid and checks that at least `min_opaque` pixels are non-transparent.
///
/// Returns the opaque pixel count on success. Reusable for `16×16` crafted items (`min_opaque = 16`).
pub fn validate_min_opaque(
    w: u16,
    h: u16,
    pixels: &[u8],
    min_opaque: usize,
) -> Result<usize, PixelError> {
    validate_grid(w, h, pixels)?;
    let opaque = count_opaque(pixels);
    if opaque < min_opaque {
        return Err(PixelError::TooTransparent { opaque, min_opaque });
    }
    Ok(opaque)
}

/// Validates a `w×h` grid and checks that at least `min_pct`% (rounded up) of its pixels are opaque.
pub fn validate_min_opaque_pct(
    w: u16,
    h: u16,
    pixels: &[u8],
    min_pct: u8,
) -> Result<usize, PixelError> {
    let total = expected_len(w, h)?;
    let min_opaque = total
        .checked_mul(usize::from(min_pct))
        .ok_or(PixelError::BadDimensions { w, h })?
        .div_ceil(100);
    validate_min_opaque(w, h, pixels, min_opaque)
}

/// A self-contained `w×h` indexed-pixel bitmap (`0..=31`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PixelGrid {
    pub w: u16,
    pub h: u16,
    pub pixels: Vec<u8>,
}

impl PixelGrid {
    /// Creates an all-transparent `w×h` grid.
    pub fn blank(w: u16, h: u16) -> Result<Self, PixelError> {
        let len = expected_len(w, h)?;
        Ok(Self {
            w,
            h,
            pixels: vec![TRANSPARENT; len],
        })
    }

    /// Wraps `pixels` as a validated `w×h` grid.
    pub fn new(w: u16, h: u16, pixels: Vec<u8>) -> Result<Self, PixelError> {
        validate_grid(w, h, &pixels)?;
        Ok(Self { w, h, pixels })
    }

    /// Re-validates dimensions, length, and pixel indices (`0..=31`).
    pub fn validate(&self) -> Result<(), PixelError> {
        validate_grid(self.w, self.h, &self.pixels)
    }

    /// Number of opaque (`!= 0`) pixels.
    pub fn opaque_count(&self) -> usize {
        count_opaque(&self.pixels)
    }

    /// Validates the grid and checks that at least `min_opaque` pixels are non-transparent.
    pub fn validate_min_opaque(&self, min_opaque: usize) -> Result<usize, PixelError> {
        validate_min_opaque(self.w, self.h, &self.pixels, min_opaque)
    }

    /// Returns the pixel at `(x, y)`, or `None` if out of bounds.
    pub fn get(&self, x: u16, y: u16) -> Option<u8> {
        if x >= self.w || y >= self.h {
            return None;
        }
        self.pixels
            .get(usize::from(y) * usize::from(self.w) + usize::from(x))
            .copied()
    }

    /// Sets the pixel at `(x, y)` to `index`, validating bounds and `index <= 31`.
    pub fn set(&mut self, x: u16, y: u16, index: u8) -> Result<(), PixelError> {
        if x >= self.w || y >= self.h {
            return Err(PixelError::BadDimensions {
                w: self.w,
                h: self.h,
            });
        }
        let offset = usize::from(y) * usize::from(self.w) + usize::from(x);
        if !is_valid_pixel(index) {
            return Err(PixelError::InvalidIndex {
                offset,
                value: index,
            });
        }
        let actual = self.pixels.len();
        let expected = usize::from(self.w) * usize::from(self.h);
        let slot = self
            .pixels
            .get_mut(offset)
            .ok_or(PixelError::LengthMismatch { expected, actual })?;
        *slot = index;
        Ok(())
    }

    /// Resolves pixel `(x, y)` to RGB, or `None` if transparent, out of bounds, or invalid.
    pub fn resolve(&self, x: u16, y: u16, custom: &CustomPalette) -> Option<[u8; 3]> {
        resolve_pixel(self.get(x, y)?, custom)
    }

    /// Encodes a validated grid as bounded canonical postcard bytes.
    pub fn to_postcard(&self, max_bytes: usize) -> Result<Vec<u8>, PixelError> {
        self.validate()?;
        encode_postcard(self, max_bytes)
    }

    /// Decodes a `PixelGrid` from bounded postcard bytes (no trailing bytes) and verifies it
    /// matches `expected_w × expected_h` and valid pixel indices (`0..=31`).
    pub fn from_postcard(
        bytes: &[u8],
        expected_w: u16,
        expected_h: u16,
        max_bytes: usize,
    ) -> Result<Self, PixelError> {
        expected_len(expected_w, expected_h)?;
        let grid: Self = decode_postcard_exact(bytes, max_bytes)?;
        if grid.w != expected_w || grid.h != expected_h {
            return Err(PixelError::BadDimensions {
                w: grid.w,
                h: grid.h,
            });
        }
        grid.validate()?;
        Ok(grid)
    }

    /// Encodes a validated grid as raw deflate (level 9) over canonical postcard bytes.
    pub fn to_deflated(&self, max_raw_bytes: usize) -> Result<Vec<u8>, PixelError> {
        let raw = self.to_postcard(max_raw_bytes)?;
        Ok(encode_deflate(&raw))
    }

    /// Inflates with strict input and output caps, decodes postcard exact, and validates dimensions
    /// and pixel indices (`0..=31`).
    pub fn from_deflated(
        bytes: &[u8],
        expected_w: u16,
        expected_h: u16,
        max_compressed: usize,
        max_inflated: usize,
    ) -> Result<Self, PixelError> {
        let raw = decode_inflate(bytes, max_compressed, max_inflated)?;
        Self::from_postcard(&raw, expected_w, expected_h, max_inflated)
    }
}

// ------------------------------------------------------------------------------- bounded wire io

/// Serialises `value` with postcard, refusing output larger than `max_bytes`.
pub fn encode_postcard<T: Serialize>(value: &T, max_bytes: usize) -> Result<Vec<u8>, PixelError> {
    let bytes = postcard::to_allocvec(value).map_err(|_| PixelError::Malformed)?;
    if bytes.len() > max_bytes {
        return Err(PixelError::Malformed);
    }
    Ok(bytes)
}

/// Deserialises `T` from postcard bytes, enforcing `bytes.len() <= max_bytes` and refusing any
/// trailing bytes so each value has a single canonical encoding.
pub fn decode_postcard_exact<T: DeserializeOwned>(
    bytes: &[u8],
    max_bytes: usize,
) -> Result<T, PixelError> {
    if bytes.len() > max_bytes {
        return Err(PixelError::Malformed);
    }
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((v, [])) => Ok(v),
        _ => Err(PixelError::Malformed),
    }
}

/// Raw deflate at fixed level 9 (matches `crate::share::deflate` for canonical output).
pub fn encode_deflate(bytes: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(bytes, 9)
}

/// Raw inflate with hard bounds on both compressed and decompressed lengths (blocks deflate bombs).
pub fn decode_inflate(
    bytes: &[u8],
    max_compressed: usize,
    max_inflated: usize,
) -> Result<Vec<u8>, PixelError> {
    if bytes.len() > max_compressed {
        return Err(PixelError::Malformed);
    }
    miniz_oxide::inflate::decompress_to_vec_with_limit(bytes, max_inflated)
        .map_err(|_| PixelError::Malformed)
}

// ------------------------------------------------------------------------------- hex share codes

/// Encodes canonical bytes as `<prefix>.<lowercase hex>` (`artificer-spec.md` §12).
pub fn encode_hex_share_code(prefix: &str, bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(prefix.len() + 1 + bytes.len() * 2);
    out.push_str(prefix);
    out.push('.');
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0F)]));
    }
    out
}

/// Decodes `<prefix>.<hex>` (whitespace ignored, prefix and hex case-insensitive, bounded by
/// `max_bytes`).
///
/// Any retired `bs*` prefix (`bss1.`, `bss2.`, `bsl1.`, `bsb1.`, `bsp1-`, …) returns
/// [`ShareCodeError::OldCode`].
pub fn decode_hex_share_code(
    expected_prefix: &str,
    code: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, ShareCodeError> {
    // Hard O(1) guard against gigabyte whitespace-padded inputs before scanning.
    let max_raw = max_bytes.saturating_mul(3).saturating_add(4096);
    if code.len() > max_raw {
        return Err(ShareCodeError::Malformed);
    }

    let mut chars = code.chars().filter(|c| !c.is_whitespace());
    let mut prefix = String::new();
    let mut delim: Option<char> = None;
    for c in chars.by_ref() {
        if c == '.' || c == '-' {
            delim = Some(c);
            break;
        }
        if prefix.len() >= 16 || !c.is_ascii() {
            return Err(ShareCodeError::Malformed);
        }
        prefix.push(c);
    }

    match delim {
        Some('.') if prefix.eq_ignore_ascii_case(expected_prefix) => {}
        Some('.')
            if prefix.len() >= 3
                && prefix[..2].eq_ignore_ascii_case("bs")
                && prefix.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            return Err(ShareCodeError::OldCode);
        }
        Some('-')
            if prefix.len() >= 4
                && prefix[..3].eq_ignore_ascii_case("bsp")
                && prefix[3..].bytes().all(|b| b.is_ascii_digit()) =>
        {
            return Err(ShareCodeError::OldCode);
        }
        _ => return Err(ShareCodeError::Malformed),
    }

    let cap = (code.len() / 2).min(max_bytes).min(8192);
    let mut out = Vec::with_capacity(cap);
    while let Some(hi) = chars.next() {
        let lo = chars.next().ok_or(ShareCodeError::Malformed)?;
        if out.len() >= max_bytes {
            return Err(ShareCodeError::Malformed);
        }
        let h = hex_nibble(hi).ok_or(ShareCodeError::Malformed)?;
        let l = hex_nibble(lo).ok_or(ShareCodeError::Malformed)?;
        out.push((h << 4) | l);
    }
    if out.is_empty() {
        return Err(ShareCodeError::Malformed);
    }
    Ok(out)
}

fn hex_nibble(c: char) -> Option<u8> {
    if !c.is_ascii() {
        return None;
    }
    match c as u8 {
        b'0'..=b'9' => Some(c as u8 - b'0'),
        b'a'..=b'f' => Some(c as u8 - b'a' + 10),
        b'A'..=b'F' => Some(c as u8 - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_palette_matches_hex_and_has_distinct_entries() {
        for (i, (&rgb, &hex)) in CURATED_PALETTE
            .iter()
            .zip(CURATED_PALETTE_HEX.iter())
            .enumerate()
        {
            let parsed = crate::pngx::parse_hex(hex).expect("valid hex");
            assert_eq!(rgb, parsed, "index {}", i + 1);
        }
        for (i, &a) in CURATED_PALETTE.iter().enumerate() {
            for (j, &b) in CURATED_PALETTE.iter().enumerate().skip(i + 1) {
                assert_ne!(a, b, "duplicate curated colour at {} and {}", i + 1, j + 1);
            }
        }
    }

    #[test]
    fn resolve_pixel_covers_all_u8_values() {
        let custom: CustomPalette = [
            [1, 2, 3],
            [4, 5, 6],
            [7, 8, 9],
            [10, 11, 12],
            [13, 14, 15],
            [16, 17, 18],
            [19, 20, 21],
        ];
        assert_eq!(resolve_pixel(0, &custom), None);
        for i in 1..=24u8 {
            assert_eq!(
                resolve_pixel(i, &custom),
                Some(CURATED_PALETTE[(i - 1) as usize])
            );
            assert!(is_valid_pixel(i));
        }
        for i in 25..=31u8 {
            assert_eq!(resolve_pixel(i, &custom), Some(custom[(i - 25) as usize]));
            assert!(is_valid_pixel(i));
        }
        for i in 32..=255u8 {
            assert_eq!(resolve_pixel(i, &custom), None);
            assert!(!is_valid_pixel(i));
        }
    }

    #[test]
    fn validate_grid_rejects_bad_dimensions_lengths_and_indices() {
        assert_eq!(
            validate_grid(0, 16, &[]),
            Err(PixelError::BadDimensions { w: 0, h: 16 })
        );
        assert_eq!(
            validate_grid(16, 0, &[]),
            Err(PixelError::BadDimensions { w: 16, h: 0 })
        );
        assert_eq!(
            validate_grid(4, 4, &[0; 15]),
            Err(PixelError::LengthMismatch {
                expected: 16,
                actual: 15
            })
        );
        assert_eq!(
            validate_grid(4, 4, &[0; 17]),
            Err(PixelError::LengthMismatch {
                expected: 16,
                actual: 17
            })
        );
        for bad in 32..=255u8 {
            let mut px = vec![0u8; 16];
            px[11] = bad;
            assert_eq!(
                validate_grid(4, 4, &px),
                Err(PixelError::InvalidIndex {
                    offset: 11,
                    value: bad
                })
            );
        }
    }

    #[test]
    fn item_16x16_grid_smoke_test() {
        // Items-1 contract: 16×16 indexed-pixel sprite with >= 16 opaque pixels.
        let mut grid = PixelGrid::blank(16, 16).unwrap();
        assert_eq!(grid.opaque_count(), 0);
        assert_eq!(
            grid.validate_min_opaque(16),
            Err(PixelError::TooTransparent {
                opaque: 0,
                min_opaque: 16
            })
        );

        // Paint 15 pixels using curated and custom indices (including max index 31).
        for x in 0..15u16 {
            let idx = if x < 8 {
                (x as u8) + 1
            } else {
                25 + ((x - 8) as u8)
            };
            grid.set(x, 7, idx).unwrap();
        }
        assert_eq!(
            grid.validate_min_opaque(16),
            Err(PixelError::TooTransparent {
                opaque: 15,
                min_opaque: 16
            })
        );
        // Painting an invalid index >= 32 is rejected.
        assert_eq!(
            grid.set(15, 7, 32),
            Err(PixelError::InvalidIndex {
                offset: 7 * 16 + 15,
                value: 32
            })
        );

        // 16th opaque pixel crosses threshold.
        grid.set(15, 7, 31).unwrap();
        assert_eq!(grid.validate_min_opaque(16), Ok(16));

        // Postcard round-trip and dimension/trailing-byte checks.
        let wire = grid.to_postcard(512).unwrap();
        assert_eq!(PixelGrid::from_postcard(&wire, 16, 16, 512).unwrap(), grid);
        assert_eq!(
            PixelGrid::from_postcard(&wire, 12, 12, 512),
            Err(PixelError::BadDimensions { w: 16, h: 16 })
        );
        let mut trailing = wire.clone();
        trailing.push(0);
        assert_eq!(
            PixelGrid::from_postcard(&trailing, 16, 16, 512),
            Err(PixelError::Malformed)
        );

        // Deflated round-trip.
        let deflated = grid.to_deflated(512).unwrap();
        assert_eq!(
            PixelGrid::from_deflated(&deflated, 16, 16, 512, 512).unwrap(),
            grid
        );
    }

    #[test]
    fn deflate_bomb_is_rejected_without_allocating_past_limit() {
        // 1 MiB of zeros compresses to ~1 KiB; bounded inflate must refuse it cleanly.
        let bomb = encode_deflate(&vec![0u8; 1 << 20]);
        assert!(bomb.len() < 2048, "bomb is small: {} B", bomb.len());
        assert_eq!(
            decode_inflate(&bomb, 4096, 4096),
            Err(PixelError::Malformed)
        );
        assert_eq!(
            PixelGrid::from_deflated(&bomb, 16, 16, 4096, 512),
            Err(PixelError::Malformed)
        );
    }

    #[test]
    fn count_opaque_rect_and_pct_boundaries() {
        let mut px = vec![0u8; 16 * 20];
        // Fill 38 pixels inside (4, 6, 8, 12) = 96 pixels.
        for i in 0..38 {
            let x = 4 + (i % 8);
            let y = 6 + (i / 8);
            px[y * 16 + x] = 5;
        }
        assert_eq!(count_opaque_rect(16, 20, &px, 4, 6, 8, 12), Ok(38));
        // Out-of-bounds rect rejected cleanly.
        assert_eq!(
            count_opaque_rect(16, 20, &px, 10, 6, 8, 12),
            Err(PixelError::BadDimensions { w: 8, h: 12 })
        );
        // 40% of 10 = 4 pixels.
        let mut small = vec![0u8; 10];
        small[..3].fill(1);
        assert_eq!(
            validate_min_opaque_pct(5, 2, &small, 40),
            Err(PixelError::TooTransparent {
                opaque: 3,
                min_opaque: 4
            })
        );
        small[3] = 25;
        assert_eq!(validate_min_opaque_pct(5, 2, &small, 40), Ok(4));
    }

    #[test]
    fn map_rgb_prefers_curated_allocates_custom_then_snaps() {
        let mut custom = [[0u8; 3]; CUSTOM_SLOTS];
        let mut used = 0u8;
        // Curated exact match does not consume a custom slot.
        assert_eq!(
            map_rgb_to_palette(CURATED_PALETTE[7], &mut custom, &mut used),
            8
        );
        assert_eq!(used, 0);

        // Allocate all 7 custom slots with foreign colours.
        let foreign = [
            [10, 20, 30],
            [40, 50, 60],
            [70, 80, 90],
            [100, 110, 120],
            [130, 140, 150],
            [160, 170, 180],
            [190, 200, 210],
        ];
        for (i, &c) in foreign.iter().enumerate() {
            assert_eq!(
                map_rgb_to_palette(c, &mut custom, &mut used),
                CUSTOM_SLOT_START + i as u8
            );
        }
        assert_eq!(used, 7);
        // Re-mapping an existing custom colour reuses its slot.
        assert_eq!(
            map_rgb_to_palette(foreign[3], &mut custom, &mut used),
            CUSTOM_SLOT_START + 3
        );
        // 8th foreign colour snaps to the nearest colour in 1..=31.
        assert_eq!(
            map_rgb_to_palette([191, 200, 210], &mut custom, &mut used),
            CUSTOM_SLOT_START + 6
        );
    }

    #[test]
    fn hex_share_code_round_trips_and_rejects_old_and_malformed() {
        let code = encode_hex_share_code("ars2", &[0x02, 0xAB, 0x00, 0xFF]);
        assert_eq!(code, "ars2.02ab00ff");
        assert_eq!(
            decode_hex_share_code("ars2", "  ARS2.\n02AB 00ff\t", 64),
            Ok(vec![0x02, 0xAB, 0x00, 0xFF])
        );
        for old in [
            "bss1.0011",
            "BSS2.deadbeef",
            "bsl1.00",
            "bsb1.0102",
            "bsp1-invite-abcdef",
        ] {
            assert_eq!(
                decode_hex_share_code("ars2", old, 64),
                Err(ShareCodeError::OldCode),
                "{old}"
            );
        }
        for bad in [
            "",
            "   ",
            "ars2.",
            "ars2.0",
            "ars2.zz",
            "ars1.00",
            "arl1.00",
            "eJwLAAAA",
            "ars2.0011223344",
        ] {
            assert_eq!(
                decode_hex_share_code("ars2", bad, 4),
                Err(ShareCodeError::Malformed),
                "{bad}"
            );
        }
    }
}

//! Indexed-PNG cartridges with one private metadata chunk (`arLv` levels, `arSk` skins).
//!
//! The `png` crate writes and reads pixels; our ancillary chunk is written with
//! `Writer::write_chunk` and read back by walking the chunk list directly (the decoder skips
//! unknown ancillary chunks).

/// Largest PNG file accepted (same as the blob cap, tech §4.4).
pub(crate) const PNG_MAX_BYTES: usize = 1 << 20;
/// Largest metadata chunk accepted.
const META_MAX_BYTES: usize = 64 * 1024;

/// An indexed image: one palette index per pixel, row-major.
pub(crate) struct Indexed {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
    /// RGB triples.
    pub palette: Vec<[u8; 3]>,
}

/// Writes an 8-bit indexed PNG with index 0 transparent and `meta` in chunk `name`.
pub(crate) fn encode(img: &Indexed, name: [u8; 4], meta: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.w, img.h);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::High);
        let plte: Vec<u8> = img.palette.iter().flatten().copied().collect();
        enc.set_palette(plte);
        enc.set_trns(vec![0u8]);
        let mut w = enc.write_header().ok()?;
        w.write_chunk(png::chunk::ChunkType(name), meta).ok()?;
        w.write_image_data(&img.px).ok()?;
        w.finish().ok()?;
    }
    Some(out)
}

/// Failure modes for [`decode_checked`].
pub(crate) enum DecodeError<E> {
    Malformed,
    Check(E),
}

/// Reads an indexed PNG (bit depth 1, 2, 4 or 8) no larger than `max_w × max_h`, plus the
/// contents of chunk `name` (or `None` if absent).
pub(crate) fn decode(
    bytes: &[u8],
    name: [u8; 4],
    max_w: u32,
    max_h: u32,
) -> Option<(Indexed, Option<Vec<u8>>)> {
    decode_checked(bytes, name, |w, h| {
        (w > 0 && h > 0 && w <= max_w && h <= max_h)
            .then_some(())
            .ok_or(())
    })
    .ok()
}

/// Reads an indexed PNG (bit depth 1, 2, 4 or 8), validating `(w, h)` with `check_dims` before
/// allocating any pixel buffer, plus the contents of chunk `name` (or `None` if absent).
pub(crate) fn decode_checked<E>(
    bytes: &[u8],
    name: [u8; 4],
    check_dims: impl FnOnce(u32, u32) -> Result<(), E>,
) -> Result<(Indexed, Option<Vec<u8>>), DecodeError<E>> {
    if bytes.len() > PNG_MAX_BYTES {
        return Err(DecodeError::Malformed);
    }
    let meta = find_chunk(bytes, name).ok_or(DecodeError::Malformed)?;
    let limits = png::Limits { bytes: 8 << 20 };
    let dec = png::Decoder::new_with_limits(std::io::Cursor::new(bytes), limits);
    let mut reader = dec.read_info().map_err(|_| DecodeError::Malformed)?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if info.color_type != png::ColorType::Indexed {
        return Err(DecodeError::Malformed);
    }
    check_dims(w, h).map_err(DecodeError::Check)?;
    let depth = match info.bit_depth {
        png::BitDepth::One => 1,
        png::BitDepth::Two => 2,
        png::BitDepth::Four => 4,
        png::BitDepth::Eight => 8,
        png::BitDepth::Sixteen => return Err(DecodeError::Malformed),
    };
    let palette: Vec<[u8; 3]> = info
        .palette
        .as_ref()
        .ok_or(DecodeError::Malformed)?
        .chunks_exact(3)
        .map(|c| [c[0], c[1], c[2]])
        .collect();
    let mut buf = vec![0u8; reader.output_buffer_size().ok_or(DecodeError::Malformed)?];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|_| DecodeError::Malformed)?;
    let line = frame.line_size;
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h as usize {
        let row = buf
            .get(y * line..(y + 1) * line)
            .ok_or(DecodeError::Malformed)?;
        for x in 0..w as usize {
            let bit = x * depth;
            let byte = *row.get(bit / 8).ok_or(DecodeError::Malformed)?;
            let shift = 8 - depth - (bit % 8);
            px.push((byte >> shift) & ((1u16 << depth) - 1) as u8);
        }
    }
    Ok((Indexed { w, h, px, palette }, meta))
}

/// Walks the chunk list for `name`. `None` = not a PNG or a truncated chunk list;
/// `Some(None)` = PNG without the chunk.
fn find_chunk(bytes: &[u8], name: [u8; 4]) -> Option<Option<Vec<u8>>> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.get(..8)? != SIG {
        return None;
    }
    let mut at = 8usize;
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().ok()?) as usize;
        let kind: [u8; 4] = bytes[at + 4..at + 8].try_into().ok()?;
        let body = bytes.get(at + 8..at.checked_add(8 + len)?)?;
        if kind == name {
            if len > META_MAX_BYTES {
                return None;
            }
            return Some(Some(body.to_vec()));
        }
        if &kind == b"IEND" {
            return Some(None);
        }
        at = at.checked_add(12 + len)?;
    }
    Some(None)
}

/// `"#RRGGBB"` → RGB.
pub(crate) fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([c(0)?, c(2)?, c(4)?])
}

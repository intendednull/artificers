//! Donor snapshots for the party Lab and Practice. `net::Session` checks the compressed
//! blob hash before handing us bytes and verifies the tick and any agreed state hash after
//! restore. The relay can forward a donor's malformed data, even with a matching blob hash.
//!
//! Version 1 is a single RFC 1950 stream. Its inflated payload is `ARH`, version byte 1,
//! the initial level's 128-bit BlobHash in little-endian order, then the unchanged
//! `Sim::snapshot()`. All 20 header bytes count against both payload limits. The level
//! pin catches a mix-up between same-sized arenas. A lone donor can still lie about state.

use std::sync::Arc;

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use sim::{BlobHash, RestoreError, Sim, Tables};

/// Mirrors the wire caps in proto. The harness checks these across crate boundaries.
pub const MAX_COMPRESSED_BYTES: usize = 1 << 20;
pub const MAX_RAW_BYTES: usize = 1024 * 576 * 4 + 256 * 1024;
const PREFIX: &[u8; 4] = b"ARH\x01";
const HEADER_BYTES: usize = PREFIX.len() + size_of::<u128>();

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotError {
    CompressedSize,
    RawSize,
    InvalidStream,
    TrailingBytes,
    InvalidHeader,
    Restore(RestoreError),
    WrongWorld,
}

/// Keep the frequent donor path fast. Only retry with a deeper search on a large upload.
fn compress(raw: &[u8], cap: usize) -> Result<Vec<u8>, SnapshotError> {
    if raw.is_empty() || raw.len() > MAX_RAW_BYTES {
        return Err(SnapshotError::RawSize);
    }
    for level in [1, 6] {
        let bytes = compress_to_vec_zlib(raw, level);
        if !bytes.is_empty() && bytes.len() <= cap {
            return Ok(bytes);
        }
    }
    Err(SnapshotError::CompressedSize)
}

/// Decode exactly one checksummed zlib stream. Limit the output as we consume it.
/// The extra byte distinguishes an exact fit from a truncated prefix at the limit.
fn inflate_exact(bytes: &[u8]) -> Result<Vec<u8>, SnapshotError> {
    if bytes.is_empty() || bytes.len() > MAX_COMPRESSED_BYTES {
        return Err(SnapshotError::CompressedSize);
    }
    const CHUNK: usize = 32 * 1024;
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let mut raw = Vec::new();
    let mut scratch = vec![0; CHUNK];
    let mut input = bytes;
    loop {
        let remaining = MAX_RAW_BYTES - raw.len();
        let target = &mut scratch[..(remaining + 1).min(CHUNK)];
        let step = inflate(&mut state, input, target, MZFlush::None);
        input = &input[step.bytes_consumed..];
        if step.bytes_written > remaining {
            return Err(SnapshotError::RawSize);
        }
        raw.extend_from_slice(&target[..step.bytes_written]);
        match step.status {
            Ok(MZStatus::StreamEnd) => {
                if !input.is_empty() {
                    return Err(SnapshotError::TrailingBytes);
                }
                return Ok(raw);
            }
            Ok(MZStatus::Ok) if step.bytes_consumed != 0 || step.bytes_written != 0 => {}
            _ => return Err(SnapshotError::InvalidStream),
        }
    }
}

fn payload(level: BlobHash, raw: &[u8]) -> Result<Vec<u8>, SnapshotError> {
    if raw.is_empty() || raw.len() > MAX_RAW_BYTES - HEADER_BYTES {
        return Err(SnapshotError::RawSize);
    }
    Ok([PREFIX.as_slice(), &level.0.to_le_bytes(), raw].concat())
}

/// Encode a live session snapshot for a waiting peer. The size limits include the
/// level pin inside the compressed stream.
pub fn encode_open(sim: &Sim, level: BlobHash) -> Result<Vec<u8>, SnapshotError> {
    let (w, h) = sim.size();
    if !sim.is_open_sandbox() || !crate::fits_open_session(w, h) || !sim.workshop_books_only() {
        return Err(SnapshotError::WrongWorld);
    }
    compress(&payload(level, &sim.snapshot())?, MAX_COMPRESSED_BYTES)
}

/// Recover an open Sandbox of the exact size of the caller's verified level.
pub fn restore_open(
    tables: Arc<Tables>,
    bytes: &[u8],
    expected_level: BlobHash,
    expected_size: (u16, u16),
) -> Result<Sim, SnapshotError> {
    if !crate::fits_open_session(expected_size.0, expected_size.1) {
        return Err(SnapshotError::WrongWorld);
    }
    let decoded = inflate_exact(bytes)?;
    let (level, raw) = decoded
        .strip_prefix(PREFIX)
        .and_then(|bytes| bytes.split_first_chunk::<16>())
        .ok_or(SnapshotError::InvalidHeader)?;
    if u128::from_le_bytes(*level) != expected_level.0 {
        return Err(SnapshotError::WrongWorld);
    }
    let world = Sim::restore(tables, raw).map_err(SnapshotError::Restore)?;
    if !world.is_open_sandbox() || world.size() != expected_size || !world.workshop_books_only() {
        return Err(SnapshotError::WrongWorld);
    }
    Ok(world)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAP_SIZE_LARGE, MAP_SIZE_MEDIUM, MAP_SIZE_SMALL};
    use sim::{
        Act, Level, MatchConfig, MatchInit, MatchMode, SeatInit, TeamId, TickInput, TombstoneMask,
    };

    const LEVEL: BlobHash = BlobHash(0x1234_5678);

    fn init(tables: &Tables, (w, h): (u16, u16)) -> MatchInit {
        MatchInit {
            seed: 41,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                ..MatchConfig::duel()
            },
            level: Level::flat(w, h),
            seats: vec![SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: tables.default_spellbook.clone(),
                tombstone: TombstoneMask::SOLID,
            }],
        }
    }

    #[test]
    fn open_snapshots_refuse_retired_recipes_on_encode_and_restore() {
        let set = crate::load(&crate::builtin::files()).unwrap();
        let t = Arc::new(crate::compile(&set).unwrap());
        let mut start = init(&t, MAP_SIZE_SMALL);
        start.seats[0].spellbook = crate::spellbooks(&set, &t).unwrap().remove(0);
        let sim = Sim::new_open_sandbox(t.clone(), &start).unwrap();
        assert!(!sim.workshop_books_only());
        assert_eq!(encode_open(&sim, LEVEL), Err(SnapshotError::WrongWorld));
        // Emulate a donor that sent a structurally valid historical book.
        let bytes = compress(
            &payload(LEVEL, &sim.snapshot()).unwrap(),
            MAX_COMPRESSED_BYTES,
        )
        .unwrap();
        assert!(matches!(
            restore_open(t, &bytes, LEVEL, MAP_SIZE_SMALL),
            Err(SnapshotError::WrongWorld)
        ));
    }

    #[test]
    fn exact_inflate_cap_and_single_stream_only() {
        let raw = vec![0; MAX_RAW_BYTES];
        assert_eq!(
            payload(LEVEL, &raw[HEADER_BYTES..]).unwrap().len(),
            MAX_RAW_BYTES
        );
        assert_eq!(
            payload(LEVEL, &raw[HEADER_BYTES - 1..]),
            Err(SnapshotError::RawSize)
        );
        let z = compress_to_vec_zlib(&raw, 1);
        assert_eq!(inflate_exact(&z).unwrap(), raw);
        let larger = compress_to_vec_zlib(&vec![0; MAX_RAW_BYTES + 1], 1);
        assert_eq!(inflate_exact(&larger), Err(SnapshotError::RawSize));
        assert_eq!(inflate_exact(&[]), Err(SnapshotError::CompressedSize));
        assert_eq!(
            inflate_exact(&vec![0; MAX_COMPRESSED_BYTES + 1]),
            Err(SnapshotError::CompressedSize)
        );
        let mut corrupt = z.clone();
        *corrupt.last_mut().unwrap() ^= 1;
        assert_eq!(inflate_exact(&corrupt), Err(SnapshotError::InvalidStream));
        assert_eq!(
            inflate_exact(&z[..z.len() - 1]),
            Err(SnapshotError::InvalidStream)
        );
        assert_eq!(
            inflate_exact(&[z.as_slice(), &z].concat()),
            Err(SnapshotError::TrailingBytes)
        );
        assert_eq!(
            inflate_exact(&[z.as_slice(), &[0]].concat()),
            Err(SnapshotError::TrailingBytes)
        );
        assert!(inflate_exact(&miniz_oxide::deflate::compress_to_vec(&raw, 1)).is_err());
    }

    #[test]
    fn fast_path_and_larger_snapshot_fallback_preserve_future_hashes() {
        let tables = Arc::new(Tables::minimal());
        for dims in [MAP_SIZE_SMALL, MAP_SIZE_MEDIUM] {
            let mut sim = Sim::new_open_sandbox(tables.clone(), &init(&tables, dims)).unwrap();
            let mut events = Vec::new();
            sim.tick_multi(
                &[TickInput {
                    aim: 5000,
                    buttons: sim::buttons::RIGHT,
                    act: Some(Act::Cast { slot: 0, power: 80 }),
                }],
                &mut events,
            );
            let raw = payload(LEVEL, &sim.snapshot()).unwrap();
            let l1 = compress_to_vec_zlib(&raw, 1);
            let l6 = compress_to_vec_zlib(&raw, 6);
            assert!(l6.len() < l1.len());
            assert_eq!(encode_open(&sim, LEVEL).unwrap(), l1);
            assert_eq!(compress(&raw, l6.len()).unwrap(), l6);
            assert_eq!(
                compress(&raw, l6.len() - 1),
                Err(SnapshotError::CompressedSize)
            );
            let mut primary = restore_open(tables.clone(), &l1, LEVEL, dims).unwrap();
            let mut fallback = restore_open(tables.clone(), &l6, LEVEL, dims).unwrap();
            for _ in 0..30 {
                let expected = sim.state_hash();
                assert_eq!(primary.state_hash(), expected);
                assert_eq!(fallback.state_hash(), expected);
                for world in [&mut sim, &mut primary, &mut fallback] {
                    world.tick_multi(&[TickInput::default()], &mut events);
                }
            }
        }
    }

    #[test]
    fn rejects_the_wrong_world_and_invalid_postcard_even_with_valid_zlib() {
        let tables = Arc::new(Tables::minimal());
        let small = init(&tables, MAP_SIZE_SMALL);
        let local = Sim::new(tables.clone(), &small).unwrap();
        assert_eq!(encode_open(&local, LEVEL), Err(SnapshotError::WrongWorld));
        assert_eq!(
            restore_open(
                tables.clone(),
                &compress_to_vec_zlib(&payload(LEVEL, &local.snapshot()).unwrap(), 1),
                LEVEL,
                MAP_SIZE_SMALL
            )
            .unwrap_err(),
            SnapshotError::WrongWorld
        );
        let large = Sim::new_open_sandbox(tables.clone(), &init(&tables, MAP_SIZE_LARGE)).unwrap();
        assert_eq!(encode_open(&large, LEVEL), Err(SnapshotError::WrongWorld));
        let open = Sim::new_open_sandbox(tables.clone(), &small).unwrap();
        let z = encode_open(&open, LEVEL).unwrap();
        assert_eq!(
            restore_open(tables.clone(), &z, BlobHash(LEVEL.0 + 1), MAP_SIZE_SMALL).unwrap_err(),
            SnapshotError::WrongWorld
        );
        for dims in [MAP_SIZE_MEDIUM, MAP_SIZE_LARGE, (0, 0), (512, 287)] {
            assert_eq!(
                restore_open(tables.clone(), &z, LEVEL, dims).unwrap_err(),
                SnapshotError::WrongWorld
            );
        }
        let mut invalid = payload(LEVEL, &open.snapshot()).unwrap();
        assert_eq!(&invalid[..4], b"ARH\x01");
        assert_eq!(&invalid[4..HEADER_BYTES], &LEVEL.0.to_le_bytes());
        assert_eq!(&invalid[HEADER_BYTES..], &open.snapshot());
        invalid[3] = 2;
        for bytes in [&invalid[..], &invalid[..4], &open.snapshot()] {
            assert_eq!(
                restore_open(
                    tables.clone(),
                    &compress_to_vec_zlib(bytes, 1),
                    LEVEL,
                    MAP_SIZE_SMALL
                )
                .unwrap_err(),
                SnapshotError::InvalidHeader
            );
        }
        invalid[3] = 1;
        invalid.push(1);
        assert!(matches!(
            restore_open(
                tables,
                &compress_to_vec_zlib(&invalid, 1),
                LEVEL,
                MAP_SIZE_SMALL
            ),
            Err(SnapshotError::Restore(_))
        ));
    }
}

//! `resolve`: logged [`MatchStart`] + blobs → decoded [`MatchInit`] (tech §4.4).
//!
//! The single start path: live matches, local matches, the harness and replays all build a
//! `MatchStart` plus blobs and call [`resolve`]. Every peer runs it on the same inputs and so
//! gets the same `MatchInit`.

use std::collections::BTreeMap;

use sim::{BlobHash, MatchInit, MatchStart, Tables};

/// Blobs available to a peer, by content address. Bytes are the canonical form (`LevelBlob`,
/// skin), already checked against their hash on receipt.
pub type Blobs = BTreeMap<BlobHash, Vec<u8>>;

/// Why a `MatchStart` could not be resolved.
///
/// After `Start` is logged this can only mean a peer acknowledged a level it cannot decode: that
/// peer reports a desync and leaves (tech §4.4). Invalid spellbooks are **not** errors; they are
/// replaced by `tables.default_spellbook`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// The level blob is not in `blobs`.
    MissingBlob(BlobHash),
    /// The bytes in `blobs` do not hash to their key.
    HashMismatch(BlobHash),
    /// The level blob does not decode (deflate, postcard, RLE, size, metadata).
    CorruptLevel,
    /// The level decodes but breaks the level rules of CD §4.2.
    InvalidLevel(Vec<LevelRule>),
    /// The level has a material id that is not in `tables`.
    UnknownMaterial(u8),
    /// Seat count outside 1..=6, a seat with 0 wizards, or more wizards than spawns.
    BadSeats,
    /// `tables.default_spellbook` itself is invalid (a content bug, caught at compile time).
    BadDefaultSpellbook,
    /// U0 stub: the level codec is track B2's.
    NotYetImplemented,
}

/// The level rules of CD §4.2. Each maps to a `err.canvas.<rule>` UI id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LevelRule {
    /// 2..=6 spawns (`err.canvas.spawns`).
    Spawns,
    /// 16×22 headroom at every spawn (`err.canvas.spawn_clearance`).
    SpawnClearance,
    /// No spawn over Lava or Acid (`err.canvas.safe_footing`).
    SafeFooting,
    /// Terrain density 12–72 % (`err.canvas.terrain_density`).
    TerrainDensity,
}

impl LevelRule {
    /// The `err.canvas.<rule>` suffix.
    pub const fn ui_suffix(self) -> &'static str {
        match self {
            LevelRule::Spawns => "spawns",
            LevelRule::SpawnClearance => "spawn_clearance",
            LevelRule::SafeFooting => "safe_footing",
            LevelRule::TerrainDensity => "terrain_density",
        }
    }
}

/// Resolves a logged match start on this peer (tech §4.4):
///
/// 1. fetch the level blob by hash and check the hash;
/// 2. decode it into cells and spawns, and validate the level rules;
/// 3. validate each seat's spellbook with [`sim::validate_spellbook`] and replace an invalid one
///    with `tables.default_spellbook` (deterministic: depends only on the inputs);
/// 4. build the [`MatchInit`] (`seats[i].team`, `wizards`, `tombstone` carried over; skins
///    stay out of the sim).
///
/// Pure: no I/O, no clock. Never panics on any input.
///
/// U0 stub: performs step 1, then returns [`ResolveError::NotYetImplemented`].
pub fn resolve(
    start: &MatchStart,
    blobs: &Blobs,
    tables: &Tables,
) -> Result<MatchInit, ResolveError> {
    let _ = tables;
    let Some(level) = blobs.get(&start.level) else {
        return Err(ResolveError::MissingBlob(start.level));
    };
    if BlobHash::of(level) != start.level {
        return Err(ResolveError::HashMismatch(start.level));
    }
    Err(ResolveError::NotYetImplemented)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{MatchConfig, SeatStart, TeamId, TombstoneMask};

    #[test]
    fn missing_or_tampered_level_blob_is_reported() {
        let tables = Tables::minimal();
        let seat = SeatStart {
            team: TeamId(0),
            wizards: 1,
            spellbook: tables.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
            skin: None,
        };
        let start = MatchStart {
            seed: 1,
            config: MatchConfig::duel(),
            level: BlobHash::of(b"level"),
            seats: vec![
                seat.clone(),
                SeatStart {
                    team: TeamId(1),
                    ..seat
                },
            ],
        };
        assert_eq!(
            resolve(&start, &Blobs::new(), &tables),
            Err(ResolveError::MissingBlob(start.level))
        );
        let tampered = Blobs::from([(start.level, b"other".to_vec())]);
        assert_eq!(
            resolve(&start, &tampered, &tables),
            Err(ResolveError::HashMismatch(start.level))
        );
    }
}

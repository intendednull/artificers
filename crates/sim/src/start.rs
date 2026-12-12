//! The match start as it travels on the wire and in replays (tech §4.4).
//!
//! `MatchStart` is what the sequencer logs (`proto::LogEntry::Start`): small, content-free, and
//! buildable without decoding anything. Each peer turns it into a decoded [`crate::MatchInit`]
//! with `content::resolve`, which fetches the level by [`BlobHash`]. `MatchInit` never travels.
//!
//! These types live in `sim` (and are re-exported by `proto`) because both `proto` and `content`
//! need them and neither may depend on the other (tech §1).

use serde::{Deserialize, Serialize};

use crate::{MatchConfig, SeatId, Spellbook, TeamId, TombstoneMask};

/// Content address of a blob (level, skin): `xxh3_128` of its canonical bytes (tech §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BlobHash(pub u128);

impl BlobHash {
    /// Hashes canonical blob bytes. The relay uses this to check uploads.
    pub fn of(bytes: &[u8]) -> BlobHash {
        BlobHash(xxhash_rust::xxh3::xxh3_128(bytes))
    }
}

/// The logged start of a match (tech §4.4). Well under the 4 KB message cap.
///
/// The sequencer emits it only when every seat is ready **and** every seated client has
/// acknowledged the level blob with `Lobby(BlobOk(level))`; it draws `seed` itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchStart {
    pub seed: u64,
    pub config: MatchConfig,
    /// The level blob (`LevelBlob`, tech §3.6), resolved by each peer.
    pub level: BlobHash,
    /// One entry per seat, indexed by `SeatId.0`.
    pub seats: Vec<SeatStart>,
}

/// One seat as logged at match start.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeatStart {
    pub team: TeamId,
    /// Artificers this seat controls (≥ 1).
    #[serde(rename = "wizards")]
    pub artificers: u8,
    /// As chosen in the lobby; may be invalid; `content::resolve` substitutes the default
    /// spellbook deterministically.
    pub spellbook: Spellbook,
    /// The skin's tombstone mask (the only part of a skin that becomes sim state).
    pub tombstone: TombstoneMask,
    /// The full skin, cosmetic only; never enters the sim.
    pub skin: Option<BlobHash>,
}

/// The seat that acts in turn 0 (tech §4.3): `seed % seats`, so the room creator does not always
/// move first. The one rule shared by the sequencer (which never simulates, but must know whose
/// input to accept in turn 0) and the turn machine. `seats == 0` gives seat 0.
pub fn first_seat(seed: u64, seats: u8) -> SeatId {
    match seats {
        0 => SeatId(0),
        n => SeatId((seed % u64::from(n)) as u8), // < n
    }
}

#[cfg(test)]
mod tests {
    use super::{BlobHash, first_seat};
    use crate::SeatId;

    #[test]
    fn first_seat_is_seed_mod_seats() {
        assert_eq!(first_seat(7, 3), SeatId(1));
        assert_eq!(first_seat(u64::MAX, 6), SeatId((u64::MAX % 6) as u8));
        assert_eq!(first_seat(5, 0), SeatId(0));
    }

    #[test]
    fn blob_hash_is_xxh3_128() {
        assert_eq!(
            BlobHash::of(b""),
            BlobHash(0x99aa_06d3_0147_98d8_6001_c324_468d_497f)
        );
        assert_ne!(BlobHash::of(b"a"), BlobHash::of(b"b"));
    }
}

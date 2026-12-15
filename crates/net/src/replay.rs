//! Unified untrusted replay validation and share-link helpers for `client`, `relay`, and
//! `harness` (`docs/handoff/replays-and-inspect-spec.md` §4–§10).
//!
//! `net` depends on `proto` only (tech §1; never directly on `content` or `sim`), so callers that
//! link `content` supply a [`ReplayContentValidator`] (the same inversion-of-control pattern as
//! [`crate::MatchFactory`]). Client import, link open, and relay upload all funnel through
//! [`validate_replay_file`] so every ingress path enforces identical §5 rules.

pub use proto::replay_file::{
    BlobRole, CastLogHighlight, MAX_EMBEDDED_BLOB_BYTES, MAX_EMBEDDED_BLOBS, MAX_LOG_ENTRIES,
    MAX_REPLAY_FILE_BYTES, MAX_REPLAY_TICKS, MAX_SUMMARY_BYTES, MAX_SUMMARY_CAST_HIGHLIGHTS,
    MAX_SUMMARY_MOMENTS, MAX_TURN_HASHES, MOMENT_JUMP_LEAD_TICKS, MatchConfig, MomentKind, Outcome,
    REPLAY_ENVELOPE_OVERHEAD, REPLAY_FILE_FLAGS, REPLAY_FILE_FORMAT, REPLAY_HEADER_LEN,
    REPLAY_MAGIC, REPLAY_TRAILER_LEN, ReplayFile, ReplayFileError, ReplayMoment, ReplaySummary,
    SIM_VERSION, SeatSummary, Spellbook, Tables, compute_sim_id, decode_replay_file,
    decode_replay_file_with_roles, encode_replay_file, validate_match_config,
    validate_replay_spellbooks, validate_replay_summary, xxh3_64,
};
pub use proto::replay_player::{
    DESKTOP_KEYFRAME_BUDGET_BYTES, HashMismatch, IncompatibleReplay, IndexProgress, KeyframeBudget,
    MIN_KEYFRAME_INTERVAL_TICKS, OpenedReplay, PHONE_KEYFRAME_BUDGET_BYTES, PlaybackSpeed,
    ReplayCompatibility, ReplayOpenError, ReplayPlayer, ReplaySim, SeekError, check_compatibility,
    estimated_keyframe_bytes, open_replay,
};

use proto::{BlobHash, SeatId};

/// Content-layer validator injected into [`validate_replay_file`] by callers that link `content`
/// (client import, `#r=` link open, and relay upload).
///
/// Mirrors [`crate::MatchFactory`]: keeps `net` independent of `content` (tech §1) while giving
/// every ingress point one unified validation entry point.
pub trait ReplayContentValidator {
    /// Validates an embedded level blob (`content::LevelData::from_blob` + `LevelData::validate`).
    fn validate_level_blob(&mut self, hash: &BlobHash, bytes: &[u8]) -> Result<(), String>;

    /// Validates an embedded skin blob (`content::Skin::from_canonical` + `Skin::validate`).
    fn validate_skin_blob(&mut self, hash: &BlobHash, bytes: &[u8]) -> Result<(), String>;

    /// Optional extra check on each seat's spellbook (for example `content::validate_spellbook`).
    /// Defaults to `Ok(())` because [`validate_replay_file_with_tables`] also validates against
    /// `sim::Tables`.
    fn validate_seat_spellbook(&mut self, seat: SeatId, book: &Spellbook) -> Result<(), String> {
        let _ = (seat, book);
        Ok(())
    }
}

/// Unified §5 validation entry point used identically by client import, link open, and relay
/// upload.
///
/// Decodes and verifies the `ARRP` container, checksum, `postcard` framing, `sim_id`, lobby
/// `MatchConfig` ranges, seat/artificer ceiling, tick/log caps, advisory summary caps, blob-table
/// integrity, every embedded level/skin blob via `validator`, and every seat's spellbook via
/// `validator`. Never panics on any input.
pub fn validate_replay_file(
    bytes: &[u8],
    validator: &mut impl ReplayContentValidator,
) -> Result<ReplayFile, ReplayFileError> {
    let file = decode_replay_file_with_roles(bytes, &mut |role, hash, data| match role {
        BlobRole::Level => validator.validate_level_blob(hash, data),
        BlobRole::Skin => validator.validate_skin_blob(hash, data),
    })?;
    for (i, seat) in file.replay.start.seats.iter().enumerate() {
        let seat_id = SeatId(u8::try_from(i).unwrap_or(u8::MAX));
        validator
            .validate_seat_spellbook(seat_id, &seat.spellbook)
            .map_err(|reason| ReplayFileError::InvalidSpellbook {
                seat: seat_id,
                reason,
            })?;
    }
    Ok(file)
}

/// [`validate_replay_file`] plus full `sim::validate_spellbook` checking against compiled
/// [`Tables`].
pub fn validate_replay_file_with_tables(
    bytes: &[u8],
    tables: &Tables,
    validator: &mut impl ReplayContentValidator,
) -> Result<ReplayFile, ReplayFileError> {
    let file = validate_replay_file(bytes, validator)?;
    validate_replay_spellbooks(&file, tables)?;
    Ok(file)
}

/// Structural §5 validation without `content` blob decoding: verifies container framing,
/// `xxh3_64` checksum, exact `postcard` body, `sim_id`, `MatchConfig` ranges, seat/log/tick/
/// summary caps, and blob hash/size/reference integrity.
pub fn validate_replay_file_structural(bytes: &[u8]) -> Result<ReplayFile, ReplayFileError> {
    decode_replay_file(bytes, &mut |_hash, _data| Ok(()))
}

// ---------------------------------------------------------------------------------------------
// Short-link fragment helpers (`#r=<id>&t=<tick>`, §9)

/// Maximum accepted share id length in `#r=<id>&t=<tick>`.
pub const MAX_SHARE_ID_LEN: usize = 64;

/// Parsed replay share fragment (`#r=<id>` or `#r=<id>&t=<tick>`, §9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayFragment {
    pub id: String,
    pub tick: Option<u32>,
}

/// Formats a canonical `#r=<id>` or `#r=<id>&t=<tick>` fragment (§9).
pub fn format_replay_fragment(id: &str, tick: Option<u32>) -> String {
    match tick {
        Some(t) => format!("#r={id}&t={t}"),
        None => format!("#r={id}"),
    }
}

/// Parses `#r=<id>` or `#r=<id>&t=<tick>` (with or without leading `#`).
///
/// Rejects empty or non-URL-safe ids, duplicate/unknown keys, non-numeric ticks, or ticks above
/// [`MAX_REPLAY_TICKS`].
pub fn parse_replay_fragment(fragment: &str) -> Option<ReplayFragment> {
    let s = fragment.strip_prefix('#').unwrap_or(fragment);
    if s.is_empty() {
        return None;
    }
    let mut id: Option<String> = None;
    let mut tick: Option<u32> = None;
    for part in s.split('&') {
        let (k, v) = part.split_once('=')?;
        match k {
            "r" => {
                if id.is_some()
                    || v.is_empty()
                    || v.len() > MAX_SHARE_ID_LEN
                    || !v
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                {
                    return None;
                }
                id = Some(v.to_owned());
            }
            "t" => {
                if tick.is_some() || v.is_empty() {
                    return None;
                }
                let parsed: u32 = v.parse().ok()?;
                if parsed > MAX_REPLAY_TICKS {
                    return None;
                }
                tick = Some(parsed);
            }
            _ => return None,
        }
    }
    Some(ReplayFragment { id: id?, tick })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::{MatchStart, Replay, SeatStart};

    struct TestContentValidator {
        reject_level: bool,
        reject_skin: bool,
        reject_book: bool,
        levels_checked: usize,
        skins_checked: usize,
        books_checked: usize,
    }

    impl ReplayContentValidator for TestContentValidator {
        fn validate_level_blob(&mut self, _hash: &BlobHash, _bytes: &[u8]) -> Result<(), String> {
            self.levels_checked += 1;
            if self.reject_level {
                Err("invalid level geometry".into())
            } else {
                Ok(())
            }
        }

        fn validate_skin_blob(&mut self, _hash: &BlobHash, _bytes: &[u8]) -> Result<(), String> {
            self.skins_checked += 1;
            if self.reject_skin {
                Err("skin too transparent".into())
            } else {
                Ok(())
            }
        }

        fn validate_seat_spellbook(
            &mut self,
            _seat: SeatId,
            _book: &Spellbook,
        ) -> Result<(), String> {
            self.books_checked += 1;
            if self.reject_book {
                Err("over complexity budget".into())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn unified_validator_routes_level_skin_and_spellbooks() {
        let tables = Tables::minimal();
        let level_bytes = b"level-canonical-bytes".to_vec();
        let level_hash = BlobHash::of(&level_bytes);
        let skin_bytes = b"skin-canonical-bytes".to_vec();
        let skin_hash = BlobHash::of(&skin_bytes);
        let mut blobs = vec![(level_hash, level_bytes), (skin_hash, skin_bytes)];
        blobs.sort_by_key(|(h, _)| *h);

        // Reuse `MatchConfig::duel()` and `Tables::minimal()` via `proto::replay_file`.
        let file = sample_file_via_proto(&tables, level_hash, skin_hash, blobs);
        let bytes = encode_replay_file(&file).expect("encodes");

        let mut ok_v = TestContentValidator {
            reject_level: false,
            reject_skin: false,
            reject_book: false,
            levels_checked: 0,
            skins_checked: 0,
            books_checked: 0,
        };
        let decoded = validate_replay_file_with_tables(&bytes, &tables, &mut ok_v).expect("valid");
        assert_eq!(decoded, file);
        assert_eq!(ok_v.levels_checked, 1);
        assert_eq!(ok_v.skins_checked, 1);
        assert_eq!(ok_v.books_checked, 2);

        // Level rejection surfaces BlobRole::Level.
        let mut bad_level = TestContentValidator {
            reject_level: true,
            reject_skin: false,
            reject_book: false,
            levels_checked: 0,
            skins_checked: 0,
            books_checked: 0,
        };
        assert!(matches!(
            validate_replay_file(&bytes, &mut bad_level),
            Err(ReplayFileError::BlobValidationFailed {
                role: BlobRole::Level,
                ..
            })
        ));

        // Skin rejection surfaces BlobRole::Skin.
        let mut bad_skin = TestContentValidator {
            reject_level: false,
            reject_skin: true,
            reject_book: false,
            levels_checked: 0,
            skins_checked: 0,
            books_checked: 0,
        };
        assert!(matches!(
            validate_replay_file(&bytes, &mut bad_skin),
            Err(ReplayFileError::BlobValidationFailed {
                role: BlobRole::Skin,
                ..
            })
        ));

        // Spellbook rejection surfaces InvalidSpellbook.
        let mut bad_book = TestContentValidator {
            reject_level: false,
            reject_skin: false,
            reject_book: true,
            levels_checked: 0,
            skins_checked: 0,
            books_checked: 0,
        };
        assert!(matches!(
            validate_replay_file(&bytes, &mut bad_book),
            Err(ReplayFileError::InvalidSpellbook {
                seat: SeatId(0),
                ..
            })
        ));

        // Structural-only entry point accepts the same valid bytes.
        assert_eq!(validate_replay_file_structural(&bytes), Ok(file));
    }

    fn sample_file_via_proto(
        tables: &Tables,
        level_hash: BlobHash,
        skin_hash: BlobHash,
        blobs: Vec<(BlobHash, Vec<u8>)>,
    ) -> ReplayFile {
        // Construct seats via `proto::RoomCore` lobby defaults (no direct `sim` dep in `net`).
        let mut room = proto::RoomCore::new(proto::RoomConfig::new(
            proto::RoomCode("LOCAL".into()),
            proto::RoomKind::Local,
        ));
        let fresh = [7u8; 16];
        let _ = room.handle(
            0,
            proto::ConnId(1),
            proto::ClientMsg::Hello {
                proto: proto::PROTO_VERSION,
                sim_id: compute_sim_id(SIM_VERSION, tables.content_hash),
                room: proto::RoomCode("LOCAL".into()),
                token: None,
                name: "Ignis".into(),
                role: proto::Role::Player,
                resume_seq: None,
            },
            fresh,
        );
        let _ = room.handle(
            1,
            proto::ConnId(1),
            proto::ClientMsg::Lobby(proto::LobbyOp::AddLocalSeat),
            fresh,
        );
        let lobby = room.lobby();
        let start = MatchStart {
            seed: 123,
            config: MatchConfig::duel(),
            level: level_hash,
            seats: vec![
                SeatStart {
                    team: lobby.seats[0].team,
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: lobby.seats[0].tombstone,
                    skin: Some(skin_hash),
                },
                SeatStart {
                    team: lobby.seats[1].team,
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: lobby.seats[1].tombstone,
                    skin: None,
                },
            ],
        };
        ReplayFile {
            sim_version: SIM_VERSION,
            content_hash: tables.content_hash,
            summary: ReplaySummary::default(),
            replay: Replay {
                sim_id: compute_sim_id(SIM_VERSION, tables.content_hash),
                start,
                blobs,
                log: Vec::new(),
                turn_hashes: Vec::new(),
            },
        }
    }

    #[test]
    fn replay_fragment_round_trip_and_rejection() {
        assert_eq!(format_replay_fragment("abc_123-Z", None), "#r=abc_123-Z");
        assert_eq!(
            format_replay_fragment("abc_123-Z", Some(1200)),
            "#r=abc_123-Z&t=1200"
        );
        assert_eq!(
            parse_replay_fragment("#r=abc_123-Z"),
            Some(ReplayFragment {
                id: "abc_123-Z".into(),
                tick: None,
            })
        );
        assert_eq!(
            parse_replay_fragment("#r=abc_123-Z&t=1200"),
            Some(ReplayFragment {
                id: "abc_123-Z".into(),
                tick: Some(1200),
            })
        );
        assert_eq!(
            parse_replay_fragment("r=xyz&t=0"),
            Some(ReplayFragment {
                id: "xyz".into(),
                tick: Some(0),
            })
        );
        for bad in [
            "",
            "#",
            "#r=",
            "#t=10",
            "#r=abc&t=9999999",
            "#r=abc&x=1",
            "#r=bad/slash",
            "#r=a&r=b",
            "#r=a&t=1&t=2",
        ] {
            assert_eq!(
                parse_replay_fragment(bad),
                None,
                "expected None for {bad:?}"
            );
        }
    }
}

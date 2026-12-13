//! `.rbreplay` (`RBRP`) binary replay container, advisory summary, moment index types, and
//! untrusted validation (`docs/handoff/replays-and-inspect-spec.md` §4–§6, §10).
//!
//! # Container layout (§4)
//!
//! | Offset | Size | Field |
//! | :--- | :--- | :--- |
//! | 0 | 4 | magic `RBRP` |
//! | 4 | 2 | `format: u16` LE (= 1) |
//! | 6 | 2 | `flags: u16` LE (= 0; non-zero rejected) |
//! | 8 | 4 | `body_len: u32` LE |
//! | 12 | `body_len` | `postcard(ReplayFile)` (no trailing bytes) |
//! | `12 + body_len` | 8 | `xxh3_64` LE over `bytes[..12 + body_len]` |
//!
//! # Untrusted validation (§5)
//!
//! [`decode_replay_file`] and [`decode_replay_file_with_roles`] enforce every structural and
//! domain invariant before handing back a [`ReplayFile`]: total size `<= 4 MiB`, exact framing,
//! checksum verification before deserialisation, bounded `postcard` decode with zero trailing
//! bytes, `sim_id` consistency, lobby `MatchConfig` range checks (rejecting unlimited or huge
//! phase durations), seat/artificer ceiling checks, `<= 432_000` ticks and capped log entries,
//! advisory summary size (`<= 64 KiB`) and moment count (`<= 512`), blob table hash/size/reference
//! integrity, and an injected content validator callback for every embedded blob.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
pub use sim::{MatchConfig, Outcome, SIM_VERSION, Spellbook, Tables};
use sim::{MatchMode, SeatId, TeamId, validate_spellbook};

use crate::{BlobHash, Ctl, LogEntry, MAX_SEATS, Replay};

// ---------------------------------------------------------------------------------------------
// Container and validation constants

/// Fixed 4-byte magic prefix of `.rbreplay` containers (§4).
pub const REPLAY_MAGIC: [u8; 4] = *b"RBRP";
/// Current `.rbreplay` container format version (§4).
pub const REPLAY_FILE_FORMAT: u16 = 1;
/// Required flags word for format v1 (§4–§5: non-zero flags are rejected).
pub const REPLAY_FILE_FLAGS: u16 = 0;
/// Header size in bytes: `magic(4) + format(2) + flags(2) + body_len(4)`.
pub const REPLAY_HEADER_LEN: usize = 12;
/// Trailing `xxh3_64` checksum size in bytes.
pub const REPLAY_TRAILER_LEN: usize = 8;
/// Total fixed container overhead (`REPLAY_HEADER_LEN + REPLAY_TRAILER_LEN`).
pub const REPLAY_ENVELOPE_OVERHEAD: usize = REPLAY_HEADER_LEN + REPLAY_TRAILER_LEN;

/// Maximum `.rbreplay` container size: 4 MiB (§5 item 1).
pub const MAX_REPLAY_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum replay duration: 432 000 ticks (2 hours at 60 Hz, §5 item 5).
pub const MAX_REPLAY_TICKS: u32 = 432_000;
/// Maximum canonical log entries in a replay (§5 item 5).
pub const MAX_LOG_ENTRIES: usize = 200_000;
/// Maximum RLE runs inside a single `LogEntry::Input`.
pub const MAX_FRAME_RUNS_PER_ENTRY: usize = 4_096;
/// Maximum recorded `TurnHash` entries in a replay.
pub const MAX_TURN_HASHES: usize = 10_000;
/// Maximum embedded blobs in one replay (at most 1 level + 1 skin per seat).
pub const MAX_EMBEDDED_BLOBS: usize = MAX_SEATS as usize + 1;
/// Maximum single embedded blob size: 1 MiB (§5 item 3).
pub const MAX_EMBEDDED_BLOB_BYTES: usize = crate::room::MAX_BLOB_BYTES;

/// Maximum postcard-serialised size of [`ReplaySummary`]: 64 KiB (§6).
pub const MAX_SUMMARY_BYTES: usize = 64 * 1024;
/// Maximum moments in [`ReplaySummary`] and derived moment index (§6).
pub const MAX_SUMMARY_MOMENTS: usize = 512;
/// Maximum cast-log highlight entries in [`ReplaySummary`].
pub const MAX_SUMMARY_CAST_HIGHLIGHTS: usize = 512;
/// Lead-in ticks subtracted when jumping to a moment (§6: 2 seconds at 60 Hz).
pub const MOMENT_JUMP_LEAD_TICKS: u32 = 120;

/// Bounded string limits inside [`ReplaySummary`] (characters).
pub const MAX_MAP_TITLE_CHARS: usize = 64;
pub const MAX_SEAT_NAME_CHARS: usize = 32;
pub const MAX_BOOK_NAME_CHARS: usize = 32;
pub const MAX_DETAIL_CHARS: usize = 128;

// MatchConfig lobby range bounds (§5 item 4).
pub const CONFIG_HP_MIN: u16 = 1;
pub const CONFIG_HP_MAX: u16 = 1_000;
pub const CONFIG_INTRO_MIN: u32 = 1;
pub const CONFIG_INTRO_MAX: u32 = 600;
pub const CONFIG_ACTION_MIN: u32 = 60;
pub const CONFIG_ACTION_MAX: u32 = 3_600;
pub const CONFIG_RETREAT_MIN: u32 = 1;
pub const CONFIG_RETREAT_MAX: u32 = 600;
pub const CONFIG_CHAOS_MIN_LO: u32 = 1;
pub const CONFIG_CHAOS_MIN_HI: u32 = 600;
pub const CONFIG_CHAOS_CAP_MAX: u32 = 1_800;
pub const CONFIG_RESOLVE_MIN: u32 = 1;
pub const CONFIG_RESOLVE_MAX: u32 = 600;
pub const CONFIG_ROUND_LIMIT_MIN: u16 = 1;
pub const CONFIG_ROUND_LIMIT_MAX: u16 = 100;
pub const CONFIG_SUDDEN_DEATH_ROUND_MAX: u16 = 100;

// ---------------------------------------------------------------------------------------------
// Data types (§4, §6)

/// Category of a timeline highlight in the moment index (§6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MomentKind {
    Knockout,
    UltimateCast,
    Chain3Plus,
    MatchEnd,
}

/// One notable moment on the replay timeline (§6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayMoment {
    pub tick: u32,
    pub kind: MomentKind,
    pub seat: Option<u8>,
    pub detail: String,
}

impl ReplayMoment {
    /// Target tick when jumping to this moment (§6: 120 ticks before the moment).
    pub const fn jump_tick(&self) -> u32 {
        self.tick.saturating_sub(MOMENT_JUMP_LEAD_TICKS)
    }
}

/// Advisory per-seat metadata stored in [`ReplaySummary`] (public match display data only;
/// never carries seat tokens or network addresses, §4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSummary {
    pub seat: SeatId,
    pub name: String,
    pub team: TeamId,
    pub spellbook_name: String,
}

/// Advisory cast-log highlight line stored in [`ReplaySummary`] (§2, §6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastLogHighlight {
    pub tick: u32,
    pub round: u16,
    pub seat: SeatId,
    pub slot: u8,
    pub damage: u32,
    pub chain: u16,
    pub knockouts: u8,
    pub detail: String,
}

/// Advisory display data stored beside a replay (§6).
///
/// Shown directly for replays whose `sim_version` / `content_hash` no longer matches (§10), and
/// replaced by the derived index whenever the replay is playable. Never fed to the sim, and holds
/// zero seat tokens or network addresses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplaySummary {
    pub map_title: String,
    pub seats: Vec<SeatSummary>,
    pub outcome: Option<Outcome>,
    pub total_ticks: u32,
    pub rounds: u16,
    pub cast_highlights: Vec<CastLogHighlight>,
    pub moments: Vec<ReplayMoment>,
}

/// Payload encoded inside an `RBRP` container (§4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayFile {
    pub sim_version: u32,
    pub content_hash: u64,
    pub summary: ReplaySummary,
    pub replay: Replay,
}

/// How an embedded blob in [`Replay::blobs`] is referenced by [`Replay::start`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlobRole {
    Level,
    Skin,
}

/// Why an untrusted `.rbreplay` payload was rejected (§5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayFileError {
    /// Total file size exceeds [`MAX_REPLAY_FILE_BYTES`] (4 MiB).
    TooLarge { len: usize, max: usize },
    /// Container is shorter than [`REPLAY_ENVELOPE_OVERHEAD`] (20 bytes).
    Truncated,
    /// Leading 4 bytes are not `RBRP`.
    BadMagic([u8; 4]),
    /// Container `format` is not [`REPLAY_FILE_FORMAT`] (1).
    UnsupportedFormat(u16),
    /// Container `flags` is non-zero.
    UnsupportedFlags(u16),
    /// Header `body_len` does not match `bytes.len() - 20` (truncated or trailing bytes).
    LengthMismatch { declared: u32, actual: usize },
    /// Trailing `xxh3_64` checksum mismatch.
    BadChecksum { expected: u64, computed: u64 },
    /// Postcard decode failed or trailing bytes remained inside `body_len`.
    MalformedBody,
    /// `replay.sim_id` disagrees with `compute_sim_id(sim_version, content_hash)`.
    SimIdMismatch { declared: u64, computed: u64 },
    /// `MatchConfig` failed lobby range checks (§5 item 4).
    InvalidMatchConfig(&'static str),
    /// Seat count, artificer count, or spellbook structure is out of bounds.
    InvalidSeats(&'static str),
    /// Log entries, RLE runs, turn hashes, or total tick count exceed §5 item 5 caps.
    InvalidLog(&'static str),
    /// Advisory [`ReplaySummary`] exceeds 64 KiB, 512 moments, or string/count bounds (§6).
    InvalidSummary(&'static str),
    /// Embedded blob table failed structural, size, duplicate, hash, or reference checks.
    InvalidBlobTable {
        hash: Option<BlobHash>,
        reason: &'static str,
    },
    /// Injected content validator rejected an embedded blob (§5 item 3).
    BlobValidationFailed {
        hash: BlobHash,
        role: BlobRole,
        reason: String,
    },
    /// Seat spellbook failed `sim::validate_spellbook`.
    InvalidSpellbook { seat: SeatId, reason: String },
}

impl fmt::Display for ReplayFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayFileError::TooLarge { len, max } => {
                write!(f, "replay file too large ({len} bytes; max {max})")
            }
            ReplayFileError::Truncated => write!(f, "replay container truncated"),
            ReplayFileError::BadMagic(m) => write!(f, "bad replay magic {m:?}"),
            ReplayFileError::UnsupportedFormat(v) => write!(f, "unsupported replay format v{v}"),
            ReplayFileError::UnsupportedFlags(fl) => {
                write!(f, "unsupported non-zero replay flags 0x{fl:04x}")
            }
            ReplayFileError::LengthMismatch { declared, actual } => write!(
                f,
                "replay body length mismatch (header declares {declared}, container has {actual})"
            ),
            ReplayFileError::BadChecksum { expected, computed } => write!(
                f,
                "replay checksum mismatch (expected 0x{expected:016x}, got 0x{computed:016x})"
            ),
            ReplayFileError::MalformedBody => write!(f, "malformed postcard replay body"),
            ReplayFileError::SimIdMismatch { declared, computed } => write!(
                f,
                "replay sim_id mismatch (declared 0x{declared:016x}, expected 0x{computed:016x})"
            ),
            ReplayFileError::InvalidMatchConfig(msg) => write!(f, "invalid match config: {msg}"),
            ReplayFileError::InvalidSeats(msg) => write!(f, "invalid seats: {msg}"),
            ReplayFileError::InvalidLog(msg) => write!(f, "invalid replay log: {msg}"),
            ReplayFileError::InvalidSummary(msg) => write!(f, "invalid replay summary: {msg}"),
            ReplayFileError::InvalidBlobTable { hash, reason } => match hash {
                Some(h) => write!(f, "invalid embedded blob {:032x}: {reason}", h.0),
                None => write!(f, "invalid embedded blob table: {reason}"),
            },
            ReplayFileError::BlobValidationFailed { hash, role, reason } => {
                write!(f, "blob {:032x} ({role:?}) rejected: {reason}", hash.0)
            }
            ReplayFileError::InvalidSpellbook { seat, reason } => {
                write!(f, "seat {} spellbook rejected: {reason}", seat.0)
            }
        }
    }
}

impl std::error::Error for ReplayFileError {}

// ---------------------------------------------------------------------------------------------
// Encode & untrusted decode (§4–§5)

/// Computes `sim_id = xxh3_64(sim_version_le || content_hash_le)`, matching `sim::sim_id` for any
/// `sim_version`.
pub fn compute_sim_id(sim_version: u32, content_hash: u64) -> u64 {
    let mut bytes = [0u8; 12];
    bytes[..4].copy_from_slice(&sim_version.to_le_bytes());
    bytes[4..].copy_from_slice(&content_hash.to_le_bytes());
    xxh3_64(&bytes)
}

/// Validates and encodes a [`ReplayFile`] into the canonical `RBRP` binary container (§4).
///
/// Enforces all structural §5 caps before emitting bytes so a writer cannot accidentally produce
/// an oversized or malformed file.
pub fn encode_replay_file(file: &ReplayFile) -> Result<Vec<u8>, ReplayFileError> {
    validate_replay_structure(file)?;

    let body = postcard::to_allocvec(file).map_err(|_| ReplayFileError::MalformedBody)?;
    let total_len =
        body.len()
            .checked_add(REPLAY_ENVELOPE_OVERHEAD)
            .ok_or(ReplayFileError::TooLarge {
                len: usize::MAX,
                max: MAX_REPLAY_FILE_BYTES,
            })?;
    if total_len > MAX_REPLAY_FILE_BYTES {
        return Err(ReplayFileError::TooLarge {
            len: total_len,
            max: MAX_REPLAY_FILE_BYTES,
        });
    }
    let body_len = u32::try_from(body.len()).map_err(|_| ReplayFileError::TooLarge {
        len: total_len,
        max: MAX_REPLAY_FILE_BYTES,
    })?;

    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&REPLAY_MAGIC);
    out.extend_from_slice(&REPLAY_FILE_FORMAT.to_le_bytes());
    out.extend_from_slice(&REPLAY_FILE_FLAGS.to_le_bytes());
    out.extend_from_slice(&body_len.to_le_bytes());
    out.extend_from_slice(&body);
    let checksum = xxh3_64(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    Ok(out)
}

/// Strict §5 untrusted decoder for `.rbreplay` (`RBRP`) files.
///
/// Invokes `blob_validator(&BlobHash, &[u8])` once for every embedded blob after container,
/// checksum, postcard, config, seat, log, summary, and blob-table integrity checks pass.
/// Never panics on any input.
pub fn decode_replay_file<F>(
    bytes: &[u8],
    blob_validator: &mut F,
) -> Result<ReplayFile, ReplayFileError>
where
    F: FnMut(&BlobHash, &[u8]) -> Result<(), String>,
{
    decode_replay_file_with_roles(bytes, &mut |_role, hash, data| blob_validator(hash, data))
}

/// Strict §5 untrusted decoder that also supplies each embedded blob's [`BlobRole`] (`Level` or
/// `Skin`) to `blob_validator`.
///
/// If a blob hash is referenced as both level and skin, `blob_validator` is invoked for both roles.
/// Never panics on any input.
pub fn decode_replay_file_with_roles<F>(
    bytes: &[u8],
    blob_validator: &mut F,
) -> Result<ReplayFile, ReplayFileError>
where
    F: FnMut(BlobRole, &BlobHash, &[u8]) -> Result<(), String>,
{
    if bytes.len() > MAX_REPLAY_FILE_BYTES {
        return Err(ReplayFileError::TooLarge {
            len: bytes.len(),
            max: MAX_REPLAY_FILE_BYTES,
        });
    }
    if bytes.len() < REPLAY_ENVELOPE_OVERHEAD {
        return Err(ReplayFileError::Truncated);
    }

    let magic = [bytes[0], bytes[1], bytes[2], bytes[3]];
    if magic != REPLAY_MAGIC {
        return Err(ReplayFileError::BadMagic(magic));
    }
    let format = u16::from_le_bytes([bytes[4], bytes[5]]);
    if format != REPLAY_FILE_FORMAT {
        return Err(ReplayFileError::UnsupportedFormat(format));
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    if flags != REPLAY_FILE_FLAGS {
        return Err(ReplayFileError::UnsupportedFlags(flags));
    }
    let declared_body_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let actual_body_len = bytes.len() - REPLAY_ENVELOPE_OVERHEAD;
    if declared_body_len as usize != actual_body_len {
        return Err(ReplayFileError::LengthMismatch {
            declared: declared_body_len,
            actual: actual_body_len,
        });
    }

    let payload_end = REPLAY_HEADER_LEN + actual_body_len;
    let expected_checksum = u64::from_le_bytes([
        bytes[payload_end],
        bytes[payload_end + 1],
        bytes[payload_end + 2],
        bytes[payload_end + 3],
        bytes[payload_end + 4],
        bytes[payload_end + 5],
        bytes[payload_end + 6],
        bytes[payload_end + 7],
    ]);
    let computed_checksum = xxh3_64(&bytes[..payload_end]);
    if expected_checksum != computed_checksum {
        return Err(ReplayFileError::BadChecksum {
            expected: expected_checksum,
            computed: computed_checksum,
        });
    }

    let body = &bytes[REPLAY_HEADER_LEN..payload_end];
    let (file, trailing): (ReplayFile, &[u8]) =
        postcard::take_from_bytes(body).map_err(|_| ReplayFileError::MalformedBody)?;
    if !trailing.is_empty() {
        return Err(ReplayFileError::MalformedBody);
    }

    validate_replay_structure(&file)?;

    // Run injected content validator for every embedded blob (§5 item 3).
    for (hash, data) in &file.replay.blobs {
        let is_level = *hash == file.replay.start.level;
        let is_skin = file
            .replay
            .start
            .seats
            .iter()
            .any(|seat| seat.skin == Some(*hash));
        if is_level {
            blob_validator(BlobRole::Level, hash, data).map_err(|reason| {
                ReplayFileError::BlobValidationFailed {
                    hash: *hash,
                    role: BlobRole::Level,
                    reason,
                }
            })?;
        }
        if is_skin {
            blob_validator(BlobRole::Skin, hash, data).map_err(|reason| {
                ReplayFileError::BlobValidationFailed {
                    hash: *hash,
                    role: BlobRole::Skin,
                    reason,
                }
            })?;
        }
    }

    Ok(file)
}

/// Validates every seat's spellbook in `file` against compiled `Tables` via
/// `sim::validate_spellbook`.
pub fn validate_replay_spellbooks(
    file: &ReplayFile,
    tables: &Tables,
) -> Result<(), ReplayFileError> {
    for (i, seat) in file.replay.start.seats.iter().enumerate() {
        let seat_id = SeatId(u8::try_from(i).unwrap_or(u8::MAX));
        if let Err(err) = validate_spellbook(tables, &seat.spellbook) {
            return Err(ReplayFileError::InvalidSpellbook {
                seat: seat_id,
                reason: format!("{err:?}"),
            });
        }
    }
    Ok(())
}

/// Enforces lobby range checks on `MatchConfig` (§5 item 4).
///
/// Rejects unlimited (`action: None`) or huge phase durations and absurd round/HP limits that
/// would otherwise hang or blow up replay indexing and playback.
pub fn validate_match_config(config: &MatchConfig) -> Result<(), ReplayFileError> {
    if !(CONFIG_HP_MIN..=CONFIG_HP_MAX).contains(&config.hp) {
        return Err(ReplayFileError::InvalidMatchConfig("hp out of range"));
    }
    let pt = &config.phase_ticks;
    if !(CONFIG_INTRO_MIN..=CONFIG_INTRO_MAX).contains(&pt.intro) {
        return Err(ReplayFileError::InvalidMatchConfig(
            "intro phase ticks out of range",
        ));
    }
    match pt.action {
        Some(a) if (CONFIG_ACTION_MIN..=CONFIG_ACTION_MAX).contains(&a) => {}
        None => {
            return Err(ReplayFileError::InvalidMatchConfig(
                "unlimited action timer not permitted in replay",
            ));
        }
        Some(_) => {
            return Err(ReplayFileError::InvalidMatchConfig(
                "action phase ticks out of range",
            ));
        }
    }
    if !(CONFIG_RETREAT_MIN..=CONFIG_RETREAT_MAX).contains(&pt.retreat) {
        return Err(ReplayFileError::InvalidMatchConfig(
            "retreat phase ticks out of range",
        ));
    }
    if !(CONFIG_CHAOS_MIN_LO..=CONFIG_CHAOS_MIN_HI).contains(&pt.chaos_min) {
        return Err(ReplayFileError::InvalidMatchConfig(
            "chaos_min ticks out of range",
        ));
    }
    if pt.chaos_cap < pt.chaos_min || pt.chaos_cap > CONFIG_CHAOS_CAP_MAX {
        return Err(ReplayFileError::InvalidMatchConfig(
            "chaos_cap ticks out of range",
        ));
    }
    if !(CONFIG_RESOLVE_MIN..=CONFIG_RESOLVE_MAX).contains(&pt.resolve) {
        return Err(ReplayFileError::InvalidMatchConfig(
            "resolve phase ticks out of range",
        ));
    }
    if !(CONFIG_ROUND_LIMIT_MIN..=CONFIG_ROUND_LIMIT_MAX).contains(&config.round_limit) {
        return Err(ReplayFileError::InvalidMatchConfig(
            "round_limit out of range",
        ));
    }
    if config.sudden_death.calamity.is_some() {
        if config.sudden_death.start_round == 0
            || config.sudden_death.start_round > CONFIG_SUDDEN_DEATH_ROUND_MAX
        {
            return Err(ReplayFileError::InvalidMatchConfig(
                "sudden_death start_round out of range",
            ));
        }
    } else if config.sudden_death.start_round > CONFIG_SUDDEN_DEATH_ROUND_MAX {
        return Err(ReplayFileError::InvalidMatchConfig(
            "sudden_death start_round out of range",
        ));
    }
    Ok(())
}

/// Validates advisory [`ReplaySummary`] caps (§5 item 6, §6).
pub fn validate_replay_summary(
    summary: &ReplaySummary,
    seat_count: usize,
) -> Result<(), ReplayFileError> {
    if !valid_text(&summary.map_title, MAX_MAP_TITLE_CHARS) {
        return Err(ReplayFileError::InvalidSummary(
            "map_title exceeds cap or has control characters",
        ));
    }
    if summary.total_ticks > MAX_REPLAY_TICKS {
        return Err(ReplayFileError::InvalidSummary(
            "total_ticks exceeds MAX_REPLAY_TICKS",
        ));
    }
    if summary.rounds > CONFIG_ROUND_LIMIT_MAX {
        return Err(ReplayFileError::InvalidSummary(
            "rounds exceeds round limit cap",
        ));
    }
    if summary.seats.len() > seat_count || summary.seats.len() > usize::from(MAX_SEATS) {
        return Err(ReplayFileError::InvalidSummary(
            "summary seat count exceeds match seats",
        ));
    }
    for s in &summary.seats {
        if usize::from(s.seat.0) >= seat_count {
            return Err(ReplayFileError::InvalidSummary(
                "summary seat id out of bounds",
            ));
        }
        if s.team.0 >= MAX_SEATS {
            return Err(ReplayFileError::InvalidSummary(
                "summary seat team out of bounds",
            ));
        }
        if !valid_text(&s.name, MAX_SEAT_NAME_CHARS) {
            return Err(ReplayFileError::InvalidSummary(
                "summary seat name exceeds cap or has control characters",
            ));
        }
        if !valid_text(&s.spellbook_name, MAX_BOOK_NAME_CHARS) {
            return Err(ReplayFileError::InvalidSummary(
                "summary spellbook_name exceeds cap or has control characters",
            ));
        }
    }
    if summary.cast_highlights.len() > MAX_SUMMARY_CAST_HIGHLIGHTS {
        return Err(ReplayFileError::InvalidSummary(
            "cast_highlights exceeds cap",
        ));
    }
    for h in &summary.cast_highlights {
        if h.tick > MAX_REPLAY_TICKS {
            return Err(ReplayFileError::InvalidSummary(
                "cast highlight tick exceeds MAX_REPLAY_TICKS",
            ));
        }
        if usize::from(h.seat.0) >= seat_count {
            return Err(ReplayFileError::InvalidSummary(
                "cast highlight seat out of bounds",
            ));
        }
        if usize::from(h.slot) >= sim::SLOTS {
            return Err(ReplayFileError::InvalidSummary(
                "cast highlight slot out of bounds",
            ));
        }
        if !valid_text(&h.detail, MAX_DETAIL_CHARS) {
            return Err(ReplayFileError::InvalidSummary(
                "cast highlight detail exceeds cap or has control characters",
            ));
        }
    }
    if summary.moments.len() > MAX_SUMMARY_MOMENTS {
        return Err(ReplayFileError::InvalidSummary(
            "moments exceeds 512 moment cap",
        ));
    }
    for m in &summary.moments {
        if m.tick > MAX_REPLAY_TICKS {
            return Err(ReplayFileError::InvalidSummary(
                "moment tick exceeds MAX_REPLAY_TICKS",
            ));
        }
        if let Some(seat) = m.seat
            && usize::from(seat) >= seat_count
        {
            return Err(ReplayFileError::InvalidSummary("moment seat out of bounds"));
        }
        if !valid_text(&m.detail, MAX_DETAIL_CHARS) {
            return Err(ReplayFileError::InvalidSummary(
                "moment detail exceeds cap or has control characters",
            ));
        }
    }
    let encoded_len = postcard::to_allocvec(summary)
        .map_err(|_| ReplayFileError::InvalidSummary("summary failed to serialise"))?
        .len();
    if encoded_len > MAX_SUMMARY_BYTES {
        return Err(ReplayFileError::InvalidSummary(
            "serialised summary exceeds 64 KiB cap",
        ));
    }
    Ok(())
}

fn validate_replay_structure(file: &ReplayFile) -> Result<(), ReplayFileError> {
    let computed_sim_id = compute_sim_id(file.sim_version, file.content_hash);
    if file.replay.sim_id != computed_sim_id {
        return Err(ReplayFileError::SimIdMismatch {
            declared: file.replay.sim_id,
            computed: computed_sim_id,
        });
    }

    let start = &file.replay.start;
    validate_match_config(&start.config)?;

    // Seat ceiling and structural bounds (§5 item 5).
    let seat_count = start.seats.len();
    let min_seats = if start.config.mode == MatchMode::Sandbox {
        1
    } else {
        2
    };
    if seat_count < min_seats || seat_count > usize::from(MAX_SEATS) {
        return Err(ReplayFileError::InvalidSeats(
            "seat count outside room ceiling",
        ));
    }
    let mut total_artificers: u32 = 0;
    for seat in &start.seats {
        if seat.artificers == 0 {
            return Err(ReplayFileError::InvalidSeats("seat with 0 artificers"));
        }
        if seat.team.0 >= MAX_SEATS {
            return Err(ReplayFileError::InvalidSeats("seat team id out of bounds"));
        }
        total_artificers = total_artificers.saturating_add(u32::from(seat.artificers));
        if !valid_text(&seat.spellbook.name, MAX_BOOK_NAME_CHARS) {
            return Err(ReplayFileError::InvalidSeats(
                "seat spellbook name exceeds cap or has control characters",
            ));
        }
        for spell in seat
            .spellbook
            .spells
            .iter()
            .chain(seat.spellbook.ultimates.iter())
        {
            if spell.0.len() > sim::SPELL_MAX_MODULES {
                return Err(ReplayFileError::InvalidSeats(
                    "seat spell exceeds SPELL_MAX_MODULES",
                ));
            }
        }
    }
    if total_artificers > u32::from(sim::Sim::MAX_ARTIFICERS) {
        return Err(ReplayFileError::InvalidSeats(
            "total artificers exceeds Sim::MAX_ARTIFICERS",
        ));
    }

    // Embedded blob table integrity (§4, §5 item 3).
    if file.replay.blobs.len() > MAX_EMBEDDED_BLOBS {
        return Err(ReplayFileError::InvalidBlobTable {
            hash: None,
            reason: "too many embedded blobs",
        });
    }
    let mut seen_hashes = BTreeSet::new();
    for (hash, data) in &file.replay.blobs {
        if !seen_hashes.insert(*hash) {
            return Err(ReplayFileError::InvalidBlobTable {
                hash: Some(*hash),
                reason: "duplicate blob hash",
            });
        }
        if data.is_empty() || data.len() > MAX_EMBEDDED_BLOB_BYTES {
            return Err(ReplayFileError::InvalidBlobTable {
                hash: Some(*hash),
                reason: "blob size out of bounds",
            });
        }
        if BlobHash::of(data) != *hash {
            return Err(ReplayFileError::InvalidBlobTable {
                hash: Some(*hash),
                reason: "blob bytes do not match BlobHash",
            });
        }
        let referenced = *hash == start.level || start.seats.iter().any(|s| s.skin == Some(*hash));
        if !referenced {
            return Err(ReplayFileError::InvalidBlobTable {
                hash: Some(*hash),
                reason: "unreferenced blob in replay",
            });
        }
    }

    // Log entries and tick bounds (§5 item 5).
    if file.replay.log.len() > MAX_LOG_ENTRIES {
        return Err(ReplayFileError::InvalidLog(
            "log entry count exceeds MAX_LOG_ENTRIES",
        ));
    }
    let mut total_input_ticks: u64 = 0;
    for entry in &file.replay.log {
        match entry {
            LogEntry::Start(_) => {
                return Err(ReplayFileError::InvalidLog(
                    "unexpected Start entry in replay log",
                ));
            }
            LogEntry::Input { seat, frames, .. } => {
                if usize::from(seat.0) >= seat_count {
                    return Err(ReplayFileError::InvalidLog("input seat out of bounds"));
                }
                if frames.0.len() > MAX_FRAME_RUNS_PER_ENTRY {
                    return Err(ReplayFileError::InvalidLog(
                        "input entry exceeds MAX_FRAME_RUNS_PER_ENTRY",
                    ));
                }
                for &(_, run) in &frames.0 {
                    if run == 0 {
                        return Err(ReplayFileError::InvalidLog("zero-length RLE frame run"));
                    }
                    total_input_ticks = total_input_ticks.saturating_add(u64::from(run));
                    if total_input_ticks > u64::from(MAX_REPLAY_TICKS) {
                        return Err(ReplayFileError::InvalidLog(
                            "total logged input ticks exceed MAX_REPLAY_TICKS",
                        ));
                    }
                }
            }
            LogEntry::Ctl(ctl) => {
                let seat = match *ctl {
                    Ctl::Forfeit(s) | Ctl::SeatLeft(s) | Ctl::Concede(s) => s,
                };
                if usize::from(seat.0) >= seat_count {
                    return Err(ReplayFileError::InvalidLog("control seat out of bounds"));
                }
            }
        }
    }

    // TurnHash bounds.
    if file.replay.turn_hashes.len() > MAX_TURN_HASHES {
        return Err(ReplayFileError::InvalidLog(
            "turn_hashes exceeds MAX_TURN_HASHES",
        ));
    }
    let mut prev_turn: Option<u32> = None;
    let mut prev_tick: u32 = 0;
    for th in &file.replay.turn_hashes {
        if th.tick > MAX_REPLAY_TICKS {
            return Err(ReplayFileError::InvalidLog(
                "turn hash tick exceeds MAX_REPLAY_TICKS",
            ));
        }
        if th.tick < prev_tick {
            return Err(ReplayFileError::InvalidLog("turn hash ticks not monotonic"));
        }
        if prev_turn.is_some_and(|pt| th.turn <= pt) {
            return Err(ReplayFileError::InvalidLog(
                "turn hash turns not strictly increasing",
            ));
        }
        if let Some(next_seat) = th.next_seat
            && usize::from(next_seat.0) >= seat_count
        {
            return Err(ReplayFileError::InvalidLog(
                "turn hash next_seat out of bounds",
            ));
        }
        prev_turn = Some(th.turn);
        prev_tick = th.tick;
    }

    validate_replay_summary(&file.summary, seat_count)?;
    Ok(())
}

fn valid_text(s: &str, max_chars: usize) -> bool {
    let mut count = 0usize;
    for ch in s.chars() {
        if ch.is_control() {
            return false;
        }
        count += 1;
        if count > max_chars {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------------------------
// Pure-Rust safe XXH3_64 (seed = 0, exact match to xxhash-rust)

const PRIME32_1: u64 = 0x9E37_79B1;
const PRIME32_2: u64 = 0x85EB_CA77;
const PRIME32_3: u64 = 0xC2B2_AE3D;

const PRIME64_1: u64 = 0x9E37_79B1_85EB_CA87;
const PRIME64_2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const PRIME64_3: u64 = 0x1656_67B1_9E37_79F9;
const PRIME64_4: u64 = 0x85EB_CA77_C2B2_AE63;
const PRIME64_5: u64 = 0x27D4_EB2F_1656_67C5;

const PRIME_MX1: u64 = 0x1656_6791_9E37_79F9;
const PRIME_MX2: u64 = 0x9FB2_1C65_1E98_DF25;

const STRIPE_LEN: usize = 64;
const ACC_NB: usize = 8;
const SECRET_CONSUME_RATE: usize = 8;
const SECRET_MERGEACCS_START: usize = 11;
const SECRET_LASTACC_START: usize = 7;
const SECRET_SIZE_MIN: usize = 136;
const DEFAULT_SECRET_SIZE: usize = 192;

const DEFAULT_SECRET: [u8; DEFAULT_SECRET_SIZE] = [
    0xb8, 0xfe, 0x6c, 0x39, 0x23, 0xa4, 0x4b, 0xbe, 0x7c, 0x01, 0x81, 0x2c, 0xf7, 0x21, 0xad, 0x1c,
    0xde, 0xd4, 0x6d, 0xe9, 0x83, 0x90, 0x97, 0xdb, 0x72, 0x40, 0xa4, 0xa4, 0xb7, 0xb3, 0x67, 0x1f,
    0xcb, 0x79, 0xe6, 0x4e, 0xcc, 0xc0, 0xe5, 0x78, 0x82, 0x5a, 0xd0, 0x7d, 0xcc, 0xff, 0x72, 0x21,
    0xb8, 0x08, 0x46, 0x74, 0xf7, 0x43, 0x24, 0x8e, 0xe0, 0x35, 0x90, 0xe6, 0x81, 0x3a, 0x26, 0x4c,
    0x3c, 0x28, 0x52, 0xbb, 0x91, 0xc3, 0x00, 0xcb, 0x88, 0xd0, 0x65, 0x8b, 0x1b, 0x53, 0x2e, 0xa3,
    0x71, 0x64, 0x48, 0x97, 0xa2, 0x0d, 0xf9, 0x4e, 0x38, 0x19, 0xef, 0x46, 0xa9, 0xde, 0xac, 0xd8,
    0xa8, 0xfa, 0x76, 0x3f, 0xe3, 0x9c, 0x34, 0x3f, 0xf9, 0xdc, 0xbb, 0xc7, 0xc7, 0x0b, 0x4f, 0x1d,
    0x8a, 0x51, 0xe0, 0x4b, 0xcd, 0xb4, 0x59, 0x31, 0xc8, 0x9f, 0x7e, 0xc9, 0xd9, 0x78, 0x73, 0x64,
    0xea, 0xc5, 0xac, 0x83, 0x34, 0xd3, 0xeb, 0xc3, 0xc5, 0x81, 0xa0, 0xff, 0xfa, 0x13, 0x63, 0xeb,
    0x17, 0x0d, 0xdd, 0x51, 0xb7, 0xf0, 0xda, 0x49, 0xd3, 0x16, 0x55, 0x26, 0x29, 0xd4, 0x68, 0x9e,
    0x2b, 0x16, 0xbe, 0x58, 0x7d, 0x47, 0xa1, 0xfc, 0x8f, 0xf8, 0xb8, 0xd1, 0x7a, 0xd0, 0x31, 0xce,
    0x45, 0xcb, 0x3a, 0x8f, 0x95, 0x16, 0x04, 0x28, 0xaf, 0xd7, 0xfb, 0xca, 0xbb, 0x4b, 0x40, 0x7e,
];

const INITIAL_ACC: [u64; ACC_NB] = [
    PRIME32_3, PRIME64_1, PRIME64_2, PRIME64_3, PRIME64_4, PRIME32_2, PRIME64_5, PRIME32_1,
];

#[inline]
fn read_u32_le(slice: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        slice[offset],
        slice[offset + 1],
        slice[offset + 2],
        slice[offset + 3],
    ])
}

#[inline]
fn read_u64_le(slice: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        slice[offset],
        slice[offset + 1],
        slice[offset + 2],
        slice[offset + 3],
        slice[offset + 4],
        slice[offset + 5],
        slice[offset + 6],
        slice[offset + 7],
    ])
}

#[inline]
const fn xorshift64(value: u64, shift: u32) -> u64 {
    value ^ (value >> shift)
}

#[inline]
const fn mul128_fold64(lhs: u64, rhs: u64) -> u64 {
    let product = (lhs as u128).wrapping_mul(rhs as u128);
    (product as u64) ^ ((product >> 64) as u64)
}

#[inline]
const fn avalanche(mut value: u64) -> u64 {
    value = xorshift64(value, 37);
    value = value.wrapping_mul(PRIME_MX1);
    xorshift64(value, 32)
}

#[inline]
const fn xxh64_avalanche(mut value: u64) -> u64 {
    value ^= value >> 33;
    value = value.wrapping_mul(PRIME64_2);
    value ^= value >> 29;
    value = value.wrapping_mul(PRIME64_3);
    value ^ (value >> 32)
}

#[inline]
const fn strong_avalanche(mut value: u64, len: u64) -> u64 {
    value ^= value.rotate_left(49) ^ value.rotate_left(24);
    value = value.wrapping_mul(PRIME_MX2);
    value ^= (value >> 35).wrapping_add(len);
    value = value.wrapping_mul(PRIME_MX2);
    xorshift64(value, 28)
}

#[inline]
fn mix16b(input: &[u8], input_off: usize, secret: &[u8], secret_off: usize) -> u64 {
    let input_lo = read_u64_le(input, input_off) ^ read_u64_le(secret, secret_off);
    let input_hi = read_u64_le(input, input_off + 8) ^ read_u64_le(secret, secret_off + 8);
    mul128_fold64(input_lo, input_hi)
}

#[inline]
fn accumulate_512(
    acc: &mut [u64; ACC_NB],
    input: &[u8],
    input_off: usize,
    secret: &[u8],
    secret_off: usize,
) {
    for i in 0..ACC_NB {
        let data_val = read_u64_le(input, input_off + 8 * i);
        let data_key = data_val ^ read_u64_le(secret, secret_off + 8 * i);
        acc[i ^ 1] = acc[i ^ 1].wrapping_add(data_val);
        let lo = data_key & 0xFFFF_FFFF;
        let hi = data_key >> 32;
        acc[i] = acc[i].wrapping_add(lo.wrapping_mul(hi));
    }
}

#[inline]
fn scramble_acc(acc: &mut [u64; ACC_NB], secret: &[u8], secret_off: usize) {
    for (i, lane) in acc.iter_mut().enumerate() {
        let key = read_u64_le(secret, secret_off + 8 * i);
        let v = xorshift64(*lane, 47) ^ key;
        *lane = v.wrapping_mul(PRIME32_1);
    }
}

#[inline]
fn merge_accs(acc: &[u64; ACC_NB], secret: &[u8], secret_off: usize, mut result: u64) -> u64 {
    for i in 0..4 {
        let lhs = acc[2 * i] ^ read_u64_le(secret, secret_off + 16 * i);
        let rhs = acc[2 * i + 1] ^ read_u64_le(secret, secret_off + 16 * i + 8);
        result = result.wrapping_add(mul128_fold64(lhs, rhs));
    }
    avalanche(result)
}

/// Pure-Rust safe XXH3 64-bit hash (seed = 0, default secret), bit-identical to
/// `xxhash_rust::xxh3::xxh3_64`.
pub fn xxh3_64(input: &[u8]) -> u64 {
    let secret = &DEFAULT_SECRET;
    let len = input.len();
    if len <= 16 {
        if len > 8 {
            let flip1 = read_u64_le(secret, 24) ^ read_u64_le(secret, 32);
            let flip2 = read_u64_le(secret, 40) ^ read_u64_le(secret, 48);
            let input_lo = read_u64_le(input, 0) ^ flip1;
            let input_hi = read_u64_le(input, len - 8) ^ flip2;
            let acc = (len as u64)
                .wrapping_add(input_lo.swap_bytes())
                .wrapping_add(input_hi)
                .wrapping_add(mul128_fold64(input_lo, input_hi));
            avalanche(acc)
        } else if len >= 4 {
            let input1 = read_u32_le(input, 0);
            let input2 = read_u32_le(input, len - 4);
            let flip = read_u64_le(secret, 8) ^ read_u64_le(secret, 16);
            let input64 = u64::from(input2).wrapping_add(u64::from(input1) << 32);
            strong_avalanche(input64 ^ flip, len as u64)
        } else if len > 0 {
            let c1 = u32::from(input[0]);
            let c2 = u32::from(input[len >> 1]);
            let c3 = u32::from(input[len - 1]);
            let combo = (c1 << 16) | (c2 << 24) | c3 | ((len as u32) << 8);
            let flip = u64::from(read_u32_le(secret, 0) ^ read_u32_le(secret, 4));
            xxh64_avalanche(u64::from(combo) ^ flip)
        } else {
            xxh64_avalanche(read_u64_le(secret, 56) ^ read_u64_le(secret, 64))
        }
    } else if len <= 128 {
        let mut acc = (len as u64).wrapping_mul(PRIME64_1);
        if len > 32 {
            if len > 64 {
                if len > 96 {
                    acc = acc.wrapping_add(mix16b(input, 48, secret, 96));
                    acc = acc.wrapping_add(mix16b(input, len - 64, secret, 112));
                }
                acc = acc.wrapping_add(mix16b(input, 32, secret, 64));
                acc = acc.wrapping_add(mix16b(input, len - 48, secret, 80));
            }
            acc = acc.wrapping_add(mix16b(input, 16, secret, 32));
            acc = acc.wrapping_add(mix16b(input, len - 32, secret, 48));
        }
        acc = acc.wrapping_add(mix16b(input, 0, secret, 0));
        acc = acc.wrapping_add(mix16b(input, len - 16, secret, 16));
        avalanche(acc)
    } else if len <= 240 {
        const START_OFFSET: usize = 3;
        const LAST_OFFSET: usize = 17;
        let mut acc = (len as u64).wrapping_mul(PRIME64_1);
        let nb_rounds = len / 16;
        for i in 0..8 {
            acc = acc.wrapping_add(mix16b(input, 16 * i, secret, 16 * i));
        }
        acc = avalanche(acc);
        for i in 8..nb_rounds {
            acc = acc.wrapping_add(mix16b(input, 16 * i, secret, 16 * (i - 8) + START_OFFSET));
        }
        acc = acc.wrapping_add(mix16b(
            input,
            len - 16,
            secret,
            SECRET_SIZE_MIN - LAST_OFFSET,
        ));
        avalanche(acc)
    } else {
        let mut acc = INITIAL_ACC;
        let nb_stripes_per_block = (secret.len() - STRIPE_LEN) / SECRET_CONSUME_RATE;
        let block_len = STRIPE_LEN * nb_stripes_per_block;
        let nb_blocks = (len - 1) / block_len;

        for n in 0..nb_blocks {
            for s in 0..nb_stripes_per_block {
                accumulate_512(
                    &mut acc,
                    input,
                    n * block_len + s * STRIPE_LEN,
                    secret,
                    s * SECRET_CONSUME_RATE,
                );
            }
            scramble_acc(&mut acc, secret, secret.len() - STRIPE_LEN);
        }

        let nb_stripes = ((len - 1) - (block_len * nb_blocks)) / STRIPE_LEN;
        for s in 0..nb_stripes {
            accumulate_512(
                &mut acc,
                input,
                nb_blocks * block_len + s * STRIPE_LEN,
                secret,
                s * SECRET_CONSUME_RATE,
            );
        }
        accumulate_512(
            &mut acc,
            input,
            len - STRIPE_LEN,
            secret,
            secret.len() - STRIPE_LEN - SECRET_LASTACC_START,
        );
        merge_accs(
            &acc,
            secret,
            SECRET_MERGEACCS_START,
            (len as u64).wrapping_mul(PRIME64_1),
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Unit tests and 20,000-iteration deterministic mutation fuzzer

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Gen;
    use crate::{Frames, MatchStart, SeatStart, TurnHash};
    use sim::{Act, PhaseTicks, SIM_VERSION, TickInput, TombstoneMask};

    fn sample_replay_file() -> ReplayFile {
        let tables = Tables::minimal();
        let level_bytes = b"sample-level-blob-bytes".to_vec();
        let level_hash = BlobHash::of(&level_bytes);
        let skin_bytes = b"sample-skin-blob-bytes".to_vec();
        let skin_hash = BlobHash::of(&skin_bytes);
        let mut blobs = vec![(level_hash, level_bytes), (skin_hash, skin_bytes)];
        blobs.sort_by_key(|(h, _)| *h);

        let seat0 = SeatStart {
            team: TeamId(0),
            artificers: 1,
            spellbook: tables.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
            skin: Some(skin_hash),
        };
        let seat1 = SeatStart {
            team: TeamId(1),
            artificers: 1,
            spellbook: tables.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
            skin: None,
        };
        let start = MatchStart {
            seed: 42,
            config: MatchConfig::duel(),
            level: level_hash,
            seats: vec![seat0, seat1],
        };
        let content_hash = tables.content_hash;
        let sim_id = sim::sim_id(content_hash);
        let log = vec![
            LogEntry::Input {
                seat: SeatId(0),
                turn: 0,
                frames: Frames::encode(&[
                    TickInput::default(),
                    TickInput {
                        buttons: sim::buttons::RIGHT,
                        aim: 4096,
                        act: Some(Act::Cast { slot: 0, power: 75 }),
                    },
                ]),
            },
            LogEntry::Ctl(Ctl::Forfeit(SeatId(1))),
        ];
        let turn_hashes = vec![TurnHash {
            turn: 0,
            tick: 300,
            hash: 0xDEAD_BEEF_CAFE_BABE,
            next_seat: Some(SeatId(1)),
        }];
        let summary = ReplaySummary {
            map_title: "Drowned Apothecary".into(),
            seats: vec![
                SeatSummary {
                    seat: SeatId(0),
                    name: "Ignis".into(),
                    team: TeamId(0),
                    spellbook_name: "Starter".into(),
                },
                SeatSummary {
                    seat: SeatId(1),
                    name: "Volta".into(),
                    team: TeamId(1),
                    spellbook_name: "Starter".into(),
                },
            ],
            outcome: Some(Outcome::Win(TeamId(0))),
            total_ticks: 600,
            rounds: 1,
            cast_highlights: vec![CastLogHighlight {
                tick: 120,
                round: 1,
                seat: SeatId(0),
                slot: 5,
                damage: 80,
                chain: 3,
                knockouts: 1,
                detail: "Ultimate detonation".into(),
            }],
            moments: vec![
                ReplayMoment {
                    tick: 120,
                    kind: MomentKind::UltimateCast,
                    seat: Some(0),
                    detail: "Ultimate slot 6".into(),
                },
                ReplayMoment {
                    tick: 600,
                    kind: MomentKind::MatchEnd,
                    seat: None,
                    detail: "Team 1 wins".into(),
                },
            ],
        };
        ReplayFile {
            sim_version: SIM_VERSION,
            content_hash,
            summary,
            replay: Replay {
                sim_id,
                start,
                blobs,
                log,
                turn_hashes,
            },
        }
    }

    fn ok_blob(_hash: &BlobHash, _data: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn pattern_buffer(len: usize) -> Vec<u8> {
        (0..len)
            .map(|i| ((i.wrapping_mul(37).wrapping_add(17)) & 0xFF) as u8)
            .collect()
    }

    #[test]
    fn xxh3_64_matches_sim_id_and_official_vectors() {
        // Direct cross-check against `sim::sim_id` (which calls `xxhash_rust::xxh3::xxh3_64`).
        for content_hash in [
            0u64,
            1,
            42,
            0x0123_4567_89AB_CDEF,
            0xFFFF_FFFF_FFFF_FFFF,
            Tables::minimal().content_hash,
        ] {
            assert_eq!(
                compute_sim_id(SIM_VERSION, content_hash),
                sim::sim_id(content_hash),
                "mismatch for content_hash=0x{content_hash:016x}"
            );
        }

        // Exact cross-checked XXH3_64 vectors across every length branch (0, 1..=3, 4..=8,
        // 9..=16, 17..=128, 129..=240, 241..=1024, multi-block >1024).
        let vectors: &[(usize, u64)] = &[
            (0, 0x2D06_8005_38D3_94C2),
            (1, 0xF319_FE2B_DFCD_FEBD),
            (2, 0x707D_066D_AA4D_AE34),
            (3, 0xD010_495D_0E93_5D14),
            (4, 0xC5D2_1DFC_093B_0787),
            (8, 0xDB2F_A1BC_8C6E_9D59),
            (9, 0x0594_03FD_EB1B_F769),
            (14, 0x13DC_28B8_70DB_B434),
            (16, 0x551C_6CBE_1AC8_2842),
            (17, 0x5F26_24BE_FC09_0EC9),
            (32, 0xA37E_A689_FB18_AB8A),
            (64, 0x9B14_0634_175C_6DF1),
            (96, 0x381D_E80E_693E_C350),
            (128, 0xDFF5_2E4D_B4C5_8CA4),
            (129, 0xDA53_1E50_5714_BA6E),
            (222, 0x256C_B462_8F2E_5BC8),
            (240, 0xF4A1_E1AB_ADB5_402F),
            (241, 0x977E_9515_77F6_2481),
            (512, 0x210A_1601_0ACA_ED21),
            (1024, 0xABCF_BD38_D569_5C08),
            (1025, 0xC3FA_B4C1_1446_3A0C),
            (2048, 0xF1CD_188A_65C0_1F96),
            (4099, 0xDAEA_99EF_3FA2_AC27),
        ];
        for &(len, expected) in vectors {
            let mut buf = pattern_buffer(len);
            let actual = xxh3_64(&buf);
            assert_eq!(actual, expected, "xxh3_64 mismatch at len={len}");
            if !buf.is_empty() {
                buf[len / 2] ^= 1;
                assert_ne!(actual, xxh3_64(&buf), "bit flip undetected at len={len}");
            }
        }
    }

    #[test]
    fn round_trip_valid_rbrp() {
        let file = sample_replay_file();
        let bytes = encode_replay_file(&file).expect("encodes");
        assert_eq!(&bytes[..4], b"RBRP");
        assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), REPLAY_FILE_FORMAT);
        assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), REPLAY_FILE_FLAGS);

        let mut validated = 0usize;
        let decoded = decode_replay_file(&bytes, &mut |_hash, _data| {
            validated += 1;
            Ok(())
        })
        .expect("decodes");
        assert_eq!(validated, 2);
        assert_eq!(decoded, file);
        assert_eq!(decoded.summary.moments[0].jump_tick(), 0);
        assert_eq!(decoded.summary.moments[1].jump_tick(), 480);

        let tables = Tables::minimal();
        assert_eq!(validate_replay_spellbooks(&decoded, &tables), Ok(()));
    }

    #[test]
    fn rejects_every_section_5_container_and_payload_error() {
        let valid = sample_replay_file();
        let bytes = encode_replay_file(&valid).expect("encodes");

        // 1. Too large (> 4 MiB)
        let huge = vec![0u8; MAX_REPLAY_FILE_BYTES + 1];
        assert!(matches!(
            decode_replay_file(&huge, &mut ok_blob),
            Err(ReplayFileError::TooLarge { .. })
        ));

        // 2. Truncated (< 20 bytes)
        assert_eq!(
            decode_replay_file(&bytes[..10], &mut ok_blob),
            Err(ReplayFileError::Truncated)
        );

        // 3. Bad magic
        let mut bad_magic = bytes.clone();
        bad_magic[0] = b'X';
        assert_eq!(
            decode_replay_file(&bad_magic, &mut ok_blob),
            Err(ReplayFileError::BadMagic(*b"XBRP"))
        );

        // 4. Unsupported format version
        let mut bad_ver = bytes.clone();
        bad_ver[4..6].copy_from_slice(&2u16.to_le_bytes());
        assert_eq!(
            decode_replay_file(&bad_ver, &mut ok_blob),
            Err(ReplayFileError::UnsupportedFormat(2))
        );

        // 5. Non-zero flags
        let mut bad_flags = bytes.clone();
        bad_flags[6..8].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(
            decode_replay_file(&bad_flags, &mut ok_blob),
            Err(ReplayFileError::UnsupportedFlags(1))
        );

        // 6. Trailing bytes (container length mismatch)
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(matches!(
            decode_replay_file(&trailing, &mut ok_blob),
            Err(ReplayFileError::LengthMismatch { .. })
        ));

        // 7. Bad checksum
        let mut bad_ck = bytes.clone();
        let last = bad_ck.len() - 1;
        bad_ck[last] ^= 0xFF;
        assert!(matches!(
            decode_replay_file(&bad_ck, &mut ok_blob),
            Err(ReplayFileError::BadChecksum { .. })
        ));

        // 8. Trailing byte inside body_len (valid container framing + checksum, invalid postcard)
        let mut inner_trailing = Vec::new();
        let mut inner_body = postcard::to_allocvec(&valid).unwrap();
        inner_body.push(0xAA);
        inner_trailing.extend_from_slice(&REPLAY_MAGIC);
        inner_trailing.extend_from_slice(&REPLAY_FILE_FORMAT.to_le_bytes());
        inner_trailing.extend_from_slice(&REPLAY_FILE_FLAGS.to_le_bytes());
        inner_trailing.extend_from_slice(&(inner_body.len() as u32).to_le_bytes());
        inner_trailing.extend_from_slice(&inner_body);
        let ck = xxh3_64(&inner_trailing);
        inner_trailing.extend_from_slice(&ck.to_le_bytes());
        assert_eq!(
            decode_replay_file(&inner_trailing, &mut ok_blob),
            Err(ReplayFileError::MalformedBody)
        );

        // Helper to build an unvalidated RBRP container around an arbitrary ReplayFile.
        let raw_wrap = |f: &ReplayFile| -> Vec<u8> {
            let body = postcard::to_allocvec(f).unwrap();
            let mut out = Vec::new();
            out.extend_from_slice(&REPLAY_MAGIC);
            out.extend_from_slice(&REPLAY_FILE_FORMAT.to_le_bytes());
            out.extend_from_slice(&REPLAY_FILE_FLAGS.to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
            let ck = xxh3_64(&out);
            out.extend_from_slice(&ck.to_le_bytes());
            out
        };

        // 9. Bad MatchConfig: unlimited action timer
        let mut unlimited = valid.clone();
        unlimited.replay.start.config.phase_ticks.action = None;
        assert!(matches!(
            decode_replay_file(&raw_wrap(&unlimited), &mut ok_blob),
            Err(ReplayFileError::InvalidMatchConfig(_))
        ));

        // 10. Bad MatchConfig: huge phase ticks
        let mut huge_phase = valid.clone();
        huge_phase.replay.start.config.phase_ticks = PhaseTicks {
            intro: 999_999,
            ..PhaseTicks::default()
        };
        assert!(matches!(
            decode_replay_file(&raw_wrap(&huge_phase), &mut ok_blob),
            Err(ReplayFileError::InvalidMatchConfig(_))
        ));

        // 11. > 432_000 ticks in log
        let mut too_long = valid.clone();
        too_long.replay.log = vec![
            LogEntry::Input {
                seat: SeatId(0),
                turn: 0,
                frames: Frames(vec![(TickInput::default(), 60_000); 8]),
            };
            1
        ];
        assert!(matches!(
            decode_replay_file(&raw_wrap(&too_long), &mut ok_blob),
            Err(ReplayFileError::InvalidLog(_))
        ));

        // 12. > 512 moments in summary
        let mut too_many_moments = valid.clone();
        too_many_moments.summary.moments = (0..=MAX_SUMMARY_MOMENTS)
            .map(|i| ReplayMoment {
                tick: i as u32,
                kind: MomentKind::Knockout,
                seat: Some(0),
                detail: "KO".into(),
            })
            .collect();
        assert!(matches!(
            decode_replay_file(&raw_wrap(&too_many_moments), &mut ok_blob),
            Err(ReplayFileError::InvalidSummary(_))
        ));

        // 13. > 64 KiB summary (within 512 moments + 512 highlights, each with max-length detail)
        let mut huge_summary = valid.clone();
        huge_summary.summary.moments = (0..MAX_SUMMARY_MOMENTS)
            .map(|i| ReplayMoment {
                tick: i as u32,
                kind: MomentKind::Knockout,
                seat: Some(0),
                detail: "A".repeat(MAX_DETAIL_CHARS),
            })
            .collect();
        assert!(matches!(
            decode_replay_file(&raw_wrap(&huge_summary), &mut ok_blob),
            Err(ReplayFileError::InvalidSummary(_))
        ));

        // 14. Bad embedded blob (rejected by injected validator)
        assert!(matches!(
            decode_replay_file(&bytes, &mut |_hash, _data| Err("corrupt map".into())),
            Err(ReplayFileError::BlobValidationFailed {
                reason, ..
            }) if reason == "corrupt map"
        ));

        // 15. Corrupted blob hash inside blob table
        let mut bad_blob_hash = valid.clone();
        bad_blob_hash.replay.blobs[0].1[0] ^= 0xFF;
        assert!(matches!(
            decode_replay_file(&raw_wrap(&bad_blob_hash), &mut ok_blob),
            Err(ReplayFileError::InvalidBlobTable { .. })
        ));

        // 16. Too many seats
        let mut too_many_seats = valid.clone();
        let extra = too_many_seats.replay.start.seats[0].clone();
        for _ in 0..MAX_SEATS {
            too_many_seats.replay.start.seats.push(extra.clone());
        }
        assert!(matches!(
            decode_replay_file(&raw_wrap(&too_many_seats), &mut ok_blob),
            Err(ReplayFileError::InvalidSeats(_))
        ));
    }

    /// Deterministic 20,000-iteration byte-mutation fuzz test over valid RBRP payloads,
    /// truncated buffers, re-checksummed mutated bodies, and random garbage inputs (§5).
    #[test]
    fn fuzz_decode_replay_file_20k_never_panics() {
        let base = encode_replay_file(&sample_replay_file()).expect("encodes");
        let mut g = Gen(0x5242_5250_0001);
        let mut accepted = 0u32;

        for i in 0..20_000u32 {
            let mut candidate: Vec<u8> = match i % 5 {
                // Mutate valid container bytes directly (tests header/length/checksum rejection).
                0 => {
                    let mut buf = base.clone();
                    let flips = 1 + g.below(6) as usize;
                    for _ in 0..flips {
                        let idx = g.below(buf.len() as u64) as usize;
                        buf[idx] ^= 1u8.wrapping_shl((g.below(8)) as u32);
                    }
                    buf
                }
                // Mutate postcard body AND recompute valid container framing + checksum so the
                // fuzzer deeply exercises postcard deserialisation & every semantic §5 check!
                1 | 2 => {
                    let body_end = base.len() - REPLAY_TRAILER_LEN;
                    let mut body = base[REPLAY_HEADER_LEN..body_end].to_vec();
                    match g.below(4) {
                        0 => {
                            let flips = 1 + g.below(8) as usize;
                            for _ in 0..flips {
                                let idx = g.below(body.len() as u64) as usize;
                                body[idx] = g.below(256) as u8;
                            }
                        }
                        1 => {
                            let cut = g.below(body.len() as u64) as usize;
                            body.truncate(cut);
                        }
                        2 => {
                            let extra = 1 + g.below(16) as usize;
                            for _ in 0..extra {
                                body.push(g.below(256) as u8);
                            }
                        }
                        _ => {
                            // Adversarial varint-bomb prefix inside valid checksummed body.
                            let len = g.below(64) as usize;
                            body = (0..len)
                                .map(|k| if k % 3 == 0 { 0xFF } else { g.below(256) as u8 })
                                .collect();
                        }
                    }
                    let mut out = Vec::with_capacity(body.len() + REPLAY_ENVELOPE_OVERHEAD);
                    out.extend_from_slice(&REPLAY_MAGIC);
                    out.extend_from_slice(&REPLAY_FILE_FORMAT.to_le_bytes());
                    out.extend_from_slice(&REPLAY_FILE_FLAGS.to_le_bytes());
                    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
                    out.extend_from_slice(&body);
                    let ck = xxh3_64(&out);
                    out.extend_from_slice(&ck.to_le_bytes());
                    out
                }
                // Truncated slices of valid payload.
                3 => {
                    let cut = g.below(base.len() as u64) as usize;
                    base[..cut].to_vec()
                }
                // Pure random garbage (0..=128 bytes).
                _ => {
                    let len = g.below(129) as usize;
                    (0..len).map(|_| g.below(256) as u8).collect()
                }
            };

            // Occasionally inject random flags/format/length mutations on top.
            if i % 37 == 0 && candidate.len() >= REPLAY_HEADER_LEN {
                candidate[6] ^= 1;
            }

            if decode_replay_file(&candidate, &mut ok_blob).is_ok() {
                accepted += 1;
            }
        }
        // Almost every mutated/garbage input should fail; sanity-check it didn't trivially accept all.
        assert!(
            accepted < 500,
            "unexpectedly accepted {accepted} mutated files"
        );
    }
}

//! `.artreplay` (`ARRP`) binary replay container, advisory summary, moment index types, and
//! untrusted validation (`docs/handoff/replays-and-inspect-spec.md` §4–§6, §10).
//!
//! # Container layout (§4)
//!
//! | Offset | Size | Field |
//! | :--- | :--- | :--- |
//! | 0 | 4 | magic `ARRP` |
//! | 4 | 2 | `format: u16` LE (1 unnamed, 2 with labels, 3 with the rules of a Live Trial) |
//! | 6 | 2 | `flags: u16` LE (= 0; non-zero rejected) |
//! | 8 | 4 | `body_len: u32` LE |
//! | 12 | `body_len` | `postcard(ReplayFile)` (no trailing bytes) |
//! | `12 + body_len` | 8 | `xxh3_64` LE over `bytes[..12 + body_len]` |
//!
//! # Untrusted validation (§5)
//!
//! [`decode_replay_file`] and [`decode_replay_file_with_roles`] enforce every structural and
//! domain invariant before handing back a [`ReplayFile`]: total size `<= 4 MiB`, exact framing,
//! checksum verification before deserialisation, memory-budgeted `postcard` decode
//! ([`MAX_REPLAY_DECODE_BYTES`]) with zero trailing bytes, `sim_id` consistency, lobby
//! `MatchConfig` range checks (rejecting unlimited or huge phase durations), seat/artificer
//! ceiling checks, `<= 432_000` ticks and capped log entries, advisory summary size (`<= 64 KiB`)
//! and moment count (`<= 512`), blob table hash/size/reference integrity, and an injected content
//! validator callback for every embedded blob.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
pub use sim::{MatchConfig, Outcome, SIM_VERSION, Spellbook, Tables};
use sim::{MatchMode, SeatId, TeamId, validate_spellbook};

use crate::{BlobHash, Ctl, LogEntry, MAX_SEATS, Replay};

mod budget;
mod legacy;

// ---------------------------------------------------------------------------------------------
// Container and validation constants

/// Fixed 4-byte magic prefix of `.artreplay` containers (§4).
pub const REPLAY_MAGIC: [u8; 4] = *b"ARRP";
/// Current `.artreplay` container format version (§4).
pub const REPLAY_FILE_FORMAT: u16 = 3;
const NAMED_FORMAT: u16 = 2;
const UNNAMED_FORMAT: u16 = 1;
/// Required flags word for every supported format (§4–§5: non-zero flags are rejected).
pub const REPLAY_FILE_FLAGS: u16 = 0;
/// Header size in bytes: `magic(4) + format(2) + flags(2) + body_len(4)`.
pub const REPLAY_HEADER_LEN: usize = 12;
/// Trailing `xxh3_64` checksum size in bytes.
pub const REPLAY_TRAILER_LEN: usize = 8;
/// Total fixed container overhead (`REPLAY_HEADER_LEN + REPLAY_TRAILER_LEN`).
pub const REPLAY_ENVELOPE_OVERHEAD: usize = REPLAY_HEADER_LEN + REPLAY_TRAILER_LEN;

/// Maximum `.artreplay` container size: 4 MiB (§5 item 1).
pub const MAX_REPLAY_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Heap budget for decoding one untrusted replay body: 64 MiB.
///
/// `postcard` materialises the whole [`ReplayFile`] before [`decode_replay_file`] can apply the
/// §5 caps, and a value can be ~40x larger in memory than on the wire (a 3-byte `Ctl::Forfeit`
/// log entry fills a 112-byte `LogEntry` slot on 64-bit), so the decode is charged against this
/// budget as it goes and fails with [`ReplayFileError::DecodeBudgetExceeded`] once it is spent.
/// The charge tracks real heap closely: modelled `Vec` capacity (std's doubling), `Box` contents,
/// and string/byte lengths (see `replay_file/budget.rs`).
///
/// Why 64 MiB: the heaviest file a real recording can produce is a turn-based match logged up to
/// [`MAX_REPLAY_TICKS`]. Input entries are flushed every `BATCH_TICKS` (4) ticks, so that is about
/// 108k `LogEntry::Input`s, each a 112-byte slot plus a 4-run `Frames` buffer (4 x 80 B), with
/// the rest of the 4 MiB file filled by blobs: it charges 50.2 MiB on 64-bit (measured by
/// `longest_legit_shaped_replay_fits_the_decode_budget`, built from the SIM 18 fixture's log).
/// 64 MiB keeps every such file decoding as before with over 25% headroom; a 24-32 MiB budget would
/// reject legitimate replays longer than roughly 50-70 minutes of logged play. A file the
/// structural caps admit but no recorder writes (e.g. `MAX_LOG_ENTRIES` one-tick input entries)
/// may now be refused. Peak real heap for a hostile file stays below ~1.5x the budget: charged
/// capacity is what `Vec` really reserves, plus at most the old buffer a growing `Vec` holds while
/// `realloc` copies (half the new one). Peaks are measured in
/// `crates/harness/tests/replay_decode_budget.rs`.
pub const MAX_REPLAY_DECODE_BYTES: usize = 64 * 1024 * 1024;
/// Maximum replay duration: 432 000 ticks (2 hours at 60 Hz, §5 item 5).
pub const MAX_REPLAY_TICKS: u32 = 432_000;
/// Maximum canonical log entries in a replay (§5 item 5).
pub const MAX_LOG_ENTRIES: usize = 200_000;
/// Maximum RLE runs inside a single `LogEntry::Input`.
pub const MAX_FRAME_RUNS_PER_ENTRY: usize = 4_096;

/// Whether a live (`Bundle`) log's bundles follow one another with no tick gap: the first starts
/// at tick 0 and each next begins exactly `BUNDLE_TICKS` later, as the sequencer always writes
/// them. A real recording is always contiguous (a seat leaving is a `ctl` inside a bundle, not a
/// skipped tick; a reload replays from the Start). A gap, or a first tick far ahead, would let a
/// replay driver — which ignores `first_tick` and plays sequentially — show a match that never
/// happened, so an import must refuse it. Logs with no `Bundle` (Turn-Based) are trivially true.
pub fn live_bundles_contiguous(log: &[LogEntry]) -> bool {
    let mut next: u32 = 0;
    for entry in log {
        if let LogEntry::Bundle { first_tick, .. } = entry {
            if *first_tick != next {
                return false;
            }
            next = next.saturating_add(crate::BUNDLE_TICKS);
        }
    }
    true
}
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

/// Payload encoded inside an `ARRP` container (§4).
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

/// Why an untrusted `.artreplay` payload was rejected (§5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayFileError {
    /// Total file size exceeds [`MAX_REPLAY_FILE_BYTES`] (4 MiB).
    TooLarge { len: usize, max: usize },
    /// Container is shorter than [`REPLAY_ENVELOPE_OVERHEAD`] (20 bytes).
    Truncated,
    /// Leading 4 bytes are not `ARRP`.
    BadMagic([u8; 4]),
    /// Container format is newer than this reader or unrecognized.
    UnsupportedFormat(u16),
    /// Container `flags` is non-zero.
    UnsupportedFlags(u16),
    /// Header `body_len` does not match `bytes.len() - 20` (truncated or trailing bytes).
    LengthMismatch { declared: u32, actual: usize },
    /// Trailing `xxh3_64` checksum mismatch.
    BadChecksum { expected: u64, computed: u64 },
    /// Postcard decode failed or trailing bytes remained inside `body_len`.
    MalformedBody,
    /// Decoding the body would need more than `budget` ([`MAX_REPLAY_DECODE_BYTES`]) bytes of
    /// memory: a hostile file packing many tiny wire values that expand in memory.
    DecodeBudgetExceeded { budget: usize },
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
            ReplayFileError::DecodeBudgetExceeded { budget } => write!(
                f,
                "replay body needs more than {budget} bytes of memory to decode"
            ),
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

/// Validates and encodes a [`ReplayFile`] into the canonical `ARRP` binary container (§4).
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

/// Strict §5 untrusted decoder for `.artreplay` (`ARRP`) files.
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
    if !matches!(format, UNNAMED_FORMAT | NAMED_FORMAT | REPLAY_FILE_FORMAT) {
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
    let file = decode_budgeted_body(format, body, MAX_REPLAY_DECODE_BYTES)?;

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

/// Decodes a `postcard(ReplayFile)` body with no trailing bytes, charging the decode against a
/// `budget`-byte memory budget (see [`MAX_REPLAY_DECODE_BYTES`]). Valid bodies decode to exactly
/// what `postcard::from_bytes` would produce.
fn decode_budgeted_body(
    format: u16,
    body: &[u8],
    budget: usize,
) -> Result<ReplayFile, ReplayFileError> {
    let meter = budget::Budget::new(budget);
    let mut de = postcard::Deserializer::from_bytes(body);
    let reader = budget::BudgetDeserializer::new(&mut de, &meter);
    let decoded = match format {
        UNNAMED_FORMAT => legacy::File::deserialize(reader).and_then(|file| {
            meter.charge(file.upgrade_cost())?;
            Ok(file.upgrade())
        }),
        NAMED_FORMAT => legacy::NamedFile::deserialize(reader).map(legacy::NamedFile::upgrade),
        REPLAY_FILE_FORMAT => ReplayFile::deserialize(reader),
        _ => return Err(ReplayFileError::UnsupportedFormat(format)),
    };
    let file = match decoded {
        Ok(file) => file,
        Err(_) if meter.exhausted() => {
            return Err(ReplayFileError::DecodeBudgetExceeded { budget });
        }
        Err(_) => return Err(ReplayFileError::MalformedBody),
    };
    let trailing = de.finalize().map_err(|_| ReplayFileError::MalformedBody)?;
    if !trailing.is_empty() {
        return Err(ReplayFileError::MalformedBody);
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
        if !Spellbook::display_name_ok(&seat.spellbook.name) || !seat.spellbook.spell_names_ok() {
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
            LogEntry::Start(_) | LogEntry::OpenStart { .. } => {
                return Err(ReplayFileError::InvalidLog(
                    "unexpected Start entry in replay log",
                ));
            }
            LogEntry::Bundle { inputs, ctl, .. } => {
                if inputs.len() > usize::from(MAX_SEATS) || ctl.len() > usize::from(MAX_SEATS) * 2 {
                    return Err(ReplayFileError::InvalidLog("bundle exceeds seat cap"));
                }
                for frames in inputs {
                    if frames.0.len() > MAX_FRAME_RUNS_PER_ENTRY {
                        return Err(ReplayFileError::InvalidLog(
                            "bundle input exceeds MAX_FRAME_RUNS_PER_ENTRY",
                        ));
                    }
                    for &(_, run) in &frames.0 {
                        if run == 0 {
                            return Err(ReplayFileError::InvalidLog("zero-length RLE frame run"));
                        }
                    }
                }
                total_input_ticks =
                    total_input_ticks.saturating_add(u64::from(crate::BUNDLE_TICKS));
                if total_input_ticks > u64::from(MAX_REPLAY_TICKS) {
                    return Err(ReplayFileError::InvalidLog(
                        "total logged input ticks exceed MAX_REPLAY_TICKS",
                    ));
                }
                for c in ctl {
                    check_joined_book(c)?;
                    let seat = match c {
                        Ctl::Forfeit(s)
                        | Ctl::SeatLeft(s)
                        | Ctl::Concede(s)
                        | Ctl::SeatJoined { seat: s, .. } => *s,
                    };
                    if usize::from(seat.0) >= usize::from(MAX_SEATS) {
                        return Err(ReplayFileError::InvalidLog(
                            "bundle control seat out of bounds",
                        ));
                    }
                }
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
                check_joined_book(ctl)?;
                let seat = match ctl {
                    Ctl::Forfeit(s)
                    | Ctl::SeatLeft(s)
                    | Ctl::Concede(s)
                    | Ctl::SeatJoined { seat: s, .. } => *s,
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

fn check_joined_book(ctl: &Ctl) -> Result<(), ReplayFileError> {
    if let Ctl::SeatJoined { start, .. } = ctl
        && !crate::room_live::valid_spellbook_wire(&start.spellbook)
    {
        return Err(ReplayFileError::InvalidLog("invalid joining spellbook"));
    }
    Ok(())
}

// Summary captions may be absent. Nonempty text must be safe to place
// beside player labels, shortcut numbers and damage in a shared UI line.
fn valid_text(s: &str, max_chars: usize) -> bool {
    s.is_empty() || sim::init::display_text_ok(s, max_chars)
}

// ---------------------------------------------------------------------------------------------
// XXH3_64 (seed 0): the workspace `xxhash-rust`, the one XXH3 implementation (also `sim::sim_id`,
// the content hash and the profile checksum).

pub use xxhash_rust::xxh3::xxh3_64;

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
        assert_eq!(&bytes[..4], b"ARRP");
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
            Err(ReplayFileError::BadMagic(*b"XRRP"))
        );

        // 4. Unsupported format version
        let mut bad_ver = bytes.clone();
        bad_ver[4..6].copy_from_slice(&4u16.to_le_bytes());
        assert_eq!(
            decode_replay_file(&bad_ver, &mut ok_blob),
            Err(ReplayFileError::UnsupportedFormat(4))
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

        // Helper to build an unvalidated ARRP container around an arbitrary ReplayFile.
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

    /// Deterministic 20,000-iteration byte-mutation fuzz test over valid ARRP payloads,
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

    // -----------------------------------------------------------------------------------------
    // M1: memory-budgeted body decode. Peak-heap measurements live in
    // `crates/harness/tests/replay_decode_budget.rs` (a counting allocator needs `unsafe`).

    fn legacy_fixture() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/replays/legacy/sim18-apothecary.artreplay"
        ))
        .expect("legacy fixture present")
    }

    fn container(body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(body.len() + REPLAY_ENVELOPE_OVERHEAD);
        out.extend_from_slice(&REPLAY_MAGIC);
        out.extend_from_slice(&REPLAY_FILE_FORMAT.to_le_bytes());
        out.extend_from_slice(&REPLAY_FILE_FLAGS.to_le_bytes());
        out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        out.extend_from_slice(body);
        let ck = xxh3_64(&out);
        out.extend_from_slice(&ck.to_le_bytes());
        out
    }

    fn varint(mut n: usize, out: &mut Vec<u8>) {
        while n >= 0x80 {
            out.push((n as u8) | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    }

    /// `sample_replay_file()` with `log = [head ++ varint(count) ++ item * count ++ tail]` spliced
    /// in as raw postcard bytes, so the hostile file never exists as an in-memory `ReplayFile`.
    /// With `head` empty the items are whole log entries and `count` is the log length.
    fn spliced(head: &[u8], count: usize, item: &[u8], tail: &[u8]) -> Vec<u8> {
        let mut base = sample_replay_file();
        base.replay.log.clear();
        base.replay.turn_hashes.clear();
        let mut body = postcard::to_allocvec(&base).unwrap();
        // ... log: varint(0), turn_hashes: varint(0) end the body.
        assert_eq!(body.split_off(body.len() - 2), [0, 0]);
        if head.is_empty() {
            varint(count, &mut body);
        } else {
            body.push(1);
            body.extend_from_slice(head);
            varint(count, &mut body);
        }
        for _ in 0..count {
            body.extend_from_slice(item);
        }
        body.extend_from_slice(tail);
        body.push(0); // turn_hashes
        let bytes = container(&body);
        assert!(
            bytes.len() <= MAX_REPLAY_FILE_BYTES,
            "{} bytes",
            bytes.len()
        );
        bytes
    }

    /// Smallest budget `decode_budgeted_body` accepts `body` under.
    fn min_budget(body: &[u8]) -> usize {
        min_budget_for(REPLAY_FILE_FORMAT, body)
    }

    fn min_budget_for(format: u16, body: &[u8]) -> usize {
        let (mut lo, mut hi) = (0usize, MAX_REPLAY_DECODE_BYTES);
        assert!(decode_budgeted_body(format, body, hi).is_ok());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if decode_budgeted_body(format, body, mid).is_ok() {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        lo
    }

    fn assert_budget_error(bytes: &[u8]) {
        assert_eq!(
            decode_replay_file(bytes, &mut ok_blob).map(|_| ()),
            Err(ReplayFileError::DecodeBudgetExceeded {
                budget: MAX_REPLAY_DECODE_BYTES
            })
        );
    }

    #[test]
    fn hostile_tiny_entry_logs_exhaust_the_decode_budget() {
        let forfeit = postcard::to_allocvec(&LogEntry::Ctl(Ctl::Forfeit(SeatId(0)))).unwrap();
        assert_eq!(forfeit, [2, 0, 0]);
        assert_budget_error(&spliced(&[], 1_350_000, &forfeit, &[]));

        let empty_bundle = postcard::to_allocvec(&LogEntry::Bundle {
            first_tick: 0,
            ctl: Vec::new(),
            inputs: Vec::new(),
        })
        .unwrap();
        assert_eq!(empty_bundle, [4, 0, 0, 0]);
        assert_budget_error(&spliced(&[], 1_000_000, &empty_bundle, &[]));

        // One Bundle { first_tick: 0, ctl: [], inputs: [Frames([]); 4M] }.
        let one_frame = postcard::to_allocvec(&LogEntry::Bundle {
            first_tick: 0,
            ctl: Vec::new(),
            inputs: vec![Frames(Vec::new())],
        })
        .unwrap();
        assert_eq!(one_frame, [4, 0, 0, 1, 0]);
        assert_budget_error(&spliced(&[4, 0, 0], 4_000_000, &[0], &[]));
    }

    /// `Box<SeatStart>` in `Ctl::SeatJoined` is invisible to a deserializer; the charge must still
    /// include every boxed `SeatStart`, not just the 16-byte `Ctl` slot.
    #[test]
    fn boxed_seat_starts_are_charged() {
        let seat = sample_replay_file().replay.start.seats[0].clone();
        let ctl = postcard::to_allocvec(&Ctl::SeatJoined {
            seat: SeatId(0),
            start: Box::new(seat),
            at: None,
        })
        .unwrap();
        let n = 10_000;
        // Bundle { first_tick: 0, ctl: [SeatJoined; n], inputs: [] }
        let bytes = spliced(&[4, 0], n, &ctl, &[0]);
        let body = &bytes[REPLAY_HEADER_LEN..bytes.len() - REPLAY_TRAILER_LEN];
        let need = min_budget(body);
        let boxed = n * (std::mem::size_of::<SeatStart>() - std::mem::size_of::<usize>());
        println!("{n} boxed SeatJoined charge {need} B (boxed SeatStarts alone: {boxed} B)");
        assert!(need > boxed, "{need} B charged");
    }

    #[test]
    fn budgeted_decode_matches_plain_postcard_and_legit_files_charge_little() {
        let bytes = legacy_fixture();
        let body = &bytes[REPLAY_HEADER_LEN..bytes.len() - REPLAY_TRAILER_LEN];
        let plain: legacy::File = postcard::from_bytes(body).unwrap();
        let upgraded = plain.upgrade();
        assert!(
            upgraded
                .replay
                .start
                .seats
                .iter()
                .all(|s| !s.spellbook.has_spell_names())
        );
        assert_eq!(
            decode_budgeted_body(UNNAMED_FORMAT, body, MAX_REPLAY_DECODE_BYTES),
            Ok(upgraded)
        );
        let need = min_budget_for(UNNAMED_FORMAT, body);
        println!("legacy SIM 18 fixture charges {need} B");
        assert!(need < 1024 * 1024, "fixture charges {need} B");
        assert_eq!(
            decode_budgeted_body(UNNAMED_FORMAT, body, need - 1),
            Err(ReplayFileError::DecodeBudgetExceeded { budget: need - 1 })
        );

        let sample = encode_replay_file(&sample_replay_file()).unwrap();
        let sample_body = &sample[REPLAY_HEADER_LEN..sample.len() - REPLAY_TRAILER_LEN];
        assert_eq!(
            decode_budgeted_body(REPLAY_FILE_FORMAT, sample_body, MAX_REPLAY_DECODE_BYTES),
            Ok(sample_replay_file())
        );
    }

    #[test]
    fn named_replay_keeps_every_display_slot_and_rejects_unsafe_labels() {
        let mut file = sample_replay_file();
        file.replay.start.seats[0].spellbook.spell_names[6] = "Fjord ✦".into();
        let bytes = encode_replay_file(&file).unwrap();
        assert_eq!(decode_replay_file(&bytes, &mut ok_blob).unwrap(), file);
        for invalid in ["bidi\u{202e}", "first\nsecond", "123456789012345678901"] {
            file.replay.start.seats[0].spellbook.spell_names[6] = invalid.into();
            assert!(encode_replay_file(&file).is_err());
            let raw = container(&postcard::to_allocvec(&file).unwrap());
            assert!(decode_replay_file(&raw, &mut ok_blob).is_err());
        }
    }

    #[test]
    fn max_log_entries_fit_the_decode_budget() {
        let forfeit = postcard::to_allocvec(&LogEntry::Ctl(Ctl::Forfeit(SeatId(0)))).unwrap();
        let bytes = spliced(&[], MAX_LOG_ENTRIES, &forfeit, &[]);
        let body = &bytes[REPLAY_HEADER_LEN..bytes.len() - REPLAY_TRAILER_LEN];
        let need = min_budget(body);
        println!("{MAX_LOG_ENTRIES} Ctl::Forfeit entries charge {need} B");
        let file = decode_replay_file(&bytes, &mut ok_blob).expect("ceiling log decodes");
        assert_eq!(file.replay.log.len(), MAX_LOG_ENTRIES);
    }

    /// The heaviest legitimately shaped file: the SIM 18 fixture's turn-based log repeated up to
    /// `MAX_REPLAY_TICKS`, with the rest of the 4 MiB file filled by a level and two skin blobs.
    /// [`MAX_REPLAY_DECODE_BYTES`] is sized from what this charges.
    #[test]
    fn longest_legit_shaped_replay_fits_the_decode_budget() {
        let bytes = legacy_fixture();
        let body = &bytes[REPLAY_HEADER_LEN..bytes.len() - REPLAY_TRAILER_LEN];
        let mut file = postcard::from_bytes::<legacy::File>(body)
            .unwrap()
            .upgrade();
        let ticks: u32 = file
            .replay
            .log
            .iter()
            .map(|e| match e {
                LogEntry::Input { frames, .. } => {
                    frames.0.iter().map(|&(_, run)| u32::from(run)).sum()
                }
                _ => 0,
            })
            .sum();
        let repeats = (MAX_REPLAY_TICKS / ticks) as usize;
        let one = std::mem::take(&mut file.replay.log);
        for _ in 0..repeats {
            file.replay.log.extend(one.iter().cloned());
        }
        // Fill the rest of the 4 MiB file with three blobs (level, two skins).
        let log_only = encode_replay_file(&file)
            .expect("log-only file encodes")
            .len();
        let each = ((MAX_REPLAY_FILE_BYTES - log_only - 128) / 3).min(MAX_EMBEDDED_BLOB_BYTES);
        let blob = |salt: u8| -> (BlobHash, Vec<u8>) {
            let mut data = pattern_buffer(each);
            data[0] = salt;
            (BlobHash::of(&data), data)
        };
        let (level, skin0, skin1) = (blob(1), blob(2), blob(3));
        file.replay.start.level = level.0;
        file.replay.start.seats[0].skin = Some(skin0.0);
        file.replay.start.seats[1].skin = Some(skin1.0);
        file.replay.blobs = vec![level, skin0, skin1];
        file.replay.blobs.sort_by_key(|(h, _)| *h);

        let bytes = encode_replay_file(&file).expect("legit-shaped file encodes");
        let body = &bytes[REPLAY_HEADER_LEN..bytes.len() - REPLAY_TRAILER_LEN];
        let need = min_budget(body);
        println!(
            "{} log entries ({repeats} x fixture), {} B on disk, charge {need} B",
            file.replay.log.len(),
            bytes.len()
        );
        // At least 20% headroom under the budget.
        assert!(
            need + need / 5 < MAX_REPLAY_DECODE_BYTES,
            "legit-shaped file charges {need} B"
        );
        assert_eq!(decode_replay_file(&bytes, &mut ok_blob), Ok(file));
    }
}

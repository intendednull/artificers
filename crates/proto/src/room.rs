//! [`RoomCore`]: the pure sequencer (tech §4.3). The relay and the P2P host tab run the same
//! code; the host owns transports and the clock and calls [`RoomCore::handle`],
//! [`RoomCore::closed`] and [`RoomCore::tick`] with `now` in milliseconds.
//!
//! `RoomCore` never simulates and never decodes content. It orders the log, owns the lobby,
//! enforces seat ownership and turn order, tracks turn boundaries by `TurnHash` quorum, detects
//! desyncs, and enforces deadlines. It has no clock, randomness or I/O: the host passes `now`
//! and, with every message, 16 fresh random bytes (OS generator on the relay,
//! `crypto.getRandomValues` in a tab, fixed values in tests), which become a seat token or a
//! match seed when the message needs one. The same calls produce the same outputs.

use serde::{Deserialize, Serialize};
use sim::{MatchMode, SeatId, SpellRef, Spellbook, TeamId, TombstoneMask, UtilityId};

use crate::history::TurnLog;
use crate::lockstep::BATCH_TICKS;
use crate::{
    BlobHash, BotKind, ClientMsg, ConnId, Ctl, ErrorCode, LevelAck, LobbyOp, LobbySeat, LobbyState,
    LogEntry, MAX_SEATS, MAX_SPECTATORS, MatchStart, PROTO_VERSION, Role, RoomCode, SeatKind,
    SeatStart, SeatToken, Seq, ServerMsg, Turn, TurnHash, decode, decode_client,
};

mod trials;
mod watching;
use crate::WatchKey;
use watching::{Asked, Watcher};
mod delayed;
use delayed::Delay;
pub(crate) use trials::Presence;
pub use trials::{TrialEnd, TrialReport, TrialWinner};

/// Handoff wire format version carried in [`RoomCore::export`] alongside [`PROTO_VERSION`].
pub const HANDOFF_VERSION: u16 = 2;
/// Fixed magic prefix of [`RoomCore::export`] payloads.
const HANDOFF_MAGIC: [u8; 4] = *b"ARHO";
/// Header length: magic (4) + handoff version (2) + proto version (2).
const HANDOFF_HEADER_LEN: usize = 8;

/// Why [`RoomCore::import`] refused a handoff payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportError {
    /// Handoff format version, [`PROTO_VERSION`], or `sim_id` does not match this build.
    VersionMismatch,
    /// Truncated, wrong magic, trailing bytes, or inconsistent room state.
    Malformed,
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::VersionMismatch => f.write_str("room handoff version mismatch"),
            ImportError::Malformed => f.write_str("malformed room handoff payload"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Largest single blob (a level or skin) a room stores.
pub const MAX_BLOB_BYTES: usize = 1 << 20;
/// All blobs of a room together, complete and partial.
pub const MAX_ROOM_BLOB_BYTES: usize = 8 << 20;
/// Upper bound for the art blob referenced by an open-session seat. Mirrors
/// content::skin::SKIN_BLOB_MAX. The selected map still uses MAX_BLOB_BYTES.
pub const MAX_OPEN_SKIN_BYTES: usize = 1024;
/// Every canonical skin stores 512 raw pixel indices before metadata. A separate
/// count ceiling prevents anonymous tiny values from bypassing the byte budget.
const MAX_OPEN_BLOBS: usize = 1 + MAX_ROOM_BLOB_BYTES / 512;
const MAX_MATCH_BLOBS: usize = 64;
const MAX_PARTIAL_UPLOADS: usize = 4;
/// Bytes per forwarded `ServerMsg::Blob` chunk (under [`MAX_BLOB_MSG`] with headers).
pub const BLOB_CHUNK: usize = 60 * 1024;
/// Inputs for the next turn held for one seat until its turn starts: everything a page may send before it waits for
/// the room. With fewer, the rest was lost whenever another page's turn hash came seconds late, as while it catches up
/// after a reload. The sender took the turn for finished, and everybody waited for its deadline.
const MAX_EARLY_INPUTS: usize = MAX_EARLY_TICKS.div_ceil(BATCH_TICKS) + 20;
/// Ticks in them.
const MAX_EARLY_TICKS: usize = crate::lockstep::MAX_UNCONFIRMED_TICKS;
/// Late disagreements a room remembers, each of them once.
const MAX_DESYNCS: usize = 64;
/// The longest log of a turn-based match: more than two hours of moves without a pause. Then the match ends without
/// a result.
pub const MAX_TURN_LOG_BYTES: usize = 4 << 20;
/// A match may come from another server with a longer one, up to this. It goes on with what it has.
pub const MAX_MOVED_TURN_LOG_BYTES: usize = 8 << 20;
/// Space beside the log of every match for input ahead of its turn. Only three seats can have any: with four players
/// who disagree about the next turn, no majority is left, and the match is over.
pub const HELD_INPUT_BYTES: usize = 112 << 10;
const _: () = assert!(
    3 * (MAX_EARLY_INPUTS * size_of::<(ConnId, SeatId, crate::Frames)>()
        + MAX_EARLY_TICKS * size_of::<(sim::TickInput, u16)>())
        <= HELD_INPUT_BYTES
);
/// What a turn-based match has for itself from its start to its end, whatever the others use, [`HELD_INPUT_BYTES`]
/// included. Without it, it doesn't start.
pub const TURN_LOG_RESERVE: usize = 256 << 10;
/// Turn-hash records kept for late desync detection.
const HASH_TURNS_KEPT: u32 = 4;
/// Interactive ticks per turn when the action timer is unlimited (bounds the log).
const UNLIMITED_TURN_TICKS: u32 = 60 * 60 * 10;
/// Minimum wait (ms) for `TurnHash` reports after a turn is forfeited.
const MIN_HASH_WAIT_MS: u64 = 45_000;

/// Wait allowance (ms) for `TurnHash` reports once a turn is forfeited:
/// `max(45 s, 3 * (chaos_cap + resolve) / 60 s + 15 s)`.
fn hash_wait_ms(config: &sim::MatchConfig) -> u64 {
    let t = &config.phase_ticks;
    let rem_ticks = u64::from(t.chaos_cap).saturating_add(u64::from(t.resolve));
    rem_ticks
        .saturating_mul(3_000)
        .div_ceil(u64::from(sim::TICKS_PER_SECOND))
        .saturating_add(15_000)
        .max(MIN_HASH_WAIT_MS)
}

/// Who hosts the room; only affects admin migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomKind {
    /// Fly relay: the admin role passes to the lowest owned seat if the admin leaves.
    Relay,
    /// A browser tab hosting over WebRTC; the match ends if the host leaves (tech §4.6).
    P2pHost,
    /// In-process hot-seat / versus-bot over `Loopback`.
    Local,
}

/// Per-connection token bucket (tech §4.3 "per-connection rate limits").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateLimit {
    pub per_sec: u32,
    pub burst: u32,
}

/// Refills a token bucket (thousandths of a message) at `per_sec` up to `burst` and takes one
/// message's worth if it holds one.
fn take_from(bucket: &mut u64, refilled: &mut u64, now: u64, per_sec: u32, burst: u32) -> bool {
    let dt = now.saturating_sub(*refilled);
    *bucket = bucket
        .saturating_add(dt.saturating_mul(u64::from(per_sec)))
        .min(u64::from(burst) * 1000);
    *refilled = now.max(*refilled);
    if *bucket >= 1000 {
        *bucket -= 1000;
        true
    } else {
        false
    }
}

/// Room settings chosen by the host.
#[derive(Clone, Debug)]
pub struct RoomConfig {
    pub room: RoomCode,
    pub kind: RoomKind,
    /// The room's `sim_id`; `None` lets the first `Hello` fix it.
    pub sim_id: Option<u64>,
    /// Think allowance for the admin's Easy/Tactical bot seats (tech §4.3, default 45 s).
    pub bot_think_ms: u64,
    /// Largest `LobbyOp::SetLlmThink` the room accepts, seconds (default 600).
    pub llm_think_max_s: u16,
    /// Silence before a connection is closed and its seats become ownerless, and time an ownerless
    /// active seat may be gone before its turn forfeits (default 10 s; tech §4.3).
    pub leave_grace_ms: u64,
    /// How long an ownerless seat (its socket closed or timed out after `leave_grace_ms`) may stay
    /// away before it is logged as `SeatLeft` (default 120 s on relay for mobile backgrounding,
    /// 10 s on P2P where links cannot reconnect; Fable mobile ruling §2). In the lobby: how long a
    /// relay room keeps its host's role and seat, and the seat of a player who is ready.
    pub away_grace_ms: u64,
    /// How long the lobby keeps the seat of an absent guest who is not ready (default 30 s, never
    /// more than `away_grace_ms`).
    pub unready_grace_ms: u64,
    pub rate: RateLimit,
    /// `LiveInput`'s own limit, per active seat a connection drives, in a Live Trial or an
    /// open session. A client sends one per driven seat on every frame with a tick (about 60 a
    /// second each), and a host drives its bots' seats too: sharing [`Self::rate`] dropped
    /// almost every bot input (`docs/handoff/live-netcode-options.md` §10). `LiveInput` the room
    /// would refuse (another phase, a bad or unowned seat, a malformed batch) spends `rate`.
    pub live_rate: RateLimit,
    /// Bounded Live / Open-Session input log ring length in ticks (default 10,800 = 3 min).
    pub live_log_ring_ticks: u32,
    /// Below this tick count, late Lab joiners replay the log instead of requesting a donor snapshot
    /// (default 1,800 = 30 s, `hub-spec.md` §5.2).
    pub fast_forward_max_ticks: u32,
    /// Time a snapshot donor has after `target_tick` to send `SnapshotBegin` (default 3 s).
    pub donor_begin_timeout_ms: u64,
    /// Time a snapshot donor has after `SnapshotBegin` to finish streaming chunks (default 15 s).
    pub donor_finish_timeout_ms: u64,
    /// Joiners arriving within this window share one pending snapshot transfer (default 5 s).
    pub snapshot_coalesce_ms: u64,
    /// Hidden tab duration before leaving a seat in an open session (default 30 s).
    pub hidden_tab_leave_ms: u64,
    /// Minimum interval between open-session epoch restarts (default 10 s).
    pub epoch_restart_cooldown_ms: u64,
    /// Minimum interval between distinct non-failover snapshot transfers per room (default 2 s).
    pub snapshot_req_cooldown_ms: u64,
}

impl RoomConfig {
    pub fn new(room: RoomCode, kind: RoomKind) -> RoomConfig {
        let leave_grace_ms = 10_000;
        let away_grace_ms = if kind == RoomKind::P2pHost {
            leave_grace_ms
        } else {
            120_000
        };
        RoomConfig {
            room,
            kind,
            sim_id: None,
            bot_think_ms: 45_000,
            llm_think_max_s: 600,
            leave_grace_ms,
            away_grace_ms,
            unready_grace_ms: 30_000,
            rate: RateLimit {
                per_sec: 60,
                burst: 120,
            },
            live_rate: RateLimit {
                per_sec: 120,
                burst: 240,
            },
            live_log_ring_ticks: crate::LIVE_LOG_RING_TICKS,
            fast_forward_max_ticks: crate::FAST_FORWARD_LOG_TICKS,
            donor_begin_timeout_ms: crate::DONOR_BEGIN_TIMEOUT_MS,
            donor_finish_timeout_ms: crate::DONOR_FINISH_TIMEOUT_MS,
            snapshot_coalesce_ms: crate::SNAPSHOT_COALESCE_MS,
            hidden_tab_leave_ms: crate::HIDDEN_TAB_LEAVE_MS,
            epoch_restart_cooldown_ms: crate::EPOCH_RESTART_COOLDOWN_MS,
            snapshot_req_cooldown_ms: crate::SNAPSHOT_REQ_COOLDOWN_MS,
        }
    }
}

/// One instruction for the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Send(ConnId, ServerMsg),
    /// Close this connection (after sending anything queued before it).
    Close(ConnId),
}

/// Where the room is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomPhase {
    Lobby,
    Playing {
        turn: Turn,
        active: SeatId,
    },
    /// Running on the 60 Hz Live sequencer (`Live Trial` or `Open Session`).
    Live {
        tick: u32,
        epoch: u32,
        open_session: bool,
    },
    /// Ended by quorum (`next_seat: None` or Live `ended: true`).
    Over,
    /// Ended as no-contest.
    Desynced {
        turn: Turn,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Conn {
    watcher: Option<Watcher>,
    pub(crate) delayed: bool,
    pub(crate) files: std::collections::VecDeque<BlobHash>,
    pub(crate) file_offset: usize,
    pub(crate) delivery_since: Option<u64>,
    pub(crate) file_progress: Option<(u64, usize, usize)>,
    pub(crate) snapshot_after_files: bool,
    pub(crate) id: ConnId,
    pub(crate) role: Role,
    pub(crate) name: String,
    /// The client identity's token (players only).
    pub(crate) token: Option<SeatToken>,
    pub(crate) last_heard: u64,
    /// Rate-limit bucket in thousandths of a message.
    pub(crate) bucket: u64,
    pub(crate) refilled: u64,
    /// `LiveInput` buckets per seat (thousandths of a message) and when each was refilled.
    pub(crate) live_buckets: [(u64, u64); MAX_SEATS as usize],
    pub(crate) limited: bool,
    /// `true` while waiting for a donor snapshot (live bundles are held back until snapshot completes).
    pub(crate) syncing_snapshot: bool,
    /// Next canonical log `Seq` waiting to be paged to this connection (`None` when caught up).
    pub(crate) replay_next_seq: Option<Seq>,
    /// When a pending turn-based replay first got zero send budget; closed after `leave_grace_ms`.
    pub(crate) replay_stalled_since: Option<u64>,
    /// Timestamp (ms) when this connection became caught up (`Hello`, or end of queued files and
    /// history replay, whichever is later).
    pub(crate) ready_at: u64,
    /// When the client reported its tab hidden (`None` while visible).
    pub(crate) hidden_since: Option<u64>,
    /// Number of `SnapshotReject`s received from this connection (anti-DoS cap).
    pub(crate) snapshot_rejects: u8,
    /// `true` once ejected for hash desync; never eligible as a snapshot donor until epoch reset.
    pub(crate) ejected: bool,
    /// `true` once caught violating relay snapshot bounds or timing out as a donor this epoch.
    pub(crate) bad_donor: bool,
    /// Donors this joiner has already rejected via `SnapshotReject` (bounded by reject cap).
    pub(crate) rejected_donors: Vec<ConnId>,
    /// An upload belongs to one transport. A drop or token takeover frees all
    /// partials without letting another player append to an abandoned prefix.
    pub(crate) uploads: Vec<(BlobHash, Vec<u8>)>,
    /// One completed outfit waiting for EnterSeat. An unannounced upload never
    /// enters shared history and never generates traffic to other connections.
    pub(crate) staged_skin: Option<(BlobHash, Vec<u8>)>,
    /// How often rows had moved when it got its `Welcome`: it has never seen the lobby before that.
    pub(crate) moves_seen: u64,
    /// Which of [`RoomCore::told`] this connection has, from its `Welcome` or since. 0: none.
    pub(crate) lobby: u64,
}

impl Conn {
    /// `true` while this connection still has queued files or history catch-up to receive.
    pub(crate) fn catching_up(&self) -> bool {
        !self.files.is_empty() || self.replay_next_seq.is_some()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Seat {
    pub(crate) s: LobbySeat,
    /// The owning identity; `None` for an unclaimed `LlmHarness` slot.
    pub(crate) token: Option<SeatToken>,
    /// When the owner dropped (close or silence).
    pub(crate) gone_since: Option<u64>,
    /// Lobby: when the owner came back the last time, and since when they had been gone.
    pub(crate) came_back: Option<(u64, u64)>,
    /// Lobby: the seat's row at that time. A page takes the seat in this row for its own until it
    /// loads again, so the seat has to be there when its player returns.
    pub(crate) row: u8,
    /// Out of the match (`SeatLeft` or `Concede` logged, or vacated in Open Session).
    pub(crate) out: bool,
    /// Spawn points of the current level as this seat's client reported them
    /// ([`LobbyOp::LevelOk`]); `None` until then, or after a plain `BlobOk`.
    pub(crate) level_spawns: Option<u8>,
}

#[derive(Clone, Debug)]
pub(crate) struct Play {
    turn: Turn,
    active: SeatId,
    deadline: Option<u64>,
    /// Start timestamp (ms) of the post-forfeit `TurnHash` wait once a connected voter has
    /// reported for this turn.
    hash_wait_since: Option<u64>,
    /// The active seat's turn is forfeited: later input for it is dropped.
    forfeited: bool,
    /// Input ticks logged this turn.
    ticks: u32,
    /// `(turn, conn, hash)` for recent turns.
    /// Votes keyed by the voter's identity token, so they survive a reconnect.
    hashes: Vec<(SeatToken, TurnHash)>,
    /// Current-turn hashes from connections that check but do not vote.
    checks: Vec<(ConnId, TurnHash)>,
    /// Decided hashes of recent turns, for late dissent.
    canon: Vec<TurnHash>,
    /// Input for `turn + 1`, held until that turn starts: `(conn, seat, frames)`. At most
    /// [`MAX_EARLY_INPUTS`] and [`MAX_EARLY_TICKS`] for a seat, and only while `conn` drives it.
    early: Vec<(ConnId, SeatId, crate::Frames)>,
}

#[derive(Clone, Debug)]
pub(crate) enum Phase {
    Lobby,
    Playing(Play),
    Live(Box<crate::room_live::LivePlay>),
    // Only Live Trials need a result without the original match log.
    Over(Option<sim::Outcome>),
    Desynced(Turn),
}

/// How long after a lobby seat went away a message may still mean the rows from before: its way
/// here, and a finger already on its way to the button.
const SEATS_MOVED_MS: u64 = 1_500;

/// A lobby waits no longer for somebody who was back for less than this. A hidden page can connect
/// for a moment, again and again, without anybody looking at it.
const GLIMPSE_MS: u64 = 3_000;

/// For so long after somebody came in, no seat is freed: a page learns its row from `Welcome`, and
/// if the next lobby is there before it has drawn the first one, it looks for itself in the old row.
const ROWS_REST_MS: u64 = 2_000;

/// A lobby seat was taken out, and every later one moved up; or it `came` back, and they moved down.
#[derive(Clone, Copy, Debug)]
struct Moved {
    at: u64,
    index: u8,
    came: bool,
    /// [`RoomCore::moves`] with this one.
    n: u64,
    /// The admin who kicked: they expect the rows to move.
    by: Option<ConnId>,
}

/// Most freed lobby seats a room remembers. Past it the longest gone is forgotten.
const MAX_PARKED: usize = MAX_SEATS as usize;

/// The pure sequencer of one room (tech §4.3).
#[derive(Clone, Debug)]
pub struct RoomCore {
    asked: Vec<Asked>,
    /// Made the room, and may let the party watch it.
    creator: Option<SeatToken>,
    /// Relay lobbies: whose the host role is. Whoever holds it meanwhile gives it back when this
    /// player returns. The creator, or once they have left for good, the host after them.
    maker: Option<SeatToken>,
    /// Who was host until the maker came back, and when that was.
    was_host: Option<(ConnId, u64)>,
    /// Lobby: how often rows have moved.
    moves: u64,
    /// Lobby: when somebody came in the last time.
    arrived: u64,
    /// Lobby: since when arrivals have put off freeing seats.
    put_off: Option<u64>,
    ticket: Option<crate::WatchTicket>,
    watch_key: Option<WatchKey>,
    finished_at: Option<u64>,
    pub(crate) history_account: Option<(crate::history::Pool, Option<crate::history::Origin>)>,
    pub(crate) delay: Delay,
    pub(crate) paged: bool,
    pub(crate) file_limit: usize,
    pub(crate) snapshot_limit: usize,
    pub(crate) cfg: RoomConfig,
    /// Helloed connections, ascending by id.
    pub(crate) conns: Vec<Conn>,
    pub(crate) seats: Vec<Seat>,
    /// Seats the lobby freed because their player stayed away ([`RoomCore::free_away_seats`]),
    /// oldest first, at most [`MAX_PARKED`]. A returning token takes its seat back from here.
    pub(crate) parked: Vec<Seat>,
    /// Lobby seats taken out in the last [`SEATS_MOVED_MS`], oldest first.
    moved: Vec<Moved>,
    pub(crate) config: sim::MatchConfig,
    pub(crate) level: Option<BlobHash>,
    pub(crate) admin: SeatId,
    /// `LobbyState::llm_think_s`.
    pub(crate) llm_think_s: u16,
    pub(crate) phase: Phase,
    log: TurnLog,
    /// What the log may grow to now, and at most.
    log_limit: usize,
    log_cap: usize,
    pub(crate) blobs: Vec<(BlobHash, Vec<u8>)>,
    blob_bytes: usize,
    /// Every recorded desync: `(turn, connection)`.
    pub(crate) desyncs: Vec<(Turn, ConnId)>,
    finished_trial: Option<TrialReport>,
    /// The last lobby state that anybody was sent, and its number. Delayed viewers have one of their own.
    told: (u64, Option<LobbyState>),
}

impl RoomCore {
    pub fn new(cfg: RoomConfig) -> RoomCore {
        RoomCore {
            asked: Vec::new(),
            creator: None,
            maker: None,
            was_host: None,
            moves: 0,
            arrived: 0,
            put_off: None,
            ticket: None,
            watch_key: None,
            finished_at: None,
            history_account: None,
            delay: Delay::default(),
            cfg,
            conns: Vec::new(),
            paged: false,
            file_limit: MAX_ROOM_BLOB_BYTES,
            snapshot_limit: crate::MAX_SNAPSHOT_COMPRESSED_BYTES,
            seats: Vec::new(),
            parked: Vec::new(),
            moved: Vec::new(),
            config: sim::MatchConfig::duel(),
            level: None,
            admin: SeatId(0),
            llm_think_s: crate::DEFAULT_LLM_THINK_S,
            phase: Phase::Lobby,
            log: TurnLog::default(),
            log_limit: MAX_TURN_LOG_BYTES,
            log_cap: MAX_TURN_LOG_BYTES,
            blobs: Vec::new(),
            blob_bytes: 0,
            desyncs: Vec::new(),
            finished_trial: None,
            told: (0, None),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Queries

    pub fn lobby(&self) -> LobbyState {
        LobbyState {
            room: self.cfg.room.clone(),
            seats: self.seats.iter().map(|s| s.s.clone()).collect(),
            config: self.config.clone(),
            level: self.level,
            admin: self.admin,
            started: !matches!(self.phase, Phase::Lobby),
            llm_think_s: self.llm_think_s,
        }
    }

    pub fn phase(&self) -> RoomPhase {
        match &self.phase {
            Phase::Lobby => RoomPhase::Lobby,
            Phase::Playing(p) => RoomPhase::Playing {
                turn: p.turn,
                active: p.active,
            },
            Phase::Live(l) => RoomPhase::Live {
                tick: l.next_bundle_tick,
                epoch: l.epoch,
                open_session: l.open_session,
            },
            Phase::Over(_) => RoomPhase::Over,
            Phase::Desynced(t) => RoomPhase::Desynced { turn: *t },
        }
    }

    /// The canonical log; index = `Seq`. It is unpacked for every call: for tests and tools.
    pub fn log(&self) -> Vec<LogEntry> {
        self.log.iter(0).collect()
    }

    /// Host-owned space for a turn-based match: its log, and [`HELD_INPUT_BYTES`].
    pub fn set_turn_space(&mut self, bytes: usize) {
        self.log_limit = bytes.saturating_sub(HELD_INPUT_BYTES).min(self.log_cap);
    }

    /// The most of it that this room can use.
    pub fn max_turn_space(&self) -> usize {
        self.log_cap + HELD_INPUT_BYTES
    }

    /// What the host keeps for this room until it asks again.
    pub fn turn_reserve(&self) -> usize {
        match &self.phase {
            Phase::Playing(_) => (self.log.bytes() + HELD_INPUT_BYTES).max(TURN_LOG_RESERVE),
            _ => self.log.bytes(),
        }
    }

    /// Memory for the log of a turn-based match.
    pub fn turn_log_bytes(&self) -> usize {
        self.log.bytes()
    }

    /// No connections left: the host may drop the room.
    pub fn is_empty(&self) -> bool {
        self.conns.is_empty()
    }

    /// Every desync recorded so far: `(turn, connection)` (tech §4.3: always recorded).
    pub fn desyncs(&self) -> &[(Turn, ConnId)] {
        &self.desyncs
    }

    /// The deadline of the current turn, if any (ms).
    pub fn deadline(&self) -> Option<u64> {
        match &self.phase {
            Phase::Playing(p) => p.deadline,
            _ => None,
        }
    }

    // -----------------------------------------------------------------------------------------
    // Handoff (tech §4.5)

    /// Serialises the whole room (lobby, seats with their tokens, config, log, blobs, turn and
    /// hash state) without connections and with deadlines stored as time remaining from `now`.
    ///
    /// **Security:** the returned bytes contain seat tokens. Never log them or send them outside
    /// the private relay network.
    pub fn export(&self, now: u64) -> Vec<u8> {
        // The handoff has no list of freed seats. They travel as empty seats while there is
        // room, and the importing room frees them again if nobody returns.
        let parked = if matches!(self.phase, Phase::Lobby) {
            usize::from(MAX_SEATS).saturating_sub(self.seats.len())
        } else {
            0
        };
        // The maker's goes first: the host role hangs on it.
        let maker = |s: &&Seat| self.is_makers(s);
        let freed = (self.parked.iter().filter(maker))
            .chain(self.parked.iter().rev().filter(|s| !maker(s)));
        let seats = self
            .seats
            .iter()
            .chain(freed.take(parked))
            .map(|seat| {
                let mut s = seat.s.clone();
                s.owner = None;
                HandoffSeat {
                    s,
                    token: seat.token.clone(),
                    out: seat.out,
                    level_spawns: seat.level_spawns,
                }
            })
            .collect();
        let phase = match &self.phase {
            Phase::Lobby => HandoffPhase::Lobby,
            Phase::Playing(p) => HandoffPhase::Playing {
                turn: p.turn,
                active: p.active,
                deadline_remaining_ms: p.deadline.map(|d| d.saturating_sub(now)),
                forfeited: p.forfeited,
                ticks: p.ticks,
                hashes: p.hashes.clone(),
                canon: p.canon.clone(),
            },
            Phase::Live(l) => HandoffPhase::Live(l.to_handoff(now)),
            Phase::Over(outcome) => HandoffPhase::Over(*outcome),
            Phase::Desynced(t) => HandoffPhase::Desynced(*t),
        };
        let body = HandoffRef {
            creator: &self.creator,
            ticket: &self.ticket,
            watch_key: &self.watch_key,
            room: &self.cfg.room,
            sim_id: self.cfg.sim_id,
            seats,
            config: &self.config,
            level: self.level,
            admin: self.admin,
            llm_think_s: self.llm_think_s,
            phase,
            log: &self.log,
            blobs: &self.blobs,
        };
        // Written once, straight to where it stays: a server that closes has no space for copies.
        let size = self.blob_bytes + self.log.bytes() + self.history_bytes() + (32 << 10);
        let mut out = Vec::with_capacity(HANDOFF_HEADER_LEN + size);
        out.extend_from_slice(&HANDOFF_MAGIC);
        out.extend_from_slice(&HANDOFF_VERSION.to_le_bytes());
        out.extend_from_slice(&PROTO_VERSION.to_le_bytes());
        // Serialising owned data into a Vec cannot fail.
        postcard::to_extend(&body, out).unwrap_or_default()
    }

    /// Rebuilds a room from [`RoomCore::export`] bytes at `now` (tech §4.5). Every seat starts
    /// unowned, and both the leave grace and any active turn deadline restart from `now`.
    /// Refuses payloads with a different [`HANDOFF_VERSION`] or [`PROTO_VERSION`], or malformed
    /// state. Never panics.
    pub fn import(cfg: RoomConfig, bytes: &[u8], now: u64) -> Result<RoomCore, ImportError> {
        Self::import_with(cfg, bytes, now, crate::ALCHEMICAL_STORM_OFFERED)
    }

    fn import_with(
        mut cfg: RoomConfig,
        bytes: &[u8],
        now: u64,
        storm_offered: bool,
    ) -> Result<RoomCore, ImportError> {
        if bytes.len() < HANDOFF_HEADER_LEN || bytes[..4] != HANDOFF_MAGIC {
            return Err(ImportError::Malformed);
        }
        let handoff_version = u16::from_le_bytes([bytes[4], bytes[5]]);
        let proto_version = u16::from_le_bytes([bytes[6], bytes[7]]);
        if handoff_version != HANDOFF_VERSION || proto_version != PROTO_VERSION {
            return Err(ImportError::VersionMismatch);
        }
        let mut body: HandoffBody =
            decode(&bytes[HANDOFF_HEADER_LEN..]).map_err(|_| ImportError::Malformed)?;
        if body.room != cfg.room
            || body.watch_key.is_some() && body.ticket.is_none()
            || body.ticket.is_some() && body.creator.is_none()
        {
            return Err(ImportError::Malformed);
        }
        if let (Some(expected), Some(actual)) = (cfg.sim_id, body.sim_id)
            && expected != actual
        {
            return Err(ImportError::VersionMismatch);
        }
        cfg.sim_id = body.sim_id.or(cfg.sim_id);

        if body.seats.len() > usize::from(MAX_SEATS) {
            return Err(ImportError::Malformed);
        }
        for seat in &body.seats {
            if !valid_name(&seat.s.name)
                || seat.s.team.0 >= MAX_SEATS
                || seat
                    .s
                    .spellbook
                    .as_ref()
                    .is_some_and(|b| !crate::room_live::valid_spellbook_wire(b))
            {
                return Err(ImportError::Malformed);
            }
        }
        if body.seats.is_empty() {
            if body.admin != SeatId(0) {
                return Err(ImportError::Malformed);
            }
        } else if usize::from(body.admin.0) >= body.seats.len() {
            return Err(ImportError::Malformed);
        }
        if u32::try_from(body.log.len()).is_err() {
            return Err(ImportError::Malformed);
        }

        if matches!(&body.phase, HandoffPhase::Live(l) if l.open_session)
            && body.blobs.len() > MAX_OPEN_BLOBS
        {
            return Err(ImportError::Malformed);
        }
        let mut total_blob_bytes = 0usize;
        for (i, (hash, blob)) in body.blobs.iter().enumerate() {
            if blob.is_empty() || blob.len() > MAX_BLOB_BYTES {
                return Err(ImportError::Malformed);
            }
            total_blob_bytes = total_blob_bytes
                .checked_add(blob.len())
                .ok_or(ImportError::Malformed)?;
            if total_blob_bytes > MAX_ROOM_BLOB_BYTES || BlobHash::of(blob) != *hash {
                return Err(ImportError::Malformed);
            }
            if i > 0 && body.blobs[i - 1].0 >= *hash {
                return Err(ImportError::Malformed);
            }
        }

        // Older lobbies can carry additional drafts. Preserve every selected
        // asset across a handoff and discard unreferenced revisions if needed.
        if !matches!(&body.phase,HandoffPhase::Live(l) if l.open_session)
            && body.blobs.len() > MAX_MATCH_BLOBS
        {
            body.blobs.retain(|(hash, _)| {
                Some(*hash) == body.level || body.seats.iter().any(|s| s.s.skin == Some(*hash))
            });
            total_blob_bytes = body.blobs.iter().map(|(_, b)| b.len()).sum();
        }
        let phase = match body.phase {
            HandoffPhase::Lobby => Phase::Lobby,
            HandoffPhase::Playing {
                turn,
                active,
                deadline_remaining_ms,
                forfeited,
                ticks,
                hashes,
                canon,
            } => {
                if body.seats.is_empty()
                    || usize::from(active.0) >= body.seats.len()
                    || body.log.is_empty()
                    || canon.len() > HASH_TURNS_KEPT as usize
                    || hashes.len() > usize::from(MAX_SEATS)
                {
                    return Err(ImportError::Malformed);
                }
                for (i, (tok, _)) in hashes.iter().enumerate() {
                    if hashes[..i].iter().any(|(prev, _)| prev == tok) {
                        return Err(ImportError::Malformed);
                    }
                }
                let deadline = if forfeited {
                    None
                } else {
                    deadline_remaining_ms.map(|rem| now.saturating_add(rem))
                };
                Phase::Playing(Play {
                    turn,
                    active,
                    deadline,
                    hash_wait_since: None,
                    forfeited,
                    ticks,
                    hashes,
                    checks: Vec::new(),
                    canon,
                    early: Vec::new(),
                })
            }
            HandoffPhase::Live(h) => {
                let live =
                    crate::room_live::LivePlay::from_handoff(h, now, cfg.live_log_ring_ticks)
                        .ok_or(ImportError::Malformed)?;
                Phase::Live(Box::new(live))
            }
            HandoffPhase::Over(outcome) => {
                if outcome.is_some() != (body.config.mode == sim::MatchMode::Live)
                    || matches!(outcome, Some(sim::Outcome::Win(team)) if !body.seats.iter().any(|s| s.s.team == team))
                {
                    return Err(ImportError::Malformed);
                }
                Phase::Over(outcome)
            }
            HandoffPhase::Desynced(t) => Phase::Desynced(t),
        };

        let counts_absence = matches!(phase, Phase::Lobby | Phase::Playing(_) | Phase::Live(_));
        let seats: Vec<Seat> = body
            .seats
            .into_iter()
            .enumerate()
            .map(|(i, mut seat)| {
                seat.s.owner = None;
                Seat {
                    s: seat.s,
                    token: seat.token,
                    gone_since: (!seat.out && counts_absence).then_some(now),
                    came_back: None,
                    row: i as u8, // < MAX_SEATS
                    out: seat.out,
                    level_spawns: seat.level_spawns,
                }
            })
            .collect();

        let max_think = cfg.llm_think_max_s.max(crate::MIN_LLM_THINK_S);
        let llm_think_s = body.llm_think_s.clamp(crate::MIN_LLM_THINK_S, max_think);
        if matches!(phase, Phase::Lobby) {
            body.config.sudden_death.calamity =
                crate::fallback_calamity(body.config.sudden_death.calamity, storm_offered);
        }

        let mut room = RoomCore {
            asked: Vec::new(),
            maker: body.creator.clone(),
            was_host: None,
            moves: 0,
            arrived: now,
            put_off: None,
            creator: body.creator,
            ticket: body.ticket,
            watch_key: body.watch_key,
            delay: Delay::imported(&phase, now),
            finished_at: None,
            history_account: None,
            cfg,
            conns: Vec::new(),
            paged: false,
            file_limit: MAX_ROOM_BLOB_BYTES,
            snapshot_limit: crate::MAX_SNAPSHOT_COMPRESSED_BYTES,
            seats,
            parked: Vec::new(),
            moved: Vec::new(),
            config: body.config,
            level: body.level,
            admin: body.admin,
            llm_think_s,
            phase,
            log_limit: body.log.bytes().max(MAX_TURN_LOG_BYTES),
            log_cap: body.log.bytes().max(MAX_TURN_LOG_BYTES),
            log: body.log,
            blobs: body.blobs,
            blob_bytes: total_blob_bytes,
            desyncs: Vec::new(),
            finished_trial: None,
            told: (0, None),
        };
        room.settle_maker();
        Ok(room)
    }

    // -----------------------------------------------------------------------------------------
    // Inputs

    /// One raw frame from `from`. Oversized or malformed frames (including unknown tags) close
    /// the connection (tech §4.3). Never panics.
    pub fn handle_bytes(
        &mut self,
        now: u64,
        from: ConnId,
        bytes: &[u8],
        fresh: [u8; 16],
    ) -> Vec<Out> {
        match decode_client(bytes) {
            Ok(msg) => self.handle(now, from, msg, fresh),
            Err(code) => {
                let code = if self.is_watching(from) {
                    ErrorCode::CannotWatch
                } else {
                    code
                };
                let mut out = vec![Out::Send(from, ServerMsg::Error { code }), Out::Close(from)];
                self.drop_conn(now, now, from, &mut out);
                out
            }
        }
    }

    /// One decoded message from `from`. Never panics.
    ///
    /// `fresh` must be unpredictable random bytes; they become the seat token of a new player
    /// (`Hello`) or the match seed (`Start`).
    pub fn handle(&mut self, now: u64, from: ConnId, msg: ClientMsg, fresh: [u8; 16]) -> Vec<Out> {
        let mut out = Vec::new();
        let Some(ci) = self.conn_index(from) else {
            if self.is_watching(from)
                || matches!(
                    msg,
                    ClientMsg::Watch { .. }
                        | ClientMsg::WatchProof { .. }
                        | ClientMsg::WantWatchTicket
                )
            {
                self.before_welcome(now, from, msg, fresh, &mut out);
            } else if let ClientMsg::Hello { .. } = msg {
                self.hello(now, from, msg, fresh, &mut out);
            } else {
                err(&mut out, from, ErrorCode::Malformed);
                out.push(Out::Close(from));
            }
            return out;
        };
        if self.conns[ci].watcher.is_some() {
            self.handle_watcher(now, ci, msg, fresh, &mut out);
            return out;
        }
        self.conns[ci].last_heard = now;
        let allowed = match &msg {
            ClientMsg::LiveInput { seat, frames }
                if self.live_input_budgeted(from, *seat, frames) =>
            {
                self.take_live_token(ci, *seat, now)
            }
            _ => self.take_token(ci, now),
        };
        if !allowed {
            if !self.conns[ci].limited {
                self.conns[ci].limited = true;
                err(&mut out, from, ErrorCode::RateLimited);
            }
            return out;
        }
        self.conns[ci].limited = false;
        match msg {
            ClientMsg::WantWatchTicket
                if self.cfg.kind == RoomKind::Relay
                    && self.creator.is_some()
                    && self.conns[ci].token == self.creator =>
            {
                let ticket = self.ticket.get_or_insert(crate::WatchTicket(fresh));
                out.push(Out::Send(from, ServerMsg::WatchTicket(ticket.clone())));
            }
            ClientMsg::WantWatchTicket | ClientMsg::Watch { .. } | ClientMsg::WatchProof { .. } => {
                err(&mut out, from, ErrorCode::CannotWatch)
            }
            ClientMsg::Hello { .. } => err(&mut out, from, ErrorCode::Malformed),
            ClientMsg::Lobby(op) => self.lobby_op(now, from, op, fresh, &mut out),
            ClientMsg::Blob {
                hash,
                offset,
                bytes,
            } => self.blob(from, hash, offset, bytes, &mut out),
            ClientMsg::Input { seat, turn, frames } => {
                self.input(now, from, seat, turn, frames, &mut out)
            }
            ClientMsg::TurnHash(th) => self.turn_hash(now, from, th, &mut out),
            ClientMsg::Concede(seat) => self.concede(now, from, seat, &mut out),
            ClientMsg::Ephemeral(bytes) => {
                for c in &self.conns {
                    if c.id != from && c.watcher.is_none() {
                        out.push(Out::Send(
                            c.id,
                            ServerMsg::Ephemeral {
                                from,
                                bytes: bytes.clone(),
                            },
                        ));
                    }
                }
            }
            ClientMsg::Ping => out.push(Out::Send(from, ServerMsg::Pong)),
            ClientMsg::LiveInput { seat, frames } => self.live_input(from, seat, frames, &mut out),
            ClientMsg::LiveHash(lh) => self.live_hash(now, from, lh, &mut out),
            ClientMsg::EnterSeat { start, at } => self.enter_seat(from, *start, at, &mut out),
            ClientMsg::LeaveSeat(seat) => self.leave_seat_msg(now, from, seat, &mut out),
            ClientMsg::SnapshotBegin {
                transfer_id,
                tick,
                total_len,
                hash,
            } => self.snapshot_begin(now, from, transfer_id, tick, total_len, hash, &mut out),
            ClientMsg::SnapshotChunk {
                transfer_id,
                offset,
                bytes,
            } => self.snapshot_chunk(now, from, transfer_id, offset, bytes, &mut out),
            ClientMsg::SnapshotReject { transfer_id } => {
                self.snapshot_reject(now, from, transfer_id, &mut out)
            }
            ClientMsg::ResetEpoch => self.reset_epoch(now, from, fresh, &mut out),
            ClientMsg::TabHidden(hidden) => self.tab_hidden(now, from, hidden, &mut out),
        }
        out
    }

    /// The transport of `conn` closed.
    pub fn closed(&mut self, now: u64, conn: ConnId) -> Vec<Out> {
        let mut out = Vec::new();
        let player = self
            .conn_index(conn)
            .is_some_and(|i| self.conns[i].watcher.is_none());
        self.drop_conn(now, now, conn, &mut out);
        if player && matches!(self.phase, Phase::Playing(_)) {
            self.check_quorum(now, &mut out);
        }
        out
    }

    /// Time passes: silence, leave grace, deadlines, and paged live-log catch-up (using the
    /// default [`crate::LIVE_REPLAY_PAGE_ENTRIES`] per connection per tick).
    pub fn tick(&mut self, now: u64) -> Vec<Out> {
        self.tick_with_replay_budget(now, |_| crate::LIVE_REPLAY_PAGE_ENTRIES)
    }

    /// Time passes, using `replay_budget(conn)` to bound how many queued live-log catch-up
    /// entries are emitted to each replaying connection in this pump.
    pub fn tick_with_replay_budget(
        &mut self,
        now: u64,
        mut replay_budget: impl FnMut(ConnId) -> usize,
    ) -> Vec<Out> {
        let mut out = Vec::new();
        self.expire_watchers(now, &mut out);
        self.tick_delayed(now, &mut replay_budget, &mut out);
        // Silent connections are closed and treated as dropped.
        let silent: Vec<(ConnId, u64)> = self
            .conns
            .iter()
            .filter(|c| {
                c.watcher.is_none() && now.saturating_sub(c.last_heard) >= self.cfg.leave_grace_ms
            })
            .map(|c| (c.id, c.last_heard))
            .collect();
        for (id, last_heard) in silent {
            out.push(Out::Close(id));
            // The grace period counts from the last message, not from now.
            self.drop_conn(last_heard, now, id, &mut out);
        }
        if !self.paged && !matches!(self.phase, Phase::Live(_)) {
            self.pump_turn_replays(now, &mut replay_budget, &mut out);
        }
        if let Phase::Playing(_) = self.phase {
            // Two graces (tech §4.3, Fable mobile ruling §2):
            // 1. Ownerless seats gone >= `away_grace_ms` leave the match (`SeatLeft`).
            for i in 0..self.seats.len() {
                let s = &self.seats[i];
                if !s.out
                    && s.s.owner.is_none()
                    && s.gone_since
                        .is_some_and(|t| now.saturating_sub(t) >= self.cfg.away_grace_ms)
                {
                    self.seats[i].out = true;
                    let seat = SeatId(i as u8); // i < MAX_SEATS
                    if let Phase::Playing(p) = &self.phase
                        && p.active == seat
                    {
                        self.mark_forfeited(now);
                    }
                    self.append(now, LogEntry::Ctl(Ctl::SeatLeft(seat)), &mut out);
                }
            }
            // Built-in bots keep a live driver rather than forfeiting.
            self.replace_gone_admin(now, &mut out);
            // 2. An ownerless active seat gone >= `leave_grace_ms` forfeits its turn (a seat
            //    already away when its turn starts forfeits on the next room tick).
            let active_away = match &self.phase {
                Phase::Playing(p) if !p.forfeited => self
                    .seats
                    .get(usize::from(p.active.0))
                    .is_some_and(|s| {
                        !s.out
                            && s.s.owner.is_none()
                            && s.gone_since
                                .is_some_and(|t| now.saturating_sub(t) >= self.cfg.leave_grace_ms)
                    })
                    .then_some(p.active),
                _ => None,
            };
            if let Some(seat) = active_away {
                self.mark_forfeited(now);
                self.append(now, LogEntry::Ctl(Ctl::Forfeit(seat)), &mut out);
            }
            let deadline_seat = match &self.phase {
                Phase::Playing(p) if !p.forfeited && p.deadline.is_some_and(|d| now >= d) => {
                    Some(p.active)
                }
                _ => None,
            };
            if let Some(seat) = deadline_seat {
                self.mark_forfeited(now);
                self.append(now, LogEntry::Ctl(Ctl::Forfeit(seat)), &mut out);
            }
            let mut close_missing = Vec::new();
            if let Phase::Playing(p) = &mut self.phase
                && p.forfeited
            {
                let has_voter = self.conns.iter().any(|c| {
                    let is_voter = self.seats.iter().any(|s| s.s.owner == Some(c.id) && !s.out);
                    is_voter
                        && c.token
                            .as_ref()
                            .is_some_and(|v| p.hashes.iter().any(|(h, _)| h == v))
                });
                if !has_voter {
                    p.hash_wait_since = None;
                } else {
                    let wait_since = *p.hash_wait_since.get_or_insert(now);
                    let wait_ms = hash_wait_ms(&self.config);
                    for c in &self.conns {
                        let is_voter = self.seats.iter().any(|s| s.s.owner == Some(c.id) && !s.out);
                        if !is_voter || c.catching_up() {
                            continue;
                        }
                        let voted = c
                            .token
                            .as_ref()
                            .is_some_and(|v| p.hashes.iter().any(|(h, _)| h == v));
                        if voted {
                            continue;
                        }
                        let start = wait_since.max(c.ready_at);
                        if now >= start.saturating_add(wait_ms) {
                            close_missing.push(c.id);
                        }
                    }
                }
            }
            for cid in close_missing {
                out.push(Out::Close(cid));
                self.drop_conn(now, now, cid, &mut out);
            }
            // Fewer seated connections may complete a quorum.
            self.check_quorum(now, &mut out);
        } else if matches!(self.phase, Phase::Lobby) {
            if self.rows_may_move(now) {
                self.replace_gone_admin(now, &mut out);
                self.free_away_seats(now, &mut out);
            }
        } else if matches!(self.phase, Phase::Live(_)) {
            self.tick_live(now, &mut replay_budget, &mut out);
        }
        out
    }

    fn mark_forfeited(&mut self, now: u64) {
        if let Phase::Playing(p) = &mut self.phase {
            p.forfeited = true;
            p.deadline = None;
        }
        self.arm_hash_wait(now);
    }

    /// Arms `hash_wait_since` once the turn is forfeited and at least one connected voter has
    /// reported a `TurnHash` for the current turn.
    fn arm_hash_wait(&mut self, now: u64) {
        let should_arm = match &self.phase {
            Phase::Playing(p) if p.forfeited && p.hash_wait_since.is_none() => {
                self.conns.iter().any(|c| {
                    self.voter(c.id)
                        .is_some_and(|v| p.hashes.iter().any(|(h, _)| *h == v))
                })
            }
            _ => false,
        };
        if should_arm && let Phase::Playing(p) = &mut self.phase {
            p.hash_wait_since = Some(now);
        }
    }

    /// Emits up to `budget` queued turn-based log entries for `conn` in strict `Seq` order.
    fn pump_turn_replay_for_conn(
        &mut self,
        now: u64,
        conn: ConnId,
        budget: usize,
        out: &mut Vec<Out>,
    ) {
        if budget == 0 {
            return;
        }
        let Some(ci) = self.conn_index(conn) else {
            return;
        };
        let Some(cursor) = self.conns[ci].replay_next_seq else {
            return;
        };
        let start = cursor as usize;
        if start >= self.log.len() {
            self.conns[ci].replay_next_seq = None;
            self.conns[ci].replay_stalled_since = None;
            if self.conns[ci].files.is_empty() {
                self.conns[ci].ready_at = now;
            }
            return;
        }
        let end = start.saturating_add(budget).min(self.log.len());
        for (i, entry) in self.log.iter(start).take(end - start).enumerate() {
            out.push(Out::Send(
                conn,
                ServerMsg::Log {
                    seq: (start + i) as Seq,
                    entry,
                },
            ));
        }
        self.conns[ci].replay_next_seq = (end < self.log.len()).then_some(end as Seq);
        self.conns[ci].replay_stalled_since = None;
        if self.conns[ci].replay_next_seq.is_none() && self.conns[ci].files.is_empty() {
            self.conns[ci].ready_at = now;
        }
    }

    /// Pages pending turn-based log catch-up within each connection's transport budget and drops
    /// readers with zero budget past `leave_grace_ms`.
    fn pump_turn_replays(
        &mut self,
        now: u64,
        replay_budget: &mut impl FnMut(ConnId) -> usize,
        out: &mut Vec<Out>,
    ) {
        let replaying: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|c| !c.delayed && c.files.is_empty() && c.replay_next_seq.is_some())
            .map(|c| c.id)
            .collect();
        let mut timed_out = Vec::new();
        for cid in replaying {
            let budget = replay_budget(cid);
            if budget > 0 {
                self.pump_turn_replay_for_conn(now, cid, budget, out);
            } else if let Some(ci) = self.conn_index(cid) {
                let since = *self.conns[ci].replay_stalled_since.get_or_insert(now);
                if now.saturating_sub(since) >= self.cfg.leave_grace_ms {
                    timed_out.push((cid, since));
                }
            }
        }
        for (cid, since) in timed_out {
            out.push(Out::Close(cid));
            self.drop_conn(since, now, cid, out);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Connections

    /// A transport id is reusable only after all previous references retire.
    pub fn references_connection(&self, id: ConnId) -> bool {
        self.conn_index(id).is_some()
            || self.seats.iter().any(|s| s.s.owner == Some(id))
            || self.moved.iter().any(|m| m.by == Some(id))
            || self.was_host.is_some_and(|(c, _)| c == id)
            || self.desyncs.iter().any(|(_, c)| *c == id)
            || self.conns.iter().any(|c| c.rejected_donors.contains(&id))
            || match &self.phase {
                Phase::Playing(p) => {
                    p.early.iter().any(|(c, _, _)| *c == id)
                        || p.checks.iter().any(|(c, _)| *c == id)
                }
                Phase::Live(l) => {
                    l.waiting_snapshot.contains(&id)
                        || l.hash_buckets
                            .values()
                            .any(|b| b.checks.iter().any(|(c, _, _)| *c == id))
                        || l.active_snapshot.as_ref().is_some_and(|s| {
                            s.donor == id
                                || s.recipients.contains(&id)
                                || s.failed_donors.contains(&id)
                        })
                        || l.last_completed_snapshot.as_ref().is_some_and(|s| {
                            s.donor == id
                                || s.recipients.contains(&id)
                                || s.failed_donors.contains(&id)
                        })
                }
                _ => false,
            }
    }

    pub fn file_bytes(&self) -> usize {
        self.blob_bytes
            + self
                .conns
                .iter()
                .flat_map(|c| c.uploads.iter().chain(&c.staged_skin))
                .map(|(_, b)| b.len())
                .sum::<usize>()
    }

    /// Bytes reserved for an in-flight or active late-joiner snapshot.
    pub fn snapshot_bytes(&self) -> usize {
        self.snapshot_reservation()
    }

    /// Host-owned pacing. File contents stay in the room between pumps.
    pub fn pace_delivery(&mut self, limit: usize) {
        self.paged = true;
        self.file_limit = limit.min(MAX_ROOM_BLOB_BYTES);
    }

    /// Host-owned snapshot budget, separate from stored room files.
    pub fn set_snapshot_limit(&mut self, limit: usize) {
        self.snapshot_limit = limit.min(crate::MAX_SNAPSHOT_COMPRESSED_BYTES);
    }

    pub fn delivery_portion(
        &mut self,
        now: u64,
        id: ConnId,
        frames: usize,
        local: usize,
        shared: usize,
    ) -> Vec<Out> {
        let mut out = Vec::new();
        let Some(i) = self.conn_index(id) else {
            return out;
        };
        let was_catching_up = self.conns[i].catching_up();
        if self.expired(&self.conns[i], now) {
            return out;
        }
        if self.conns[i].delayed
            && self.conns[i].files.is_empty()
            && !self.final_setup_due(i, now)
            && self.conns[i]
                .replay_next_seq
                .is_none_or(|seq| seq >= self.delay.cutoff(now))
        {
            self.conns[i].delivery_since = None;
            self.conns[i].file_progress = None;
            return out;
        }
        let c = &mut self.conns[i];
        if c.files.is_empty() && c.replay_next_seq.is_none() && !c.syncing_snapshot {
            c.delivery_since = None;
            c.file_progress = None;
            return out;
        }
        let started = *c.delivery_since.get_or_insert(now);
        let unit = if c.files.is_empty() && !c.syncing_snapshot {
            crate::MAX_ROSTER_MSG as usize
        } else {
            BLOB_CHUNK + 32
        };
        // Shared capacity changes independently of this connection's progress.
        let stalled = if shared < unit || frames > 0 && local >= unit {
            c.file_progress = None;
            false
        } else {
            let (since, last_frames, last_bytes) =
                c.file_progress.get_or_insert((now, frames, local));
            if frames > *last_frames || local > *last_bytes {
                *since = now;
            }
            *last_frames = frames;
            *last_bytes = local;
            now.saturating_sub(*since) >= self.cfg.leave_grace_ms
        };
        if now.saturating_sub(started) >= 180_000 || stalled {
            out.push(Out::Close(id));
            self.drop_conn(now, now, id, &mut out);
            return out;
        }
        let mut bytes = local.min(shared);
        for _ in 0..frames.min(32) {
            let Some(&hash) = c.files.front() else { break };
            let Ok(index) = self.blobs.binary_search_by_key(&hash, |(h, _)| *h) else {
                c.files.pop_front();
                c.file_offset = 0;
                continue;
            };
            let data = &self.blobs[index].1;
            let end = (c.file_offset + BLOB_CHUNK).min(data.len());
            let size = end - c.file_offset + 32;
            if size > bytes {
                break;
            }
            bytes -= size;
            out.push(Out::Send(
                id,
                ServerMsg::Blob {
                    hash,
                    offset: c.file_offset as u32,
                    bytes: data[c.file_offset..end].to_vec(),
                },
            ));
            c.file_offset = end;
            c.file_progress = None;
            if end == data.len() {
                c.files.pop_front();
                c.file_offset = 0;
            }
        }
        if c.files.is_empty() {
            if c.snapshot_after_files {
                c.snapshot_after_files = false;
                self.enqueue_snapshot_joiner(now, id, Vec::new(), false, &mut out);
            } else if c.syncing_snapshot {
                self.send_snapshot_portion(
                    now,
                    i,
                    frames.saturating_sub(out.len()),
                    bytes,
                    &mut out,
                );
            } else if c.replay_next_seq.is_some() {
                let budget = frames
                    .saturating_sub(out.len())
                    .min(bytes / crate::MAX_ROSTER_MSG as usize)
                    .min(crate::LIVE_REPLAY_PAGE_ENTRIES);
                if c.delayed {
                    self.page_delayed(now, id, budget, &mut out);
                } else if matches!(self.phase, Phase::Live(_)) {
                    self.pump_replay_for_conn(now, id, budget, &mut out);
                } else {
                    self.pump_turn_replay_for_conn(now, id, budget, &mut out);
                }
            }
        }
        if was_catching_up
            && let Some(ci) = self.conn_index(id)
            && !self.conns[ci].catching_up()
        {
            self.conns[ci].ready_at = now;
        }
        out
    }

    pub(crate) fn conn_index(&self, id: ConnId) -> Option<usize> {
        self.conns.binary_search_by_key(&id, |c| c.id).ok()
    }

    fn take_token(&mut self, ci: usize, now: u64) -> bool {
        let rate = self.cfg.rate;
        let c = &mut self.conns[ci];
        take_from(
            &mut c.bucket,
            &mut c.refilled,
            now,
            rate.per_sec,
            rate.burst,
        )
    }

    /// One `LiveInput` for `seat` (below `MAX_SEATS`) from connection `ci`.
    fn take_live_token(&mut self, ci: usize, seat: SeatId, now: u64) -> bool {
        let rate = self.cfg.live_rate;
        let Some((bucket, refilled)) = self.conns[ci].live_buckets.get_mut(usize::from(seat.0))
        else {
            return false;
        };
        take_from(bucket, refilled, now, rate.per_sec, rate.burst)
    }

    pub(crate) fn new_conn(&self, now: u64, from: ConnId, role: Role, name: String) -> Conn {
        Conn {
            watcher: None,
            delayed: false,
            files: Default::default(),
            file_offset: 0,
            delivery_since: None,
            file_progress: None,
            snapshot_after_files: false,
            id: from,
            role,
            name,
            token: None,
            last_heard: now,
            bucket: u64::from(self.cfg.rate.burst) * 1000,
            refilled: now,
            live_buckets: [(u64::from(self.cfg.live_rate.burst) * 1000, now); MAX_SEATS as usize],
            limited: false,
            syncing_snapshot: false,
            replay_next_seq: None,
            replay_stalled_since: None,
            ready_at: now,
            hidden_since: None,
            snapshot_rejects: 0,
            ejected: false,
            bad_donor: false,
            rejected_donors: Vec::new(),
            uploads: Vec::new(),
            staged_skin: None,
            moves_seen: 0,
            lobby: 0,
        }
    }
    fn hello(
        &mut self,
        now: u64,
        from: ConnId,
        msg: ClientMsg,
        fresh: [u8; 16],
        out: &mut Vec<Out>,
    ) {
        let ClientMsg::Hello {
            proto,
            sim_id,
            room,
            token,
            name,
            role,
            resume_seq,
        } = msg
        else {
            return;
        };
        let refuse = |out: &mut Vec<Out>, code| {
            err(out, from, code);
            out.push(Out::Close(from));
        };
        if proto != PROTO_VERSION || self.cfg.sim_id.is_some_and(|id| id != sim_id) {
            return refuse(out, ErrorCode::VersionMismatch);
        }
        if room != self.cfg.room {
            return refuse(out, ErrorCode::RoomNotFound);
        }
        if role == Role::Spectator && self.cfg.kind != RoomKind::Local {
            return refuse(out, ErrorCode::CannotWatch);
        }
        if !valid_name(&name) {
            return refuse(out, ErrorCode::Malformed);
        }
        if matches!(self.phase, Phase::Live(_)) {
            self.hello_live(
                now,
                from,
                ClientMsg::Hello {
                    proto,
                    sim_id,
                    room,
                    token,
                    name,
                    role,
                    resume_seq,
                },
                fresh,
                out,
            );
            return;
        }
        let mut conn = self.new_conn(now, from, role, name.clone());
        let moves = self.moves;
        match role {
            Role::Spectator => {
                let spectators = self
                    .conns
                    .iter()
                    .filter(|c| c.role == Role::Spectator)
                    .count();
                if spectators >= usize::from(MAX_SPECTATORS) {
                    return refuse(out, ErrorCode::RoomFull);
                }
            }
            Role::Player => {
                if let Some(token) = token {
                    if !self.seats.iter().any(|s| s.token.as_ref() == Some(&token)) {
                        // Away so long that the lobby freed the seat: the next free one, with
                        // the same book and clothes. A kicked player's token is not kept.
                        let mine = |s: &Seat| s.token.as_ref() == Some(&token);
                        if !self.parked.iter().any(mine) {
                            return refuse(out, ErrorCode::BadToken);
                        }
                        if !matches!(self.phase, Phase::Lobby) {
                            return refuse(out, ErrorCode::InProgress);
                        }
                        if self.seats.len() >= usize::from(MAX_SEATS) {
                            return refuse(out, ErrorCode::RoomFull);
                        }
                        while self.seats.len() < usize::from(MAX_SEATS)
                            && let Some((p, _)) = (self.parked.iter().enumerate())
                                .filter(|(_, s)| mine(s))
                                .min_by_key(|(_, s)| s.row)
                        {
                            let mut seat = self.parked.remove(p);
                            if self.seats.iter().any(|s| s.s.team == seat.s.team) {
                                seat.s.team = self.free_team();
                            }
                            self.put_back_lobby_seat(seat, now);
                        }
                    }
                    // The token was verified above. A finished trial no longer has
                    // a player log to replay. Do not displace an existing result page.
                    if let Phase::Over(Some(outcome)) = self.phase {
                        out.push(Out::Send(from, ServerMsg::MatchEnded { outcome }));
                        out.push(Out::Close(from));
                        return;
                    }
                    // Take the seats over; an older connection of the same identity is closed.
                    let old: Vec<ConnId> = self
                        .seats
                        .iter()
                        .filter(|s| s.token.as_ref() == Some(&token))
                        .filter_map(|s| s.s.owner)
                        .collect();
                    for s in &mut self.seats {
                        if s.token.as_ref() == Some(&token) {
                            s.s.owner = Some(from);
                            if let Some(gone) = s.gone_since.take() {
                                s.came_back = Some((now, gone));
                            }
                            // An `artificers-cli join` client presenting the claim token names the slot.
                            if s.s.kind == SeatKind::Bot(BotKind::LlmHarness) {
                                s.s.name = name.clone();
                            }
                        }
                    }
                    for id in old {
                        if id != from
                            && let Some(i) = self.conn_index(id)
                        {
                            self.conns.remove(i);
                            out.push(Out::Close(id));
                        }
                    }
                    self.forget_early();
                    self.give_role_back(now, from, &token);
                    conn.token = Some(token);
                } else {
                    if !matches!(self.phase, Phase::Lobby) {
                        return refuse(out, ErrorCode::InProgress);
                    }
                    // A tokenless player never takes an `LlmHarness` slot: that needs the
                    // slot's claim token (sent to the admin only, `ServerMsg::ClaimToken`).
                    let token = SeatToken(fresh);
                    if self.seats.len() < usize::from(MAX_SEATS) {
                        let team = self.free_team();
                        self.seats.push(Seat {
                            s: new_seat(name.clone(), team, SeatKind::Human, Some(from)),
                            token: Some(token.clone()),
                            gone_since: None,
                            came_back: None,
                            row: 0,
                            out: false,
                            level_spawns: None,
                        });
                    } else {
                        return refuse(out, ErrorCode::RoomFull);
                    }
                    self.creator.get_or_insert_with(|| token.clone());
                    conn.token = Some(token);
                }
            }
        }
        self.cfg.sim_id.get_or_insert(sim_id);
        conn.moves_seen = self.moves;
        let pos = self.conns.partition_point(|c| c.id < from);
        self.conns.insert(pos, conn);
        self.fix_admin();
        self.settle_maker();
        self.arrived = now;
        self.arm_hash_wait(now);
        // After a move to another server the bots can still be somebody else's.
        if matches!(self.phase, Phase::Lobby)
            && self.cfg.kind == RoomKind::Relay
            && self.is_admin(from)
        {
            self.adopt_lobby_bots(now);
        }
        // Rows have moved for the host, too. Whoever arrives hears of the slots from `welcome`.
        if self.moves != moves
            && let Some(to) = self.admin_conn().filter(|to| *to != from)
        {
            self.send_claims(to, out);
        }

        self.welcome(now, from, pos, resume_seq, out);
    }
    fn welcome(
        &mut self,
        now: u64,
        from: ConnId,
        pos: usize,
        resume_seq: Option<Seq>,
        out: &mut Vec<Out>,
    ) {
        let seat = self.welcome_seat(from);
        let token = self.conns[pos].token.clone();
        let delayed = self.conns[pos].delayed;
        let lobby = if delayed {
            self.viewer_setup()
        } else {
            let (n, lobby) = self.numbered_lobby();
            self.conns[pos].lobby = n;
            lobby
        };
        let log_end = if delayed {
            self.delay.cutoff(now)
        } else {
            self.log.len() as Seq
        };
        let log_from = resume_seq.map_or(0, |s| s.saturating_add(1)).min(log_end);
        self.conns[pos].replay_next_seq = (delayed || log_from < log_end).then_some(log_from);
        out.push(Out::Send(
            from,
            ServerMsg::Welcome {
                conn: from,
                seat,
                token,
                lobby,
                log_from,
                log_end,
            },
        ));
        let before = out.len();
        // A split trial has no Start to replay. Repeat its terminal event
        // privately for a returning player who missed the broadcast.
        if let Phase::Desynced(turn) = self.phase
            && self.config.mode == MatchMode::Live
            && seat.is_some()
        {
            out.push(Out::Send(from, ServerMsg::Desync { turn }));
        }
        if self.conns[pos].watcher.is_some() {
            self.broadcast(&self.watchers(), out);
        } else if self.cfg.kind == RoomKind::Relay {
            out.push(Out::Send(from, self.watchers()));
        }
        if resume_seq.is_none() {
            for (hash, bytes) in &self.blobs {
                if self.paged {
                    self.conns[pos].files.push_back(*hash);
                } else {
                    send_blob(out, from, *hash, bytes);
                }
            }
        }
        if self.conns[pos].watcher.is_none() && self.is_admin(from) {
            self.send_claims(from, out);
        }
        let header_frames = out.len().saturating_sub(before);
        if !self.paged && log_from < log_end {
            // Page the initial catch-up burst so Hello stays within the relay's 256-frame
            // per-socket queue. Remaining entries stream in `tick_with_replay_budget`.
            let init_budget = crate::LIVE_REPLAY_PAGE_ENTRIES
                .saturating_sub(header_frames)
                .max(1);
            if delayed {
                self.page_delayed(now, from, init_budget, out);
            } else {
                self.pump_turn_replay_for_conn(now, from, init_budget, out);
            }
        }
        if self.conns[pos].watcher.is_none() {
            // `from` has it from its `Welcome`.
            self.broadcast_lobby(out);
        }
    }

    /// Sends the admin's connection the claim token of every `LlmHarness` seat (tech §4.3: the
    /// admin shows it so an external `artificers-cli join` client can take the seat).
    fn send_claims(&self, to: ConnId, out: &mut Vec<Out>) {
        for (i, s) in self.seats.iter().enumerate() {
            if s.s.kind == SeatKind::Bot(BotKind::LlmHarness)
                && let Some(token) = &s.token
            {
                out.push(Out::Send(
                    to,
                    ServerMsg::ClaimToken {
                        seat: SeatId(i as u8), // < MAX_SEATS
                        token: token.clone(),
                    },
                ));
            }
        }
    }

    /// The connection that owns the admin seat.
    pub(crate) fn admin_conn(&self) -> Option<ConnId> {
        self.seats.get(usize::from(self.admin.0))?.s.owner
    }

    /// After anything that may move the admin role: the new admin gets the claim tokens.
    pub(crate) fn claims_to_new_admin(&self, before: Option<ConnId>, out: &mut Vec<Out>) {
        let now = self.admin_conn();
        if let Some(to) = now
            && now != before
        {
            self.send_claims(to, out);
        }
    }

    /// Forgets a connection: its seats lose their owner (and later leave the match).
    pub(crate) fn drop_conn(&mut self, gone_at: u64, now: u64, id: ConnId, out: &mut Vec<Out>) {
        self.asked.retain(|a| a.id != id);
        let Some(i) = self.conn_index(id) else { return };
        if self.conns.remove(i).watcher.is_some() {
            self.broadcast(&self.watchers(), out);
            return;
        }
        if matches!(self.phase, Phase::Live(_)) {
            self.on_drop_conn_live(now, id, out);
        }
        let lobby = matches!(self.phase, Phase::Lobby);
        for (i, s) in self.seats.iter_mut().enumerate() {
            if s.s.owner == Some(id) {
                s.s.owner = None;
                let glimpse = |(back, _): &(u64, u64)| gone_at.saturating_sub(*back) < GLIMPSE_MS;
                let gone = s.came_back.filter(|b| lobby && glimpse(b));
                s.gone_since = Some(gone.map_or(gone_at, |(_, since)| since));
                s.row = i as u8; // < MAX_SEATS
            }
        }
        self.forget_early();
        if self.cfg.kind == RoomKind::Relay && !self.host_expected(now) {
            let before = self.admin_conn();
            self.migrate_admin(Some(now));
            self.claims_to_new_admin(before, out);
        }
        // Bots of a page that had given the role up. They would let it in again after a kick.
        if lobby && self.cfg.kind == RoomKind::Relay {
            self.adopt_lobby_bots(now);
        }
        self.broadcast_lobby(out);
    }

    /// Relay lobbies: the host is only away, and nobody takes their place yet. They may be sending
    /// the link, or loading the page again.
    fn host_expected(&self, now: u64) -> bool {
        self.cfg.kind == RoomKind::Relay
            && matches!(self.phase, Phase::Lobby)
            && (self.seats.get(usize::from(self.admin.0))).is_some_and(|s| {
                s.s.kind == SeatKind::Human
                    && s.s.owner.is_none()
                    && (s.gone_since)
                        .is_some_and(|t| now.saturating_sub(t) < self.cfg.away_grace_ms)
            })
    }

    fn is_makers(&self, s: &Seat) -> bool {
        self.maker.is_some() && s.token == self.maker && s.s.kind == SeatKind::Human
    }

    /// Somebody has been kicked, or left on purpose. If that was their last seat in the lobby, none
    /// that it has freed lets them in again.
    fn forget_if_gone(&mut self, token: Option<&SeatToken>) {
        let here = |s: &Seat| s.token.as_ref() == token && s.s.kind == SeatKind::Human;
        if token.is_some() && !self.seats.iter().any(here) {
            self.parked.retain(|s| s.token.as_ref() != token);
        }
    }

    /// Once the maker has no seat here any more, they have left for good: the host follows them.
    fn settle_maker(&mut self) {
        if !matches!(self.phase, Phase::Lobby)
            || (self.seats.iter().chain(&self.parked)).any(|s| self.is_makers(s))
        {
            return;
        }
        self.maker = (self.seats.get(usize::from(self.admin.0)))
            .filter(|s| s.s.kind == SeatKind::Human)
            .and_then(|s| s.token.clone());
    }

    /// Relay lobbies: the maker of the room, back on `conn`, is its host again and drives the
    /// built-in bots. Everything the host in between has changed stays.
    fn give_role_back(&mut self, now: u64, conn: ConnId, token: &SeatToken) {
        if self.cfg.kind != RoomKind::Relay
            || !matches!(self.phase, Phase::Lobby)
            || self.maker.as_ref() != Some(token)
            || self.is_admin(conn)
        {
            return;
        }
        let Some(i) = self.seats.iter().position(|s| self.is_makers(s)) else {
            return;
        };
        self.was_host = self.admin_conn().map(|c| (c, now));
        self.admin = SeatId(i as u8); // < MAX_SEATS
        for s in &mut self.seats {
            if matches!(s.s.kind, SeatKind::Bot(BotKind::Easy | BotKind::Tactical)) {
                s.s.owner = Some(conn);
                s.token = Some(token.clone());
                s.gone_since = None;
            }
        }
        self.bots_load_with_host();
    }

    /// Lobby: a page loads the map once, for every seat it has by then. A bot that changes hands
    /// has the map if its new driver has it.
    fn bots_load_with_host(&mut self) {
        if !matches!(self.phase, Phase::Lobby) {
            return;
        }
        let Some(host) = self.seats.get(usize::from(self.admin.0)) else {
            return;
        };
        let (owner, ack, spawns) = (host.s.owner, host.s.level_ack, host.level_spawns);
        for s in &mut self.seats {
            if matches!(s.s.kind, SeatKind::Bot(BotKind::Easy | BotKind::Tactical))
                && s.s.owner == owner
            {
                (s.s.level_ack, s.level_spawns) = (ack, spawns);
            }
        }
    }

    /// `conn` was host a moment ago and could not know yet that the maker is back.
    fn just_gave_role_back(&self, now: u64, conn: ConnId) -> bool {
        (self.was_host).is_some_and(|(c, at)| c == conn && now.saturating_sub(at) < SEATS_MOVED_MS)
    }

    /// Relay rooms: if the admin seat has no connected owner or is out of the match, the
    /// lowest-indexed connected human seat still in play becomes admin. With nobody left in play, a
    /// connected admin stays, and any other connected human only follows one who is gone. Built-in
    /// bot seats (`Easy` / `Tactical`) go to the admin's connection. Returns `true` if `admin` or
    /// any bot seat's owner changed.
    pub(crate) fn migrate_admin(&mut self, deadline_now: Option<u64>) -> bool {
        let conns = &self.conns;
        // A seat can still name a connection that has been replaced.
        let owner_here = |s: &Seat| {
            let here = |id: &ConnId| conns.binary_search_by_key(id, |c| c.id).is_ok();
            s.s.owner.filter(here)
        };
        let human_here = |s: &Seat| owner_here(s).is_some() && s.s.kind == SeatKind::Human;
        let admin = usize::from(self.admin.0);
        let cur_owner = (self.seats.get(admin))
            .filter(|s| s.s.kind == SeatKind::Human)
            .and_then(owner_here);
        let cur_out = self.seats.get(admin).is_some_and(|s| s.out);
        if cur_owner.is_some() && !cur_out {
            return false;
        }
        let next = self
            .seats
            .iter()
            .position(|s| human_here(s) && !s.out)
            .or(cur_owner.map(|_| admin))
            .or_else(|| self.seats.iter().position(human_here));
        let Some(i) = next else {
            return false;
        };
        let new_admin = SeatId(i as u8); // < MAX_SEATS
        let (owner, token) = (owner_here(&self.seats[i]), self.seats[i].token.clone());
        let mut changed = self.admin != new_admin;
        self.admin = new_admin;
        let active_seat = match &self.phase {
            Phase::Playing(p) if !p.forfeited => Some(p.active),
            _ => None,
        };
        let mut active_migrated = false;
        for (idx, s) in self.seats.iter_mut().enumerate() {
            let driver = owner_here(s);
            let owned_by_old_or_none = driver.is_none() || driver == cur_owner;
            if matches!(s.s.kind, SeatKind::Bot(BotKind::Easy | BotKind::Tactical))
                && owned_by_old_or_none
                && s.s.owner != owner
            {
                s.s.owner = owner;
                s.token = token.clone();
                s.gone_since = None;
                changed = true;
                if active_seat == Some(SeatId(idx as u8)) {
                    active_migrated = true;
                }
            }
        }
        if active_migrated
            && let Some(now) = deadline_now
            && let Some(seat) = active_seat
            && let Some(fresh_deadline) = self.turn_deadline(now, seat)
            && let Phase::Playing(p) = &mut self.phase
            && let Some(cur) = p.deadline
        {
            p.deadline = Some(cur.max(fresh_deadline));
        }
        self.bots_load_with_host();
        self.settle_maker();
        self.forget_early();
        changed
    }

    /// The first team nobody is on. Seats move up when someone leaves, so a seat's index can
    /// already be somebody's team.
    fn free_team(&self) -> TeamId {
        (0..MAX_SEATS)
            .map(TeamId)
            .find(|t| self.seats.iter().all(|s| s.s.team != *t))
            .unwrap_or(TeamId(0))
    }

    /// Takes seat `i` (which must exist) out of the lobby. Later seats move up one, and if it
    /// was the admin's the first connected human becomes admin, or the first who is only away.
    fn remove_lobby_seat(&mut self, i: usize, now: u64, by: Option<ConnId>) -> Seat {
        self.rows_moved(now, i, false, by);
        let removed = self.seats.remove(i);
        let admin = usize::from(self.admin.0);
        if admin > i {
            self.admin = SeatId(self.admin.0 - 1);
        } else if admin == i {
            let human = |s: &Seat| s.s.kind == SeatKind::Human;
            self.admin = (self.seats.iter())
                .position(|s| human(s) && s.s.owner.is_some())
                .or_else(|| self.seats.iter().position(human))
                .map_or(SeatId(0), |i| SeatId(i as u8)); // < MAX_SEATS
        }
        removed
    }

    /// Puts a freed seat back into the row in which its player saw it, or as near as there is one.
    /// Later seats move down one.
    fn put_back_lobby_seat(&mut self, seat: Seat, now: u64) {
        let i = usize::from(seat.row).min(self.seats.len());
        if i < self.seats.len() {
            self.rows_moved(now, i, true, None);
            if usize::from(self.admin.0) >= i {
                self.admin = SeatId(self.admin.0 + 1);
            }
        }
        self.seats.insert(i, seat);
    }

    /// Seat `i` has been taken out, or put in.
    fn rows_moved(&mut self, now: u64, i: usize, came: bool, by: Option<ConnId>) {
        self.forget_moves(now);
        self.moves += 1;
        self.moved.push(Moved {
            at: now,
            index: i as u8, // < MAX_SEATS
            came,
            n: self.moves,
            by,
        });
    }

    fn forget_moves(&mut self, now: u64) {
        self.moved
            .retain(|m| now.saturating_sub(m.at) < SEATS_MOVED_MS);
    }

    /// Row `seat` may be somebody else than the admin `from` saw when they pressed.
    fn row_just_moved(&self, from: ConnId, seat: SeatId) -> bool {
        (self.moves_unseen(from).iter()).any(|m| m.by != Some(from) && seat.0 >= m.index)
    }

    /// The latest moves that `from` may not have known of when it sent something: none that happened
    /// before it came in.
    fn moves_unseen(&self, from: ConnId) -> &[Moved] {
        let seen = self
            .conn_index(from)
            .map_or(0, |i| self.conns[i].moves_seen);
        let first = self.moved.partition_point(|m| m.n <= seen);
        &self.moved[first..]
    }

    /// Refuses a message about a seat of one's own; while rows move it is only out of date.
    fn not_your_seat(&mut self, from: ConnId, seat: SeatId, out: &mut Vec<Out>) {
        // Also if they moved the rows themselves: they can't know it yet.
        if self.moves_unseen(from).iter().any(|m| seat.0 >= m.index) {
            self.answer_with_lobby(from, out);
        } else {
            err(out, from, ErrorCode::NotAdmin);
        }
    }

    /// The seats of its own that `from` can mean by `seat`: that one, and those it has moved to.
    fn own_seats(&self, from: ConnId, seat: SeatId) -> Vec<SeatId> {
        let moved = self.moves_unseen(from);
        let mut meant = Vec::new();
        // The sender had seen the moves before `seen`, and not those after.
        for seen in 0..=moved.len() {
            let now_at = moved[seen..].iter().try_fold(seat.0, |s, m| {
                if m.came {
                    return Some(if s >= m.index { s.saturating_add(1) } else { s });
                }
                (s != m.index).then(|| if s > m.index { s - 1 } else { s })
            });
            if let Some(s) = now_at.map(SeatId).filter(|s| self.owns(from, *s))
                && !meant.contains(&s)
            {
                meant.push(s);
            }
        }
        meant
    }

    /// The one seat that `from` means by `seat`. `None` if there is none, or more than one could be
    /// meant: a book for a bot must not end up with its host.
    fn own_seat(&self, from: ConnId, seat: SeatId) -> Option<SeatId> {
        match self.own_seats(from, seat)[..] {
            [one] => Some(one),
            _ => None,
        }
    }

    /// The same for what only a player has: a page never sends a figure for a bot.
    fn own_player(&self, from: ConnId, seat: SeatId) -> Option<SeatId> {
        let human = |s: &SeatId| self.seats[usize::from(s.0)].s.kind == SeatKind::Human;
        let meant = self.own_seats(from, seat);
        let mut players = meant.iter().copied().filter(human);
        match (players.next(), players.next()) {
            (Some(one), None) => Some(one),
            (None, _) => self.own_seat(from, seat),
            _ => None,
        }
    }

    /// `LeaveSeat` in the lobby: the player left for good, so the seat is free at once and
    /// nobody waits for them. With their last seat gone the connection closes, and the bots
    /// they drove go to the admin.
    pub(crate) fn leave_lobby_seat(
        &mut self,
        now: u64,
        from: ConnId,
        seat: SeatId,
        out: &mut Vec<Out>,
    ) {
        let i = usize::from(seat.0);
        if !self.owns(from, seat) || self.seats[i].s.kind != SeatKind::Human {
            return err(out, from, ErrorCode::NotAdmin);
        }
        let removed = self.remove_lobby_seat(i, now, None);
        self.forget_if_gone(removed.token.as_ref());
        let stays = self
            .seats
            .iter()
            .any(|s| s.s.owner == Some(from) && s.s.kind == SeatKind::Human);
        if !stays {
            out.push(Out::Close(from));
            // Announces the lobby as well.
            self.drop_conn(now, now, from, out);
            self.adopt_lobby_bots(now);
        }
        self.fix_admin();
        self.settle_maker();
        // Seat ids after `i` shifted, and the admin may have changed.
        if let Some(to) = self.admin_conn() {
            self.send_claims(to, out);
        }
        self.broadcast_lobby(out);
    }

    /// Relay rooms: if the admin is gone, a connected human follows them. In a match once the leave
    /// grace is over, for the bots need a driver. The lobby waits longer ([`Self::host_expected`]).
    fn replace_gone_admin(&mut self, now: u64, out: &mut Vec<Out>) {
        let lobby = matches!(self.phase, Phase::Lobby);
        let gone = self.seats.get(usize::from(self.admin.0)).is_some_and(|s| {
            if lobby {
                s.s.kind != SeatKind::Human || s.s.owner.is_none() && !self.host_expected(now)
            } else {
                s.out
                    || (s.s.owner.is_none()
                        && s.gone_since
                            .is_some_and(|t| now.saturating_sub(t) >= self.cfg.leave_grace_ms))
            }
        });
        if self.cfg.kind == RoomKind::Relay && gone {
            let before = self.admin_conn();
            if self.migrate_admin(Some(now)) {
                self.claims_to_new_admin(before, out);
                self.broadcast_lobby(out);
            }
        }
    }

    /// Gives built-in bots without a driver to the admin. If the admin is away, the bots wait for
    /// their return, or for whoever follows them.
    fn adopt_lobby_bots(&mut self, now: u64) {
        let Some((owner, token)) = self
            .seats
            .get(usize::from(self.admin.0))
            .filter(|s| s.s.kind == SeatKind::Human)
            .map(|s| (s.s.owner, s.token.clone()))
        else {
            for i in (0..self.seats.len()).rev() {
                if self.seats[i].s.owner.is_none()
                    && matches!(
                        self.seats[i].s.kind,
                        SeatKind::Bot(BotKind::Easy | BotKind::Tactical)
                    )
                {
                    self.remove_lobby_seat(i, now, None);
                }
            }
            return;
        };
        for s in &mut self.seats {
            if s.s.owner.is_none()
                && matches!(s.s.kind, SeatKind::Bot(BotKind::Easy | BotKind::Tactical))
            {
                s.s.owner = owner;
                s.token = token.clone();
                if owner.is_some() {
                    s.gone_since = None;
                }
            }
        }
        self.bots_load_with_host();
    }

    /// Whether everybody in the lobby has had time to find their row ([`ROWS_REST_MS`]). People who
    /// come in one after the other can't put it off for more than three times as long.
    fn rows_may_move(&mut self, now: u64) -> bool {
        if now.saturating_sub(self.arrived) >= ROWS_REST_MS {
            self.put_off = None;
            return true;
        }
        let since = *self.put_off.get_or_insert(now);
        now.saturating_sub(since) >= 3 * ROWS_REST_MS
    }

    /// Lobby only: frees the seats of players gone for `away_grace_ms`, and of guests who are not
    /// ready after `unready_grace_ms`, so an absent friend cannot hold up the start. Someone must
    /// be waiting: an empty room keeps every seat until it closes. The seats stay in `parked` for
    /// a late return.
    fn free_away_seats(&mut self, now: u64, out: &mut Vec<Out>) {
        let human = |s: &Seat| s.s.kind == SeatKind::Human;
        // Two at one keyboard come back together, so their seats wait equally long.
        let waits_long = |s: &Seat| {
            (self.seats.iter().enumerate()).any(|(i, o)| {
                human(o) && o.token == s.token && (o.s.ready || i == usize::from(self.admin.0))
            })
        };
        let away = |s: &Seat| {
            let long = self.cfg.away_grace_ms;
            let wait = if waits_long(s) {
                long
            } else {
                long.min(self.cfg.unready_grace_ms)
            };
            human(s)
                && s.s.owner.is_none()
                && s.gone_since.is_some_and(|t| now.saturating_sub(t) >= wait)
        };
        let gone: Vec<usize> = (0..self.seats.len())
            .rev()
            .filter(|&i| away(&self.seats[i]))
            .collect();
        let waiting = self
            .seats
            .iter()
            .any(|s| s.s.kind == SeatKind::Human && s.s.owner.is_some());
        if gone.is_empty() || !waiting {
            return;
        }
        for i in gone {
            let mut seat = self.remove_lobby_seat(i, now, None);
            seat.s.ready = false;
            if self.parked.len() >= MAX_PARKED {
                let oldest = self.parked.iter().position(|s| !self.is_makers(s));
                self.parked.remove(oldest.unwrap_or(0));
            }
            self.parked.push(seat);
        }
        self.fix_admin();
        if let Some(to) = self.admin_conn() {
            self.send_claims(to, out);
        }
        self.broadcast_lobby(out);
    }

    /// Keeps `admin` pointing at a seat.
    pub(crate) fn fix_admin(&mut self) {
        if usize::from(self.admin.0) >= self.seats.len() {
            self.admin = SeatId(0);
        }
    }

    pub(crate) fn owned(&self, conn: ConnId) -> impl Iterator<Item = SeatId> + Clone + '_ {
        self.seats
            .iter()
            .enumerate()
            .filter(move |(_, s)| s.s.owner == Some(conn))
            .map(|(i, _)| SeatId(i as u8)) // < MAX_SEATS
    }

    /// The seat a connection is told is its own. A page can hold several players, some of them out of the
    /// match, and drive bots in earlier seats.
    pub(crate) fn welcome_seat(&self, conn: ConnId) -> Option<SeatId> {
        let seat = |s: &SeatId| &self.seats[usize::from(s.0)];
        let mut players = self
            .owned(conn)
            .filter(|s| seat(s).s.kind == SeatKind::Human);
        let first = players.clone().next();
        players
            .find(|s| !seat(s).out)
            .or(first)
            .or_else(|| self.owned(conn).next())
    }

    pub(crate) fn owns(&self, conn: ConnId, seat: SeatId) -> bool {
        self.seats
            .get(usize::from(seat.0))
            .is_some_and(|s| s.s.owner == Some(conn))
    }

    fn is_admin(&self, conn: ConnId) -> bool {
        self.owns(conn, self.admin)
    }

    pub(crate) fn broadcast(&self, msg: &ServerMsg, out: &mut Vec<Out>) {
        for c in &self.conns {
            if c.delayed && !matches!(msg, ServerMsg::Watchers(_) | ServerMsg::Draining) {
                continue;
            }
            out.push(Out::Send(c.id, msg.clone()));
        }
    }

    /// The lobby state as it is now. It has a new number if it differs from the last one.
    pub(crate) fn numbered_lobby(&mut self) -> (u64, LobbyState) {
        let lobby = self.lobby();
        if self.told.1.as_ref() != Some(&lobby) {
            self.told = (self.told.0 + 1, Some(lobby.clone()));
        }
        (self.told.0, lobby)
    }

    /// The lobby state, to everybody who doesn't have it yet. Delayed viewers get theirs in
    /// [`Self::page_delayed`], where the same one again means that the trial is over.
    pub(crate) fn broadcast_lobby(&mut self, out: &mut Vec<Out>) {
        let (n, lobby) = self.numbered_lobby();
        for c in &mut self.conns {
            if !c.delayed && c.lobby != n {
                c.lobby = n;
                out.push(Out::Send(c.id, ServerMsg::LobbyState(lobby.clone())));
            }
        }
    }

    /// Refuses what only the host may do. To somebody who was host a moment ago it is only late.
    fn not_host(&mut self, now: u64, from: ConnId, out: &mut Vec<Out>) {
        if self.just_gave_role_back(now, from) {
            self.answer_with_lobby(from, out);
        } else {
            err(out, from, ErrorCode::NotAdmin);
        }
    }

    /// The answer to a press that came too late. It goes out even if nothing in it is new.
    fn answer_with_lobby(&mut self, to: ConnId, out: &mut Vec<Out>) {
        let (n, lobby) = self.numbered_lobby();
        if let Some(i) = self.conn_index(to) {
            self.conns[i].lobby = n;
        }
        out.push(Out::Send(to, ServerMsg::LobbyState(lobby)));
    }

    /// Adds to the log of a running match and sends it to everybody. Without space for it the match is over.
    fn append(&mut self, now: u64, entry: LogEntry, out: &mut Vec<Out>) {
        let Phase::Playing(p) = &self.phase else {
            return;
        };
        let (turn, seq) = (p.turn, self.log.len() as Seq); // bounded by the log's limit
        if !self.log.push(&entry, self.log_limit) {
            return self.no_contest(now, turn, out);
        }
        let msg = ServerMsg::Log { seq, entry };
        for c in &mut self.conns {
            if !c.files.is_empty() {
                c.replay_next_seq.get_or_insert(seq);
            } else if c.replay_next_seq.is_none() {
                out.push(Out::Send(c.id, msg.clone()));
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Lobby

    fn lobby_op(
        &mut self,
        now: u64,
        from: ConnId,
        op: LobbyOp,
        fresh: [u8; 16],
        out: &mut Vec<Out>,
    ) {
        if !matches!(self.phase, Phase::Lobby) {
            return err(out, from, ErrorCode::InProgress);
        }
        let is_player = self
            .conn_index(from)
            .is_some_and(|i| self.conns[i].role == Role::Player);
        let admin_only = matches!(
            op,
            LobbyOp::SetTeam { .. }
                | LobbyOp::AddBot(_)
                | LobbyOp::SetConfig(_)
                | LobbyOp::SetLevel(_)
                | LobbyOp::Start
                | LobbyOp::SetLlmThink(_)
                | LobbyOp::StartOpenSession
        );
        if admin_only && !self.is_admin(from) {
            return self.not_host(now, from, out);
        }
        self.forget_moves(now);
        match op {
            LobbyOp::SetReady(ready) => {
                for s in &mut self.seats {
                    // Admin bots are ready when added; a claimed LLM slot readies itself.
                    if s.s.owner == Some(from)
                        && matches!(
                            s.s.kind,
                            SeatKind::Human | SeatKind::Bot(BotKind::LlmHarness)
                        )
                    {
                        s.s.ready = ready;
                    }
                }
            }
            LobbyOp::SetName(name) => {
                if !valid_name(&name) {
                    return err(out, from, ErrorCode::Malformed);
                }
                if let Some(ci) = self.conn_index(from) {
                    self.conns[ci].name = name.clone();
                }
                // The connection's first human seat; hot-seat names need a seat (backlog).
                if let Some(s) = self
                    .seats
                    .iter_mut()
                    .find(|s| s.s.owner == Some(from) && s.s.kind == SeatKind::Human)
                {
                    s.s.name = name;
                }
            }
            LobbyOp::SetSpellbook { seat, spellbook } => {
                let Some(seat) = self.own_seat(from, seat) else {
                    return self.not_your_seat(from, seat, out);
                };
                if !crate::room_live::valid_spellbook_wire(&spellbook) {
                    return err(out, from, ErrorCode::Malformed);
                }
                self.seats[usize::from(seat.0)].s.spellbook = Some(spellbook);
            }
            LobbyOp::SetSkin {
                seat,
                skin,
                tombstone,
            } => {
                let Some(seat) = self.own_player(from, seat) else {
                    return self.not_your_seat(from, seat, out);
                };
                let s = &mut self.seats[usize::from(seat.0)].s;
                s.skin = skin;
                s.tombstone = tombstone;
            }
            LobbyOp::SetTeam { seat, team } => {
                if self.row_just_moved(from, seat) {
                    self.answer_with_lobby(from, out);
                    return;
                }
                let Some(s) = self.seats.get_mut(usize::from(seat.0)) else {
                    return err(out, from, ErrorCode::Malformed);
                };
                if team.0 >= MAX_SEATS {
                    return err(out, from, ErrorCode::Malformed);
                }
                s.s.team = team;
            }
            LobbyOp::AddBot(kind) => {
                if kind == BotKind::LlmHarness && self.config.mode == MatchMode::Live {
                    return err(out, from, ErrorCode::CannotStart);
                }
                if self.seats.len() >= usize::from(MAX_SEATS) {
                    return err(out, from, ErrorCode::RoomFull);
                }
                let team = self.free_team();
                let name = match kind {
                    BotKind::Easy => "Easy Bot",
                    BotKind::Tactical => "Tactical Bot",
                    BotKind::LlmHarness => "LLM Harness Slot",
                };
                let (owner, token, ready) = match kind {
                    // Unowned until a client presents this claim token in `Hello`.
                    BotKind::LlmHarness => (None, Some(SeatToken(fresh)), false),
                    BotKind::Easy | BotKind::Tactical => {
                        let token = self
                            .conn_index(from)
                            .and_then(|i| self.conns[i].token.clone());
                        (Some(from), token, true)
                    }
                };
                let mut s = new_seat(name.into(), team, SeatKind::Bot(kind), owner);
                s.ready = ready;
                if owner.is_some() && self.level.is_some() {
                    // The admin's client acked (or not) for all of its seats.
                    s.level_ack = self.owned(from).next().map_or(LevelAck::Pending, |o| {
                        self.seats[usize::from(o.0)].s.level_ack
                    });
                }
                self.seats.push(Seat {
                    s,
                    token,
                    gone_since: None,
                    came_back: None,
                    row: 0,
                    out: false,
                    level_spawns: None,
                });
                if kind == BotKind::LlmHarness {
                    let seat = SeatId((self.seats.len() - 1) as u8); // < MAX_SEATS
                    let token = self.seats[usize::from(seat.0)].token.clone();
                    if let (Some(to), Some(token)) = (self.admin_conn(), token) {
                        out.push(Out::Send(to, ServerMsg::ClaimToken { seat, token }));
                    }
                }
            }
            LobbyOp::AddLocalSeat => {
                if !is_player || self.owned(from).next().is_none() {
                    return err(out, from, ErrorCode::NotAdmin);
                }
                if self.seats.len() >= usize::from(MAX_SEATS) {
                    return err(out, from, ErrorCode::RoomFull);
                }
                let token = self
                    .conn_index(from)
                    .and_then(|i| self.conns[i].token.clone());
                let n = self.seats.len();
                // The host's bots can stand above their own seat.
                let first = self.welcome_seat(from);
                let base = first
                    .map(|s| self.seats[usize::from(s.0)].s.name.clone())
                    .unwrap_or_default();
                let mut name: String = base.chars().take(13).collect();
                name.push_str(&format!(" {}", n + 1));
                let ack = first.map_or(LevelAck::Pending, |o| {
                    self.seats[usize::from(o.0)].s.level_ack
                });
                let mut s = new_seat(name, self.free_team(), SeatKind::Human, Some(from));
                s.level_ack = ack;
                self.seats.push(Seat {
                    s,
                    token,
                    gone_since: None,
                    came_back: None,
                    row: 0,
                    out: false,
                    level_spawns: None,
                });
            }
            LobbyOp::Kick(seat) => {
                let i = usize::from(seat.0);
                if i >= self.seats.len() {
                    return err(out, from, ErrorCode::Malformed);
                }
                if !self.is_admin(from) && !self.owns(from, seat) {
                    return self.not_host(now, from, out);
                }
                if self.row_just_moved(from, seat) {
                    self.answer_with_lobby(from, out);
                    return;
                }
                let removed = self.remove_lobby_seat(i, now, Some(from));
                self.forget_if_gone(removed.token.as_ref());
                if let Some(owner) = removed.s.owner
                    && !self.seats.iter().any(|s| {
                        s.s.owner == Some(owner)
                            && matches!(
                                s.s.kind,
                                SeatKind::Human | SeatKind::Bot(BotKind::LlmHarness)
                            )
                    })
                {
                    out.push(Out::Close(owner));
                    self.drop_conn(now, now, owner, out);
                    self.adopt_lobby_bots(now);
                }
                self.fix_admin();
                self.settle_maker();
                // Seat ids after `i` shifted (and the admin may have changed): re-announce.
                if let Some(to) = self.admin_conn() {
                    self.send_claims(to, out);
                }
            }
            LobbyOp::SetConfig(config) => {
                if !self.apply_config(from, config, crate::ALCHEMICAL_STORM_OFFERED, out) {
                    return;
                }
            }
            LobbyOp::SetLlmThink(s) => {
                let max = self.cfg.llm_think_max_s.max(crate::MIN_LLM_THINK_S);
                self.llm_think_s = s.clamp(crate::MIN_LLM_THINK_S, max);
            }
            LobbyOp::SetLevel(hash) => {
                self.level = Some(hash);
                for s in self.seats.iter_mut().chain(&mut self.parked) {
                    s.s.level_ack = LevelAck::Pending;
                    s.level_spawns = None;
                }
            }
            LobbyOp::Start => return self.start(now, from, fresh, out),
            LobbyOp::StartOpenSession => return self.start_open_session(now, from, fresh, out),
            LobbyOp::BlobOk(hash)
            | LobbyOp::BlobBad(hash)
            | LobbyOp::LevelOk { level: hash, .. } => {
                if self.level != Some(hash) {
                    return; // A stale ack for a previous level.
                }
                let ack = if matches!(op, LobbyOp::BlobBad(_)) {
                    LevelAck::Bad
                } else {
                    LevelAck::Ok
                };
                let spawns = match op {
                    LobbyOp::LevelOk { spawns, .. } => Some(spawns),
                    _ => None,
                };
                for s in &mut self.seats {
                    if s.s.owner == Some(from) {
                        s.s.level_ack = ack;
                        s.level_spawns = spawns;
                    }
                }
            }
        }
        self.broadcast_lobby(out);
    }

    fn apply_config(
        &mut self,
        from: ConnId,
        config: sim::MatchConfig,
        storm_offered: bool,
        out: &mut Vec<Out>,
    ) -> bool {
        if !crate::calamity_offered(config.sudden_death.calamity, storm_offered) {
            err(out, from, ErrorCode::Malformed);
            return false;
        }
        self.config = config;
        true
    }

    /// Whether a seat's client reported fewer spawn points for the current level than the seats
    /// need: the same rule each client's match build applies ([`sim::MatchMode::fits_map`]).
    pub(crate) fn map_too_small(&self) -> bool {
        let seats = u8::try_from(self.seats.len()).unwrap_or(u8::MAX);
        self.seats
            .iter()
            .filter_map(|s| s.level_spawns)
            .min()
            .is_some_and(|spawns| !self.config.mode.fits_map(seats, usize::from(spawns)))
    }

    fn start(&mut self, now: u64, from: ConnId, fresh: [u8; 16], out: &mut Vec<Out>) {
        if self.map_too_small() {
            return err(out, from, ErrorCode::MapTooSmall);
        }
        if self.config.mode == MatchMode::Live {
            return self.start_live_trial(now, from, fresh, out);
        }
        if self.log_limit < TURN_LOG_RESERVE - HELD_INPUT_BYTES {
            return err(out, from, ErrorCode::CannotStart);
        }
        let n = self.seats.len();
        let min = if self.config.mode == MatchMode::Sandbox {
            1
        } else {
            2
        };
        let artificers = self.config.mode.artificers_per_seat(n as u8); // n <= MAX_SEATS
        let ok = n >= min
            && usize::from(artificers) * n <= usize::from(sim::Sim::MAX_ARTIFICERS)
            && self.level.is_some()
            && self
                .seats
                .iter()
                .all(|s| s.s.ready && s.s.owner.is_some() && s.s.level_ack == LevelAck::Ok);
        let Some(level) = self.level.filter(|_| ok) else {
            return err(out, from, ErrorCode::CannotStart);
        };
        let mut seed_bytes = [0u8; 8];
        seed_bytes.copy_from_slice(&fresh[..8]);
        let seed = u64::from_le_bytes(seed_bytes);
        let seats = self
            .seats
            .iter()
            .map(|s| SeatStart {
                team: s.s.team,
                artificers,
                // An absent book is invalid on purpose: `content::resolve` substitutes the
                // default deterministically.
                spellbook: s.s.spellbook.clone().unwrap_or_else(empty_spellbook),
                tombstone: s.s.tombstone,
                skin: s.s.skin,
            })
            .collect();
        let start = MatchStart {
            seed,
            config: self.config.clone(),
            level,
            seats,
        };
        let mut play = Play {
            turn: 0,
            active: sim::first_seat(seed, n as u8), // n <= MAX_SEATS
            deadline: None,
            hash_wait_since: None,
            forfeited: false,
            ticks: 0,
            hashes: Vec::new(),
            checks: Vec::new(),
            canon: Vec::new(),
            early: Vec::new(),
        };
        play.deadline = self.turn_deadline(now, play.active);
        self.phase = Phase::Playing(play);
        self.append(now, LogEntry::Start(start), out);
        self.broadcast_lobby(out);
    }

    /// tech §4.3: longest possible turn in the sim (a timeout pass or a cast at the last moment
    /// with a shot still in flight at the end of `Chaos`) plus thinking time and 5 s.
    fn turn_deadline(&self, now: u64, active: SeatId) -> Option<u64> {
        let t = &self.config.phase_ticks;
        let action = self.config.action_limit()?;
        let intro = u64::from(t.intro.max(1));
        let pass = intro
            + u64::from(action)
            + u64::from(t.resolve).max(u64::from(sim::WORLD_TICKS_PER_TURN));
        let settle = u64::from(t.resolve.max(u32::from(sim::WORLD_AFTER_LANDING)));
        let cast = intro
            + u64::from(action.saturating_sub(1))
            + (u64::from(t.retreat.max(1)) + u64::from(t.chaos_cap.max(1)) + settle)
                .max(u64::from(sim::WORLD_TICKS_PER_TURN));
        let ticks = pass.max(cast);
        let think = match self.seats.get(usize::from(active.0)).map(|s| s.s.kind) {
            Some(SeatKind::Bot(BotKind::LlmHarness)) => u64::from(self.llm_think_s) * 1000,
            Some(SeatKind::Bot(BotKind::Easy | BotKind::Tactical)) => self.cfg.bot_think_ms,
            Some(SeatKind::Human) | None => 0,
        };
        Some(now + ticks * 1000 / u64::from(sim::TICKS_PER_SECOND) + think + 5000)
    }

    fn turn_tick_cap(&self) -> u32 {
        let t = &self.config.phase_ticks;
        self.config
            .action_limit()
            .map_or(UNLIMITED_TURN_TICKS, |a| a.saturating_add(t.retreat))
    }

    // -----------------------------------------------------------------------------------------
    // Blobs

    /// Open sessions only use the selected map and active seats from a lobby.
    /// Discard drafts, superseded maps and interrupted uploads at the transition.
    pub(crate) fn prepare_open_blobs(&mut self) {
        for c in &mut self.conns {
            c.uploads = Vec::new();
            c.staged_skin = None;
        }
        self.blobs.retain(|(hash, bytes)| {
            !bytes.is_empty()
                && if Some(*hash) == self.level {
                    bytes.len() <= MAX_BLOB_BYTES
                } else {
                    bytes.len() <= MAX_OPEN_SKIN_BYTES
                        && self.seats.iter().any(|s| !s.out && s.s.skin == Some(*hash))
                }
        });
        self.blobs.shrink_to_fit();
        self.blob_bytes = self.blobs.iter().map(|(_, bytes)| bytes.len()).sum();
    }

    pub(crate) fn stored_blob(&self, hash: BlobHash) -> Option<&[u8]> {
        let i = self.blobs.binary_search_by_key(&hash, |(h, _)| *h).ok()?;
        Some(&self.blobs[i].1)
    }

    fn store_blob(&mut self, hash: BlobHash, bytes: Vec<u8>) {
        // Two owners can upload the same bytes concurrently. Once complete,
        // that hash must stop occupying every other owner's reservation.
        for conn in &mut self.conns {
            conn.uploads.retain(|(h, _)| *h != hash);
            let _ = conn.staged_skin.take_if(|(h, _)| *h == hash);
        }
        if let Err(i) = self.blobs.binary_search_by_key(&hash, |(h, _)| *h) {
            self.blob_bytes += bytes.len();
            self.blobs.insert(i, (hash, bytes));
        }
    }

    /// Send art when it becomes visible, including a re-equip of an existing
    /// hash. A late joiner deliberately does not have the whole outfit history.
    pub(crate) fn activate_skin(&mut self, ci: usize, hash: BlobHash, out: &mut Vec<Out>) {
        if let Some((_, bytes)) = self.conns[ci].staged_skin.take_if(|(h, _)| *h == hash) {
            self.store_blob(hash, bytes);
        }
        if let Some(bytes) = self
            .stored_blob(hash)
            .filter(|b| b.len() <= MAX_OPEN_SKIN_BYTES)
        {
            for c in &self.conns {
                send_blob(out, c.id, hash, bytes);
            }
        }
    }

    fn blob(
        &mut self,
        from: ConnId,
        hash: BlobHash,
        offset: u32,
        bytes: Vec<u8>,
        out: &mut Vec<Out>,
    ) {
        let Some(ci) = self.conn_index(from) else {
            return;
        };
        let open = self.is_open_session();
        if self.conns[ci].role != Role::Player || !(matches!(self.phase, Phase::Lobby) || open) {
            return err(out, from, ErrorCode::InProgress);
        }
        if bytes.is_empty() {
            return err(out, from, ErrorCode::Malformed);
        }
        if self.stored_blob(hash).is_some() {
            return;
        }
        let pending: usize = self
            .conns
            .iter()
            .flat_map(|c| c.uploads.iter().chain(&c.staged_skin))
            .map(|(_, b)| b.len())
            .sum();
        let limit = if open {
            MAX_OPEN_SKIN_BYTES
        } else {
            MAX_BLOB_BYTES
        };
        let reserved = self
            .conns
            .iter()
            .filter(|c| c.id != from && c.staged_skin.is_some())
            .count();
        let full = !open
            && self.blobs.len() + self.conns.iter().map(|c| c.uploads.len()).sum::<usize>()
                >= MAX_MATCH_BLOBS;
        let available = self.file_limit.min(MAX_ROOM_BLOB_BYTES);
        let uploads = &mut self.conns[ci].uploads;
        let i = match uploads.iter().position(|(h, _)| *h == hash) {
            Some(i) => i,
            None if full || uploads.len() >= MAX_PARTIAL_UPLOADS || offset != 0 => {
                return err(out, from, ErrorCode::TooLarge);
            }
            None => {
                uploads.push((hash, Vec::new()));
                uploads.len() - 1
            }
        };
        let partial = &mut uploads[i].1;
        if offset as usize != partial.len()
            || bytes.len() > limit.saturating_sub(partial.len())
            || bytes.len() > available.saturating_sub(self.blob_bytes + pending)
            || (open && self.blobs.len() + reserved >= MAX_OPEN_BLOBS)
        {
            uploads.remove(i);
            return err(out, from, ErrorCode::TooLarge);
        }
        partial.reserve_exact(bytes.len());
        partial.extend_from_slice(&bytes);
        if BlobHash::of(partial) != hash {
            return;
        }
        let (_, bytes) = uploads.remove(i);
        if open {
            self.conns[ci].staged_skin = Some((hash, bytes));
            if self
                .seats
                .iter()
                .any(|s| !s.out && s.s.owner == Some(from) && s.s.skin == Some(hash))
            {
                self.activate_skin(ci, hash, out);
            }
        } else {
            for c in &mut self.conns {
                if c.id != from {
                    if self.paged {
                        c.files.push_back(hash);
                    } else {
                        send_blob(out, c.id, hash, &bytes);
                    }
                }
            }
            self.store_blob(hash, bytes);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Match

    fn input(
        &mut self,
        now: u64,
        from: ConnId,
        seat: SeatId,
        turn: Turn,
        frames: crate::Frames,
        out: &mut Vec<Out>,
    ) {
        // A page sends [`BATCH_TICKS`] at a time, so there are never more runs than that.
        if frames.0.is_empty()
            || frames.0.len() > BATCH_TICKS
            || frames.0.iter().any(|&(_, n)| n == 0)
        {
            return err(out, from, ErrorCode::Malformed);
        }
        if !self.owns(from, seat) {
            return; // Not the owner: dropped (tech §4.3).
        }
        let cap = self.turn_tick_cap();
        let voter = self.voter(from);
        let Phase::Playing(p) = &mut self.phase else {
            return;
        };
        if turn == p.turn.wrapping_add(1) {
            // The sender finished the previous turn before the quorum: hold it. Its own hash of that
            // turn is here already, and says whose turn is next.
            let vote = p.hashes.iter().find(|(v, _)| voter.as_ref() == Some(v));
            let check = p.checks.iter().find(|(c, _)| *c == from);
            let next = (vote.map(|(_, h)| h))
                .or(check.map(|(_, h)| h))
                .and_then(|h| h.next_seat);
            let held = p.early.iter().filter(|(_, s, _)| *s == seat);
            let ticks = held.clone().map(|(_, _, f)| f.ticks()).sum::<u32>() + frames.ticks();
            if next != Some(seat)
                || held.count() >= MAX_EARLY_INPUTS
                || ticks as usize > MAX_EARLY_TICKS
            {
                // The page sends its turn again once it knows, after its hash. Whether the log has space for
                // it must not matter here: a page that is refused time and again leaves the match.
                return err(out, from, ErrorCode::RateLimited);
            }
            p.early.push((from, seat, frames));
            return;
        }
        if turn != p.turn || seat != p.active || p.forfeited {
            return;
        }
        let ticks = frames.ticks();
        if p.ticks.saturating_add(ticks) > cap {
            return;
        }
        p.ticks += ticks;
        self.append(now, LogEntry::Input { seat, turn, frames }, out);
    }

    fn concede(&mut self, now: u64, from: ConnId, seat: SeatId, out: &mut Vec<Out>) {
        if !self.owns(from, seat) {
            return err(out, from, ErrorCode::NotAdmin);
        }
        if let Phase::Live(l) = &mut self.phase {
            if l.open_session {
                self.leave_open_seat(now, seat, out);
                return;
            }
            let idx = usize::from(seat.0);
            if self.seats[idx].out {
                return;
            }
            self.seats[idx].out = true;
            l.queues[idx].reset();
            l.pending_ctl.push(Ctl::Concede(seat));
            if self.cfg.kind == RoomKind::Relay && seat == self.admin {
                let before = self.admin_conn();
                if self.migrate_admin(Some(now)) {
                    self.claims_to_new_admin(before, out);
                    self.broadcast_lobby(out);
                }
            }
            return;
        }
        let Phase::Playing(p) = &mut self.phase else {
            return err(out, from, ErrorCode::InProgress);
        };
        let s = &mut self.seats[usize::from(seat.0)];
        if s.out {
            return;
        }
        s.out = true;
        if p.active == seat {
            self.mark_forfeited(now);
        }
        self.forget_early();
        self.append(now, LogEntry::Ctl(Ctl::Concede(seat)), out);
        if self.cfg.kind == RoomKind::Relay && seat == self.admin {
            let before = self.admin_conn();
            if self.migrate_admin(Some(now)) {
                self.claims_to_new_admin(before, out);
                self.broadcast_lobby(out);
            }
        }
        self.check_quorum(now, out);
    }

    /// Held input is there for as long as its sender drives the seat. Whoever follows sends their own.
    /// Hashes that are only checked go with their connection, too.
    fn forget_early(&mut self) {
        if let Phase::Playing(p) = &mut self.phase {
            let conns = &self.conns;
            p.checks
                .retain(|(id, _)| conns.binary_search_by_key(id, |c| c.id).is_ok());
            p.early.retain(|(conn, seat, _)| {
                (self.seats.get(usize::from(seat.0)))
                    .is_some_and(|s| !s.out && s.s.owner == Some(*conn))
            });
        }
    }

    /// The same turn hash again: the page went back to what the room has confirmed
    /// ([`crate::Lockstep::resync`]), and sends everything after this hash once more.
    fn forget_early_of(&mut self, from: ConnId) {
        if let Phase::Playing(p) = &mut self.phase {
            p.early.retain(|(conn, _, _)| *conn != from);
        }
    }

    fn turn_hash(&mut self, now: u64, from: ConnId, th: TurnHash, out: &mut Vec<Out>) {
        let voter = self.voter(from);
        let Phase::Playing(p) = &mut self.phase else {
            return;
        };
        if th.turn > p.turn {
            return;
        }
        if th.turn < p.turn {
            // A late hash for a decided turn: checked against the canonical one.
            if p.canon.iter().any(|c| c.turn == th.turn && *c != th) {
                self.eject(now, from, th.turn, out);
            }
            return;
        }
        match voter {
            Some(voter) => {
                if p.hashes.iter().any(|(v, _)| *v == voter) {
                    return self.forget_early_of(from);
                }
                p.hashes.push((voter, th));
            }
            // Spectators, and players whose seats are all out: checked, never counted.
            None => {
                if p.checks.iter().any(|(c, _)| *c == from) {
                    return self.forget_early_of(from);
                }
                p.checks.push((from, th));
            }
        }
        self.arm_hash_wait(now);
        self.check_quorum(now, out);
    }

    /// The identity a connection votes as: its token, if it owns a seat still in the match.
    pub(crate) fn voter(&self, conn: ConnId) -> Option<SeatToken> {
        self.seats
            .iter()
            .any(|s| s.s.owner == Some(conn) && !s.out)
            .then_some(())?;
        self.conns[self.conn_index(conn)?].token.clone()
    }

    /// A connection's hash disagreed with the canonical one for `turn` (Fable's ruling, tech
    /// §4.3): it gets `Desync`; its seats leave the match; a spectator is dropped.
    fn eject(&mut self, now: u64, conn: ConnId, turn: Turn, out: &mut Vec<Out>) {
        if self.desyncs.len() < MAX_DESYNCS && !self.desyncs.contains(&(turn, conn)) {
            self.desyncs.push((turn, conn));
        }
        out.push(Out::Send(conn, ServerMsg::Desync { turn }));
        let Some(ci) = self.conn_index(conn) else {
            return;
        };
        if self.conns[ci].role == Role::Spectator {
            out.push(Out::Close(conn));
            self.conns.remove(ci);
            return;
        }
        for i in 0..self.seats.len() {
            if self.seats[i].s.owner == Some(conn) && !self.seats[i].out {
                self.seats[i].out = true;
                let seat = SeatId(i as u8); // < MAX_SEATS
                if let Phase::Playing(p) = &self.phase
                    && p.active == seat
                {
                    self.mark_forfeited(now);
                }
                self.append(now, LogEntry::Ctl(Ctl::SeatLeft(seat)), out);
            }
        }
        self.forget_early();
    }

    /// The match ends here, without a result.
    fn no_contest(&mut self, now: u64, turn: Turn, out: &mut Vec<Out>) {
        self.finished_at = Some(now);
        self.phase = Phase::Desynced(turn);
        self.broadcast(&ServerMsg::Desync { turn }, out);
        self.broadcast_lobby(out);
    }

    /// Decides the current turn (tech §4.3, Fable's ruling): a strict majority of connected,
    /// seat-owning identities agreeing on a hash defines the boundary and the next seat, and
    /// every dissenter is ejected. If disagreement leaves no majority possible, the match ends
    /// as no-contest.
    fn check_quorum(&mut self, now: u64, out: &mut Vec<Out>) {
        let Phase::Playing(p) = &self.phase else {
            return;
        };
        let mut seated: Vec<SeatToken> =
            self.conns.iter().filter_map(|c| self.voter(c.id)).collect();
        seated.sort_by_key(|t| t.0);
        seated.dedup();
        let n = seated.len();
        if n == 0 {
            return;
        }
        let votes: Vec<(SeatToken, TurnHash)> = p
            .hashes
            .iter()
            .filter(|(v, _)| seated.contains(v))
            .cloned()
            .collect();
        let count = |th: &TurnHash| votes.iter().filter(|(_, h)| h == th).count();
        let Some((best, best_n)) = votes
            .iter()
            .map(|(_, h)| (*h, count(h)))
            .max_by_key(|&(_, c)| c)
        else {
            return;
        };
        if best_n * 2 <= n {
            let split = votes.iter().any(|(_, h)| *h != best);
            if split && (best_n + (n - votes.len())) * 2 <= n {
                let turn = p.turn;
                for (v, _) in &votes {
                    for c in &self.conns {
                        if c.token.as_ref() == Some(v) {
                            self.desyncs.push((turn, c.id));
                        }
                    }
                }
                self.no_contest(now, turn, out);
            }
            return;
        }
        // Decided. Eject dissenters (voters and checkers).
        let turn = p.turn;
        let mut dissent: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|c| {
                votes
                    .iter()
                    .any(|(v, h)| c.token.as_ref() == Some(v) && *h != best)
            })
            .map(|c| c.id)
            .collect();
        dissent.extend(p.checks.iter().filter(|(_, h)| *h != best).map(|(c, _)| *c));
        for conn in dissent {
            self.eject(now, conn, turn, out);
        }
        if !matches!(self.phase, Phase::Playing(_)) {
            return;
        }
        let Some(next) = best.next_seat else {
            self.finished_at = Some(now);
            self.phase = Phase::Over(None);
            self.broadcast_lobby(out);
            return;
        };
        let deadline = self.turn_deadline(now, next);
        let Phase::Playing(p) = &mut self.phase else {
            return;
        };
        p.canon.push(best);
        if p.canon.len() > HASH_TURNS_KEPT as usize {
            p.canon.remove(0);
        }
        p.turn = turn.wrapping_add(1);
        p.active = next;
        p.deadline = deadline;
        p.hash_wait_since = None;
        p.forfeited = false;
        p.ticks = 0;
        p.hashes.clear();
        p.checks.clear();
        let early = std::mem::take(&mut p.early);
        let turn = p.turn;
        for (conn, seat, frames) in early {
            self.input(now, conn, seat, turn, frames, out);
        }
        // A seat that already left forfeits at once.
        if self.seats.get(usize::from(next.0)).is_none_or(|s| s.out)
            && matches!(self.phase, Phase::Playing(_))
        {
            self.mark_forfeited(now);
            self.append(now, LogEntry::Ctl(Ctl::Forfeit(next)), out);
        }
    }
}

pub(crate) fn err(out: &mut Vec<Out>, to: ConnId, code: ErrorCode) {
    out.push(Out::Send(to, ServerMsg::Error { code }));
}

fn valid_name(name: &str) -> bool {
    sim::init::display_text_ok(name, 16)
}

pub(crate) fn new_seat(
    name: String,
    team: TeamId,
    kind: SeatKind,
    owner: Option<ConnId>,
) -> LobbySeat {
    LobbySeat {
        name,
        team,
        ready: false,
        kind,
        spellbook: None,
        skin: None,
        tombstone: TombstoneMask::SOLID,
        owner,
        level_ack: LevelAck::Pending,
    }
}

pub(crate) fn empty_spellbook() -> Spellbook {
    Spellbook {
        name: "Codex".into(),
        spell_names: Default::default(),
        spells: core::array::from_fn(|_| SpellRef(Vec::new())),
        ultimates: core::array::from_fn(|_| SpellRef(Vec::new())),
        swift: UtilityId(0),
    }
}

pub(crate) fn send_blob(out: &mut Vec<Out>, to: ConnId, hash: BlobHash, bytes: &[u8]) {
    let mut offset = 0usize;
    for chunk in bytes.chunks(BLOB_CHUNK) {
        out.push(Out::Send(
            to,
            ServerMsg::Blob {
                hash,
                offset: offset as u32, // < MAX_BLOB_BYTES
                bytes: chunk.to_vec(),
            },
        ));
        offset += chunk.len();
    }
}

#[derive(Serialize, Deserialize)]
struct HandoffSeat {
    s: LobbySeat,
    token: Option<SeatToken>,
    out: bool,
    level_spawns: Option<u8>,
}

#[derive(Serialize, Deserialize)]
enum HandoffPhase {
    Lobby,
    Playing {
        turn: Turn,
        active: SeatId,
        deadline_remaining_ms: Option<u64>,
        forfeited: bool,
        ticks: u32,
        hashes: Vec<(SeatToken, TurnHash)>,
        canon: Vec<TurnHash>,
    },
    // Only Live Trials need a result without the original match log.
    Over(Option<sim::Outcome>),
    Desynced(Turn),
    Live(crate::room_live::HandoffLive),
}

/// [`HandoffBody`] as it is written: the same fields in the same order.
#[derive(Serialize)]
struct HandoffRef<'a> {
    creator: &'a Option<SeatToken>,
    ticket: &'a Option<crate::WatchTicket>,
    watch_key: &'a Option<WatchKey>,
    room: &'a RoomCode,
    sim_id: Option<u64>,
    seats: Vec<HandoffSeat>,
    config: &'a sim::MatchConfig,
    level: Option<BlobHash>,
    admin: SeatId,
    llm_think_s: u16,
    phase: HandoffPhase,
    log: &'a TurnLog,
    blobs: &'a [(BlobHash, Vec<u8>)],
}

#[derive(Deserialize)]
struct HandoffBody {
    creator: Option<SeatToken>,
    ticket: Option<crate::WatchTicket>,
    watch_key: Option<WatchKey>,
    room: RoomCode,
    sim_id: Option<u64>,
    seats: Vec<HandoffSeat>,
    config: sim::MatchConfig,
    level: Option<BlobHash>,
    admin: SeatId,
    llm_think_s: u16,
    phase: HandoffPhase,
    log: TurnLog,
    blobs: Vec<(BlobHash, Vec<u8>)>,
}

#[cfg(test)]
const _: () = assert!(BLOB_CHUNK + 64 < crate::MAX_BLOB_MSG as usize);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{FakeRules, FakeSim};
    use crate::{Frames, Lockstep};
    use sim::{Act, Outcome, TickInput};

    fn relay_room() -> RoomCore {
        RoomCore::new(RoomConfig::new(RoomCode("Q51TST".into()), RoomKind::Relay))
    }

    fn hello_player(name: &str) -> ClientMsg {
        ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 42,
            room: RoomCode("Q51TST".into()),
            token: None,
            name: name.into(),
            role: Role::Player,
            resume_seq: None,
        }
    }

    fn piece(hash: BlobHash, offset: u32, bytes: &[u8]) -> ClientMsg {
        ClientMsg::Blob {
            hash,
            offset,
            bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn tiny_open_records_cannot_overbook_the_last_slot_or_displace_known_art() {
        let cfg = RoomConfig::new(RoomCode("Q51TST".into()), RoomKind::Relay);
        let level = BlobHash::of(&[13; 64]);
        let start = MatchStart {
            seed: 1,
            config: sim::MatchConfig {
                mode: MatchMode::Sandbox,
                ..sim::MatchConfig::duel()
            },
            level,
            seats: vec![],
        };
        let mut room = RoomCore::new_open_session(cfg, start, vec![(level, vec![13; 64])], 0);
        // Set up a room with just one remaining record. Tiny fixture bodies make
        // the count guard observable well before the 8 MiB payload limit.
        for n in 0..(MAX_OPEN_BLOBS - 2) as u32 {
            let b = n.to_le_bytes();
            room.blobs.push((BlobHash::of(&b), b.to_vec()));
            room.blob_bytes += b.len();
        }
        room.blobs.sort_by_key(|(h, _)| *h);
        assert!(room.blob_bytes < MAX_ROOM_BLOB_BYTES);
        let (one, two) = (ConnId(1), ConnId(2));
        room.handle(0, one, hello_player("One"), [1; 16]);
        room.handle(0, two, hello_player("Two"), [2; 16]);
        let first = BlobHash::of(&[3; 32]);
        let last = BlobHash::of(&[4; 32]);
        assert!(
            room.handle(1, one, piece(first, 0, &[3; 32]), [0; 16])
                .is_empty()
        );
        let denied = room.handle(1, two, piece(last, 0, &[4; 32]), [0; 16]);
        assert!(denied.contains(&Out::Send(
            two,
            ServerMsg::Error {
                code: ErrorCode::TooLarge
            }
        )));
        room.activate_skin(0, first, &mut Vec::new());
        assert_eq!(room.blobs.len(), MAX_OPEN_BLOBS);
        assert!(room.stored_blob(level).is_some());
        assert!(room.stored_blob(last).is_none());
        let mut replay = vec![];
        room.activate_skin(1, first, &mut replay);
        assert_eq!(replay.len(), 2);
        assert_eq!(room.blobs.len(), MAX_OPEN_BLOBS);
    }

    #[test]
    fn partial_uploads_are_bounded_owned_and_freed_on_disconnect() {
        let mut room = relay_room();
        let (one, two) = (ConnId(1), ConnId(2));
        room.handle(0, one, hello_player("One"), [1; 16]);
        room.handle(0, two, hello_player("Two"), [2; 16]);
        let hash = BlobHash::of(&[4, 5]);
        let empty = room.handle(1, one, piece(hash, 0, &[]), [0; 16]);
        assert!(empty.contains(&Out::Send(
            one,
            ServerMsg::Error {
                code: ErrorCode::Malformed
            }
        )));
        assert!(room.conns[0].uploads.is_empty());
        room.handle(2, one, piece(hash, 0, &[4]), [0; 16]);
        // An offset from another socket cannot read, append to or destroy the prefix.
        let wrong = room.handle(3, two, piece(hash, 1, &[5]), [0; 16]);
        assert!(wrong.contains(&Out::Send(
            two,
            ServerMsg::Error {
                code: ErrorCode::TooLarge
            }
        )));
        assert!(room.stored_blob(hash).is_none());
        assert!(room.conns[1].uploads.is_empty());
        room.handle(4, two, piece(hash, 0, &[4]), [0; 16]);
        let forward = room.handle(5, one, piece(hash, 1, &[5]), [0; 16]);
        assert!(forward.contains(&Out::Send(
            two,
            ServerMsg::Blob {
                hash,
                offset: 0,
                bytes: vec![4, 5],
            }
        )));
        assert!(room.conns.iter().all(|c| c.uploads.is_empty()));
        for n in 0..MAX_PARTIAL_UPLOADS {
            room.handle(6, one, piece(BlobHash(n as u128), 0, &[9]), [0; 16]);
        }
        let over = room.handle(7, one, piece(BlobHash(100), 0, &[9]), [0; 16]);
        assert!(over.contains(&Out::Send(
            one,
            ServerMsg::Error {
                code: ErrorCode::TooLarge
            }
        )));
        assert_eq!(room.conns[0].uploads.len(), MAX_PARTIAL_UPLOADS);
        room.closed(8, one);
        assert!(room.conns.iter().all(|c| c.uploads.is_empty()));
        assert_eq!(room.stored_blob(hash), Some([4u8, 5].as_slice()));
    }

    #[test]
    fn opening_a_lobby_keeps_the_selected_map_and_outfit_but_discards_orphans() {
        let mut room = relay_room();
        let owner = ConnId(1);
        room.handle(0, owner, hello_player("Owner"), [1; 16]);
        let selected = vec![10; BLOB_CHUNK];
        let level = BlobHash::of(&selected);
        let skin = BlobHash::of(&[7; 512]);
        for bytes in [&selected[..], &[7; 512], &[8; 512], &[11; BLOB_CHUNK]] {
            room.handle(10, owner, piece(BlobHash::of(bytes), 0, bytes), [2; 16]);
        }
        room.handle(11, owner, piece(BlobHash(17), 0, &[13; 400]), [2; 16]);
        assert_eq!(room.blobs.len(), 4);
        assert_eq!(room.conns[0].uploads.len(), 1);
        for op in [
            LobbyOp::SetConfig(sim::MatchConfig {
                mode: sim::MatchMode::Sandbox,
                ..sim::MatchConfig::duel()
            }),
            LobbyOp::SetSkin {
                seat: SeatId(0),
                skin: Some(skin),
                tombstone: sim::TombstoneMask::SOLID,
            },
            LobbyOp::SetLevel(level),
            LobbyOp::BlobOk(level),
            LobbyOp::StartOpenSession,
        ] {
            room.handle(12, owner, ClientMsg::Lobby(op), [3; 16]);
        }
        assert!(room.is_open_session());
        assert!(room.conns[0].uploads.is_empty());
        assert_eq!(room.blobs.len(), 2);
        assert_eq!(room.blob_bytes, selected.len() + 512);
        assert_eq!(room.stored_blob(level), Some(&selected[..]));
        assert_eq!(room.stored_blob(skin), Some([7u8; 512].as_slice()));
        let large = vec![42; MAX_OPEN_SKIN_BYTES + 1];
        let over = room.handle(13, owner, piece(BlobHash::of(&large), 0, &large), [0; 16]);
        assert!(over.contains(&Out::Send(
            owner,
            ServerMsg::Error {
                code: ErrorCode::TooLarge
            }
        )));
        for n in 0..500u32 {
            let bytes = n.to_le_bytes();
            assert!(
                room.handle(
                    100 + 25 * u64::from(n),
                    owner,
                    piece(BlobHash::of(&bytes), 0, &bytes),
                    [0; 16]
                )
                .is_empty()
            );
        }
        assert_eq!(room.blobs.len(), 2);
        assert!(room.conns[0].uploads.is_empty());
        assert!(room.conns[0].staged_skin.is_some());
        let adopted = RoomCore::import(room.cfg.clone(), &room.export(13_000), 13_010).unwrap();
        assert_eq!(adopted.blobs, room.blobs);
        assert_eq!(adopted.blob_bytes, room.blob_bytes);
    }

    fn start_three_seat_match(bot_kind: BotKind) -> (RoomCore, ConnId, ConnId) {
        let mut room = relay_room();
        let host = ConnId(1);
        let guest = ConnId(2);
        let level = BlobHash(0xBEEF);
        let _ = room.handle(0, host, hello_player("Host"), [1; 16]);
        let _ = room.handle(10, guest, hello_player("Guest"), [2; 16]);
        let _ = room.handle(
            20,
            host,
            ClientMsg::Lobby(LobbyOp::AddBot(bot_kind)),
            [3; 16],
        );
        let _ = room.handle(
            30,
            host,
            ClientMsg::Lobby(LobbyOp::SetLevel(level)),
            [4; 16],
        );
        let _ = room.handle(40, host, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [5; 16]);
        let _ = room.handle(50, guest, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [6; 16]);
        let _ = room.handle(60, host, ClientMsg::Lobby(LobbyOp::SetReady(true)), [7; 16]);
        let _ = room.handle(
            70,
            guest,
            ClientMsg::Lobby(LobbyOp::SetReady(true)),
            [8; 16],
        );
        let _ = room.handle(100, host, ClientMsg::Lobby(LobbyOp::Start), [9; 16]);
        assert!(matches!(room.phase(), RoomPhase::Playing { turn: 0, .. }));
        (room, host, guest)
    }

    /// A lobby of `bots + 2` seats in `mode` whose clients report `spawns` spawn points with
    /// their level acknowledgement (`LobbyOp::LevelOk`, PROTO 8).
    fn capacity_room(mode: MatchMode, bots: usize, spawns: u8) -> (RoomCore, ConnId, BlobHash) {
        let mut room = relay_room();
        let (host, guest) = (ConnId(1), ConnId(2));
        let level = BlobHash(0xBEEF);
        let _ = room.handle(0, host, hello_player("Host"), [1; 16]);
        let _ = room.handle(10, guest, hello_player("Guest"), [2; 16]);
        let mut config = room.lobby().config.clone();
        config.mode = mode;
        let _ = room.handle(
            15,
            host,
            ClientMsg::Lobby(LobbyOp::SetConfig(config)),
            [3; 16],
        );
        for _ in 0..bots {
            let _ = room.handle(
                20,
                host,
                ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)),
                [3; 16],
            );
        }
        let _ = room.handle(
            30,
            host,
            ClientMsg::Lobby(LobbyOp::SetLevel(level)),
            [4; 16],
        );
        for (t, c) in [(40, host), (50, guest)] {
            let ok = LobbyOp::LevelOk { level, spawns };
            let _ = room.handle(t, c, ClientMsg::Lobby(ok), [5; 16]);
            let _ = room.handle(t + 5, c, ClientMsg::Lobby(LobbyOp::SetReady(true)), [7; 16]);
        }
        (room, host, level)
    }

    fn refused_too_small(outs: &[Out], host: ConnId) -> bool {
        outs.contains(&Out::Send(
            host,
            ServerMsg::Error {
                code: ErrorCode::MapTooSmall,
            },
        ))
    }

    #[test]
    fn the_room_refuses_a_start_the_map_cannot_hold() {
        // Free-for-all: five seats on four spawns are refused; on six they start.
        let (mut room, host, _) = capacity_room(MatchMode::FreeForAll, 3, 4);
        let outs = room.handle(100, host, ClientMsg::Lobby(LobbyOp::Start), [9; 16]);
        assert!(refused_too_small(&outs, host), "{outs:?}");
        assert_eq!(room.phase(), RoomPhase::Lobby);
        let (mut room, host, _) = capacity_room(MatchMode::FreeForAll, 3, 6);
        let outs = room.handle(100, host, ClientMsg::Lobby(LobbyOp::Start), [9; 16]);
        assert!(!refused_too_small(&outs, host));
        assert!(matches!(room.phase(), RoomPhase::Playing { .. }));

        // Live Trial takes the same rule before its own checks.
        let (mut room, host, _) = capacity_room(MatchMode::Live, 3, 4);
        let outs = room.handle(100, host, ClientMsg::Lobby(LobbyOp::Start), [9; 16]);
        assert!(refused_too_small(&outs, host));
    }

    #[test]
    fn squad_counts_two_artificers_a_seat_when_there_are_two_seats() {
        // Two-seat Squad puts two Artificers on each seat: four spawns needed, three refused.
        let (mut room, host, _) = capacity_room(MatchMode::Squad, 0, 3);
        let outs = room.handle(100, host, ClientMsg::Lobby(LobbyOp::Start), [9; 16]);
        assert!(refused_too_small(&outs, host));
        // Three-seat Squad is one Artificer a seat: three spawns hold it.
        let (mut room, host, _) = capacity_room(MatchMode::Squad, 1, 3);
        let outs = room.handle(100, host, ClientMsg::Lobby(LobbyOp::Start), [9; 16]);
        assert!(!refused_too_small(&outs, host), "{outs:?}");
    }

    #[test]
    fn a_map_change_forgets_the_old_spawn_count_and_handoff_keeps_it() {
        let (mut room, host, _) = capacity_room(MatchMode::FreeForAll, 3, 4);
        let adopted = RoomCore::import(room.cfg.clone(), &room.export(90), 95).unwrap();
        assert!(
            adopted.map_too_small(),
            "the reported count survives a relay handoff"
        );
        // A new map clears every report until its own acknowledgements arrive.
        let bigger = BlobHash(0xCAFE);
        let _ = room.handle(
            100,
            host,
            ClientMsg::Lobby(LobbyOp::SetLevel(bigger)),
            [4; 16],
        );
        assert!(!room.map_too_small());
        assert!(room.seats.iter().all(|s| s.level_spawns.is_none()));
        // A stale ack for the old level changes nothing.
        let stale = LobbyOp::LevelOk {
            level: BlobHash(0xBEEF),
            spawns: 2,
        };
        let _ = room.handle(110, host, ClientMsg::Lobby(stale), [5; 16]);
        assert!(!room.map_too_small());
        let fresh = LobbyOp::LevelOk {
            level: bigger,
            spawns: 6,
        };
        let _ = room.handle(120, host, ClientMsg::Lobby(fresh), [5; 16]);
        assert!(!room.map_too_small());
    }

    fn cast_frames() -> Frames {
        Frames::encode(&[TickInput {
            buttons: 0,
            aim: 4096,
            act: Some(Act::Cast { slot: 0, power: 80 }),
        }])
    }

    #[test]
    fn host_concede_mid_match_promotes_guest_and_accepts_guest_bot_inputs() {
        let (mut room, host, guest) = start_three_seat_match(BotKind::Easy);
        let bot = SeatId(2);
        assert_eq!(room.lobby().admin, SeatId(0));
        assert_eq!(room.lobby().seats[2].owner, Some(host));

        // Host forfeits mid-match: RoomCore logs Concede, promotes Guest to admin, moves Easy Bot
        // to Guest, and broadcasts LobbyState immediately.
        let outs = room.handle(200, host, ClientMsg::Concede(SeatId(0)), [10; 16]);
        assert!(room.log().contains(&LogEntry::Ctl(Ctl::Concede(SeatId(0)))));
        let lobby = room.lobby();
        assert_eq!(lobby.admin, SeatId(1));
        assert_eq!(lobby.seats[2].owner, Some(guest));
        assert!(outs.iter().any(|o| matches!(
            o,
            Out::Send(c, ServerMsg::LobbyState(l))
                if *c == guest && l.admin == SeatId(1) && l.seats[2].owner == Some(guest)
        )));

        // Advance to Turn 1 with Bot (seat 2) active via Guest's sole remaining voter hash.
        let th = TurnHash {
            turn: 0,
            tick: 100,
            hash: 0xABCD,
            next_seat: Some(bot),
        };
        let _ = room.handle(250, guest, ClientMsg::TurnHash(th), [11; 16]);
        assert_eq!(
            room.phase(),
            RoomPhase::Playing {
                turn: 1,
                active: bot,
            }
        );

        // Stale bot inputs from the departed Host are rejected.
        let before = room.log().len();
        let _ = room.handle(
            300,
            host,
            ClientMsg::Input {
                seat: bot,
                turn: 1,
                frames: cast_frames(),
            },
            [12; 16],
        );
        assert_eq!(room.log().len(), before);

        // Bot inputs from the newly promoted admin (Guest) are accepted and logged.
        let _ = room.handle(
            310,
            guest,
            ClientMsg::Input {
                seat: bot,
                turn: 1,
                frames: cast_frames(),
            },
            [13; 16],
        );
        assert_eq!(room.log().len(), before + 1);
        assert!(matches!(
            room.log().last(),
            Some(LogEntry::Input {
                seat,
                turn: 1,
                ..
            }) if *seat == bot
        ));
    }

    #[test]
    fn host_disconnect_mid_bot_turn_migrates_bot_and_preserves_turn() {
        let (mut room, host, guest) = start_three_seat_match(BotKind::Tactical);
        let bot = SeatId(2);

        // Reach Turn 1 where Tactical Bot is active.
        let th = TurnHash {
            turn: 0,
            tick: 80,
            hash: 0x1234,
            next_seat: Some(bot),
        };
        let _ = room.handle(200, host, ClientMsg::TurnHash(th), [10; 16]);
        let _ = room.handle(210, guest, ClientMsg::TurnHash(th), [11; 16]);
        assert_eq!(
            room.phase(),
            RoomPhase::Playing {
                turn: 1,
                active: bot,
            }
        );
        let old_deadline = room.deadline();

        // Host disconnects mid-bot-turn at t = 15_000.
        let outs = room.closed(15_000, host);
        let lobby = room.lobby();
        assert_eq!(lobby.admin, SeatId(1));
        assert_eq!(lobby.seats[2].owner, Some(guest));
        assert!(outs.iter().any(|o| matches!(
            o,
            Out::Send(c, ServerMsg::LobbyState(l))
                if *c == guest && l.admin == SeatId(1) && l.seats[2].owner == Some(guest)
        )));
        // Deadline is extended (not forfeited) so Guest has full think budget to finish the turn.
        if let (Some(old), Some(new)) = (old_deadline, room.deadline()) {
            assert!(new >= old);
        }

        // Guest immediately submits a Cast for the bot on Turn 1; RoomCore accepts it.
        let before = room.log().len();
        let _ = room.handle(
            15_100,
            guest,
            ClientMsg::Input {
                seat: bot,
                turn: 1,
                frames: cast_frames(),
            },
            [12; 16],
        );
        assert_eq!(room.log().len(), before + 1);
    }

    #[test]
    fn admin_migration_prefers_active_human_over_conceded_human() {
        let mut room = relay_room();
        let host = ConnId(1);
        let g1 = ConnId(2);
        let g2 = ConnId(3);
        let level = BlobHash(0xCAFE);
        let _ = room.handle(0, host, hello_player("Host"), [1; 16]);
        let _ = room.handle(10, g1, hello_player("Guest1"), [2; 16]);
        let _ = room.handle(20, g2, hello_player("Guest2"), [3; 16]);
        let _ = room.handle(
            30,
            host,
            ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)),
            [4; 16],
        );
        let _ = room.handle(
            40,
            host,
            ClientMsg::Lobby(LobbyOp::SetLevel(level)),
            [5; 16],
        );
        for c in [host, g1, g2] {
            let _ = room.handle(50, c, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [6; 16]);
            let _ = room.handle(60, c, ClientMsg::Lobby(LobbyOp::SetReady(true)), [7; 16]);
        }
        let _ = room.handle(100, host, ClientMsg::Lobby(LobbyOp::Start), [8; 16]);

        // Guest1 (seat 1) concedes first; Host still owns admin + bot.
        let _ = room.handle(200, g1, ClientMsg::Concede(SeatId(1)), [9; 16]);
        assert_eq!(room.lobby().admin, SeatId(0));

        // Now Host concedes: Guest2 (seat 2, still active) is promoted over conceded Guest1.
        let _ = room.handle(300, host, ClientMsg::Concede(SeatId(0)), [10; 16]);
        let lobby = room.lobby();
        assert_eq!(lobby.admin, SeatId(2));
        assert_eq!(lobby.seats[3].owner, Some(g2));
    }

    fn start_long_turn_room(input_count: u32) -> (RoomCore, ConnId, ConnId, SeatId, ConnId, u64) {
        let mut room = relay_room();
        let host = ConnId(1);
        let guest = ConnId(2);
        let level_bytes = vec![7u8; 64];
        let level = BlobHash::of(&level_bytes);
        let _ = room.handle(0, host, hello_player("Host"), [1; 16]);
        let _ = room.handle(10, guest, hello_player("Guest"), [2; 16]);
        let _ = room.handle(20, host, piece(level, 0, &level_bytes), [3; 16]);
        let _ = room.handle(
            30,
            host,
            ClientMsg::Lobby(LobbyOp::SetLevel(level)),
            [4; 16],
        );
        for c in [host, guest] {
            let _ = room.handle(40, c, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [5; 16]);
            let _ = room.handle(50, c, ClientMsg::Lobby(LobbyOp::SetReady(true)), [6; 16]);
        }
        let _ = room.handle(60, host, ClientMsg::Lobby(LobbyOp::Start), [7; 16]);
        let RoomPhase::Playing { turn: 0, active } = room.phase() else {
            panic!("expected Playing turn 0, got {:?}", room.phase());
        };
        let active_conn = if active == SeatId(0) { host } else { guest };
        let other_conn = if active_conn == host { guest } else { host };
        let mut now = 100u64;
        for i in 0..input_count {
            now += 20;
            let _ = room.handle(
                now,
                active_conn,
                ClientMsg::Input {
                    seat: active,
                    turn: 0,
                    frames: Frames::encode(&[TickInput {
                        buttons: 0,
                        aim: (i % 360) as u16,
                        act: None,
                    }]),
                },
                [8; 16],
            );
            if i.is_multiple_of(100) {
                let _ = room.handle(now, other_conn, ClientMsg::Ping, [9; 16]);
            }
        }
        assert_eq!(room.log().len(), input_count as usize + 1);
        (room, host, guest, active, active_conn, now)
    }

    #[test]
    fn welcome_names_the_end_of_the_history() {
        fn cursors(out: &[Out]) -> (Seq, Seq) {
            out.iter()
                .find_map(|m| match m {
                    Out::Send(
                        _,
                        ServerMsg::Welcome {
                            log_from, log_end, ..
                        },
                    ) => Some((*log_from, *log_end)),
                    _ => None,
                })
                .unwrap()
        }
        let mut lobby = relay_room();
        assert_eq!(
            cursors(&lobby.handle(0, ConnId(1), hello_player("Ada"), [1; 16])),
            (0, 0)
        );
        let (mut room, _, _, _, _, now) = start_long_turn_room(300);
        let fresh = join_watcher(&mut room, now, ConnId(8), "Mara");
        assert_eq!(cursors(&fresh), (0, 301));
        assert!(
            fresh
                .iter()
                .any(|m| matches!(m, Out::Send(ConnId(8), ServerMsg::Blob { .. })))
        );
        let resume = |seq| {
            let mut msg = hello_player("Ada");
            if let ClientMsg::Hello {
                token, resume_seq, ..
            } = &mut msg
            {
                *token = Some(SeatToken([1; 16]));
                *resume_seq = Some(seq);
            }
            msg
        };
        assert_eq!(
            cursors(&room.handle(now, ConnId(4), resume(120), [4; 16])),
            (121, 301)
        );
        assert_eq!(
            cursors(&room.handle(now, ConnId(5), resume(300), [5; 16])),
            (301, 301)
        );
        let (mut live, host, _) = capacity_room(MatchMode::Live, 0, 6);
        live.handle(100, host, ClientMsg::Lobby(LobbyOp::Start), [7; 16]);
        live.tick(200);
        let Phase::Live(l) = &live.phase else {
            panic!()
        };
        let end = l.next_seq;
        assert!(end > 1);
        assert_eq!(
            cursors(&live.handle(200, ConnId(4), resume(0), [4; 16])),
            (1, end)
        );
    }

    fn join_watcher(room: &mut RoomCore, now: u64, id: ConnId, name: &str) -> Vec<Out> {
        let key = WatchKey([9; 16]);
        room.handle(now, ConnId(1), ClientMsg::WantWatchTicket, [8; 16]);
        assert_eq!(
            room.set_watch_key(&crate::WatchTicket([8; 16]), key.clone()),
            200
        );
        let code = room.cfg.room.clone();
        let nonce = [id.0 as u8; 16];
        room.handle(
            now,
            id,
            ClientMsg::Watch {
                proto: PROTO_VERSION,
                sim_id: 42,
                room: code.clone(),
                resume_seq: None,
            },
            nonce,
        );
        let member = crate::MemberId(id.0);
        room.handle(
            now,
            id,
            ClientMsg::WatchProof {
                member,
                name: name.into(),
                mac: key.sign(&code, nonce, member, name).unwrap(),
            },
            [0; 16],
        )
    }

    #[test]
    fn turn_replay_paged_order_interleaved_move_two_joiners_and_leave() {
        let (mut room, host, guest, active, active_conn, mut now) = start_long_turn_room(300);
        assert_eq!(room.next_wake_ms(now), None);

        let j1 = ConnId(3);
        let j2 = ConnId(4);
        let outs1 = join_watcher(&mut room, now, j1, "Eye1");
        let outs2 = join_watcher(&mut room, now, j2, "Eye2");

        let to_j1 = outs1
            .iter()
            .filter(|o| matches!(o, Out::Send(c, _) if *c == j1))
            .count();
        let to_j2 = outs2
            .iter()
            .filter(|o| matches!(o, Out::Send(c, _) if *c == j2))
            .count();
        assert!(
            to_j1 <= crate::LIVE_REPLAY_PAGE_ENTRIES + 4,
            "j1 hello burst too large: {to_j1}"
        );
        assert!(
            to_j2 <= crate::LIVE_REPLAY_PAGE_ENTRIES + 4,
            "j2 hello burst too large: {to_j2}"
        );
        assert!(room.next_wake_ms(now).is_some());

        let mut j1_logs: Vec<(Seq, LogEntry)> = outs1
            .into_iter()
            .filter_map(|o| match o {
                Out::Send(c, ServerMsg::Log { seq, entry }) if c == j1 => Some((seq, entry)),
                _ => None,
            })
            .collect();
        assert!(!j1_logs.is_empty() && j1_logs.len() < room.log().len());

        // Active player makes a move while BOTH j1 and j2 are mid-replay.
        let marker_frames = Frames::encode(&[TickInput {
            buttons: 0,
            aim: 12_345,
            act: None,
        }]);
        now += 20;
        let move_outs = room.handle(
            now,
            active_conn,
            ClientMsg::Input {
                seat: active,
                turn: 0,
                frames: marker_frames.clone(),
            },
            [12; 16],
        );
        let move_seq = (room.log().len() - 1) as Seq;
        assert_eq!(move_seq, 301);
        // Caught-up players receive the live move immediately.
        for c in [host, guest] {
            assert!(move_outs.iter().any(|o| matches!(
                o,
                Out::Send(to, ServerMsg::Log { seq, .. }) if *to == c && *seq == move_seq
            )));
        }
        // Neither replaying joiner may see the new move overtake its history.
        for c in [j1, j2] {
            assert!(
                !move_outs
                    .iter()
                    .any(|o| matches!(o, Out::Send(to, ServerMsg::Log { .. }) if *to == c)),
                "new move overtook history for {c:?}"
            );
        }

        // j2 leaves halfway through history replay.
        let _ = room.closed(now, j2);
        assert!(room.conn_index(j2).is_none());

        // Temporary zero budget pauses j1 without dropping it before leave_grace_ms.
        now += 100;
        let paused = room.tick_with_replay_budget(now, |_| 0);
        assert!(
            !paused
                .iter()
                .any(|o| matches!(o, Out::Send(c, ServerMsg::Log { .. }) if *c == j1))
        );
        assert!(room.conn_index(j1).is_some());

        // Stream remaining pages to j1 with budget 32; j2 must never receive anything.
        for _ in 0..32 {
            now += 20;
            let page = room.tick_with_replay_budget(now, |cid| if cid == j1 { 32 } else { 0 });
            assert!(
                !page
                    .iter()
                    .any(|o| matches!(o, Out::Send(c, _) if *c == j2)),
                "departed joiner j2 received output"
            );
            let logs: Vec<(Seq, LogEntry)> = page
                .into_iter()
                .filter_map(|o| match o {
                    Out::Send(c, ServerMsg::Log { seq, entry }) if c == j1 => Some((seq, entry)),
                    _ => None,
                })
                .collect();
            assert!(logs.len() <= 32, "page exceeded budget: {}", logs.len());
            if logs.is_empty() {
                break;
            }
            j1_logs.extend(logs);
        }

        assert_eq!(j1_logs.len(), room.log().len());
        for (i, (seq, entry)) in j1_logs.iter().enumerate() {
            assert_eq!(*seq, i as Seq, "gap or reorder at index {i}");
            assert_eq!(entry, &room.log()[i], "entry mismatch at seq {i}");
        }
        assert_eq!(
            j1_logs[move_seq as usize].1,
            LogEntry::Input {
                seat: active,
                turn: 0,
                frames: marker_frames,
            }
        );
        assert_eq!(room.next_wake_ms(now), None);

        // Once caught up, the next live move broadcasts directly to j1.
        now += 20;
        let after = room.handle(
            now,
            active_conn,
            ClientMsg::Input {
                seat: active,
                turn: 0,
                frames: Frames::encode(&[TickInput::default()]),
            },
            [13; 16],
        );
        assert!(after.iter().any(|o| matches!(
            o,
            Out::Send(c, ServerMsg::Log { seq, .. }) if *c == j1 && *seq == move_seq + 1
        )));
    }

    #[test]
    fn turn_replay_stalled_reader_is_dropped_after_leave_grace() {
        let (mut room, host, guest, _, _, mut now) = start_long_turn_room(200);
        let stalled = ConnId(3);
        let _ = join_watcher(&mut room, now, stalled, "Stalled");
        assert!(room.conn_index(stalled).is_some());

        let grace = room.cfg.leave_grace_ms;
        // First zero-budget tick starts the stall clock.
        let t0 = now + 100;
        let _ = room.tick_with_replay_budget(t0, |_| 0);
        assert!(room.conn_index(stalled).is_some());

        // Keep Ping traffic flowing so last_heard stays fresh; zero budget must still drop it.
        now = t0;
        while now.saturating_sub(t0) + 1_000 < grace {
            now += 1_000;
            for c in [host, guest, stalled] {
                let _ = room.handle(now, c, ClientMsg::Ping, [21; 16]);
            }
            let outs = room.tick_with_replay_budget(now, |_| 0);
            assert!(
                !outs.contains(&Out::Close(stalled)),
                "stalled reader dropped too early at dt={}",
                now - t0
            );
            assert!(room.conn_index(stalled).is_some());
        }

        now = t0 + grace;
        for c in [host, guest, stalled] {
            let _ = room.handle(now, c, ClientMsg::Ping, [22; 16]);
        }
        let outs = room.tick_with_replay_budget(now, |_| 0);
        assert!(
            outs.contains(&Out::Close(stalled)),
            "stalled reader must be closed at leave_grace_ms"
        );
        assert!(room.conn_index(stalled).is_none());
        assert_eq!(room.next_wake_ms(now), None);
    }

    #[test]
    fn room_capacity_adopts_selected_art_from_earlier_lobbies() {
        let mut r = relay_room();
        r.handle(0, ConnId(1), hello_player("Ada"), [1; 16]);
        let mut blobs: Vec<_> = (0..90u8).map(|n| (BlobHash::of(&[n]), vec![n])).collect();
        blobs.sort_by_key(|(h, _)| *h);
        let level = blobs[80].0;
        let skin = blobs[87].0;
        r.level = Some(level);
        r.seats[0].s.skin = Some(skin);
        r.blobs = blobs;
        let adopted = RoomCore::import(r.cfg.clone(), &r.export(0), 1).unwrap();
        assert_eq!(adopted.blobs.len(), 2);
        assert!(adopted.stored_blob(level).is_some());
        assert!(adopted.stored_blob(skin).is_some());
    }

    #[test]
    fn room_capacity_reuse_waits_for_pending_inputs_and_checks() {
        let (mut r, _, _, active, _, _) = start_long_turn_room(1);
        let id = ConnId(9);
        let Phase::Playing(p) = &mut r.phase else {
            panic!()
        };
        p.early
            .push((id, active, Frames::encode(&[TickInput::default()])));
        assert!(r.references_connection(id));
        let Phase::Playing(p) = &mut r.phase else {
            panic!()
        };
        p.early.clear();
        p.checks.push((
            id,
            TurnHash {
                turn: 0,
                tick: 0,
                hash: 0,
                next_seat: None,
            },
        ));
        assert!(r.references_connection(id));
        let Phase::Playing(p) = &mut r.phase else {
            panic!()
        };
        p.checks.clear();
        assert!(!r.references_connection(id));
    }

    struct DuelPeer {
        conn: Option<ConnId>,
        seat: SeatId,
        team: TeamId,
        token: Option<SeatToken>,
        ls: Option<Lockstep<FakeSim>>,
    }

    struct DuelHarness {
        room: RoomCore,
        peers: Vec<DuelPeer>,
        rules: FakeRules,
        next_conn: u16,
        now: u64,
    }

    impl DuelHarness {
        fn start(rules: FakeRules) -> Self {
            Self::start_n(rules, 2)
        }

        fn start_n(rules: FakeRules, n: usize) -> Self {
            let room = relay_room();
            let peers = (0..n)
                .map(|i| DuelPeer {
                    conn: Some(ConnId((i + 1) as u16)),
                    seat: SeatId(i as u8),
                    team: TeamId(i as u8),
                    token: None,
                    ls: None,
                })
                .collect();
            let mut h = Self {
                room,
                peers,
                rules,
                next_conn: (n + 1) as u16,
                now: 0,
            };
            let level_bytes = vec![7u8; 64];
            let level = BlobHash::of(&level_bytes);
            for i in 0..n {
                let cid = ConnId((i + 1) as u16);
                let outs = h.room.handle(
                    (i as u64) * 10,
                    cid,
                    hello_player(&format!("P{i}")),
                    [(i + 1) as u8; 16],
                );
                h.deliver(outs);
            }
            let base = (n as u64) * 10;
            let outs = h
                .room
                .handle(base, ConnId(1), piece(level, 0, &level_bytes), [20; 16]);
            h.deliver(outs);
            let outs = h.room.handle(
                base + 10,
                ConnId(1),
                ClientMsg::Lobby(LobbyOp::SetLevel(level)),
                [21; 16],
            );
            h.deliver(outs);
            for i in 0..n {
                let cid = ConnId((i + 1) as u16);
                let outs = h.room.handle(
                    base + 20,
                    cid,
                    ClientMsg::Lobby(LobbyOp::BlobOk(level)),
                    [22; 16],
                );
                h.deliver(outs);
                let outs = h.room.handle(
                    base + 30,
                    cid,
                    ClientMsg::Lobby(LobbyOp::SetReady(true)),
                    [23; 16],
                );
                h.deliver(outs);
            }
            h.now = base + 40;
            let outs = h
                .room
                .handle(h.now, ConnId(1), ClientMsg::Lobby(LobbyOp::Start), [24; 16]);
            h.deliver(outs);
            let lobby = h.room.lobby();
            for i in 0..n {
                h.peers[i].team = lobby.seats[i].team;
                assert!(h.peers[i].ls.is_some());
            }
            h
        }

        fn deliver(&mut self, outs: Vec<Out>) {
            for o in outs {
                match o {
                    Out::Send(to, msg) => {
                        let Some(p) = self.peers.iter_mut().find(|p| p.conn == Some(to)) else {
                            continue;
                        };
                        match msg {
                            ServerMsg::Welcome { token, seat, .. } => {
                                if token.is_some() {
                                    p.token = token;
                                }
                                if let Some(s) = seat {
                                    p.seat = s;
                                }
                            }
                            ServerMsg::Log { seq, entry } => match entry {
                                LogEntry::Start(start) => {
                                    let sim = FakeSim::from_start(&start, self.rules);
                                    p.ls = Some(Lockstep::new(sim, seq, vec![p.seat]));
                                }
                                other => {
                                    p.ls.as_mut()
                                        .expect("log after start")
                                        .on_log(seq, other)
                                        .expect("ordered log");
                                }
                            },
                            _ => {}
                        }
                    }
                    Out::Close(to) => {
                        if let Some(p) = self.peers.iter_mut().find(|p| p.conn == Some(to)) {
                            p.conn = None;
                        }
                    }
                }
            }
        }

        fn ping_connected(&mut self) {
            for i in 0..self.peers.len() {
                if let Some(cid) = self.peers[i].conn {
                    let outs = self.room.handle(self.now, cid, ClientMsg::Ping, [8; 16]);
                    self.deliver(outs);
                }
            }
        }

        fn pump_peer(&mut self, i: usize, play: bool, end_turn: bool) {
            let mut outgoing = Vec::new();
            if let Some(ls) = &mut self.peers[i].ls {
                let mut ev = Vec::new();
                ls.advance(4_096, &mut ev);
                if play && ls.local_turn().is_some() {
                    if end_turn {
                        ls.push_local(
                            TickInput {
                                buttons: 0,
                                aim: 0,
                                act: Some(Act::EndTurn),
                            },
                            &mut ev,
                        );
                    } else {
                        for _ in 0..4 {
                            if !ls.push_local(TickInput::default(), &mut ev) {
                                break;
                            }
                        }
                    }
                    ls.advance(4_096, &mut ev);
                }
                ls.drain_outgoing(&mut outgoing);
            }
            if let Some(cid) = self.peers[i].conn {
                for msg in outgoing {
                    let outs = self.room.handle(self.now, cid, msg, [9; 16]);
                    self.deliver(outs);
                }
            }
        }

        fn pump_peers(&mut self, play: &[bool], end_turn: &[bool]) {
            for i in 0..self.peers.len() {
                self.pump_peer(i, play[i], end_turn[i]);
            }
        }

        fn active_peer(&self) -> usize {
            let RoomPhase::Playing { active, .. } = self.room.phase() else {
                panic!("expected Playing, got {:?}", self.room.phase());
            };
            (0..self.peers.len())
                .find(|&i| self.peers[i].seat == active)
                .expect("active peer")
        }

        fn turn(&self) -> Turn {
            let RoomPhase::Playing { turn, .. } = self.room.phase() else {
                panic!("expected Playing, got {:?}", self.room.phase());
            };
            turn
        }

        fn play_turns(&mut self, target_turn: Turn) {
            let mut steps = 0u32;
            let n = self.peers.len();
            let play = vec![true; n];
            let end = vec![false; n];
            while self.turn() < target_turn {
                self.now += 20;
                steps += 1;
                if steps.is_multiple_of(50) {
                    self.ping_connected();
                }
                self.pump_peers(&play, &end);
                let outs = self.room.tick(self.now);
                self.deliver(outs);
            }
        }

        fn disconnect_peer(&mut self, idx: usize) {
            if let Some(old) = self.peers[idx].conn.take() {
                let outs = self.room.closed(self.now, old);
                self.deliver(outs);
            }
        }

        fn reload_peer(&mut self, idx: usize) -> ConnId {
            self.disconnect_peer(idx);
            self.peers[idx].ls = None;
            let cid = ConnId(self.next_conn);
            self.next_conn += 1;
            self.peers[idx].conn = Some(cid);
            let token = self.peers[idx].token.clone();
            let outs = self.room.handle(
                self.now,
                cid,
                ClientMsg::Hello {
                    proto: PROTO_VERSION,
                    sim_id: 42,
                    room: RoomCode("Q51TST".into()),
                    token,
                    name: format!("P{idx}"),
                    role: Role::Player,
                    resume_seq: None,
                },
                [11; 16],
            );
            self.deliver(outs);
            cid
        }

        fn catch_up_replays(&mut self) {
            for _ in 0..64 {
                if self.room.next_wake_ms(self.now).is_none() {
                    break;
                }
                self.now += 20;
                let outs = self.room.tick(self.now);
                self.deliver(outs);
            }
            assert_eq!(self.room.next_wake_ms(self.now), None);
            for p in &mut self.peers {
                if let Some(ls) = &mut p.ls {
                    let mut ev = Vec::new();
                    while ls.advance(4_096, &mut ev) > 0 {}
                }
            }
        }
    }

    #[test]
    fn turn_reload_during_own_turn_finishes_or_forfeits_once() {
        let rules = FakeRules {
            intro: 1,
            action: 100,
            retreat: 1,
            chaos: 1,
            resolve: 1,
            turn_limit: 40,
        };
        let mut h = DuelHarness::start(rules);
        // 10 full turns = 250 input batches (> 256 after Start + turn 10 start).
        h.play_turns(10);
        assert!(h.room.log().len() >= 251);

        // Part A: active player reloads during their own turn before leave_grace_ms and finishes
        // it with zero forfeits.
        let active = h.active_peer();
        let other = 1 - active;
        for _ in 0..2 {
            h.now += 20;
            h.pump_peers(&[true, true], &[false, false]);
        }
        assert_eq!(h.turn(), 10);

        h.disconnect_peer(active);
        h.now += 2_000;
        h.ping_connected();
        let outs = h.room.tick(h.now);
        h.deliver(outs);
        let _ = h.reload_peer(active);
        h.catch_up_replays();

        h.play_turns(11);
        assert_eq!(
            h.room.phase(),
            RoomPhase::Playing {
                turn: 11,
                active: h.peers[other].seat,
            }
        );
        let forfeits = h
            .room
            .log()
            .iter()
            .filter(|e| matches!(e, LogEntry::Ctl(Ctl::Forfeit(_))))
            .count();
        assert_eq!(forfeits, 0);
        assert_eq!(
            h.peers[0].ls.as_ref().unwrap().hash_trail(),
            h.peers[1].ls.as_ref().unwrap().hash_trail()
        );

        // Part B: active player drops during their own turn, leave_grace_ms passes (forfeit logged
        // once), and they reload during the forfeited turn; extra inputs and later ticks produce no
        // second forfeit, and the turn completes cleanly.
        let active = h.active_peer();
        let active_seat = h.peers[active].seat;
        h.disconnect_peer(active);
        let grace = h.room.cfg.leave_grace_ms;
        for _ in 0..(grace / 2_000) {
            h.now += 2_000;
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        let forfeit_count = |room: &RoomCore| {
            room.log()
                .iter()
                .filter(|e| matches!(e, LogEntry::Ctl(Ctl::Forfeit(s)) if *s == active_seat))
                .count()
        };
        assert_eq!(forfeit_count(&h.room), 1);

        let reconn = h.reload_peer(active);
        h.catch_up_replays();
        let log_len_before = h.room.log().len();
        let outs = h.room.handle(
            h.now,
            reconn,
            ClientMsg::Input {
                seat: active_seat,
                turn: 11,
                frames: Frames::encode(&[TickInput::default()]),
            },
            [12; 16],
        );
        h.deliver(outs);
        assert_eq!(h.room.log().len(), log_len_before);

        // Even well past the old turn deadline, the turn forfeits only once.
        for _ in 0..20 {
            h.now += 2_000;
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        assert_eq!(forfeit_count(&h.room), 1);

        // Both peers simulate the forfeited turn and advance cleanly to turn 12.
        h.pump_peers(&[false, false], &[false, false]);
        assert_eq!(h.turn(), 12);
        assert_eq!(
            h.peers[0].ls.as_ref().unwrap().hash_trail(),
            h.peers[1].ls.as_ref().unwrap().hash_trail()
        );
    }

    #[test]
    fn duel_slow_reader_forfeits_and_leaves_or_resumes_in_time() {
        let rules = FakeRules {
            intro: 1,
            action: 100,
            retreat: 1,
            chaos: 1,
            resolve: 1,
            turn_limit: 80,
        };

        // Part A: active duel player drops after replay grace, forfeits own turn, and stays away
        // past 120 s away_grace_ms -> SeatLeft logged and opponent wins.
        let mut h = DuelHarness::start(rules);
        h.play_turns(10);
        assert!(h.room.log().len() >= 251);
        let active = h.active_peer();
        let other = 1 - active;
        let active_seat = h.peers[active].seat;
        let reconn = h.reload_peer(active);
        assert!(h.room.next_wake_ms(h.now).is_some());

        let grace = h.room.cfg.leave_grace_ms;
        for _ in 0..=(grace / 1_000) {
            h.now += 1_000;
            h.ping_connected();
            let outs = h
                .room
                .tick_with_replay_budget(h.now, |cid| if cid == reconn { 0 } else { 64 });
            h.deliver(outs);
        }
        assert!(h.peers[active].conn.is_none());
        assert!(
            h.room
                .log()
                .iter()
                .any(|e| matches!(e, LogEntry::Ctl(Ctl::Forfeit(s)) if *s == active_seat)),
            "active seat should forfeit its turn after being closed at leave_grace_ms"
        );

        // Opponent finishes the forfeited turn and continues until 120 s away_grace_ms elapses.
        for step in 0..70u32 {
            h.now += 2_000;
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
            let end_now = step.is_multiple_of(10);
            h.pump_peers(
                &[other == 0 && end_now, other == 1 && end_now],
                &[true, true],
            );
            if h.room.phase() == RoomPhase::Over {
                break;
            }
        }
        assert!(
            h.room
                .log()
                .iter()
                .any(|e| matches!(e, LogEntry::Ctl(Ctl::SeatLeft(s)) if *s == active_seat)),
            "SeatLeft should be logged after 120 s away"
        );
        assert_eq!(h.room.phase(), RoomPhase::Over);
        assert_eq!(
            h.peers[other].ls.as_ref().unwrap().outcome(),
            Some(Outcome::Win(h.peers[other].team))
        );

        // Part B: same drop and forfeit, but the player comes back before 120 s and the match goes
        // on cleanly.
        let mut h = DuelHarness::start(rules);
        h.play_turns(10);
        let active = h.active_peer();
        let other = 1 - active;
        let reconn = h.reload_peer(active);

        for _ in 0..=(h.room.cfg.leave_grace_ms / 1_000) {
            h.now += 1_000;
            h.ping_connected();
            let outs = h
                .room
                .tick_with_replay_budget(h.now, |cid| if cid == reconn { 0 } else { 64 });
            h.deliver(outs);
        }
        assert!(h.peers[active].conn.is_none());

        // Opponent completes the forfeited turn and plays for 40 s (< 120 s away_grace_ms).
        for step in 0..20u32 {
            h.now += 2_000;
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
            let end_now = step.is_multiple_of(8);
            h.pump_peers(
                &[other == 0 && end_now, other == 1 && end_now],
                &[true, true],
            );
        }
        assert!(
            !h.room
                .log()
                .iter()
                .any(|e| matches!(e, LogEntry::Ctl(Ctl::SeatLeft(_))))
        );

        // Returning player reconnects in time, catches up via paged replay, and both continue.
        let _ = h.reload_peer(active);
        h.catch_up_replays();
        let turn_on_return = h.turn();
        h.play_turns(turn_on_return + 2);
        assert!(matches!(h.room.phase(), RoomPhase::Playing { .. }));
        assert_eq!(
            h.peers[0].ls.as_ref().unwrap().hash_trail(),
            h.peers[1].ls.as_ref().unwrap().hash_trail()
        );
    }

    #[test]
    fn forfeit_hash_wait_closes_unreported_voter_and_allows_return_in_time() {
        let rules = FakeRules {
            intro: 1,
            action: 100,
            retreat: 1,
            chaos: 1,
            resolve: 1,
            turn_limit: 40,
        };
        let mut h = DuelHarness::start(rules);
        h.play_turns(4);
        let active = h.active_peer();
        let other = 1 - active;
        let turn_at_forfeit = h.turn();

        // Advance to the turn deadline with both players pinging; active forfeits.
        let deadline = h.room.deadline().expect("active turn deadline");
        while h.now < deadline {
            h.now = (h.now + 2_000).min(deadline);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        let forfeit_at = h.now;
        assert_eq!(h.room.deadline(), None);

        // Only `other` advances and submits its TurnHash; `active` keeps pinging without voting.
        h.pump_peer(other, false, false);
        assert_eq!(h.turn(), turn_at_forfeit);

        // Below the 45 s floor (44 s): both peers remain connected and turn has not moved yet.
        while h.now < forfeit_at + 44_000 {
            h.now = (h.now + 2_000).min(forfeit_at + 44_000);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        assert!(h.peers[active].conn.is_some());
        assert_eq!(h.turn(), turn_at_forfeit);

        // At 45 s: the unreported voter is closed and the reporting peer moves on at once.
        h.now = forfeit_at + MIN_HASH_WAIT_MS;
        h.ping_connected();
        let outs = h.room.tick(h.now);
        assert!(outs.contains(&Out::Close(h.peers[active].conn.unwrap())));
        h.deliver(outs);
        assert!(h.peers[active].conn.is_none());
        assert!(h.peers[other].conn.is_some());
        assert_eq!(h.turn(), turn_at_forfeit + 1);
        assert!(
            !h.room
                .log()
                .iter()
                .any(|e| matches!(e, LogEntry::Ctl(Ctl::SeatLeft(_))))
        );

        // The closed player returns 30 s later (within 120 s away_grace_ms) and plays on.
        for _ in 0..15 {
            h.now += 2_000;
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        let _ = h.reload_peer(active);
        h.catch_up_replays();
        let resume_turn = h.turn();
        h.play_turns(resume_turn + 2);
        assert!(matches!(h.room.phase(), RoomPhase::Playing { .. }));
        assert_eq!(
            h.peers[0].ls.as_ref().unwrap().hash_trail(),
            h.peers[1].ls.as_ref().unwrap().hash_trail()
        );

        // Longer end-of-turn config scales beyond 45 s: 3 * (720 + 120) / 60 + 15 s = 57 s.
        let mut long_cfg = sim::MatchConfig::duel();
        long_cfg.phase_ticks.chaos_cap = 720;
        long_cfg.phase_ticks.resolve = 120;
        assert_eq!(hash_wait_ms(&long_cfg), 57_000);
    }

    #[test]
    fn forfeit_hash_wait_gives_reconnecting_peer_full_wait() {
        let rules = FakeRules {
            intro: 1,
            action: 100,
            retreat: 1,
            chaos: 1,
            resolve: 1,
            turn_limit: 40,
        };
        let mut h = DuelHarness::start_n(rules, 3);
        h.play_turns(3);
        let active = h.active_peer();
        let voter = (active + 1) % 3;
        let quiet = (active + 2) % 3;
        let turn_at_forfeit = h.turn();

        // Advance to deadline so active forfeits; `voter` submits TurnHash while `active` and
        // `quiet` do not vote.
        let deadline = h.room.deadline().expect("active turn deadline");
        while h.now < deadline {
            h.now = (h.now + 2_000).min(deadline);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        let forfeit_at = h.now;
        h.pump_peer(voter, false, false);
        assert_eq!(h.turn(), turn_at_forfeit);

        // `active` drops mid-wait, then reconnects at 43 s (shortly before the 45 s limit) with
        // full catch-up complete at Hello (`resume_seq` up to date).
        h.disconnect_peer(active);
        while h.now < forfeit_at + 43_000 {
            h.now = (h.now + 2_000).min(forfeit_at + 43_000);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        let reconn_at = h.now;
        let reconn = ConnId(h.next_conn);
        h.next_conn += 1;
        h.peers[active].conn = Some(reconn);
        let resume_seq = (h.room.log().len() as Seq).saturating_sub(1);
        let outs = h.room.handle(
            h.now,
            reconn,
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: 42,
                room: RoomCode("Q51TST".into()),
                token: h.peers[active].token.clone(),
                name: "Reconn".into(),
                role: Role::Player,
                resume_seq: Some(resume_seq),
            },
            [51; 16],
        );
        h.deliver(outs);
        assert_eq!(h.room.next_wake_ms(h.now), None);

        // At 45 s from forfeit: `quiet` (connected from the start) is closed, while `active`
        // (connected at 43 s) keeps its full 45 s allowance from Hello.
        h.now = forfeit_at + MIN_HASH_WAIT_MS;
        h.ping_connected();
        let quiet_conn = h.peers[quiet].conn.unwrap();
        let outs = h.room.tick(h.now);
        assert!(outs.contains(&Out::Close(quiet_conn)));
        assert!(!outs.contains(&Out::Close(reconn)));
        h.deliver(outs);
        assert!(h.peers[quiet].conn.is_none());
        assert_eq!(h.peers[active].conn, Some(reconn));
        assert_eq!(h.turn(), turn_at_forfeit);

        // Up to 44 s after `active`'s Hello (`reconn_at + 44 s`): `active` is still spared.
        while h.now < reconn_at + 44_000 {
            h.now = (h.now + 2_000).min(reconn_at + 44_000);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            assert!(!outs.contains(&Out::Close(reconn)));
            h.deliver(outs);
        }
        assert_eq!(h.peers[active].conn, Some(reconn));
        assert_eq!(h.turn(), turn_at_forfeit);

        // `active` submits its TurnHash within its 45 s window: turn advances with both connected.
        h.pump_peer(active, false, false);
        assert_eq!(h.turn(), turn_at_forfeit + 1);
        assert_eq!(h.peers[active].conn, Some(reconn));
        assert!(h.peers[voter].conn.is_some());
    }

    #[test]
    fn forfeit_hash_wait_spares_peer_with_pending_files() {
        let rules = FakeRules {
            intro: 1,
            action: 100,
            retreat: 1,
            chaos: 1,
            resolve: 1,
            turn_limit: 40,
        };
        let mut h = DuelHarness::start(rules);
        h.room.pace_delivery(MAX_ROOM_BLOB_BYTES);
        h.play_turns(2);
        let active = h.active_peer();
        let other = 1 - active;
        let turn_at_forfeit = h.turn();

        let deadline = h.room.deadline().expect("active turn deadline");
        while h.now < deadline {
            h.now = (h.now + 2_000).min(deadline);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        h.pump_peer(other, false, false);
        assert_eq!(h.turn(), turn_at_forfeit);

        // `active` replaces its socket via Hello in paged mode so the level file is queued in
        // `c.files` while the forfeited turn stays open. Clear `replay_next_seq` to isolate the
        // pending-files check.
        let reconn = ConnId(h.next_conn);
        h.next_conn += 1;
        h.peers[active].conn = Some(reconn);
        let reconn_at = h.now;
        let outs = h.room.handle(
            h.now,
            reconn,
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: 42,
                room: RoomCode("Q51TST".into()),
                token: h.peers[active].token.clone(),
                name: "PendingFiles".into(),
                role: Role::Player,
                resume_seq: None,
            },
            [52; 16],
        );
        h.deliver(outs);
        let ci = h.room.conn_index(reconn).unwrap();
        assert!(!h.room.conns[ci].files.is_empty());
        h.room.conns[ci].replay_next_seq = None;
        assert_eq!(h.turn(), turn_at_forfeit);

        // Advance well past `reconn_at + 45 s` while the file is still queued: `active` is spared.
        while h.now < reconn_at + MIN_HASH_WAIT_MS + 5_000 {
            h.now += 2_000;
            h.ping_connected();
            let outs = h.room.tick(h.now);
            assert!(
                !outs.contains(&Out::Close(reconn)),
                "peer with pending files should not be closed by hash wait limit"
            );
            h.deliver(outs);
        }
        assert_eq!(h.peers[active].conn, Some(reconn));

        // Finish sending the file via `delivery_portion`; `active` gets a full 45 s from here.
        let done_at = h.now;
        let outs = h
            .room
            .delivery_portion(done_at, reconn, 32, 256 * 1024, 256 * 1024);
        h.deliver(outs);
        let ci = h.room.conn_index(reconn).unwrap();
        assert!(h.room.conns[ci].files.is_empty());
        assert_eq!(h.room.conns[ci].ready_at, done_at);

        while h.now < done_at + 44_000 {
            h.now = (h.now + 2_000).min(done_at + 44_000);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            assert!(!outs.contains(&Out::Close(reconn)));
            h.deliver(outs);
        }
        // Once the full 45 s after file delivery elapses without a vote, `active` is closed.
        h.now = done_at + MIN_HASH_WAIT_MS;
        h.ping_connected();
        let outs = h.room.tick(h.now);
        assert!(outs.contains(&Out::Close(reconn)));
        h.deliver(outs);
        assert!(h.peers[active].conn.is_none());
        assert_eq!(h.turn(), turn_at_forfeit + 1);
    }

    #[test]
    fn forfeit_hash_wait_spares_peer_mid_replay() {
        let rules = FakeRules {
            intro: 1,
            action: 100,
            retreat: 1,
            chaos: 1,
            resolve: 1,
            turn_limit: 40,
        };
        let mut h = DuelHarness::start(rules);
        h.play_turns(10);
        assert!(h.room.log().len() >= 251);
        let active = h.active_peer();
        let other = 1 - active;
        let turn_at_forfeit = h.turn();

        // Advance to deadline so turn 10 forfeits; `other` submits TurnHash.
        let deadline = h.room.deadline().expect("active turn deadline");
        while h.now < deadline {
            h.now = (h.now + 2_000).min(deadline);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            h.deliver(outs);
        }
        h.pump_peer(other, false, false);
        assert_eq!(h.turn(), turn_at_forfeit);

        // `active` replaces its socket via Hello so it has > 180 entries left to replay.
        let reconn = ConnId(h.next_conn);
        h.next_conn += 1;
        h.peers[active].conn = Some(reconn);
        h.peers[active].ls = None;
        let reconn_at = h.now;
        let outs = h.room.handle(
            h.now,
            reconn,
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: 42,
                room: RoomCode("Q51TST".into()),
                token: h.peers[active].token.clone(),
                name: "Replaying".into(),
                role: Role::Player,
                resume_seq: None,
            },
            [50; 16],
        );
        h.deliver(outs);
        assert!(h.room.next_wake_ms(h.now).is_some());

        // Advance past `reconn_at + 45 s` while `reconn` is still replaying history (2 entries
        // every 1 s -> 100 entries over 50 s, still mid-replay).
        for _ in 0..50 {
            h.now += 1_000;
            h.ping_connected();
            let outs = h
                .room
                .tick_with_replay_budget(h.now, |cid| if cid == reconn { 2 } else { 64 });
            assert!(
                !outs.contains(&Out::Close(reconn)),
                "peer mid-replay should not be closed by hash wait limit"
            );
            h.deliver(outs);
        }
        assert!(h.now >= reconn_at + MIN_HASH_WAIT_MS);
        assert!(h.peers[active].conn == Some(reconn));
        assert!(h.room.next_wake_ms(h.now).is_some());

        // Finish replay, verify `ready_at` updated to replay completion, then simulate and vote.
        h.catch_up_replays();
        let finished_at = h.now;
        let ci = h.room.conn_index(reconn).unwrap();
        assert!(h.room.conns[ci].ready_at >= finished_at.saturating_sub(20));

        // Wait 44 s after replay finished: still spared.
        while h.now < finished_at + 44_000 {
            h.now = (h.now + 2_000).min(finished_at + 44_000);
            h.ping_connected();
            let outs = h.room.tick(h.now);
            assert!(!outs.contains(&Out::Close(reconn)));
            h.deliver(outs);
        }
        h.pump_peers(&[false, false], &[false, false]);
        assert_eq!(h.turn(), turn_at_forfeit + 1);
        assert!(h.peers[active].conn == Some(reconn));
        assert!(h.peers[other].conn.is_some());
    }

    #[test]
    fn normal_turn_completion_closes_nobody() {
        let rules = FakeRules {
            intro: 1,
            action: 100,
            retreat: 1,
            chaos: 1,
            resolve: 1,
            turn_limit: 40,
        };
        let mut h = DuelHarness::start(rules);

        // Play several normal turns spanning > 60 s total wall time; nobody is closed and no
        // forfeits occur.
        for target_turn in 1..=6u32 {
            // Pause 10 s inside each turn before completing it normally.
            for _ in 0..5 {
                h.now += 2_000;
                h.ping_connected();
                let outs = h.room.tick(h.now);
                assert!(!outs.iter().any(|o| matches!(o, Out::Close(_))));
                h.deliver(outs);
            }
            while h.turn() < target_turn {
                h.now += 20;
                let active = h.active_peer();
                h.pump_peers(&[active == 0, active == 1], &[true, true]);
                let outs = h.room.tick(h.now);
                assert!(!outs.iter().any(|o| matches!(o, Out::Close(_))));
                h.deliver(outs);
            }
        }
        assert!(h.now >= 60_000);
        h.pump_peers(&[false, false], &[false, false]);
        assert!(h.peers[0].conn.is_some() && h.peers[1].conn.is_some());
        assert!(
            !h.room
                .log()
                .iter()
                .any(|e| matches!(e, LogEntry::Ctl(Ctl::Forfeit(_))))
        );
        assert_eq!(
            h.peers[0].ls.as_ref().unwrap().hash_trail(),
            h.peers[1].ls.as_ref().unwrap().hash_trail()
        );
    }

    #[test]
    fn every_kind_of_room_takes_the_storm_only_while_it_is_offered() {
        let mut storm = sim::MatchConfig::duel();
        storm.sudden_death.calamity = Some(sim::Calamity::AlchemicalStorm);

        for kind in [RoomKind::Relay, RoomKind::P2pHost, RoomKind::Local] {
            let mut room = RoomCore::new(RoomConfig::new(RoomCode("Q51TST".into()), kind));
            let host = ConnId(1);
            let _ = room.handle(0, host, hello_player("Host"), [1; 16]);
            assert_eq!(room.lobby().seats.len(), 1);
            let before = room.lobby().config.clone();
            // A new room starts with the tide.
            assert_eq!(before.sudden_death.calamity, Some(sim::Calamity::LavaTide));

            // Switched off.
            let mut out = Vec::new();
            assert!(!room.apply_config(host, storm.clone(), false, &mut out));
            assert_eq!(
                out,
                vec![Out::Send(
                    host,
                    ServerMsg::Error {
                        code: ErrorCode::Malformed,
                    },
                )],
                "{kind:?} must refuse Alchemical Storm while unoffered"
            );
            assert_eq!(room.lobby().config, before);

            // Switched on, as the game ships.
            let set = ClientMsg::Lobby(LobbyOp::SetConfig(storm.clone()));
            let out = room.handle(10, host, set, [2; 16]);
            let refused = |o: &Out| matches!(o, Out::Send(_, ServerMsg::Error { .. }));
            assert!(!out.iter().any(refused), "{kind:?}: {out:?}");
            assert_eq!(
                room.lobby().config.sudden_death.calamity,
                Some(sim::Calamity::AlchemicalStorm)
            );
        }
    }

    #[test]
    fn a_moved_lobby_keeps_the_storm_unless_it_is_switched_off() {
        let cfg = RoomConfig::new(RoomCode("Q51TST".into()), RoomKind::Relay);
        let mut room = RoomCore::new(cfg.clone());
        let _ = room.handle(0, ConnId(1), hello_player("Host"), [1; 16]);
        assert_eq!(room.lobby().seats.len(), 1);
        room.config.sudden_death.calamity = Some(sim::Calamity::AlchemicalStorm);

        let bytes = room.export(100);
        let finale = |room: RoomCore| room.lobby().config.sudden_death.calamity;
        let kept = RoomCore::import(cfg.clone(), &bytes, 200).unwrap();
        assert_eq!(finale(kept), Some(sim::Calamity::AlchemicalStorm));
        let off = RoomCore::import_with(cfg, &bytes, 200, false).unwrap();
        assert_eq!(finale(off), Some(sim::Calamity::LavaTide));
    }
}

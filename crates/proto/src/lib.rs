//! Wire protocol, match log and replay format (tech §4.2–§4.4, §3.6); later also `RoomCore`
//! (the pure sequencer) and `Lockstep` (log → sim driver).
//!
//! Depends on `sim` for its input, config and hash types only; never on sockets, async runtimes
//! or Bevy. The relay links this crate but never simulates (D4).
//!
//! # Framing
//!
//! One binary frame per message: `[tag: u8][postcard body]` (tech §4.4). Postcard encodes an enum
//! variant index as a varint, which is a single byte below 128, so a `postcard` encoding of
//! [`ClientMsg`] / [`ServerMsg`] *is* that frame: variant order is the tag and must never be
//! reordered — only appended to, with a `PROTO_VERSION` bump.
//!
//! # Modules
//!
//! [`room`] holds [`RoomCore`], the pure sequencer; [`lockstep`] holds [`Lockstep`], which drives
//! a sim from the log; [`testkit`] has a tiny deterministic turn-based sim for netcode tests.

use serde::{Deserialize, Serialize};

pub mod lockstep;
pub mod party;
pub mod replay_file;
pub mod replay_player;
pub mod room;
pub mod testkit;

pub use lockstep::{BATCH_TICKS, Lockstep, LockstepError, LockstepSim};
pub use party::{
    ActivityKind, MAX_PARTY_MEMBERS, MAX_RETIRED_CODES, MemberId, MemberToken, PARTY_CODE_LEN,
    PARTY_HANDOFF_VERSION, PARTY_LEADER_GRACE_MS, PARTY_LEAVE_GRACE_MS, PARTY_MAX_MSG,
    PARTY_PROTO_VERSION, PartyClientMsg, PartyCode, PartyConfig, PartyCore, PartyErrorCode,
    PartyHandoff, PartyMember, PartyOut, PartySecret, PartyServerMsg, PartyState, Presence,
    decode_party_client, decode_party_server, derive_party_code, normalize_activity_room_code,
    normalize_party_code, party_code_log_id, valid_party_name, verify_party_secret,
};
pub use room::{
    HANDOFF_VERSION, ImportError, Out, RateLimit, RoomConfig, RoomCore, RoomKind, RoomPhase,
};
use sim::{MatchConfig, Spellbook, TeamId, TickInput, TombstoneMask};

/// Seat ids name seats on the wire (`Input`, `Concede`, `LobbyOp`), so transports and tools can
/// use them without depending on `sim`.
pub use sim::SeatId;
/// The start-of-match types are defined in `sim` (because `content::resolve` consumes them and
/// `content` may not depend on `proto`, tech §1) and re-exported here as part of the wire
/// contract. `BlobHash` is `xxh3_128` of a blob's canonical bytes; `BlobHash::of` computes it.
pub use sim::{BlobHash, MatchStart, SeatStart};

/// Bumped on any wire-format change. `Hello` carries it.
pub const PROTO_VERSION: u16 = 5;

/// Maximum message size in bytes (tech §4.3); blob chunks may use [`MAX_BLOB_MSG`].
pub const MAX_MSG: u32 = 4 * 1024;
pub const MAX_BLOB_MSG: u32 = 64 * 1024;
/// Default think allowance of `LLM Harness Slot` seats, seconds (tech §4.3,
/// [`LobbyState::llm_think_s`]).
pub const DEFAULT_LLM_THINK_S: u16 = 120;
/// Smallest think allowance the sequencer accepts for `LLM Harness Slot` seats, seconds.
pub const MIN_LLM_THINK_S: u16 = 15;

/// Seats and spectators per room (tech §4.3).
pub const MAX_SEATS: u8 = 6;
pub const MAX_SPECTATORS: u8 = 8;

/// Index of a log entry; assigned by the sequencer, dense from 0.
pub type Seq = u32;
/// Turn number, from 0.
pub type Turn = u32;

/// Six-character Crockford base32 room code (tech §4.5), or `LOCAL` for loopback rooms.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RoomCode(pub String);

/// Opaque per-seat reconnect token, issued in [`ServerMsg::Welcome`] (and, for an
/// `LlmHarness` slot, in [`ServerMsg::ClaimToken`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeatToken(pub [u8; 16]);

impl SeatToken {
    /// 32 lowercase hex digits: how a claim token is shown to the admin and typed into
    /// `sp join --token`.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Parses [`SeatToken::to_hex`] (either case; surrounding whitespace ignored).
    pub fn from_hex(s: &str) -> Option<SeatToken> {
        let s = s.trim().as_bytes();
        if s.len() != 32 {
            return None;
        }
        let mut b = [0u8; 16];
        for (i, pair) in s.chunks(2).enumerate() {
            let pair = std::str::from_utf8(pair).ok()?;
            b[i] = u8::from_str_radix(pair, 16).ok()?;
        }
        Some(SeatToken(b))
    }
}

/// Identifies a connection within a room (for `Ephemeral` fan-out).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ConnId(pub u16);

// ---------------------------------------------------------------------------------------------
// Client → sequencer

/// Client → sequencer (tech §4.4). **Variant order is the wire tag.**
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMsg {
    /// First message on every connection. A room accepts one `sim_id`; a mismatch tells the
    /// client to reload.
    Hello {
        proto: u16,
        sim_id: u64,
        room: RoomCode,
        /// Present when reconnecting to a seat.
        token: Option<SeatToken>,
        /// Display name, 1–16 chars (UA `input.create.player_name`).
        name: String,
        role: Role,
        /// Last log sequence number this client applied; the sequencer sends the rest.
        resume_seq: Option<Seq>,
    },
    Lobby(LobbyOp),
    /// A chunk of a content-addressed blob being uploaded.
    Blob {
        hash: BlobHash,
        offset: u32,
        bytes: Vec<u8>,
    },
    /// A batch of input frames for `seat`'s current turn (sent every 4 ticks). Accepted only
    /// from the connection that owns `seat` (tech §4.3), and only while it is the active seat.
    Input {
        seat: SeatId,
        turn: Turn,
        frames: Frames,
    },
    /// Sent by every client at each `TurnResolve` entry (tech §4.3).
    TurnHash(TurnHash),
    /// Pause-menu forfeit for a seat this connection owns. The sequencer logs
    /// `Ctl::Concede(seat)`, which applies at `TurnResolve`.
    Concede(SeatId),
    /// Emotes, chat, cursor: fanned out, never logged, cannot affect the sim.
    Ephemeral(Vec<u8>),
    Ping,
}

/// What a connection wants to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Player,
    Spectator,
}

/// Run-length-encoded input frames: `(input, run)` pairs, each repeating `input` for `run`
/// consecutive interactive ticks (`run ≥ 1`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frames(pub Vec<(TickInput, u16)>);

impl Frames {
    /// Run-length encodes a tick-by-tick input slice.
    pub fn encode(inputs: &[TickInput]) -> Frames {
        let mut runs: Vec<(TickInput, u16)> = Vec::new();
        for &i in inputs {
            match runs.last_mut() {
                Some((last, n)) if *last == i && *n < u16::MAX => *n += 1,
                _ => runs.push((i, 1)),
            }
        }
        Frames(runs)
    }

    /// Expands back to one input per tick.
    pub fn decode(&self) -> impl Iterator<Item = TickInput> + '_ {
        self.0
            .iter()
            .flat_map(|&(i, n)| core::iter::repeat_n(i, usize::from(n)))
    }

    /// Number of ticks covered.
    pub fn ticks(&self) -> u32 {
        self.0.iter().map(|&(_, n)| u32::from(n)).sum()
    }
}

/// A client's view of a turn boundary (tech §4.3). A strict majority of seated clients defines
/// the boundary; disagreement is a desync.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnHash {
    pub turn: Turn,
    pub tick: u32,
    pub hash: u64,
    /// The next active seat, or `None` when the match is over. This is how the sequencer learns
    /// that a match ended without simulating.
    pub next_seat: Option<SeatId>,
}

/// Lobby operations (tech §4.4, UA §3.4). Admin-only ops from non-admins are refused with
/// [`ErrorCode::NotAdmin`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LobbyOp {
    SetReady(bool),
    SetName(String),
    /// Applies to a seat this connection owns.
    SetSpellbook {
        seat: SeatId,
        spellbook: Spellbook,
    },
    /// A seat this connection owns. `tombstone` is the skin's mask, decoded by the client: the
    /// sequencer never decodes blobs, so it copies the mask into `SeatStart` as given. Any mask
    /// is legal sim input; a wrong one only makes that player's own tombstone look wrong.
    SetSkin {
        seat: SeatId,
        skin: Option<BlobHash>,
        tombstone: TombstoneMask,
    },
    /// Admin: team of any seat (UA `btn.lobby.team.<idx>`).
    SetTeam {
        seat: SeatId,
        team: TeamId,
    },
    /// Admin: add a bot seat in the next free slot (UA `btn.lobby.add_bot`). Owned by the
    /// admin's connection (or reserved for an external `sp join` client, `LlmHarness`).
    AddBot(BotKind),
    /// Add another human seat owned by the sending connection: hot-seat play, locally over
    /// `Loopback` and in online rooms (tech §4.3).
    AddLocalSeat,
    /// Remove a seat (UA `btn.lobby.kick.<idx>`). Allowed for the admin, and for any seat the
    /// sender owns.
    Kick(SeatId),
    /// Admin: mode, timers, sudden death, presets (UA `select.lobby.*`). Teams are per seat.
    SetConfig(MatchConfig),
    /// Admin: the level, by blob hash (uploaded with `Blob`). Resets every seat's
    /// `level_ack` to [`LevelAck::Pending`].
    SetLevel(BlobHash),
    /// Admin: request the start (UA `btn.lobby.start_match`). The sequencer logs
    /// `LogEntry::Start` only when every seat is ready **and** every seated client has sent
    /// `BlobOk` for the current level; otherwise it refuses with [`ErrorCode::CannotStart`].
    Start,
    /// This client decoded and validated the level blob `hash` (tech §4.4): sets `level_ack` to
    /// [`LevelAck::Ok`] on every seat it owns. `badge.lobby.map_syncing` clears once every seat
    /// is `Ok`.
    BlobOk(BlobHash),
    /// This client could not decode or validate the level blob `hash`: sets `level_ack` to
    /// [`LevelAck::Bad`] on every seat it owns, which blocks the start with a visible reason.
    BlobBad(BlobHash),
    /// Admin, lobby only: the think allowance of `LLM Harness Slot` seats in seconds
    /// ([`LobbyState::llm_think_s`]). The sequencer clamps it to
    /// [`MIN_LLM_THINK_S`]`..=RoomConfig::llm_think_max_s`.
    SetLlmThink(u16),
}

/// Bot seat kinds (UA `btn.lobby.add_bot`, tech §4.3 seat ownership).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BotKind {
    /// Driven by the lobby admin's client.
    Easy,
    /// Driven by the lobby admin's client.
    Tactical,
    /// Reserved for an external `sp join` client.
    LlmHarness,
}

// ---------------------------------------------------------------------------------------------
// Sequencer → client

/// Sequencer → client (tech §4.4). **Variant order is the wire tag.**
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMsg {
    /// Reply to `Hello`. `conn` identifies this connection; seats it owns name it as their
    /// `owner`. `seat` is the seat it was given (`None` for spectators). `log_from` is the first
    /// sequence number that will follow in `Log` messages.
    Welcome {
        conn: ConnId,
        seat: Option<SeatId>,
        token: Option<SeatToken>,
        lobby: LobbyState,
        log_from: Seq,
    },
    LobbyState(LobbyState),
    Blob {
        hash: BlobHash,
        offset: u32,
        bytes: Vec<u8>,
    },
    /// One canonical log entry. Everyone applies entries in `seq` order.
    Log {
        seq: Seq,
        entry: LogEntry,
    },
    Ephemeral {
        from: ConnId,
        bytes: Vec<u8>,
    },
    /// Turn-hash disagreement: the match ends as no-contest (tech §4.3).
    Desync {
        turn: Turn,
    },
    /// The relay is shutting down: no new rooms; this room runs to completion.
    Draining,
    Error {
        code: ErrorCode,
    },
    Pong,
    /// To the admin's connection only: the claim token of an `LLM Harness Slot` seat. An
    /// external client (`sp join`) that sends it as `Hello.token` takes that seat, and the same
    /// token reconnects it later; a `Hello` without it never gets the slot. Sent when the slot
    /// is added, whenever a connection becomes admin, and again after a `Kick` renumbers seats.
    ClaimToken {
        seat: SeatId,
        token: SeatToken,
    },
}

/// The lobby as everyone sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyState {
    pub room: RoomCode,
    /// Seats in order; index = `SeatId.0`.
    pub seats: Vec<LobbySeat>,
    pub config: MatchConfig,
    pub level: Option<BlobHash>,
    /// The seat whose owner administers the lobby; passes to the lowest seat if they leave.
    pub admin: SeatId,
    /// `true` once `Start` has been logged.
    pub started: bool,
    /// Think allowance per turn of `LLM Harness Slot` seats, seconds (tech §4.3; default
    /// [`DEFAULT_LLM_THINK_S`]). Wall-clock: lives only in the sequencer, never in
    /// `MatchConfig`, `MatchStart`, `sim_id` or a replay.
    pub llm_think_s: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbySeat {
    pub name: String,
    pub team: TeamId,
    pub ready: bool,
    pub kind: SeatKind,
    pub spellbook: Option<Spellbook>,
    pub skin: Option<BlobHash>,
    /// The skin's tombstone mask (`TombstoneMask::SOLID` without a skin); copied into
    /// `SeatStart::tombstone` at the start.
    pub tombstone: TombstoneMask,
    /// The connection that owns this seat, or `None` while it is disconnected
    /// (UA `badge.lobby.peer_dropped`). One connection may own several seats (hot-seat, bots).
    /// Artificers per seat are not stored: `sim::MatchMode::artificers_per_seat`.
    pub owner: Option<ConnId>,
    /// The owner's acknowledgement of the current level blob (drives
    /// `badge.lobby.map_syncing` and the "cannot start" reason).
    pub level_ack: LevelAck,
}

/// A seat's acknowledgement of the current level blob (tech §4.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LevelAck {
    /// No `BlobOk`/`BlobBad` yet for the current level (still syncing).
    #[default]
    Pending,
    /// The owner sent `BlobOk`.
    Ok,
    /// The owner sent `BlobBad`: its client cannot decode or validate this level.
    Bad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeatKind {
    Human,
    Bot(BotKind),
}

/// Error codes. Each maps to a UA `err.*` id (e.g. `RoomNotFound` → `err.join.not_found`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCode {
    /// `sim_id` or `proto` mismatch: reload the client.
    VersionMismatch,
    RoomNotFound,
    RoomFull,
    InProgress,
    NotAdmin,
    /// `Start` refused: fewer than 2 seats, someone not ready, or the level not acked by all
    /// (UA `err.lobby.cannot_start`).
    CannotStart,
    BadToken,
    TooLarge,
    RateLimited,
    Malformed,
}

// ---------------------------------------------------------------------------------------------
// The log

/// One canonical log entry (tech §4.2). The match is `Start`, then `Input` and `Ctl` entries.
///
/// `Start` carries the small, content-free [`MatchStart`]; every peer turns it into a decoded
/// `sim::MatchInit` with `content::resolve` (tech §4.4). The decoded form never travels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogEntry {
    Start(MatchStart),
    Input {
        seat: SeatId,
        turn: Turn,
        frames: Frames,
    },
    Ctl(Ctl),
}

/// Sequencer control entries (tech §4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ctl {
    /// Missed deadline: `EndTurn` at the next unconsumed interactive tick.
    Forfeit(SeatId),
    /// Silence or close; forfeits if active, artificers removed at the next `TurnResolve`.
    SeatLeft(SeatId),
    /// Pause-menu forfeit; applies at `TurnResolve`.
    Concede(SeatId),
}

/// A replay file (`.sprp`, tech §3.6): `postcard{sim_id, MatchStart, referenced blobs, log
/// entries, turn hashes}`, so a replay starts through the same `content::resolve` as a live
/// match. `log` excludes the `Start` entry (its `MatchStart` is `start`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replay {
    pub sim_id: u64,
    pub start: MatchStart,
    /// Every blob `start` references (level, skins), in ascending hash order.
    pub blobs: Vec<(BlobHash, Vec<u8>)>,
    pub log: Vec<LogEntry>,
    pub turn_hashes: Vec<TurnHash>,
}

// ---------------------------------------------------------------------------------------------
// Codec

/// A frame that could not be decoded. Unknown tags close the connection (tech §4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeError;

/// Encodes one message as one binary frame.
pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    // Serialising owned data into a Vec cannot fail.
    postcard::to_allocvec(msg).unwrap_or_default()
}

/// Decodes one binary frame. Trailing bytes are an error.
pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, DecodeError> {
    match postcard::take_from_bytes(bytes) {
        Ok((msg, [])) => Ok(msg),
        _ => Err(DecodeError),
    }
}

/// Wire tag of `ClientMsg::Blob` and `ServerMsg::Blob`: the only frames allowed above
/// [`MAX_MSG`] (up to [`MAX_BLOB_MSG`]).
pub const BLOB_TAG: u8 = 2;

/// Checks a frame against the size caps of tech §4.3 before decoding.
pub fn check_size(bytes: &[u8]) -> Result<(), ErrorCode> {
    let len = bytes.len();
    if len > MAX_BLOB_MSG as usize || (len > MAX_MSG as usize && bytes.first() != Some(&BLOB_TAG)) {
        return Err(ErrorCode::TooLarge);
    }
    Ok(())
}

/// Decodes a client frame with the size caps applied: [`ErrorCode::TooLarge`] or
/// [`ErrorCode::Malformed`] (unknown tag, truncated, trailing bytes). Never panics, and never
/// allocates much more than the frame (serde caps preallocation by the remaining input).
pub fn decode_client(bytes: &[u8]) -> Result<ClientMsg, ErrorCode> {
    check_size(bytes)?;
    decode(bytes).map_err(|DecodeError| ErrorCode::Malformed)
}

/// Decodes a sequencer frame with the size caps applied; see [`decode_client`].
pub fn decode_server(bytes: &[u8]) -> Result<ServerMsg, ErrorCode> {
    check_size(bytes)?;
    decode(bytes).map_err(|DecodeError| ErrorCode::Malformed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{Act, TickInput};

    #[test]
    fn frames_round_trip_and_compress() {
        let a = TickInput::default();
        let b = TickInput {
            buttons: sim::buttons::LEFT,
            aim: 9000,
            act: None,
        };
        let c = TickInput {
            act: Some(Act::EndTurn),
            ..a
        };
        let ticks = [a, a, a, b, b, c];
        let f = Frames::encode(&ticks);
        assert_eq!(f.0.len(), 3);
        assert_eq!(f.ticks(), 6);
        assert_eq!(f.decode().collect::<Vec<_>>(), ticks);
    }

    #[test]
    fn first_byte_is_the_tag() {
        assert_eq!(encode(&ClientMsg::Ping), vec![7]);
        assert_eq!(encode(&ServerMsg::Pong), vec![8]);
        assert_eq!(encode(&ServerMsg::Desync { turn: 3 })[0], 5);
        let claim = ServerMsg::ClaimToken {
            seat: SeatId(1),
            token: SeatToken([9; 16]),
        };
        assert_eq!(encode(&claim)[0], 9);
    }

    #[test]
    fn seat_token_hex_round_trips() {
        let t = SeatToken([
            0, 1, 0xab, 0xff, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 0x80,
        ]);
        let hex = t.to_hex();
        assert_eq!(hex.len(), 32);
        assert_eq!(&hex[..8], "0001abff");
        assert_eq!(SeatToken::from_hex(&hex), Some(t.clone()));
        assert_eq!(
            SeatToken::from_hex(&format!(" {} ", hex.to_uppercase())),
            Some(t)
        );
        for bad in [
            "",
            "00",
            &"g".repeat(32),
            &"0".repeat(33),
            "é0000000000000000000000000000000",
        ] {
            assert_eq!(SeatToken::from_hex(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn codec_round_trips_and_rejects_junk() {
        let msg = ClientMsg::Input {
            seat: SeatId(1),
            turn: 4,
            frames: Frames::encode(&[TickInput::default(); 4]),
        };
        let bytes = encode(&msg);
        assert_eq!(decode::<ClientMsg>(&bytes), Ok(msg));
        // A typical 4-tick batch is tiny (tech §4.2: under 20 bytes).
        assert!(bytes.len() < 20, "{} bytes", bytes.len());
        assert_eq!(decode::<ClientMsg>(&[200]), Err(DecodeError));
        let mut trailing = encode(&ClientMsg::Ping);
        trailing.push(0);
        assert_eq!(decode::<ClientMsg>(&trailing), Err(DecodeError));
    }

    /// tech §4.4: `Start` is small enough for one message even with six full seats.
    #[test]
    fn start_entry_fits_the_message_cap() {
        let tables = sim::Tables::minimal();
        let seat = SeatStart {
            team: TeamId(0),
            artificers: 1,
            spellbook: sim::Spellbook {
                name: "A twenty-char name!!".into(),
                ..tables.default_spellbook.clone()
            },
            tombstone: sim::TombstoneMask::SOLID,
            skin: Some(BlobHash(u128::MAX)),
        };
        let start = MatchStart {
            seed: u64::MAX,
            config: sim::MatchConfig::duel(),
            level: BlobHash(u128::MAX),
            seats: vec![seat; 6],
        };
        let msg = ServerMsg::Log {
            seq: u32::MAX,
            entry: LogEntry::Start(start),
        };
        let n = encode(&msg).len();
        assert!(n < MAX_MSG as usize / 4, "{n} bytes");
    }
}

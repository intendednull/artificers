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
//! # Status (U0)
//!
//! Message, lobby and log types plus the codec are the contract. `RoomCore` and `Lockstep` are
//! track F1's.

use serde::{Deserialize, Serialize};
use sim::{MatchConfig, MatchInit, SeatId, Spellbook, TeamId, TickInput};

/// Bumped on any wire-format change. `Hello` carries it.
pub const PROTO_VERSION: u16 = 1;

/// Maximum message size in bytes (tech §4.3); blob chunks may use [`MAX_BLOB_MSG`].
pub const MAX_MSG: u32 = 4 * 1024;
pub const MAX_BLOB_MSG: u32 = 64 * 1024;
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

/// Opaque per-seat reconnect token, issued in [`ServerMsg::Welcome`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeatToken(pub [u8; 16]);

/// Content address of a blob (level, skin): `xxh3_64` of its canonical bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BlobHash(pub u64);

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
    /// A batch of input frames for the active seat's current turn (sent every 4 ticks).
    Input {
        turn: Turn,
        frames: Frames,
    },
    /// Sent by every client at each `TurnResolve` entry (tech §4.3).
    TurnHash(TurnHash),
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
    pub next_seat: SeatId,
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
    SetSkin {
        seat: SeatId,
        skin: Option<BlobHash>,
    },
    /// Admin: team of any seat (UA `btn.lobby.team.<idx>`).
    SetTeam {
        seat: SeatId,
        team: TeamId,
    },
    /// Admin: add a bot seat in the next free slot (UA `btn.lobby.add_bot`).
    AddBot(BotKind),
    /// Admin (UA `btn.lobby.kick.<idx>`).
    Kick(SeatId),
    /// Admin: map, timers, sudden death (UA `select.lobby.*`). `teams` in it is ignored; seats
    /// carry their teams.
    SetConfig(MatchConfig),
    /// Admin: the level, by blob hash (uploaded with `Blob`).
    SetLevel(BlobHash),
    /// Admin: start when everyone is ready (UA `btn.lobby.start_match`).
    Start,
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
    /// Reply to `Hello`. `seat` is `None` for spectators. `log_from` is the first sequence number
    /// that will follow in `Log` messages.
    Welcome {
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbySeat {
    pub name: String,
    pub team: TeamId,
    pub ready: bool,
    pub kind: SeatKind,
    pub spellbook: Option<Spellbook>,
    pub skin: Option<BlobHash>,
    /// `false` while the owning connection is gone (UA `badge.lobby.peer_dropped`).
    pub connected: bool,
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
    BadToken,
    TooLarge,
    RateLimited,
    Malformed,
}

// ---------------------------------------------------------------------------------------------
// The log

/// One canonical log entry (tech §4.2). The match is `Start`, then `Input` and `Ctl` entries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogEntry {
    Start(MatchInit),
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
    /// Silence or close; forfeits if active, wizards removed at the next `TurnResolve`.
    SeatLeft(SeatId),
    /// Pause-menu forfeit; applies at `TurnResolve`.
    Concede(SeatId),
}

/// A replay file (`.sprp`, tech §3.6): `postcard{sim_id, MatchInit, log entries, turn hashes}`.
/// `log` excludes the `Start` entry (its `MatchInit` is `init`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replay {
    pub sim_id: u64,
    pub init: MatchInit,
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
        assert_eq!(encode(&ClientMsg::Ping), vec![6]);
        assert_eq!(encode(&ServerMsg::Pong), vec![8]);
        assert_eq!(encode(&ServerMsg::Desync { turn: 3 })[0], 5);
    }

    #[test]
    fn codec_round_trips_and_rejects_junk() {
        let msg = ClientMsg::Input {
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
}

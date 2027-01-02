//! [`Session`]: the client side of the room protocol (tech §4.1 "Session (net)"), over any
//! [`Transport`].
//!
//! It sends `Hello`, handles `Welcome`, keeps the seat token, mirrors the lobby, assembles blobs
//! and acknowledges the level, builds the sim when `Start` is logged and routes every later
//! `Log` entry into a [`Lockstep`], pings to stay alive and measure RTT, reconnects with the
//! token and `resume_seq` after a drop, and surfaces everything the UI model needs as
//! [`SessionEvent`]s and getters (UA §3.4: errors, `badge.lobby.transport`).
//!
//! Like `RoomHost` it is pure apart from the transport: the caller passes `now` (ms). Typical
//! frame:
//!
//! ```text
//! session.pump(now);                       // network in, liveness, reconnect, flush
//! if let Some(ls) = session.lockstep_mut() { ls.advance(..); if ls.local_turn().is_some() { ls.push_local(..) } }
//! session.flush();                         // input batches and turn hashes out
//! for ev in session.drain_events() { .. }  // to the UI model
//! ```

use proto::room::{BLOB_CHUNK, MAX_BLOB_BYTES};
use proto::{
    BlobHash, ClientMsg, ConnId, ErrorCode, LobbyOp, LobbyState, Lockstep, LockstepError,
    LockstepSim, LogEntry, MAX_SNAPSHOT_COMPRESSED_BYTES, MatchStart, PROTO_VERSION, Role,
    RoomCode, SNAPSHOT_CHUNK_BYTES, SeatId, SeatStart, SeatToken, Seq, ServerMsg, Turn,
    decode_server, encode,
};

use crate::{Transport, TransportEvent};

/// What the session needs from the game: level validation, sim construction, and (for Live-2 /
/// Lab-2 open sessions) bounded snapshot compression / restoration. The client implements it with
/// `content` (`resolve` + `Sim::new` + `miniz_oxide` + `Sim::restore`); tests with `FakeSim`.
pub trait MatchFactory<S> {
    /// Decode and validate a level blob (tech §4.4): `true` sends `BlobOk`, `false` `BlobBad`.
    fn check_level(&mut self, hash: BlobHash, bytes: &[u8]) -> bool;
    /// The spawn-point count of a level that passed [`MatchFactory::check_level`], reported to
    /// the room with the acknowledgement ([`LobbyOp::LevelOk`]) so it can refuse a start the
    /// map cannot hold. `None` sends a plain `BlobOk`.
    fn level_spawns(&mut self, _hash: BlobHash, _bytes: &[u8]) -> Option<u8> {
        None
    }
    /// Builds the sim for a logged `Start` from the blobs received so far. An error means this
    /// peer acknowledged a level it cannot use; the session fails (tech §4.4).
    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<S, String>;

    /// Builds an Open-Session Sandbox sim for `LogEntry::OpenStart`. Defaults to `build(...)`
    /// followed by `sim.enable_open_sandbox()`.
    fn build_open_sandbox(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<S, String>
    where
        S: LockstepSim,
    {
        let mut sim = self.build(start, blobs)?;
        sim.enable_open_sandbox();
        Ok(sim)
    }

    /// Serialises and compresses a live sim clone for donor snapshot upload
    /// (`<= MAX_SNAPSHOT_COMPRESSED_BYTES`). Returns `None` if snapshot donation is unsupported.
    fn encode_snapshot(&mut self, _sim: &S) -> Option<Vec<u8>> {
        None
    }

    /// Inflates (with strict raw-size cap, zip-bomb protected) and validates/restores a sim from
    /// compressed donor snapshot bytes.
    fn restore_snapshot(&mut self, _compressed: &[u8]) -> Result<S, String> {
        Err("snapshot restore unsupported".into())
    }
}

/// Which transport family the session runs over (UA `badge.lobby.transport`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportKind {
    /// Fly relay over WebSocket.
    Relay,
    /// WebRTC P2P fallback (F3).
    P2p,
    /// In-process `Loopback` (hot-seat, versus bots).
    Local,
}

/// The transport badge (UA §3.4 `badge.lobby.transport`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Relay,
    P2p,
    Local,
    Reconnecting,
}

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub room: RoomCode,
    pub name: String,
    pub role: Role,
    pub sim_id: u64,
    /// A stored seat token (reloaded tab): reclaims the seats and replays the whole log.
    pub token: Option<SeatToken>,
    pub kind: TransportKind,
    /// Ping interval (RTT, and the room closes connections silent for its leave grace, 10 s by
    /// default).
    pub ping_ms: u64,
    /// Nothing heard for this long (or no `Welcome` this long after connecting): the connection
    /// is treated as dead and replaced.
    pub dead_ms: u64,
    /// Delays before reconnect attempts; the last repeats.
    pub backoff_ms: Vec<u64>,
    /// Give up after this long without a `Welcome`.
    pub give_up_ms: u64,
}

impl SessionConfig {
    pub fn new(room: RoomCode, name: &str, role: Role, sim_id: u64, kind: TransportKind) -> Self {
        let give_up_ms = match kind {
            // Relay rooms hold seats for 120 s away_grace_ms (Fable mobile ruling §2); a frozen
            // mobile tab may wake with >30 s already elapsed, so give up at 130 s.
            TransportKind::Relay => 130_000,
            TransportKind::P2p | TransportKind::Local => 30_000,
        };
        SessionConfig {
            room,
            name: name.into(),
            role,
            sim_id,
            token: None,
            kind,
            ping_ms: 2_000,
            dead_ms: 8_000,
            backoff_ms: vec![0, 250, 500, 1_000, 2_000],
            give_up_ms,
        }
    }
}

/// Why a session stopped for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The room refused us (`err.join.*`, reload on `VersionMismatch`).
    Refused(ErrorCode),
    /// No `Welcome` within `give_up_ms` of losing the connection.
    GaveUp,
    /// The level acknowledged in the lobby could not be resolved at `Start` (tech §4.4).
    Resolve(String),
    /// P2P only: the link to the host tab closed, or was silent for [`P2P_LEAVE_GRACE_MS`].
    /// The host *is* the room, so there is nothing to reconnect to (tech §4.6 v1 limit; UA
    /// `toast.lobby.host_left`).
    HostLeft,
    /// Repeated rapid drops right after `Welcome` (typically the same `SeatToken` opened in
    /// another browser tab); auto-reconnect halted to stop a ping-pong storm.
    ReplacedInAnotherTab,
}

/// P2P: silence on the host link before [`Failure::HostLeft`]; the room's leave grace (tech §4.3,
/// `RoomConfig::leave_grace_ms` default). Between `dead_ms` and this the session shows
/// `Reconnecting` on the same link.
pub const P2P_LEAVE_GRACE_MS: u64 = 10_000;

/// Minimum time (ms) a welcomed room connection must stay alive before reconnect backoff and
/// rapid-drop counters reset. Prevents two tabs sharing one `SeatToken` from resetting backoff
/// and ping-ponging forever.
pub const STABLE_WELCOME_MS: u64 = 3_000;
/// Consecutive post-welcome drops faster than [`STABLE_WELCOME_MS`] after which auto-reconnect
/// halts with [`Failure::ReplacedInAnotherTab`].
pub const RAPID_DROP_LIMIT: u8 = 3;

/// A turn match gives up after the room refused messages this many times in a row
/// ([`Failure::Refused`] with `RateLimited`): something keeps sending too much.
pub const REFUSED_LIMIT: u32 = 5;
/// This long without a refusal, and the count starts again.
const REFUSED_RESET_MS: u64 = 10_000;
/// Time between the pings that ask whether the room has read everything.
const FENCE_PING_MS: u64 = 100;

/// The room refused a message ([`Session::refused`]).
struct Fence {
    /// Pongs to wait for: one for each ping that was already under way, and one more.
    pongs: u32,
    next_ping: u64,
}

/// Initial join (before the first `Welcome`): total retry budget for transient transport errors
/// (e.g. cold Machine wake / 502), kept well under the UI's 10 s join timeout.
const INITIAL_JOIN_GIVE_UP_MS: u64 = 4_000;
/// Per-attempt handshake timeout before the first `Welcome`.
const INITIAL_CONNECT_DEAD_MS: u64 = 4_000;
/// Maximum time [`Session::concede_and_leave`] waits for the room's canonical `Ctl::Concede`
/// echo before closing locally so a departing peer never hangs on a stalled link.
const LEAVE_ACK_TIMEOUT_MS: u64 = 1_500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// First connection, before `Welcome`.
    Connecting,
    Lobby,
    Playing,
    /// Lost the connection; retrying with the token.
    Reconnecting,
    /// The match finished, desynced, or the user left.
    Ended,
    Failed(Failure),
}

/// Everything the UI model reacts to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    WatchTicket(proto::WatchTicket),
    WatchChallenge([u8; 16]),
    Watchers(Vec<String>),
    Welcome {
        conn: ConnId,
        seat: Option<SeatId>,
    },
    Lobby(LobbyState),
    /// A non-fatal refusal (`NotAdmin`, `CannotStart`, `RateLimited`) or the fatal one that
    /// precedes [`SessionEvent::Failed`].
    Error(ErrorCode),
    BlobReady(BlobHash),
    /// `Start` was logged; [`Session::lockstep_mut`] is now `Some`.
    Started,
    Ephemeral {
        from: ConnId,
        bytes: Vec<u8>,
    },
    /// No-contest, or this client was the dissenter (tech §4.3).
    Desync(Turn),
    /// Quorum result for a player who could not finish replaying the room.
    MatchEnded(proto::Outcome),
    /// The relay is shutting down; this room runs to completion.
    Draining,
    Reconnecting,
    Reconnected,
    Failed(Failure),
    /// (Admin only) the claim token of an `LLM Harness Slot` seat; see
    /// [`Session::claim_tokens`].
    ClaimToken {
        seat: SeatId,
        token: SeatToken,
    },
    /// Open-Session / >10,800-tick reconnect: waiting for a donor snapshot at `target_tick`.
    SnapshotPending {
        epoch: u32,
        target_tick: u32,
    },
    /// Successfully verified, inflated, and restored a donor snapshot at `tick`.
    SnapshotRestored {
        epoch: u32,
        tick: u32,
    },
    /// Rejected a corrupt/oversized/zip-bomb/invalid donor snapshot; awaiting failover.
    SnapshotRejected {
        transfer_id: u32,
    },
    /// Open-Session epoch restarted cleanly at `epoch`.
    EpochRestarted {
        epoch: u32,
    },
}

#[derive(Debug)]
struct IncomingSnapshot {
    transfer_id: u32,
    epoch: u32,
    tick: u32,
    tail_from_seq: Seq,
    total_len: u32,
    expected_hash: BlobHash,
    expected_state_hash: Option<u64>,
    buf: Vec<u8>,
}

/// SnapshotWanted schedules one clone. For multiple voters the relay repeats the
/// identical request only after the checkpoint has a canonical hash. The clone
/// stays in Lockstep. An older relay that never repeats the request times out safely.
struct OpenDonation {
    transfer_id: u32,
    tick: u32,
    released: bool,
    expires_at: u64,
}

/// Don't expose a restored world until the first following bundle is contiguous.
struct OpenTail<S> {
    world: S,
    corroborated: bool,
    transfer_id: u32,
    epoch: u32,
    tick: u32,
    seq: Seq,
    expires_at: u64,
}

/// Blobs (levels, skins) by hash: complete ones, and partial uploads being assembled.
#[derive(Debug, Default)]
pub struct BlobStore {
    complete: Vec<(BlobHash, Vec<u8>)>,
    partial: Vec<(BlobHash, Vec<u8>)>,
}

/// Partial blobs kept at once, and their total size (mirrors the room caps).
const MAX_PARTIAL: usize = 16;

impl BlobStore {
    /// The open relay sends a referenced outfit again on every re-equip. Keep
    /// the selected level and at most one value per seat, including owners
    /// temporarily away during a drain handoff.
    fn retain_roster(&mut self, lobby: &LobbyState) {
        if !lobby.started || lobby.config.mode != proto::MatchMode::Sandbox {
            return;
        }
        let referenced = |(hash, _): &(BlobHash, Vec<u8>)| {
            lobby.level == Some(*hash) || lobby.seats.iter().any(|s| s.skin == Some(*hash))
        };
        self.complete.retain(referenced);
        // Release the old lobby allocation. Leave room for the map, seats
        // and the next activated skin, which arrives just before LobbyState.
        self.complete.shrink_to(usize::from(proto::MAX_SEATS) + 2);
        self.partial.retain(referenced);
    }

    pub fn get(&self, hash: BlobHash) -> Option<&[u8]> {
        self.complete
            .iter()
            .find(|(h, _)| *h == hash)
            .map(|(_, b)| b.as_slice())
    }

    pub fn insert(&mut self, bytes: Vec<u8>) -> BlobHash {
        let hash = BlobHash::of(&bytes);
        if self.get(hash).is_none() {
            self.complete.push((hash, bytes));
        }
        hash
    }

    /// Adds a chunk; `true` when it completed the blob. Out-of-order or oversized chunks are
    /// dropped (the room sends them in order).
    fn chunk(&mut self, hash: BlobHash, offset: u32, bytes: &[u8]) -> bool {
        if bytes.is_empty() || self.get(hash).is_some() {
            return false;
        }
        let i = match self.partial.iter().position(|(h, _)| *h == hash) {
            Some(i) => i,
            None => {
                if self.partial.len() >= MAX_PARTIAL {
                    self.partial.remove(0);
                }
                self.partial.push((hash, Vec::new()));
                self.partial.len() - 1
            }
        };
        let buf = &mut self.partial[i].1;
        if offset as usize != buf.len() || buf.len() + bytes.len() > MAX_BLOB_BYTES {
            self.partial.remove(i);
            return false;
        }
        buf.extend_from_slice(bytes);
        if BlobHash::of(buf) == hash {
            let (_, b) = self.partial.remove(i);
            self.complete.push((hash, b));
            return true;
        }
        false
    }
}

/// Not connected (or not yet welcomed): the message was not sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotConnected;

pub struct Session<T, S, F> {
    log_end: Seq,
    cfg: SessionConfig,
    connect: Box<dyn FnMut() -> T>,
    factory: F,
    t: Option<T>,
    /// `Open` seen and `Hello` sent on the current transport.
    hello_sent: bool,
    /// A send on the current transport failed; it is replaced at the next pump.
    send_failed: bool,
    welcomed: bool,
    /// When the current connection received `Welcome` (ms); backoff & rapid-drop counters only
    /// reset once it stays welcomed for [`STABLE_WELCOME_MS`].
    welcomed_at: Option<u64>,
    /// Consecutive post-welcome drops lasting less than [`STABLE_WELCOME_MS`].
    rapid_drops: u8,
    state: SessionState,
    conn: Option<ConnId>,
    token: Option<SeatToken>,
    lobby: Option<LobbyState>,
    ls: Option<Lockstep<S>>,
    blobs: BlobStore,
    /// The level hash this client acknowledged on the current connection.
    acked: Option<BlobHash>,
    events: Vec<SessionEvent>,
    draining: bool,
    /// When the current transport was created, and when we last heard from / sent to it.
    connected_at: u64,
    last_heard: u64,
    last_sent: u64,
    /// `None`: ping at the next pump.
    last_ping: Option<u64>,
    ping_at: Option<u64>,
    /// Pings sent on this connection and not answered (a refused one never is).
    pings_out: u32,
    fence: Option<Fence>,
    /// Refusals in a row, and when the last one was.
    refusals: (u32, u64),
    rtt: Option<u64>,
    /// Reconnect bookkeeping: when the connection was lost, attempts since, next try.
    lost_at: Option<u64>,
    /// P2P: the state to restore when the quiet host link speaks again (we show
    /// `Reconnecting` meanwhile).
    quiet: Option<SessionState>,
    attempts: usize,
    retry_at: u64,
    /// The server sent a fatal error; the close that follows is final.
    fatal: Option<ErrorCode>,
    watching: bool,
    complete_trial: bool,
    waiting_party: bool,
    challenge: Option<[u8; 16]>,
    desync: Option<Turn>,
    /// Claim tokens of `LLM Harness Slot` seats (admin only), one per seat.
    claims: Vec<(SeatId, SeatToken)>,
    /// Seats whose canonical `Ctl::Concede` has been observed in the log.
    conceded: Vec<SeatId>,
    /// Waiting for `Ctl::Concede(seat)` to echo before closing cleanly (`concede_and_leave`).
    leaving_after_concede: Option<SeatId>,
    /// When `leaving_after_concede` started waiting (ms, stamped on first pump).
    leaving_since: Option<u64>,
    /// Open-Session current epoch (`0` before first `OpenStart` / `SnapshotRestored`).
    epoch: u32,
    /// `true` while waiting for an incoming donor snapshot (or epoch restart).
    awaiting_snapshot: bool,
    /// In-flight donor snapshot being assembled from `ServerMsg::SnapshotChunk` frames.
    incoming_snapshot: Option<IncomingSnapshot>,
    open_donation: Option<OpenDonation>,
    open_tail: Option<Box<OpenTail<S>>>,
}

impl<T: Transport, S: LockstepSim, F: MatchFactory<S>> Session<T, S, F> {
    /// `connect` makes a new transport to the room; it is called at once and on every
    /// reconnect attempt.
    pub fn new(cfg: SessionConfig, connect: Box<dyn FnMut() -> T>, factory: F) -> Self {
        let token = cfg.token.clone();
        Session {
            log_end: 0,
            cfg,
            connect,
            factory,
            t: None,
            hello_sent: false,
            send_failed: false,
            welcomed: false,
            welcomed_at: None,
            rapid_drops: 0,
            state: SessionState::Connecting,
            conn: None,
            token,
            lobby: None,
            ls: None,
            blobs: BlobStore::default(),
            acked: None,
            events: Vec::new(),
            draining: false,
            connected_at: 0,
            last_heard: 0,
            last_sent: 0,
            last_ping: None,
            ping_at: None,
            pings_out: 0,
            fence: None,
            refusals: (0, 0),
            rtt: None,
            lost_at: None,
            quiet: None,
            attempts: 0,
            retry_at: 0,
            fatal: None,
            watching: false,
            complete_trial: false,
            waiting_party: false,
            challenge: None,
            desync: None,
            claims: Vec::new(),
            conceded: Vec::new(),
            leaving_after_concede: None,
            leaving_since: None,
            epoch: 0,
            awaiting_snapshot: false,
            incoming_snapshot: None,
            open_donation: None,
            open_tail: None,
        }
    }

    // -----------------------------------------------------------------------------------------
    // Getters for the UI model

    pub fn state(&self) -> &SessionState {
        &self.state
    }
    pub fn lobby(&self) -> Option<&LobbyState> {
        self.lobby.as_ref()
    }
    /// First entry beyond the history advertised by the last Welcome.
    /// A page can drain one portion while the next is still on the way.
    pub fn welcome_log_end(&self) -> Seq {
        self.log_end
    }
    /// Time of the last incoming frame on this connection, on the pump clock.
    pub fn last_heard_ms(&self) -> u64 {
        self.last_heard
    }
    pub fn conn(&self) -> Option<ConnId> {
        self.conn
    }
    /// The seat token, for storage (a reloaded tab reclaims its seats with it).
    pub fn token(&self) -> Option<&SeatToken> {
        self.token.as_ref()
    }
    pub fn blobs(&self) -> &BlobStore {
        &self.blobs
    }
    /// The claim token of each current `LLM Harness Slot` seat, as last announced to this
    /// (admin) client: show it so an external `artificers-cli join --token` client can take the seat.
    pub fn claim_tokens(&self) -> Vec<(SeatId, SeatToken)> {
        let Some(l) = &self.lobby else {
            return Vec::new();
        };
        self.claims
            .iter()
            .filter(|(s, _)| {
                l.seats
                    .get(usize::from(s.0))
                    .is_some_and(|x| x.kind == proto::SeatKind::Bot(proto::BotKind::LlmHarness))
            })
            .cloned()
            .collect()
    }
    pub fn draining(&self) -> bool {
        self.draining
    }
    /// Last measured round trip (ms), for the transport badge's tooltip.
    pub fn rtt(&self) -> Option<u64> {
        self.rtt
    }
    pub fn badge(&self) -> Badge {
        match (&self.state, self.cfg.kind) {
            (SessionState::Reconnecting, _) => Badge::Reconnecting,
            (_, TransportKind::Relay) => Badge::Relay,
            (_, TransportKind::P2p) => Badge::P2p,
            (_, TransportKind::Local) => Badge::Local,
        }
    }
    pub fn lockstep(&self) -> Option<&Lockstep<S>> {
        self.ls.as_ref()
    }
    pub fn lockstep_mut(&mut self) -> Option<&mut Lockstep<S>> {
        self.ls.as_mut()
    }
    /// Seats this connection owns (and drives, for players).
    pub fn owned_seats(&self) -> Vec<SeatId> {
        let (Some(l), Some(conn)) = (&self.lobby, self.conn) else {
            return Vec::new();
        };
        l.seats
            .iter()
            .enumerate()
            .filter(|(_, s)| s.owner == Some(conn))
            .map(|(i, _)| SeatId(i as u8)) // ≤ MAX_SEATS
            .collect()
    }
    /// `true` when this player session currently owns the room's admin seat. Updates dynamically
    /// whenever `LobbyState` changes, including mid-match admin migration.
    pub fn is_admin(&self) -> bool {
        if self.cfg.role != Role::Player {
            return false;
        }
        let (Some(l), Some(conn)) = (&self.lobby, self.conn) else {
            return false;
        };
        l.seats
            .get(usize::from(l.admin.0))
            .is_some_and(|s| s.owner == Some(conn))
    }
    /// Built-in bot seats (`Easy` / `Tactical`) currently owned and driven by this session.
    /// Updates dynamically on mid-match admin migration.
    pub fn owned_bots(&self) -> Vec<(SeatId, proto::BotKind)> {
        if self.cfg.role != Role::Player {
            return Vec::new();
        }
        let (Some(l), Some(conn)) = (&self.lobby, self.conn) else {
            return Vec::new();
        };
        l.seats
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s.kind {
                proto::SeatKind::Bot(k @ (proto::BotKind::Easy | proto::BotKind::Tactical))
                    if s.owner == Some(conn) =>
                {
                    Some((SeatId(i as u8), k)) // ≤ MAX_SEATS
                }
                _ => None,
            })
            .collect()
    }
    /// `true` when this session currently drives at least one built-in bot seat (`Easy` /
    /// `Tactical`). Updates dynamically on mid-match admin migration.
    pub fn drives_bots(&self) -> bool {
        !self.owned_bots().is_empty()
    }
    /// Seats whose canonical `Ctl::Concede` has been observed in the log.
    pub fn conceded_seats(&self) -> &[SeatId] {
        &self.conceded
    }
    /// `true` once `Ctl::Concede(seat)` has been canonically logged by the room.
    pub fn has_conceded(&self, seat: SeatId) -> bool {
        self.conceded.contains(&seat)
    }
    pub fn drain_events(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.events)
    }

    /// Current open-session epoch (0 for non-open sessions or before start).
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// `true` while waiting for a donor snapshot before catching up.
    pub fn is_awaiting_snapshot(&self) -> bool {
        self.awaiting_snapshot
    }

    // -----------------------------------------------------------------------------------------
    // Commands

    pub fn lobby_op(&mut self, op: LobbyOp) -> Result<(), NotConnected> {
        self.send(&ClientMsg::Lobby(op))
    }

    /// Admin, lobby only: starts an open-session live Sandbox room immediately without a ready
    /// check (`hub-spec.md` §5.1).
    pub fn start_open_session(&mut self) -> Result<(), NotConnected> {
        self.lobby_op(LobbyOp::StartOpenSession)
    }

    /// Open-Session: requests a seat with `start` and optional spawn position `at`.
    pub fn enter_seat(
        &mut self,
        start: SeatStart,
        at: Option<(u16, u16)>,
    ) -> Result<(), NotConnected> {
        if self.open_lobby().is_some() && (self.awaiting_snapshot || self.ls.is_none()) {
            return Err(NotConnected);
        }
        self.send(&ClientMsg::EnterSeat {
            start: Box::new(start),
            at,
        })
    }

    /// Lobby or Open-Session: immediately leaves `seat` (no grace; slot freed for reuse).
    pub fn leave_seat(&mut self, seat: SeatId) -> Result<(), NotConnected> {
        self.send(&ClientMsg::LeaveSeat(seat))
    }

    /// The player leaves the room for good. In the lobby their seats go at once, so nobody waits
    /// for someone who left. A server from before this refuses the message, then sees the
    /// connection close and keeps the seats, as it always did.
    pub fn leave_for_good(&mut self) {
        let waiting = self.state == SessionState::Lobby
            && self.welcomed
            && self.lobby.as_ref().is_some_and(|l| !l.started);
        if waiting {
            let mine: Vec<SeatId> = self
                .owned_seats()
                .into_iter()
                .filter(|s| {
                    self.lobby
                        .as_ref()
                        .is_some_and(|l| l.seats[usize::from(s.0)].kind == proto::SeatKind::Human)
                })
                .collect();
            // From the last one: the seats after a freed one move up.
            for seat in mine.into_iter().rev() {
                let _ = self.leave_seat(seat);
            }
        }
        self.leave();
    }

    /// Open-Session: requests an epoch restart (`Reset Arena` / `Reset Lab`, rate-limited 1/10 s).
    pub fn reset_epoch(&mut self) -> Result<(), NotConnected> {
        self.send(&ClientMsg::ResetEpoch)
    }

    /// Open-Session: notifies the room of tab visibility (hidden >= 30 s leaves seat).
    pub fn set_tab_hidden(&mut self, hidden: bool) -> Result<(), NotConnected> {
        self.send(&ClientMsg::TabHidden(hidden))
    }

    /// Admin, lobby only: the think allowance of `LLM Harness Slot` seats, seconds (the room
    /// clamps it; the result shows in [`LobbyState::llm_think_s`]).
    pub fn set_llm_think(&mut self, secs: u16) -> Result<(), NotConnected> {
        self.lobby_op(LobbyOp::SetLlmThink(secs))
    }

    pub fn concede(&mut self, seat: SeatId) -> Result<(), NotConnected> {
        self.send(&ClientMsg::Concede(seat))
    }

    /// Forfeits `seat` and leaves the room cleanly: sends `ClientMsg::Concede(seat)`, waits for
    /// the room's canonical `Ctl::Concede(seat)` echo (one RTT, bounded by
    /// `LEAVE_ACK_TIMEOUT_MS` so it never hangs on a stalled link), then closes the transport and
    /// ends the session without reconnecting.
    pub fn concede_and_leave(&mut self, seat: SeatId) {
        if self.is_final() {
            return;
        }
        if self.has_conceded(seat) || self.concede(seat).is_err() {
            self.leave();
            return;
        }
        self.leaving_after_concede = Some(seat);
        self.leaving_since = None;
    }

    pub fn ephemeral(&mut self, bytes: Vec<u8>) -> Result<(), NotConnected> {
        self.send(&ClientMsg::Ephemeral(bytes))
    }

    /// Uploads a level or skin and returns its hash. In an open session, artwork
    /// enters the receive cache when the relay echoes the activated seat's skin.
    pub fn upload_blob(&mut self, bytes: Vec<u8>) -> Result<BlobHash, NotConnected> {
        let open = self.open_lobby().is_some();
        if open && (self.awaiting_snapshot || self.ls.is_none()) {
            return Err(NotConnected);
        }
        let hash = BlobHash::of(&bytes);
        let mut offset = 0u32;
        for chunk in bytes.chunks(BLOB_CHUNK) {
            self.send(&ClientMsg::Blob {
                hash,
                offset,
                bytes: chunk.to_vec(),
            })?;
            offset += chunk.len() as u32; // ≤ MAX_BLOB_BYTES
        }
        // An incoming skin may already be here while the roster update naming
        // it is still in flight. A local upload must not prune against that old
        // roster. RoomCore::activate_skin sends the verified bytes to the owner
        // too, so uncommitted local choices never consume an open cache slot.
        if !open {
            self.blobs.insert(bytes);
        }
        Ok(hash)
    }

    /// Admin: uploads a level and selects it.
    pub fn set_level(&mut self, bytes: Vec<u8>) -> Result<BlobHash, NotConnected> {
        let hash = self.upload_blob(bytes)?;
        self.lobby_op(LobbyOp::SetLevel(hash))?;
        Ok(hash)
    }

    /// Leaves the room: closes the transport and ends the session.
    pub fn leave(&mut self) {
        self.clear_open_transfers();
        if let Some(t) = &mut self.t {
            t.close();
        }
        self.t = None;
        self.welcomed = false;
        self.welcomed_at = None;
        self.hello_sent = false;
        self.leaving_after_concede = None;
        self.leaving_since = None;
        self.state = SessionState::Ended;
    }

    /// Called when the browser tab becomes visible again (`visibilitychange -> visible`, Fable
    /// mobile ruling §2): for relay sessions, resets reconnect backoff and retries at once if
    /// reconnecting (or triggers an immediate liveness ping if still connected). P2P and local
    /// sessions are unchanged.
    pub fn on_visible(&mut self, now: u64) {
        if self.cfg.kind != TransportKind::Relay || self.is_final() {
            return;
        }
        if self.state == SessionState::Reconnecting {
            if self
                .lost_at
                .is_some_and(|t| now.saturating_sub(t) >= self.cfg.give_up_ms)
            {
                self.fail(Failure::GaveUp);
                return;
            }
            self.attempts = 0;
            self.retry_at = now;
            if self.t.is_some()
                && !self.welcomed
                && let Some(mut t) = self.t.take()
            {
                t.close();
            }
            if self.t.is_none() {
                self.open(now);
            }
        } else if self.welcomed && self.t.is_some() {
            if self
                .welcomed_at
                .is_some_and(|at| now.saturating_sub(at) >= STABLE_WELCOME_MS)
            {
                self.lost_at = None;
                self.attempts = 0;
                self.rapid_drops = 0;
            }
            self.last_ping = None;
        }
    }

    // -----------------------------------------------------------------------------------------
    // The loop

    /// Reads the transport, handles messages, keeps the connection alive, reconnects, and
    /// flushes outgoing lockstep messages.
    pub fn pump(&mut self, now: u64) {
        if self.is_final() {
            return;
        }
        if self.t.is_none() && now >= self.retry_at {
            self.open(now);
        }
        // Bounded per pump so a flood cannot hang a frame.
        for _ in 0..4096 {
            let Some(t) = &mut self.t else { break };
            match t.poll() {
                None => break,
                Some(TransportEvent::Open) => self.hello(now),
                Some(TransportEvent::Message(bytes)) => {
                    self.last_heard = now;
                    if let Some(was) = self.quiet.take()
                        && self.state == SessionState::Reconnecting
                    {
                        // P2P: ICE recovered on the same link.
                        self.state = was;
                        self.events.push(SessionEvent::Reconnected);
                    }
                    match decode_server(&bytes) {
                        Ok(msg) => self.receive(now, msg),
                        Err(_) => self.drop_transport(now),
                    }
                }
                Some(TransportEvent::Closed(_)) => {
                    self.t = None;
                    self.lost(now);
                }
            }
        }
        if let Some(tail) = &self.open_tail
            && now >= tail.expires_at
        {
            self.reject_snapshot(now, tail.transfer_id);
        }
        if self.leaving_after_concede.is_some() {
            let since = *self.leaving_since.get_or_insert(now);
            if now.saturating_sub(since) >= LEAVE_ACK_TIMEOUT_MS {
                self.leave();
                return;
            }
        }
        if self.send_failed && self.t.is_some() {
            self.drop_transport(now);
        }
        if self.welcomed
            && self
                .welcomed_at
                .is_some_and(|at| now.saturating_sub(at) >= STABLE_WELCOME_MS)
        {
            self.lost_at = None;
            self.attempts = 0;
            self.rapid_drops = 0;
        }
        if self.t.is_some() {
            let since = if self.welcomed {
                self.last_heard
            } else {
                self.connected_at
            };
            let silent = now.saturating_sub(since);
            let p2p = self.cfg.kind == TransportKind::P2p;
            let initial = self.conn.is_none();
            // P2P: the link is the only one there will ever be, so it is kept until the room's
            // leave grace; past `dead_ms` it only shows `Reconnecting` (ICE may recover).
            // Before the first `Welcome`, bound each connect attempt so a stalled cold-start
            // handshake retries inside the UI's join timeout.
            let limit = if self.watching && !self.welcomed && self.challenge.is_some() {
                9000
            } else if p2p {
                P2P_LEAVE_GRACE_MS
            } else if initial {
                self.cfg.dead_ms.min(INITIAL_CONNECT_DEAD_MS)
            } else {
                self.cfg.dead_ms
            };
            if silent >= limit {
                self.drop_transport(now);
                self.flush_at(now);
                return;
            }
            if p2p
                && self.welcomed
                && silent >= self.cfg.dead_ms
                && matches!(self.state, SessionState::Lobby | SessionState::Playing)
            {
                self.quiet = Some(self.state.clone());
                self.state = SessionState::Reconnecting;
                self.events.push(SessionEvent::Reconnecting);
            }
            if self.welcomed
                && self
                    .last_ping
                    .is_none_or(|at| now.saturating_sub(at) >= self.cfg.ping_ms)
            {
                // Right after `Welcome`, then every `ping_ms` whatever else is sent: keeps RTT
                // fresh and the room's silence rule satisfied.
                self.ping(now);
            }
        }
        if let Some(fence) = &mut self.fence
            && now >= fence.next_ping
        {
            fence.next_ping = now + FENCE_PING_MS;
            self.ping(now);
        }
        self.flush_at(now);
    }

    fn ping(&mut self, now: u64) {
        self.last_ping = Some(now);
        if self.ping_at.is_none() {
            self.ping_at = Some(now);
        }
        if self.send_at(now, &ClientMsg::Ping).is_ok() {
            self.pings_out += 1;
        }
    }

    /// The room refused a message of a turn match, over its rate limit. It says so once, not
    /// what: an input, or a turn hash without which the match waits for ever. So play stops,
    /// and pings follow until one sent after everything else is answered. By then the room has
    /// read and echoed all it took, and [`Lockstep::resync`] sends the rest again, on this same
    /// connection (a P2P guest has no other). Each time in a row it waits longer.
    fn refused(&mut self, now: u64) {
        let playing = self
            .ls
            .as_ref()
            .is_some_and(|ls| !ls.is_live() && ls.outcome().is_none());
        if !playing || self.fence.is_some() {
            return;
        }
        let (n, last) = self.refusals;
        let n = if now.saturating_sub(last) < REFUSED_RESET_MS {
            n + 1
        } else {
            1
        };
        self.refusals = (n, now);
        if n > REFUSED_LIMIT {
            return self.fail(Failure::Refused(ErrorCode::RateLimited));
        }
        // What is queued goes first, so that every later ping comes after it.
        self.flush_at(now);
        let wait = if n == 1 { 0 } else { 250 << (n - 2) };
        self.fence = Some(Fence {
            pongs: self.pings_out + 1,
            next_ping: now + wait,
        });
        if let Some(ls) = &mut self.ls {
            ls.hold(true);
        }
    }

    /// Sends what [`Lockstep`] queued (input batches, turn hashes). Call after playing a frame.
    pub fn flush(&mut self) {
        let now = self.last_sent;
        self.flush_at(now);
    }

    fn flush_at(&mut self, now: u64) {
        if self.watching {
            if let Some(ls) = &mut self.ls {
                ls.drain_outgoing(&mut Vec::new());
            }
            return;
        }
        if !self.welcomed {
            return;
        }
        let open = self
            .ls
            .as_ref()
            .is_some_and(|ls| ls.sim().is_open_sandbox());
        if open && self.awaiting_snapshot {
            return;
        }
        if !open {
            self.pump_donations(now);
        }
        let Some(ls) = &mut self.ls else { return };
        let mut out = Vec::new();
        ls.drain_outgoing(&mut out);
        for m in out {
            if self.send_at(now, &m).is_err() {
                return;
            }
        }
        if open {
            // The donor's LiveHash for T must go out before any bytes at T.
            self.pump_donations(now);
        }
    }

    fn open_lobby(&self) -> Option<&LobbyState> {
        self.lobby
            .as_ref()
            .filter(|l| l.started && l.config.mode == proto::MatchMode::Sandbox)
    }

    /// The room decides eligibility. Clients conservatively require agreement when
    /// two distinct seat owners are visible. A restoring player is not itself a voter.
    fn multiple_open_owners(&self, except: Option<ConnId>) -> bool {
        let Some(lobby) = self.open_lobby() else {
            return false;
        };
        let mut owners = lobby
            .seats
            .iter()
            .filter_map(|s| s.owner)
            .filter(|c| Some(*c) != except);
        owners
            .next()
            .is_some_and(|first| owners.any(|other| other != first))
    }

    fn cancel_open_donation(&mut self) {
        if let (Some(active), Some(ls)) = (self.open_donation.take(), &mut self.ls) {
            ls.cancel_donation(active.transfer_id);
        }
    }

    fn clear_open_transfers(&mut self) {
        self.cancel_open_donation();
        self.open_tail = None;
        if self.open_lobby().is_some() {
            self.incoming_snapshot = None;
            self.awaiting_snapshot = false;
            // A new transport starts every blob at offset zero. Preserve verified
            // blobs but not partial byte ranges from the disconnected socket.
            self.blobs.partial.clear();
        }
    }

    fn request_open_donation(&mut self, now: u64, transfer_id: u32, tick: u32) {
        if self.awaiting_snapshot {
            return;
        }
        if let Some(active) = &mut self.open_donation
            && (active.transfer_id, active.tick) == (transfer_id, tick)
        {
            active.released = true;
            return;
        }
        // The first request always precedes the bundle that reaches T. Ignore
        // stale duplicate releases, including after reconnecting to another host.
        if !tick.is_multiple_of(proto::LIVE_HASH_INTERVAL_TICKS)
            || self
                .ls
                .as_ref()
                .is_none_or(|ls| ls.sim().tick_count() >= tick)
        {
            return;
        }
        self.cancel_open_donation();
        if let Some(ls) = &mut self.ls {
            ls.request_donation(transfer_id, tick);
            // Allow a checkpoint interval plus voting and upload-start timeouts.
            // Even without an Abort, retain only one clone for at most nine seconds.
            self.open_donation = Some(OpenDonation {
                transfer_id,
                tick,
                released: false,
                expires_at: now.saturating_add(3 * proto::DONOR_BEGIN_TIMEOUT_MS),
            });
        }
    }

    fn pump_donations(&mut self, now: u64) {
        if let Some(active) = &self.open_donation {
            if now >= active.expires_at {
                self.cancel_open_donation();
                return;
            }
            if !active.released && self.multiple_open_owners(None) {
                return;
            }
        }
        let ready = self.ls.as_mut().and_then(Lockstep::take_ready_donation);
        let Some((transfer_id, tick, sim_clone)) = ready else {
            return;
        };
        if sim_clone.is_open_sandbox()
            && !self
                .open_donation
                .take()
                .is_some_and(|active| (active.transfer_id, active.tick) == (transfer_id, tick))
        {
            return;
        }
        let Some(compressed) = self.factory.encode_snapshot(&sim_clone) else {
            return;
        };
        if compressed.is_empty() || compressed.len() > MAX_SNAPSHOT_COMPRESSED_BYTES {
            return;
        }
        let hash = BlobHash::of(&compressed);
        let total_len = compressed.len() as u32;
        if self
            .send_at(
                now,
                &ClientMsg::SnapshotBegin {
                    transfer_id,
                    tick,
                    total_len,
                    hash,
                },
            )
            .is_err()
        {
            return;
        }
        let mut offset = 0u32;
        for chunk in compressed.chunks(SNAPSHOT_CHUNK_BYTES) {
            if self
                .send_at(
                    now,
                    &ClientMsg::SnapshotChunk {
                        transfer_id,
                        offset,
                        bytes: chunk.to_vec(),
                    },
                )
                .is_err()
            {
                return;
            }
            offset += chunk.len() as u32;
        }
    }

    fn is_final(&self) -> bool {
        matches!(self.state, SessionState::Failed(_))
            || (self.state == SessionState::Ended && self.t.is_none())
    }

    fn send(&mut self, msg: &ClientMsg) -> Result<(), NotConnected> {
        let now = self.last_sent;
        self.send_at(now, msg)
    }

    fn send_at(&mut self, now: u64, msg: &ClientMsg) -> Result<(), NotConnected> {
        if self.watching {
            if !(matches!(msg, ClientMsg::WatchProof { .. }) && self.hello_sent
                || self.welcomed && matches!(msg, ClientMsg::Ping))
            {
                return Err(NotConnected);
            }
        } else if !self.welcomed {
            return Err(NotConnected);
        }
        let Some(t) = &mut self.t else {
            return Err(NotConnected);
        };
        if t.send(&encode(msg)).is_err() {
            // Not dropped yet: events already queued (an `Error` explaining a close) are read
            // first; `pump` drops the transport after reading.
            self.send_failed = true;
            return Err(NotConnected);
        }
        self.last_sent = self.last_sent.max(now);
        Ok(())
    }

    fn open(&mut self, now: u64) {
        self.t = Some((self.connect)());
        self.hello_sent = false;
        self.send_failed = false;
        self.welcomed = false;
        self.welcomed_at = None;
        self.connected_at = now;
        self.last_heard = now;
        self.last_sent = now;
        self.last_ping = None;
        self.ping_at = None;
        self.pings_out = 0;
        self.fence = None;
        if let Some(ls) = &mut self.ls {
            ls.hold(false);
        }
    }

    /// Select the proof handshake before the first pump.
    pub fn watch(&mut self) {
        if !self.hello_sent && self.conn.is_none() && self.cfg.kind == TransportKind::Relay {
            self.watching = true;
            self.cfg.role = Role::Spectator;
            self.cfg.token = None;
            self.token = None;
            self.cfg.give_up_ms = 60_000;
            self.cfg.backoff_ms = vec![2_000, 4_000, 8_000];
        }
    }
    pub fn watch_challenge(&self) -> Option<[u8; 16]> {
        self.challenge
    }
    pub fn watch_busy(&mut self) {
        if self.watching && !self.welcomed && self.challenge.is_some() {
            self.waiting_party = true;
        }
    }
    pub fn watch_room(&self) -> &RoomCode {
        &self.cfg.room
    }
    /// A trial that ended while its viewer was replaying. Never run past
    /// the last three seconds at catch-up speed, even on a long frame.
    pub fn closing_trial(&self, buffered: u32, elapsed: u32) -> Option<(u32, bool)> {
        if !self.complete_trial {
            return None;
        }
        let fast = buffered.saturating_sub(3 * 60);
        Some(if fast > 0 {
            (fast, true)
        } else {
            (buffered.min(elapsed), false)
        })
    }

    /// Seconds of already public history still to simulate. Include portions
    /// advertised by Welcome that have not arrived yet.
    pub fn watch_backlog(&self) -> Option<u32> {
        let ls = self.ls.as_ref()?;
        if !self.watching || !ls.is_live() {
            return None;
        }
        let remaining = self
            .log_end
            .max(ls.next_seq())
            .saturating_sub(1)
            .saturating_mul(proto::BUNDLE_TICKS)
            .saturating_sub(ls.sim().tick_count());
        if self.complete_trial && remaining <= 180 {
            return None;
        }
        (remaining > 12).then(|| remaining.div_ceil(60))
    }
    pub fn watching(&self) -> bool {
        self.watching
    }
    pub fn want_watch_ticket(&mut self) -> Result<(), NotConnected> {
        self.send(&ClientMsg::WantWatchTicket)
    }
    pub fn answer_watch(
        &mut self,
        room: &RoomCode,
        nonce: [u8; 16],
        member: proto::MemberId,
        name: String,
        mac: proto::WatchMac,
    ) {
        if self.watching && room == &self.cfg.room && self.challenge == Some(nonce) {
            self.challenge = None;
            self.waiting_party = false;
            let _ = self.send(&ClientMsg::WatchProof { member, name, mac });
        }
    }

    fn hello(&mut self, now: u64) {
        if self.hello_sent {
            return;
        }
        self.hello_sent = true;
        let resume_seq = match &mut self.ls {
            Some(ls) => {
                // Input sent on the old connection may be lost: back to the canonical state.
                ls.resync();
                Some(ls.next_seq().saturating_sub(1))
            }
            None => None,
        };
        self.challenge = None;
        let msg = if self.watching {
            ClientMsg::Watch {
                proto: PROTO_VERSION,
                sim_id: self.cfg.sim_id,
                room: self.cfg.room.clone(),
                resume_seq,
            }
        } else {
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: self.cfg.sim_id,
                room: self.cfg.room.clone(),
                token: match self.cfg.role {
                    Role::Player => self.token.clone(),
                    Role::Spectator => None,
                },
                name: self.cfg.name.clone(),
                role: self.cfg.role,
                resume_seq,
            }
        };
        if let Some(t) = &mut self.t
            && t.send(&encode(&msg)).is_err()
        {
            self.send_failed = true;
            return;
        }
        self.last_sent = now;
    }

    /// Closes the current transport (dead, undecodable, or a protocol error) and reconnects.
    fn drop_transport(&mut self, now: u64) {
        if let Some(mut t) = self.t.take() {
            t.close();
        }
        self.lost(now);
    }

    /// The transport is gone: fail, end, or schedule a reconnect.
    fn lost(&mut self, now: u64) {
        self.clear_open_transfers();
        let welcomed_at = self.welcomed_at.take();
        self.welcomed = false;
        self.hello_sent = false;
        if self.watching && self.ls.as_ref().is_some_and(|ls| ls.outcome().is_some()) {
            self.state = SessionState::Ended;
            return;
        }
        if let Some(code) = self.fatal {
            return self.fail(Failure::Refused(code));
        }
        if self.desync.is_some()
            || self.state == SessionState::Ended
            || self.leaving_after_concede.is_some()
        {
            self.leaving_after_concede = None;
            self.leaving_since = None;
            self.state = SessionState::Ended;
            return;
        }
        if self.ls.as_ref().is_some_and(|ls| ls.outcome().is_some()) {
            self.state = SessionState::Ended;
            return;
        }
        if self.cfg.kind == TransportKind::P2p {
            return self.fail(Failure::HostLeft);
        }
        if let Some(at) = welcomed_at {
            if now.saturating_sub(at) >= STABLE_WELCOME_MS {
                self.lost_at = None;
                self.attempts = 0;
                self.rapid_drops = 0;
            } else {
                self.rapid_drops = self.rapid_drops.saturating_add(1);
                if self.rapid_drops >= RAPID_DROP_LIMIT {
                    return self.fail(Failure::ReplacedInAnotherTab);
                }
            }
        }
        let initial = self.conn.is_none();
        if initial && std::mem::take(&mut self.waiting_party) {
            self.challenge = None;
            self.retry_at = now;
            return;
        }
        let give_up = if initial && !self.watching {
            self.cfg.give_up_ms.min(INITIAL_JOIN_GIVE_UP_MS)
        } else {
            self.cfg.give_up_ms
        };
        let lost_at = *self.lost_at.get_or_insert(now);
        if now.saturating_sub(lost_at) >= give_up {
            return self.fail(Failure::GaveUp);
        }
        // Before the first `Welcome`, skip a 0 ms first delay so a transient 502 or cold sibling
        // lookup has a moment to warm up, and stay in `Connecting` (never emitting `Reconnecting`)
        // so join callers keep waiting until `Welcome` or `GaveUp`.
        let backoff_idx = if initial
            && self.cfg.backoff_ms.first() == Some(&0)
            && self.cfg.backoff_ms.len() > 1
        {
            self.attempts + 1
        } else {
            self.attempts
        };
        let delay = self
            .cfg
            .backoff_ms
            .get(backoff_idx)
            .or(self.cfg.backoff_ms.last())
            .copied()
            .unwrap_or(1_000);
        if initial && now.saturating_add(delay).saturating_sub(lost_at) > give_up {
            return self.fail(Failure::GaveUp);
        }
        if !initial && self.state != SessionState::Reconnecting {
            self.state = SessionState::Reconnecting;
            self.events.push(SessionEvent::Reconnecting);
        }
        self.attempts += 1;
        self.retry_at = now.saturating_add(delay);
    }

    fn fail(&mut self, why: Failure) {
        if let Some(mut t) = self.t.take() {
            t.close();
        }
        self.welcomed = false;
        self.welcomed_at = None;
        self.state = SessionState::Failed(why.clone());
        self.events.push(SessionEvent::Failed(why));
    }

    fn receive(&mut self, now: u64, msg: ServerMsg) {
        match msg {
            ServerMsg::WatchChallenge { nonce } => {
                if self.watching {
                    self.challenge = Some(nonce);
                    self.events.push(SessionEvent::WatchChallenge(nonce));
                }
            }
            ServerMsg::WatchTicket(key) => self.events.push(SessionEvent::WatchTicket(key)),
            ServerMsg::Watchers(names) => {
                if names.len() <= usize::from(proto::MAX_SPECTATORS)
                    && names.iter().all(|n| proto::valid_party_name(n))
                {
                    self.events.push(SessionEvent::Watchers(names));
                }
            }
            ServerMsg::Welcome {
                conn,
                seat,
                token,
                lobby,
                log_from,
                log_end,
            } => {
                self.log_end = log_end;
                // A running trial always has Start (or a nonzero cursor).
                // A seated return to a started trial with no log is the split
                // ending. Discard any partial replay before handling Desync.
                if seat.is_some()
                    && lobby.started
                    && lobby.config.mode == proto::MatchMode::Live
                    && log_end == 0
                {
                    self.ls = None;
                }
                if let Some(ls) = &mut self.ls {
                    ls.set_log_end(log_end);
                }
                let reconnected = self.conn.is_some();
                // Beyond the replay ring, Welcome advertises a new log cursor before
                // the blobs and SnapshotPending arrive. A separate poll in that gap
                // must not make the old world playable or let the client post artwork.
                if reconnected
                    && let Some(ls) = &self.ls
                    && ls.sim().is_open_sandbox()
                    && ls.next_seq() != log_from
                {
                    self.awaiting_snapshot = true;
                }
                self.welcomed = true;
                self.welcomed_at = Some(now);
                self.fatal = None;
                self.conn = Some(conn);
                if token.is_some() {
                    self.token = token;
                }
                self.state = if lobby.started || self.ls.is_some() {
                    SessionState::Playing
                } else {
                    SessionState::Lobby
                };
                if !reconnected {
                    self.lost_at = None;
                    self.attempts = 0;
                    self.rapid_drops = 0;
                }
                self.last_ping = None;
                self.acked = None;
                self.events.push(if reconnected {
                    SessionEvent::Reconnected
                } else {
                    SessionEvent::Welcome { conn, seat }
                });
                self.set_lobby(lobby);
            }
            ServerMsg::LobbyState(l) => {
                if self.watching
                    && self.ls.as_ref().is_some_and(|ls| ls.is_live())
                    && self.lobby.as_ref() == Some(&l)
                {
                    // A delayed Live viewer receives no intermediate roster
                    // updates. The terminal one means all inputs are local.
                    self.complete_trial = true;
                    self.challenge = None;
                    self.leave();
                } else {
                    self.set_lobby(l)
                }
            }
            ServerMsg::Blob {
                hash,
                offset,
                bytes,
            } => {
                if let Some(lobby) = &self.lobby
                    && lobby.started
                    && lobby.config.mode == proto::MatchMode::Sandbox
                {
                    if Some(hash) != lobby.level
                        && bytes.len()
                            > proto::room::MAX_OPEN_SKIN_BYTES.saturating_sub(offset as usize)
                    {
                        return;
                    }
                    if self.blobs.complete.len() > usize::from(proto::MAX_SEATS) + 1 {
                        self.blobs.retain_roster(lobby);
                    }
                }
                if self.blobs.chunk(hash, offset, &bytes) {
                    self.events.push(SessionEvent::BlobReady(hash));
                    self.ack_level();
                }
            }
            ServerMsg::Log { seq, entry } => self.log(now, seq, entry),
            ServerMsg::Ephemeral { from, bytes } => {
                self.events.push(SessionEvent::Ephemeral { from, bytes })
            }
            ServerMsg::MatchEnded { outcome } => {
                // This can precede Welcome on a reload. Discard any partial
                // transfer and stop reconnecting even if the close arrives later.
                self.leave();
                self.events.push(SessionEvent::MatchEnded(outcome));
            }
            ServerMsg::Desync { turn } => {
                self.desync = Some(turn);
                if let Some(ls) = &mut self.ls {
                    ls.on_desync(turn);
                }
                self.state = SessionState::Ended;
                self.events.push(SessionEvent::Desync(turn));
            }
            ServerMsg::Draining => {
                if !self.draining {
                    self.draining = true;
                    self.events.push(SessionEvent::Draining);
                }
            }
            ServerMsg::Error { code } => {
                if self.watching && code == ErrorCode::RateLimited && !self.welcomed {
                    self.waiting_party = false;
                    if self.attempts >= 3 {
                        self.fatal = Some(code);
                    }
                    return;
                }
                self.events.push(SessionEvent::Error(code));
                if code == ErrorCode::RateLimited {
                    self.refused(now);
                }
                if is_fatal(code, self.welcomed) || self.watching && code == ErrorCode::CannotWatch
                {
                    self.fatal = Some(code);
                } else if self.leaving_after_concede.is_some() {
                    self.leave();
                }
            }
            ServerMsg::ClaimToken { seat, token } => {
                self.claims.retain(|(s, t)| *s != seat && *t != token);
                self.claims.push((seat, token.clone()));
                self.events.push(SessionEvent::ClaimToken { seat, token });
            }
            ServerMsg::Pong => {
                if let Some(at) = self.ping_at.take() {
                    self.rtt = Some(now.saturating_sub(at));
                }
                self.pings_out = self.pings_out.saturating_sub(1);
                if let Some(fence) = &mut self.fence {
                    fence.pongs -= 1;
                    if fence.pongs == 0 {
                        self.fence = None;
                        if let Some(ls) = &mut self.ls {
                            ls.hold(false);
                            ls.resync();
                        }
                    }
                }
            }
            ServerMsg::SnapshotWanted { transfer_id, tick } => {
                if self
                    .ls
                    .as_ref()
                    .is_some_and(|ls| ls.sim().is_open_sandbox())
                {
                    self.request_open_donation(now, transfer_id, tick);
                } else if let Some(ls) = &mut self.ls {
                    ls.request_donation(transfer_id, tick);
                    self.pump_donations(now);
                }
            }
            ServerMsg::SnapshotPending { epoch, target_tick } => {
                self.cancel_open_donation();
                self.open_tail = None;
                self.awaiting_snapshot = true;
                self.incoming_snapshot = None;
                self.events
                    .push(SessionEvent::SnapshotPending { epoch, target_tick });
            }
            ServerMsg::SnapshotBegin {
                transfer_id,
                epoch,
                tick,
                tail_from_seq,
                total_len,
                hash,
                state_hash,
            } => {
                self.open_tail = None;
                if total_len == 0
                    || total_len as usize > MAX_SNAPSHOT_COMPRESSED_BYTES
                    || (state_hash.is_none() && self.multiple_open_owners(self.conn))
                {
                    self.reject_snapshot(now, transfer_id);
                    return;
                }
                self.awaiting_snapshot = true;
                self.incoming_snapshot = Some(IncomingSnapshot {
                    transfer_id,
                    epoch,
                    tick,
                    tail_from_seq,
                    total_len,
                    expected_hash: hash,
                    expected_state_hash: state_hash,
                    buf: Vec::new(),
                });
            }
            ServerMsg::SnapshotChunk {
                transfer_id,
                offset,
                bytes,
            } => {
                self.on_snapshot_chunk(now, transfer_id, offset, &bytes);
            }
            ServerMsg::SnapshotAbort { transfer_id } => {
                if self
                    .open_donation
                    .as_ref()
                    .is_some_and(|d| d.transfer_id == transfer_id)
                {
                    self.open_donation = None;
                }
                if self
                    .open_tail
                    .as_ref()
                    .is_some_and(|t| t.transfer_id == transfer_id)
                {
                    self.open_tail = None;
                }
                if self
                    .incoming_snapshot
                    .as_ref()
                    .is_some_and(|s| s.transfer_id == transfer_id)
                {
                    self.incoming_snapshot = None;
                    if self.ls.is_none() {
                        self.awaiting_snapshot = true;
                    }
                }
                if let Some(ls) = &mut self.ls {
                    ls.cancel_donation(transfer_id);
                }
            }
        }
    }

    fn reject_snapshot(&mut self, now: u64, transfer_id: u32) {
        self.open_tail = None;
        self.incoming_snapshot = None;
        self.awaiting_snapshot = true;
        self.events
            .push(SessionEvent::SnapshotRejected { transfer_id });
        let _ = self.send_at(now, &ClientMsg::SnapshotReject { transfer_id });
    }

    fn on_snapshot_chunk(&mut self, now: u64, transfer_id: u32, offset: u32, bytes: &[u8]) {
        let Some(snap) = &mut self.incoming_snapshot else {
            return;
        };
        if snap.transfer_id != transfer_id {
            return;
        }
        if bytes.is_empty()
            || bytes.len() > SNAPSHOT_CHUNK_BYTES
            || offset as usize != snap.buf.len()
            || snap
                .buf
                .len()
                .checked_add(bytes.len())
                .is_none_or(|end| end > snap.total_len as usize)
        {
            self.reject_snapshot(now, transfer_id);
            return;
        }
        snap.buf.extend_from_slice(bytes);
        if snap.buf.len() < snap.total_len as usize {
            return;
        }
        let Some(snap) = self.incoming_snapshot.take() else {
            return;
        };
        if BlobHash::of(&snap.buf) != snap.expected_hash {
            self.reject_snapshot(now, transfer_id);
            return;
        }
        let mut sim = match self.factory.restore_snapshot(&snap.buf) {
            Ok(s) => s,
            Err(_) => {
                self.reject_snapshot(now, transfer_id);
                return;
            }
        };
        if sim.tick_count() != snap.tick || (self.open_lobby().is_some() && !sim.is_open_sandbox())
        {
            self.reject_snapshot(now, transfer_id);
            return;
        }
        if snap
            .expected_state_hash
            .is_some_and(|expected| sim.state_hash() != expected)
            || (snap.expected_state_hash.is_none() && self.multiple_open_owners(self.conn))
        {
            self.reject_snapshot(now, transfer_id);
            return;
        }
        if sim.is_open_sandbox() {
            self.open_tail = Some(Box::new(OpenTail {
                world: sim,
                corroborated: snap.expected_state_hash.is_some(),
                transfer_id,
                epoch: snap.epoch,
                tick: snap.tick,
                seq: snap.tail_from_seq,
                expires_at: now.saturating_add(proto::DONOR_BEGIN_TIMEOUT_MS),
            }));
            return;
        }
        self.install_snapshot(sim, snap.tail_from_seq, snap.epoch, snap.tick);
    }

    fn install_snapshot(&mut self, sim: S, seq: Seq, epoch: u32, tick: u32) {
        let local = match self.cfg.role {
            Role::Player => self.owned_seats(),
            Role::Spectator => Vec::new(),
        };
        let first_start = self.ls.is_none();
        self.ls = Some(Lockstep::from_snapshot(sim, seq, local));
        self.awaiting_snapshot = false;
        self.epoch = epoch;
        self.state = SessionState::Playing;
        self.events
            .push(SessionEvent::SnapshotRestored { epoch, tick });
        if first_start {
            self.events.push(SessionEvent::Started);
        }
    }

    fn set_lobby(&mut self, l: LobbyState) {
        let changed = self.lobby.as_ref() != Some(&l);
        self.blobs.retain_roster(&l);
        self.lobby = Some(l);
        if self.cfg.role == Role::Player {
            let owned = self.owned_seats();
            if let Some(ls) = &mut self.ls {
                ls.set_local_seats(owned);
            }
        }
        if changed && let Some(l) = &self.lobby {
            self.events.push(SessionEvent::Lobby(l.clone()));
        }
        self.ack_level();
    }

    /// Acknowledges the current level once its blob is here (players with seats only).
    fn ack_level(&mut self) {
        if self.cfg.role != Role::Player || self.ls.is_some() {
            return;
        }
        let Some(level) = self.lobby.as_ref().and_then(|l| l.level) else {
            return;
        };
        if self.acked == Some(level) || self.owned_seats().is_empty() {
            return;
        }
        let Some(bytes) = self.blobs.get(level) else {
            return;
        };
        let ok = self.factory.check_level(level, bytes);
        let op = if !ok {
            LobbyOp::BlobBad(level)
        } else if let Some(spawns) = self.factory.level_spawns(level, bytes) {
            LobbyOp::LevelOk { level, spawns }
        } else {
            LobbyOp::BlobOk(level)
        };
        if self.lobby_op(op).is_ok() {
            self.acked = Some(level);
        }
    }

    fn log(&mut self, now: u64, seq: Seq, entry: LogEntry) {
        // A Live Trial packs it into its bundles.
        let ctl = match &entry {
            LogEntry::Ctl(ctl) => std::slice::from_ref(ctl),
            LogEntry::Bundle { ctl, .. } => ctl,
            _ => &[],
        };
        let conceded: Vec<SeatId> = (ctl.iter())
            .filter_map(|ctl| match ctl {
                proto::Ctl::Concede(seat) => Some(*seat),
                _ => None,
            })
            .collect();
        if let LogEntry::OpenStart { epoch, start } = entry {
            self.cancel_open_donation();
            self.open_tail = None;
            match self.factory.build_open_sandbox(&start, &self.blobs) {
                Ok(sim) => {
                    let local = match self.cfg.role {
                        Role::Player => self.owned_seats(),
                        Role::Spectator => Vec::new(),
                    };
                    let was_started = self.epoch > 0;
                    let mut ls = Lockstep::new(sim, seq, local);
                    ls.set_log_end(self.log_end);
                    self.ls = Some(ls);
                    self.epoch = epoch;
                    self.awaiting_snapshot = false;
                    self.incoming_snapshot = None;
                    self.state = SessionState::Playing;
                    if was_started {
                        self.events.push(SessionEvent::EpochRestarted { epoch });
                    } else {
                        self.events.push(SessionEvent::Started);
                    }
                }
                Err(e) => self.fail(Failure::Resolve(e)),
            }
            return;
        }
        if let Some(tail) = self.open_tail.take() {
            if (!tail.corroborated && self.multiple_open_owners(self.conn))
                || seq != tail.seq
                || !matches!(&entry,
                    LogEntry::Bundle { first_tick, .. } if *first_tick == tail.tick
                )
            {
                self.reject_snapshot(now, tail.transfer_id);
                return;
            }
            self.install_snapshot(tail.world, tail.seq, tail.epoch, tail.tick);
        }
        if self.awaiting_snapshot {
            // Ignore stray log entries from a rejected transfer while waiting for failover.
            return;
        }
        let result = match (&mut self.ls, entry) {
            (None, LogEntry::Start(start)) => {
                match self.factory.build(&start, &self.blobs) {
                    Ok(sim) => {
                        let local = match self.cfg.role {
                            Role::Player => self.owned_seats(),
                            Role::Spectator => Vec::new(),
                        };
                        let mut ls = Lockstep::new(sim, seq, local);
                        ls.set_log_end(self.log_end);
                        self.ls = Some(ls);
                        self.state = SessionState::Playing;
                        self.events.push(SessionEvent::Started);
                    }
                    Err(e) => self.fail(Failure::Resolve(e)),
                }
                return;
            }
            // Before `Start` there is nothing to apply an entry to: a protocol error.
            (None, _) => Err(LockstepError::Gap {
                expected: 0,
                got: seq,
            }),
            (Some(ls), entry) => ls.on_log(seq, entry),
        };
        if matches!(result, Err(LockstepError::BundleTick { .. })) {
            // Never try to resume the same misaligned state and log cursor.
            self.ls = None;
        }
        if result.is_err() {
            // A gap or duplicate start: resume from what we have on a fresh connection.
            self.drop_transport(now);
            return;
        }
        for seat in conceded {
            if !self.conceded.contains(&seat) {
                self.conceded.push(seat);
            }
            if self.leaving_after_concede == Some(seat) {
                self.leave();
            }
        }
    }
}

/// Errors after which the room closes the connection and reconnecting cannot help.
/// (`Malformed` is not one: the room also sends it, without closing, for a refused message.
/// `RoomFull` / `InProgress` are only fatal before `Welcome`, because an open-session `EnterSeat`
/// may receive `RoomFull` non-fatally while the client stays connected as a spectator.)
fn is_fatal(code: ErrorCode, welcomed: bool) -> bool {
    matches!(
        code,
        ErrorCode::VersionMismatch
            | ErrorCode::RoomNotFound
            | ErrorCode::BadToken
            | ErrorCode::TooLarge
    ) || (!welcomed && matches!(code, ErrorCode::RoomFull | ErrorCode::InProgress))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use proto::testkit::{FakeRules, FakeSim};
    use proto::{BotKind, RoomConfig, RoomKind, RoomPhase};

    use super::*;
    use crate::testkit::FakeFactory;
    use crate::{Loopback, RoomHost};

    type TestSess = Session<Loopback, FakeSim, FakeFactory>;

    #[test]
    fn empty_blob_frames_never_consume_partial_slots() {
        let mut store = BlobStore::default();
        let bytes = [8, 9, 10];
        let hash = BlobHash::of(&bytes);
        assert!(!store.chunk(hash, 0, &bytes[..1]));
        for n in 0..100 {
            assert!(!store.chunk(BlobHash(n), 0, &[]));
        }
        assert_eq!(store.partial.len(), 1);
        assert!(store.chunk(hash, 1, &bytes[1..]));
        assert_eq!(store.get(hash), Some(bytes.as_slice()));
        assert!(store.partial.is_empty());
    }

    fn make_world() -> (RoomHost<Loopback>, Rc<RefCell<Vec<Loopback>>>) {
        let mut n = 0u8;
        let host = RoomHost::new(
            RoomConfig::new(RoomCode("SESSQ5".into()), RoomKind::Relay),
            Box::new(move || {
                n = n.wrapping_add(1);
                [n; 16]
            }),
        );
        (host, Rc::default())
    }

    fn join_player(pending: &Rc<RefCell<Vec<Loopback>>>, name: &str) -> TestSess {
        let p = Rc::clone(pending);
        Session::new(
            SessionConfig::new(
                RoomCode("SESSQ5".into()),
                name,
                Role::Player,
                7,
                TransportKind::Relay,
            ),
            Box::new(move || {
                let (a, b) = Loopback::pair();
                p.borrow_mut().push(b);
                a
            }),
            FakeFactory {
                rules: FakeRules::default(),
            },
        )
    }

    fn pump_all(
        host: &mut RoomHost<Loopback>,
        pending: &Rc<RefCell<Vec<Loopback>>>,
        clients: &mut [&mut TestSess],
        now: &mut u64,
        n: usize,
    ) {
        for _ in 0..n {
            *now += 16;
            for t in pending.borrow_mut().drain(..) {
                host.accept(t).unwrap();
            }
            host.pump(*now);
            for c in clients.iter_mut() {
                c.pump(*now);
            }
        }
    }

    #[test]
    fn trial_ending_while_paging_distinguishes_a_split_from_a_minority() {
        for majority in [false, true] {
            let (mut host, pending) = make_world();
            let mut now = 0;
            let mut a = join_player(&pending, "Ada");
            let mut b = join_player(&pending, "Bo");
            let mut c = join_player(&pending, "Cy");
            let mut page = join_player(&pending, "Back");
            let mut players = vec![&mut a, &mut b];
            if majority {
                players.push(&mut c);
            }
            players.push(&mut page);
            pump_all(&mut host, &pending, &mut players, &mut now, 4);
            players[0].set_level(vec![1, 2, 3]).unwrap();
            let mut config = proto::MatchConfig::duel();
            config.mode = proto::MatchMode::Live;
            players[0].lobby_op(LobbyOp::SetConfig(config)).unwrap();
            pump_all(&mut host, &pending, &mut players, &mut now, 6);
            for p in &mut players {
                p.lobby_op(LobbyOp::SetReady(true)).unwrap();
            }
            pump_all(&mut host, &pending, &mut players, &mut now, 4);
            players[0].lobby_op(LobbyOp::Start).unwrap();
            pump_all(&mut host, &pending, &mut players, &mut now, 240);
            let back = players.pop().unwrap();
            let token = back.token().cloned().unwrap();
            *back = join_with_token(&pending, "Back", token);
            pump_all(&mut host, &pending, &mut [back], &mut now, 2);
            let received = back.lockstep().unwrap().next_seq();
            assert!(received > 0 && received < back.welcome_log_end());

            let win = proto::Outcome::Win(players[0].lobby().unwrap().seats[0].team);
            let tick = proto::LIVE_HASH_INTERVAL_TICKS;
            // Even with identical hashes a draw and a win disagree.
            for (i, p) in players.iter_mut().enumerate() {
                p.send(&ClientMsg::LiveHash(proto::LiveHash {
                    tick,
                    hash: 17,
                    ended: true,
                    outcome: Some(if i == 1 { proto::Outcome::Draw } else { win }),
                    tally: None,
                }))
                .unwrap();
            }
            pump_all(&mut host, &pending, &mut [back], &mut now, 12);
            players[1].pump(now);
            let events = back.drain_events();
            assert_eq!(back.state(), &SessionState::Ended);
            if majority {
                assert_eq!(host.room().phase(), RoomPhase::Over);
                assert!(events.contains(&SessionEvent::MatchEnded(win)));
                assert!(!events.contains(&SessionEvent::Desync(tick)));
                assert!(
                    players[1]
                        .drain_events()
                        .contains(&SessionEvent::Desync(tick))
                );
                assert!(players[1].lockstep().is_some());
            } else {
                assert_eq!(host.room().phase(), RoomPhase::Desynced { turn: tick });
                assert!(events.contains(&SessionEvent::Reconnected));
                assert_eq!(
                    events
                        .iter()
                        .filter(|e| **e == SessionEvent::Desync(tick))
                        .count(),
                    1
                );
                assert!(
                    !events
                        .iter()
                        .any(|e| matches!(e, SessionEvent::MatchEnded(_)))
                );
                assert!(back.lockstep().is_none());
            }
        }
    }

    #[test]
    fn leaving_for_good_frees_the_lobby_seats_and_a_lost_link_does_not() {
        for for_good in [true, false] {
            let (mut host, pending) = make_world();
            let mut now = 0u64;
            let mut a = join_player(&pending, "Host");
            let mut b = join_player(&pending, "Guest");
            pump_all(&mut host, &pending, &mut [&mut a, &mut b], &mut now, 4);
            // Two people at one keyboard.
            a.lobby_op(LobbyOp::AddLocalSeat).unwrap();
            pump_all(&mut host, &pending, &mut [&mut a, &mut b], &mut now, 4);
            assert_eq!(b.lobby().unwrap().seats.len(), 3);
            if for_good {
                a.leave_for_good();
            } else {
                a.leave();
            }
            pump_all(&mut host, &pending, &mut [&mut a, &mut b], &mut now, 4);
            assert_eq!(a.state(), &SessionState::Ended);
            let left = b.lobby().unwrap().seats.len();
            assert_eq!(left, if for_good { 1 } else { 3 });
            // The role waits for a host who may come back.
            assert_eq!(b.is_admin(), for_good);
        }
    }

    #[test]
    fn session_dynamically_updates_admin_and_bot_ownership_and_concede_and_leave_ends_promptly() {
        let (mut host, pending) = make_world();
        let mut now = 0u64;
        let mut s_host = join_player(&pending, "Host");
        let mut s_guest = join_player(&pending, "Guest");
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );

        s_host.lobby_op(LobbyOp::AddBot(BotKind::Easy)).unwrap();
        s_host.set_level(vec![1, 2, 3]).unwrap();
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );
        s_host.lobby_op(LobbyOp::SetReady(true)).unwrap();
        s_guest.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );
        s_host.lobby_op(LobbyOp::Start).unwrap();
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );

        assert!(matches!(host.room().phase(), RoomPhase::Playing { .. }));
        assert!(s_host.is_admin());
        assert!(s_host.drives_bots());
        assert_eq!(s_host.owned_bots(), vec![(SeatId(2), BotKind::Easy)]);
        assert!(!s_guest.is_admin());
        assert!(!s_guest.drives_bots());
        assert!(s_guest.owned_bots().is_empty());

        // Host forfeits and leaves cleanly in 1 RTT (well under 10 s!).
        let t_leave = now;
        s_host.concede_and_leave(SeatId(0));
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );

        assert_eq!(s_host.state(), &SessionState::Ended);
        assert!(s_host.has_conceded(SeatId(0)));
        assert!(
            now - t_leave < 200,
            "departing host took {} ms",
            now - t_leave
        );

        // Guest dynamically promoted to admin and immediately drives the bot seat.
        assert!(s_guest.is_admin());
        assert!(s_guest.drives_bots());
        assert_eq!(s_guest.owned_bots(), vec![(SeatId(2), BotKind::Easy)]);
        assert_eq!(
            s_guest.lockstep().unwrap().local_seats(),
            &[SeatId(1), SeatId(2)]
        );
        assert!(s_guest.has_conceded(SeatId(0)));
    }

    #[test]
    fn concede_and_leave_bounds_wait_when_room_stops_answering() {
        let (mut host, pending) = make_world();
        let mut now = 0u64;
        let mut s_host = join_player(&pending, "Host");
        let mut s_guest = join_player(&pending, "Guest");
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );
        s_host.set_level(vec![1, 2, 3]).unwrap();
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );
        s_host.lobby_op(LobbyOp::SetReady(true)).unwrap();
        s_guest.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );
        s_host.lobby_op(LobbyOp::Start).unwrap();
        pump_all(
            &mut host,
            &pending,
            &mut [&mut s_host, &mut s_guest],
            &mut now,
            4,
        );

        // Room stops pumping; departing peer must still end at LEAVE_ACK_TIMEOUT_MS, never 10 s.
        let t0 = now;
        s_host.concede_and_leave(SeatId(0));
        while s_host.state() != &SessionState::Ended && now - t0 < 5_000 {
            now += 50;
            s_host.pump(now);
        }
        assert_eq!(s_host.state(), &SessionState::Ended);
        assert!(
            now - t0 <= LEAVE_ACK_TIMEOUT_MS + 100,
            "stalled leave took {} ms",
            now - t0
        );
    }

    fn join_with_token(
        pending: &Rc<RefCell<Vec<Loopback>>>,
        name: &str,
        token: SeatToken,
    ) -> TestSess {
        let p = Rc::clone(pending);
        let mut cfg = SessionConfig::new(
            RoomCode("SESSQ5".into()),
            name,
            Role::Player,
            7,
            TransportKind::Relay,
        );
        cfg.token = Some(token);
        Session::new(
            cfg,
            Box::new(move || {
                let (a, b) = Loopback::pair();
                p.borrow_mut().push(b);
                a
            }),
            FakeFactory {
                rules: FakeRules::default(),
            },
        )
    }

    #[test]
    fn duplicate_tab_same_token_halts_reconnect_storm_cleanly() {
        let (mut host, pending) = make_world();
        let mut now = 0u64;
        let mut tab_a = join_player(&pending, "Aria");
        pump_all(&mut host, &pending, &mut [&mut tab_a], &mut now, 4);
        assert_eq!(tab_a.state(), &SessionState::Lobby);
        let token = tab_a.token().cloned().expect("seat token");

        // Let Tab A stay stably welcomed past STABLE_WELCOME_MS (3 s).
        for _ in 0..25 {
            now += 150;
            host.pump(now);
            tab_a.pump(now);
        }
        assert_eq!(tab_a.state(), &SessionState::Lobby);

        // Tab B opens with the identical `artificers.seat.v1` token (simulating a duplicate tab).
        let mut tab_b = join_with_token(&pending, "Aria", token);
        let t_storm_start = now;
        for _ in 0..200 {
            now += 25;
            for t in pending.borrow_mut().drain(..) {
                host.accept(t).unwrap();
            }
            host.pump(now);
            tab_a.pump(now);
            tab_b.pump(now);
            if matches!(
                tab_a.state(),
                SessionState::Failed(Failure::ReplacedInAnotherTab)
            ) || matches!(
                tab_b.state(),
                SessionState::Failed(Failure::ReplacedInAnotherTab)
            ) {
                break;
            }
        }

        // One tab must halt promptly with `Failure::ReplacedInAnotherTab`, while the other stays
        // cleanly connected in the room (no endless ping-pong).
        let a_replaced = matches!(
            tab_a.state(),
            SessionState::Failed(Failure::ReplacedInAnotherTab)
        );
        let b_replaced = matches!(
            tab_b.state(),
            SessionState::Failed(Failure::ReplacedInAnotherTab)
        );
        assert!(
            a_replaced ^ b_replaced,
            "expected exactly one tab to halt with ReplacedInAnotherTab: a={:?}, b={:?}",
            tab_a.state(),
            tab_b.state()
        );
        assert!(
            now - t_storm_start < 4_000,
            "duplicate-tab storm took too long to halt: {} ms",
            now - t_storm_start
        );

        let (survivor, halted) = if b_replaced {
            (&mut tab_a, &mut tab_b)
        } else {
            (&mut tab_b, &mut tab_a)
        };
        assert_eq!(survivor.state(), &SessionState::Lobby);
        assert!(
            halted
                .drain_events()
                .contains(&SessionEvent::Failed(Failure::ReplacedInAnotherTab))
        );

        // Advance past STABLE_WELCOME_MS: halted tab opens zero new sockets and survivor resets
        // its backoff / rapid-drop counters cleanly.
        let mut connects_after = 0usize;
        for _ in 0..30 {
            now += 150;
            connects_after += pending.borrow().len();
            for t in pending.borrow_mut().drain(..) {
                host.accept(t).unwrap();
            }
            host.pump(now);
            survivor.pump(now);
            halted.pump(now);
        }
        assert_eq!(connects_after, 0, "halted tab must stop reconnecting");
        assert_eq!(survivor.state(), &SessionState::Lobby);
        assert_eq!(survivor.rapid_drops, 0);
        assert_eq!(survivor.attempts, 0);
    }

    #[test]
    fn stable_welcome_resets_rapid_drop_counter_and_backoff() {
        let (mut host, pending) = make_world();
        let mut now = 0u64;
        let mut s = join_player(&pending, "Aria");
        pump_all(&mut host, &pending, &mut [&mut s], &mut now, 4);
        assert_eq!(s.state(), &SessionState::Lobby);

        // 5 drops each separated by >= STABLE_WELCOME_MS must never trip ReplacedInAnotherTab.
        for _ in 0..5 {
            for _ in 0..25 {
                now += 150;
                host.pump(now);
                s.pump(now);
            }
            assert_eq!(s.rapid_drops, 0);
            assert_eq!(s.attempts, 0);
            s.drop_transport(now);
            pump_all(&mut host, &pending, &mut [&mut s], &mut now, 4);
            assert_eq!(s.state(), &SessionState::Lobby);
        }
    }
}

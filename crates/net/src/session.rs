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
    LockstepSim, LogEntry, MatchStart, PROTO_VERSION, Role, RoomCode, SeatId, SeatToken, Seq,
    ServerMsg, Turn, decode_server, encode,
};

use crate::{Transport, TransportEvent};

/// What the session needs from the game: level validation and sim construction. The client
/// implements it with `content` (`resolve` + `Sim::new`); tests with `testkit::FakeSim`.
pub trait MatchFactory<S> {
    /// Decode and validate a level blob (tech §4.4): `true` sends `BlobOk`, `false` `BlobBad`.
    fn check_level(&mut self, hash: BlobHash, bytes: &[u8]) -> bool;
    /// Builds the sim for a logged `Start` from the blobs received so far. An error means this
    /// peer acknowledged a level it cannot use; the session fails (tech §4.4).
    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<S, String>;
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
}

/// P2P: silence on the host link before [`Failure::HostLeft`]; the room's leave grace (tech §4.3,
/// `RoomConfig::leave_grace_ms` default). Between `dead_ms` and this the session shows
/// `Reconnecting` on the same link.
pub const P2P_LEAVE_GRACE_MS: u64 = 10_000;

/// Initial join (before the first `Welcome`): total retry budget for transient transport errors
/// (e.g. cold Machine wake / 502), kept well under the UI's 10 s join timeout.
const INITIAL_JOIN_GIVE_UP_MS: u64 = 4_000;
/// Per-attempt handshake timeout before the first `Welcome`.
const INITIAL_CONNECT_DEAD_MS: u64 = 4_000;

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
        if self.get(hash).is_some() {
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
    cfg: SessionConfig,
    connect: Box<dyn FnMut() -> T>,
    factory: F,
    t: Option<T>,
    /// `Open` seen and `Hello` sent on the current transport.
    hello_sent: bool,
    /// A send on the current transport failed; it is replaced at the next pump.
    send_failed: bool,
    welcomed: bool,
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
    desync: Option<Turn>,
    /// Claim tokens of `LLM Harness Slot` seats (admin only), one per seat.
    claims: Vec<(SeatId, SeatToken)>,
}

impl<T: Transport, S: LockstepSim, F: MatchFactory<S>> Session<T, S, F> {
    /// `connect` makes a new transport to the room; it is called at once and on every
    /// reconnect attempt.
    pub fn new(cfg: SessionConfig, connect: Box<dyn FnMut() -> T>, factory: F) -> Self {
        let token = cfg.token.clone();
        Session {
            cfg,
            connect,
            factory,
            t: None,
            hello_sent: false,
            send_failed: false,
            welcomed: false,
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
            rtt: None,
            lost_at: None,
            quiet: None,
            attempts: 0,
            retry_at: 0,
            fatal: None,
            desync: None,
            claims: Vec::new(),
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
    /// (admin) client: show it so an external `sp join --token` client can take the seat.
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
    pub fn drain_events(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.events)
    }

    // -----------------------------------------------------------------------------------------
    // Commands

    pub fn lobby_op(&mut self, op: LobbyOp) -> Result<(), NotConnected> {
        self.send(&ClientMsg::Lobby(op))
    }

    /// Admin, lobby only: the think allowance of `LLM Harness Slot` seats, seconds (the room
    /// clamps it; the result shows in [`LobbyState::llm_think_s`]).
    pub fn set_llm_think(&mut self, secs: u16) -> Result<(), NotConnected> {
        self.lobby_op(LobbyOp::SetLlmThink(secs))
    }

    pub fn concede(&mut self, seat: SeatId) -> Result<(), NotConnected> {
        self.send(&ClientMsg::Concede(seat))
    }

    pub fn ephemeral(&mut self, bytes: Vec<u8>) -> Result<(), NotConnected> {
        self.send(&ClientMsg::Ephemeral(bytes))
    }

    /// Uploads a blob (a level or skin) in chunks and keeps it locally. Returns its hash.
    pub fn upload_blob(&mut self, bytes: Vec<u8>) -> Result<BlobHash, NotConnected> {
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
        self.blobs.insert(bytes);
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
        if let Some(t) = &mut self.t {
            t.close();
        }
        self.t = None;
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
            self.attempts = 0;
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
        if self.send_failed && self.t.is_some() {
            self.drop_transport(now);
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
            let limit = if p2p {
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
                self.last_ping = Some(now);
                if self.ping_at.is_none() {
                    self.ping_at = Some(now);
                }
                let _ = self.send_at(now, &ClientMsg::Ping);
            }
        }
        self.flush_at(now);
    }

    /// Sends what [`Lockstep`] queued (input batches, turn hashes). Call after playing a frame.
    pub fn flush(&mut self) {
        let now = self.last_sent;
        self.flush_at(now);
    }

    fn flush_at(&mut self, now: u64) {
        if !self.welcomed {
            return;
        }
        let Some(ls) = &mut self.ls else { return };
        let mut out = Vec::new();
        ls.drain_outgoing(&mut out);
        for m in out {
            if self.send_at(now, &m).is_err() {
                break;
            }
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
        if !self.welcomed {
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
        self.connected_at = now;
        self.last_heard = now;
        self.last_sent = now;
        self.last_ping = None;
        self.ping_at = None;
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
        let msg = ClientMsg::Hello {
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
        self.welcomed = false;
        self.hello_sent = false;
        if let Some(code) = self.fatal {
            return self.fail(Failure::Refused(code));
        }
        if self.desync.is_some() || self.state == SessionState::Ended {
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
        let initial = self.conn.is_none();
        let give_up = if initial {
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
        self.state = SessionState::Failed(why.clone());
        self.events.push(SessionEvent::Failed(why));
    }

    fn receive(&mut self, now: u64, msg: ServerMsg) {
        match msg {
            ServerMsg::Welcome {
                conn,
                seat,
                token,
                lobby,
                log_from: _,
            } => {
                let reconnected = self.conn.is_some();
                self.welcomed = true;
                self.conn = Some(conn);
                if token.is_some() {
                    self.token = token;
                }
                self.state = if lobby.started || self.ls.is_some() {
                    SessionState::Playing
                } else {
                    SessionState::Lobby
                };
                self.lost_at = None;
                self.attempts = 0;
                self.last_ping = None;
                self.acked = None;
                self.events.push(if reconnected {
                    SessionEvent::Reconnected
                } else {
                    SessionEvent::Welcome { conn, seat }
                });
                self.set_lobby(lobby);
            }
            ServerMsg::LobbyState(l) => self.set_lobby(l),
            ServerMsg::Blob {
                hash,
                offset,
                bytes,
            } => {
                if self.blobs.chunk(hash, offset, &bytes) {
                    self.events.push(SessionEvent::BlobReady(hash));
                    self.ack_level();
                }
            }
            ServerMsg::Log { seq, entry } => self.log(now, seq, entry),
            ServerMsg::Ephemeral { from, bytes } => {
                self.events.push(SessionEvent::Ephemeral { from, bytes })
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
                self.events.push(SessionEvent::Error(code));
                if is_fatal(code) {
                    self.fatal = Some(code);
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
            }
        }
    }

    fn set_lobby(&mut self, l: LobbyState) {
        let changed = self.lobby.as_ref() != Some(&l);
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
        let op = if ok {
            LobbyOp::BlobOk(level)
        } else {
            LobbyOp::BlobBad(level)
        };
        if self.lobby_op(op).is_ok() {
            self.acked = Some(level);
        }
    }

    fn log(&mut self, now: u64, seq: Seq, entry: LogEntry) {
        let result = match (&mut self.ls, entry) {
            (None, LogEntry::Start(start)) => {
                match self.factory.build(&start, &self.blobs) {
                    Ok(sim) => {
                        let local = match self.cfg.role {
                            Role::Player => self.owned_seats(),
                            Role::Spectator => Vec::new(),
                        };
                        self.ls = Some(Lockstep::new(sim, seq, local));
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
        if result.is_err() {
            // A gap or duplicate start: resume from what we have on a fresh connection.
            self.drop_transport(now);
        }
    }
}

/// Errors after which the room closes the connection and reconnecting cannot help.
/// (`Malformed` is not one: the room also sends it, without closing, for a refused message.)
fn is_fatal(code: ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::VersionMismatch
            | ErrorCode::RoomNotFound
            | ErrorCode::RoomFull
            | ErrorCode::InProgress
            | ErrorCode::BadToken
            | ErrorCode::TooLarge
    )
}

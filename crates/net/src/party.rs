//! [`PartyHost`] and [`PartySession`]: the server-side and client-side drivers of the global
//! persistent party layer (`docs/handoff/hub-spec.md` §4), over any [`Transport`].
//!
//! Both types are pure and poll-based (no async runtime, no wall clock, no Bevy or UI
//! dependencies) and compile identically on native and `wasm32-unknown-unknown`.
//!
//! - [`PartyHost`] wraps a [`PartyCore`] (mirroring [`crate::RoomHost`]) and notifies its owner
//!   when a `Kick` rotates the party code so the relay can re-key its routing table atomically.
//! - [`PartySession`] manages the client's second WebSocket across the Lab, crafting, Practice,
//!   and matches: `Hello` / `Welcome`, keepalive pings, exponential-backoff reconnect, transparent
//!   credential updates on `CodeRotated`, cold revival via [`PartySecret`], and the 5-minute
//!   hidden-tab idle disconnect + silent auto-rejoin on visibility return (hub-spec §4.2).

use proto::{
    ActivityKind, ConnId, MemberId, MemberToken, PARTY_PROTO_VERSION, PartyClientMsg, PartyCode,
    PartyConfig, PartyCore, PartyErrorCode, PartyOut, PartySecret, PartyServerMsg, PartyState,
    Presence, RoomCode, decode_party_server, encode,
};

use crate::{NotConnected, Transport, TransportEvent};

/// Messages read per connection per [`PartyHost::pump`], bounding work per tick.
const READS_PER_PUMP: usize = 128;

/// Maximum simultaneous un-welcomed connections accepted by one [`PartyHost`] (H3).
pub const MAX_UNWELCOMED_CONNS: usize = 16;
/// Default deadline (ms) for an accepted connection to complete `Hello -> Welcome` before
/// [`PartyHost`] closes it (H3).
pub const UNWELCOMED_TIMEOUT_MS: u64 = 10_000;

/// Default hidden-tab idle duration before dropping the party socket (5 minutes; hub-spec §4.2).
pub const DEFAULT_HIDDEN_IDLE_MS: u64 = 5 * 60 * 1_000;
/// Initial join retry budget before the first `Welcome`.
const INITIAL_JOIN_GIVE_UP_MS: u64 = 10_000;
/// Per-attempt handshake timeout before the first `Welcome`.
const INITIAL_CONNECT_DEAD_MS: u64 = 8_000;

// ---------------------------------------------------------------------------------------------
// PartyHost (server / relay / loopback test host)

/// Host-level events emitted by [`PartyHost::pump`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartyHostEvent {
    /// A `Kick` rotated the party code; the host must register `new_code` as primary, keep
    /// `old_code` as a retired alias pointing to this party, and remove `evicted_code` if set.
    CodeRotated {
        old_code: PartyCode,
        new_code: PartyCode,
        evicted_code: Option<PartyCode>,
    },
}

struct HostConn<T> {
    id: ConnId,
    t: T,
    accepted_at: Option<u64>,
    welcomed: bool,
}

/// Serves one [`PartyCore`] over any set of [`Transport`]s (mirrors [`crate::RoomHost`]).
pub struct PartyHost<T> {
    party: PartyCore,
    entropy: Box<dyn FnMut() -> [u8; 16]>,
    conns: Vec<HostConn<T>>,
    next_id: u16,
    unwelcomed_timeout_ms: u64,
    draining: bool,
}

impl<T: Transport> PartyHost<T> {
    pub fn new(cfg: PartyConfig, entropy: Box<dyn FnMut() -> [u8; 16]>) -> PartyHost<T> {
        PartyHost::from_party(PartyCore::new(cfg), entropy)
    }

    pub fn from_party(party: PartyCore, entropy: Box<dyn FnMut() -> [u8; 16]>) -> PartyHost<T> {
        PartyHost {
            party,
            entropy,
            conns: Vec::new(),
            next_id: 1,
            unwelcomed_timeout_ms: UNWELCOMED_TIMEOUT_MS,
            draining: false,
        }
    }

    pub fn set_unwelcomed_timeout_ms(&mut self, ms: u64) {
        self.unwelcomed_timeout_ms = ms;
    }

    pub fn next_watch_offer(&mut self, now: u64) -> Option<proto::WatchOffer> {
        self.party.next_watch_offer(now)
    }
    pub fn watch_result(
        &mut self,
        now: u64,
        offer: &proto::WatchOffer,
        status: u16,
        age: Option<u64>,
    ) {
        let out = self.party.watch_confirmation(now, offer, status, age);
        self.deliver(now, out, &mut Vec::new());
    }
    pub fn party(&self) -> &PartyCore {
        &self.party
    }

    pub fn connections(&self) -> usize {
        self.conns.len()
    }

    pub fn welcomed_connections(&self) -> usize {
        self.conns.iter().filter(|c| c.welcomed).count()
    }

    pub fn draining(&self) -> bool {
        self.draining
    }

    /// Announces `PartyServerMsg::Draining` to every welcomed connection. Idempotent.
    pub fn set_draining(&mut self, now: u64) -> Vec<PartyHostEvent> {
        if self.draining {
            return Vec::new();
        }
        self.draining = true;
        let outs = self
            .conns
            .iter()
            .filter(|c| c.welcomed)
            .map(|c| PartyOut::Send(c.id, PartyServerMsg::Draining))
            .collect();
        let mut events = Vec::new();
        self.deliver(now, outs, &mut events);
        events
    }

    /// Closes every connection immediately (after handoff or duplicate revival shutdown).
    pub fn close_all(&mut self) {
        for c in &mut self.conns {
            c.t.close();
        }
        self.conns.clear();
    }

    /// Adopts a new transport connection. At [`MAX_UNWELCOMED_CONNS`] pending un-welcomed
    /// connections, evicts and closes the **oldest** un-welcomed connection before accepting the
    /// incoming one so squatters cannot hold all pending slots and block real members (H3/R1).
    /// Wraps and recycles unused [`ConnId`]s cleanly across `u16` wraparound (L4).
    pub fn accept(&mut self, transport: T) -> Option<ConnId> {
        let unwelcomed = self.conns.iter().filter(|c| !c.welcomed).count();
        if unwelcomed >= MAX_UNWELCOMED_CONNS
            && let Some(idx) = self.conns.iter().position(|c| !c.welcomed)
        {
            let mut oldest = self.conns.remove(idx);
            oldest.t.close();
        }
        let id = self.next_unused_conn_id()?;
        self.conns.push(HostConn {
            id,
            t: transport,
            accepted_at: None,
            welcomed: false,
        });
        Some(id)
    }

    fn next_unused_conn_id(&mut self) -> Option<ConnId> {
        let mut candidate = self.next_id;
        for _ in 0..u16::MAX {
            if candidate == 0 {
                candidate = 1;
            }
            let id = ConnId(candidate);
            candidate = candidate.wrapping_add(1);
            if candidate == 0 {
                candidate = 1;
            }
            if !self.conns.iter().any(|c| c.id == id) {
                self.next_id = candidate;
                return Some(id);
            }
        }
        None
    }

    /// Reads inbound frames, enforces the un-welcomed handshake deadline (H3), feeds
    /// [`PartyCore`], ticks grace timers, and delivers outputs.
    pub fn pump(&mut self, now: u64) -> Vec<PartyHostEvent> {
        let mut outs = Vec::new();
        let mut closed = Vec::new();
        for c in &mut self.conns {
            c.accepted_at.get_or_insert(now);
            for _ in 0..READS_PER_PUMP {
                match c.t.poll() {
                    None => break,
                    Some(TransportEvent::Open) => {}
                    Some(TransportEvent::Message(bytes)) => {
                        outs.extend(self.party.handle_bytes(now, c.id, &bytes, (self.entropy)()));
                    }
                    Some(TransportEvent::Closed(_)) => {
                        closed.push(c.id);
                        break;
                    }
                }
            }
        }
        for id in closed {
            self.conns.retain(|c| c.id != id);
            outs.extend(self.party.closed(now, id));
        }
        outs.extend(self.party.tick(now));
        let mut events = Vec::new();
        self.deliver(now, outs, &mut events);

        // H3: Close any connection that has still not completed Welcome past the handshake timeout.
        let mut timed_out = Vec::new();
        for c in &self.conns {
            if !c.welcomed
                && c.accepted_at
                    .is_some_and(|t| now.saturating_sub(t) >= self.unwelcomed_timeout_ms)
            {
                timed_out.push(c.id);
            }
        }
        for id in timed_out {
            if let Some(i) = self.conns.iter().position(|c| c.id == id) {
                let mut conn = self.conns.remove(i);
                conn.t.close();
            }
        }
        events
    }

    fn deliver(&mut self, now: u64, outs: Vec<PartyOut>, events: &mut Vec<PartyHostEvent>) {
        let mut failed = Vec::new();
        for o in outs {
            match o {
                PartyOut::Send(to, msg) => {
                    let welcome = matches!(msg, PartyServerMsg::Welcome { .. });
                    if let Some(c) = self.conns.iter_mut().find(|c| c.id == to) {
                        if welcome {
                            c.welcomed = true;
                        }
                        let mut ok = c.t.send(&encode(&msg)).is_ok();
                        if ok && welcome && self.draining {
                            ok = c.t.send(&encode(&PartyServerMsg::Draining)).is_ok();
                        }
                        if !ok {
                            failed.push(to);
                        }
                    }
                }
                PartyOut::Close(to) => {
                    if let Some(i) = self.conns.iter().position(|c| c.id == to) {
                        let mut c = self.conns.remove(i);
                        c.t.close();
                    }
                }
                PartyOut::CodeRotated {
                    old_code,
                    new_code,
                    evicted_code,
                } => {
                    events.push(PartyHostEvent::CodeRotated {
                        old_code,
                        new_code,
                        evicted_code,
                    });
                }
            }
        }
        failed.sort();
        failed.dedup();
        for id in failed {
            if let Some(i) = self.conns.iter().position(|c| c.id == id) {
                let mut c = self.conns.remove(i);
                c.t.close();
                let more = self.party.closed(now, id);
                self.deliver(now, more, events);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// PartySession (client side over the second WebSocket)

/// Credentials persisted in device-local storage for silent auto-rejoin and cold revival
/// (hub-spec §4.1, §4.5). Never placed in profile files or share bundles.
///
/// `token` and `secret` redact themselves in `Debug`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyCredentials {
    pub code: PartyCode,
    pub token: MemberToken,
    pub secret: PartySecret,
}

/// Configuration for a [`PartySession`].
#[derive(Clone, Debug)]
pub struct PartySessionConfig {
    pub code: PartyCode,
    pub name: String,
    /// Stored member token (reclaims slot on reconnect).
    pub token: Option<MemberToken>,
    /// Stored party secret (revives an expired party or returns to a revived party).
    pub secret: Option<PartySecret>,
    /// Ping interval (ms). Must stay well below `PARTY_LEAVE_GRACE_MS` (10 s).
    pub ping_ms: u64,
    /// Silence before treating the current socket as dead and reconnecting (ms).
    pub dead_ms: u64,
    /// Exponential backoff delays before reconnect attempts (ms); the last entry repeats.
    pub backoff_ms: Vec<u64>,
    /// Total reconnect window before giving up (ms).
    pub give_up_ms: u64,
    /// Hidden-tab idle disconnect timeout (default 5 minutes; configurable for fast tests).
    pub hidden_idle_ms: u64,
}

impl PartySessionConfig {
    pub fn new(code: PartyCode, name: &str) -> PartySessionConfig {
        PartySessionConfig {
            code,
            name: name.into(),
            token: None,
            secret: None,
            ping_ms: 2_000,
            dead_ms: 8_000,
            backoff_ms: vec![0, 250, 500, 1_000, 2_000, 5_000],
            give_up_ms: 130_000,
            hidden_idle_ms: DEFAULT_HIDDEN_IDLE_MS,
        }
    }

    pub fn with_credentials(creds: PartyCredentials, name: &str) -> PartySessionConfig {
        PartySessionConfig {
            code: creds.code,
            name: name.into(),
            token: Some(creds.token),
            secret: Some(creds.secret),
            ..PartySessionConfig::new(PartyCode(String::new()), name)
        }
    }
}

/// Minimum duration (ms) a connection must stay welcomed before reconnect backoff and rapid-drop
/// counters reset (prevents duplicate-tab `reclaim_member` reconnect storms).
const STABLE_WELCOME_MS: u64 = 3_000;
/// Number of rapid post-welcome drops (`< STABLE_WELCOME_MS`, non-draining) before treating the
/// session as superseded by another tab and stopping auto-reconnect.
const MAX_RAPID_WELCOME_DROPS: u8 = 3;

/// Why a [`PartySession`] stopped permanently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartyFailure {
    /// Refused by the party or relay (`VersionMismatch`, `PartyNotFound`, `PartyFull`,
    /// `PartyClosed`, `BadToken`, `BadRevivalProof`).
    Refused(PartyErrorCode),
    /// Repeatedly closed immediately after `Welcome` (duplicate tab presenting the same
    /// `MemberToken`); stops reconnecting so tabs never fight in a storm.
    ReplacedByAnotherTab,
    /// Could not reconnect within `give_up_ms`.
    GaveUp,
}

/// Lifecycle state of a [`PartySession`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartySessionState {
    /// Initial handshake before the first `Welcome`.
    Connecting,
    /// Welcomed and live.
    Connected,
    /// Reconnecting with exponential backoff (carries `token` + `secret`).
    Reconnecting,
    /// Tab was hidden past `hidden_idle_ms`; socket dropped cleanly until [`PartySession::on_visible`].
    IdleHidden,
    /// Voluntarily left via [`PartySession::leave`].
    Left,
    /// Kicked by the leader (terminal; credentials cleared).
    Kicked,
    /// Terminal failure.
    Failed(PartyFailure),
}

/// Events surfaced to the caller / UI layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartyEvent {
    WatchProof {
        room: RoomCode,
        nonce: [u8; 16],
        member: MemberId,
        name: String,
        mac: proto::WatchMac,
    },
    Welcome {
        member_id: MemberId,
        state: PartyState,
    },
    State(PartyState),
    ActivityResolved {
        kind: ActivityKind,
        room: RoomCode,
        accepted: bool,
    },
    /// Party code and secret rotated after a `Kick`. Read updated credentials via
    /// [`PartySession::credentials`].
    CodeRotated {
        code: PartyCode,
    },
    /// Socket was intentionally dropped after `hidden_idle_ms` with the tab hidden.
    IdleDisconnected,
    Reconnecting,
    Reconnected,
    Draining,
    Kicked,
    Error(PartyErrorCode),
    Failed(PartyFailure),
}

/// Client side of the global persistent party socket (hub-spec §4).
pub struct PartySession<T> {
    cfg: PartySessionConfig,
    /// Opens a fresh transport to the current [`PartyCode`] (called on connect, reconnect,
    /// silent auto-rejoin after idle hidden, and after `CodeRotated`).
    connect: Box<dyn FnMut(&PartyCode) -> T>,
    t: Option<T>,
    code: PartyCode,
    name: String,
    token: Option<MemberToken>,
    secret: Option<PartySecret>,
    conn: Option<ConnId>,
    member_id: Option<MemberId>,
    party: Option<PartyState>,
    state: PartySessionState,
    hello_sent: bool,
    send_failed: bool,
    welcomed: bool,
    welcomed_at: Option<u64>,
    rapid_welcome_drops: u8,
    ever_welcomed: bool,
    draining: bool,
    connected_at: u64,
    last_heard: u64,
    last_sent: u64,
    last_ping: Option<u64>,
    ping_at: Option<u64>,
    rtt: Option<u64>,
    lost_at: Option<u64>,
    attempts: usize,
    retry_at: u64,
    hidden_since: Option<u64>,
    fatal: Option<PartyErrorCode>,
    events: Vec<PartyEvent>,
}

impl<T: Transport> PartySession<T> {
    /// Creates a new party session and starts connecting on the first [`PartySession::pump`].
    pub fn new(
        cfg: PartySessionConfig,
        connect: Box<dyn FnMut(&PartyCode) -> T>,
    ) -> PartySession<T> {
        let code = cfg.code.clone();
        let name = cfg.name.clone();
        let token = cfg.token.clone();
        let secret = cfg.secret.clone();
        PartySession {
            cfg,
            connect,
            t: None,
            code,
            name,
            token,
            secret,
            conn: None,
            member_id: None,
            party: None,
            state: PartySessionState::Connecting,
            hello_sent: false,
            send_failed: false,
            welcomed: false,
            welcomed_at: None,
            rapid_welcome_drops: 0,
            ever_welcomed: false,
            draining: false,
            connected_at: 0,
            last_heard: 0,
            last_sent: 0,
            last_ping: None,
            ping_at: None,
            rtt: None,
            lost_at: None,
            attempts: 0,
            retry_at: 0,
            hidden_since: None,
            fatal: None,
            events: Vec::new(),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Getters

    pub fn state(&self) -> &PartySessionState {
        &self.state
    }

    pub fn code(&self) -> &PartyCode {
        &self.code
    }

    pub fn party(&self) -> Option<&PartyState> {
        self.party.as_ref()
    }

    pub fn member_id(&self) -> Option<MemberId> {
        self.member_id
    }

    pub fn token(&self) -> Option<&MemberToken> {
        self.token.as_ref()
    }

    pub fn secret(&self) -> Option<&PartySecret> {
        self.secret.as_ref()
    }

    /// Current credentials for device-local storage (updated automatically on `Welcome` and
    /// `CodeRotated`; cleared on `Kicked` or `leave`).
    pub fn credentials(&self) -> Option<PartyCredentials> {
        Some(PartyCredentials {
            code: self.code.clone(),
            token: self.token.clone()?,
            secret: self.secret.clone()?,
        })
    }

    pub fn is_leader(&self) -> bool {
        matches!(
            (self.member_id, &self.party),
            (Some(id), Some(p)) if p.leader == id
        )
    }

    pub fn draining(&self) -> bool {
        self.draining
    }

    pub fn rtt(&self) -> Option<u64> {
        self.rtt
    }

    pub fn drain_events(&mut self) -> Vec<PartyEvent> {
        std::mem::take(&mut self.events)
    }

    // -----------------------------------------------------------------------------------------
    // Commands

    pub fn set_name(&mut self, name: String) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::SetName(name.clone()))?;
        self.name = name;
        Ok(())
    }

    pub fn set_presence(&mut self, presence: Presence) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::SetPresence(presence))
    }

    pub fn announce_activity(
        &mut self,
        kind: ActivityKind,
        room: RoomCode,
        replacing: Option<RoomCode>,
    ) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::AnnounceActivity {
            kind,
            room,
            replacing,
        })
    }

    pub fn clear_activity(
        &mut self,
        kind: ActivityKind,
        room: RoomCode,
    ) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::ClearActivity { kind, room })
    }

    pub fn offer_watch(
        &mut self,
        room: RoomCode,
        ticket: proto::WatchTicket,
    ) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::OfferWatch { room, ticket })
    }
    pub fn sign_watch(&mut self, room: RoomCode, nonce: [u8; 16]) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::SignWatch { room, nonce })
    }
    pub fn kick(&mut self, member: MemberId) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::Kick(member))
    }

    pub fn set_open(&mut self, open: bool) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::SetOpen(open))
    }

    pub fn set_members_can_launch(&mut self, allow: bool) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::SetMembersCanLaunch(allow))
    }

    pub fn transfer_leader(&mut self, member: MemberId) -> Result<(), NotConnected> {
        self.send(&PartyClientMsg::TransferLeader(member))
    }

    /// Voluntarily leaves the party: sends `Leave` if connected, closes the transport, clears
    /// stored credentials, and enters [`PartySessionState::Left`].
    pub fn leave(&mut self) {
        if self.welcomed
            && let Some(t) = &mut self.t
        {
            let _ = t.send(&encode(&PartyClientMsg::Leave));
        }
        if let Some(mut t) = self.t.take() {
            t.close();
        }
        self.welcomed = false;
        self.welcomed_at = None;
        self.rapid_welcome_drops = 0;
        self.hello_sent = false;
        self.hidden_since = None;
        self.token = None;
        self.secret = None;
        self.state = PartySessionState::Left;
    }

    // -----------------------------------------------------------------------------------------
    // Visibility lifecycle (5-min hidden-tab idle disconnect + silent auto-rejoin)

    /// Call when the browser tab becomes hidden (`visibilitychange -> hidden`).
    /// After `cfg.hidden_idle_ms` (default 5 min), [`PartySession::pump`] closes the socket cleanly
    /// and enters [`PartySessionState::IdleHidden`].
    pub fn on_hidden(&mut self, now: u64) {
        if self.is_final() {
            return;
        }
        self.hidden_since.get_or_insert(now);
    }

    /// Call when the browser tab becomes visible again (`visibilitychange -> visible`).
    ///
    /// - From [`PartySessionState::IdleHidden`]: silently opens a fresh socket immediately with
    ///   stored `(token, secret)`, reclaiming the slot or reviving an expired party.
    /// - From [`PartySessionState::Reconnecting`]: resets backoff and retries immediately.
    /// - From [`PartySessionState::Connected`]: sends an immediate keepalive ping.
    pub fn on_visible(&mut self, now: u64) {
        self.hidden_since = None;
        if self.is_final() {
            return;
        }
        match self.state {
            PartySessionState::IdleHidden => {
                self.attempts = 0;
                self.rapid_welcome_drops = 0;
                self.lost_at = Some(now);
                self.retry_at = now;
                self.state = PartySessionState::Reconnecting;
                self.open(now);
            }
            PartySessionState::Reconnecting => {
                if self
                    .lost_at
                    .is_some_and(|t| now.saturating_sub(t) >= self.cfg.give_up_ms)
                {
                    self.fail(PartyFailure::GaveUp);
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
            }
            PartySessionState::Connected => {
                self.attempts = 0;
                self.last_ping = None;
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------------------------
    // Pump loop

    /// Drives the party transport: hidden-tab idle timer, incoming messages, liveness pings, and
    /// exponential-backoff reconnects.
    pub fn pump(&mut self, now: u64) {
        if self.is_final() {
            return;
        }
        // Hidden-tab idle disconnect (hub-spec §4.2: drop after ~5 min hidden so Fly scales to 0).
        if let Some(since) = self.hidden_since
            && self.state != PartySessionState::IdleHidden
            && now.saturating_sub(since) >= self.cfg.hidden_idle_ms
        {
            if let Some(mut t) = self.t.take() {
                t.close();
            }
            self.welcomed = false;
            self.welcomed_at = None;
            self.hello_sent = false;
            self.send_failed = false;
            self.lost_at = None;
            self.state = PartySessionState::IdleHidden;
            self.events.push(PartyEvent::IdleDisconnected);
            return;
        }
        if self.state == PartySessionState::IdleHidden {
            return;
        }

        if self.t.is_none() && now >= self.retry_at {
            self.open(now);
        }

        for _ in 0..1024 {
            let Some(t) = &mut self.t else { break };
            match t.poll() {
                None => break,
                Some(TransportEvent::Open) => self.hello(now),
                Some(TransportEvent::Message(bytes)) => {
                    self.last_heard = now;
                    match decode_party_server(&bytes) {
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

        if self.is_final() || self.state == PartySessionState::IdleHidden {
            return;
        }
        if self.send_failed && self.t.is_some() {
            self.drop_transport(now);
        }
        if self.t.is_some() {
            if self.welcomed
                && self
                    .welcomed_at
                    .is_some_and(|at| now.saturating_sub(at) >= STABLE_WELCOME_MS)
            {
                self.attempts = 0;
                self.lost_at = None;
                self.rapid_welcome_drops = 0;
            }
            let since = if self.welcomed {
                self.last_heard
            } else {
                self.connected_at
            };
            let silent = now.saturating_sub(since);
            let limit = if !self.ever_welcomed {
                self.cfg.dead_ms.min(INITIAL_CONNECT_DEAD_MS)
            } else {
                self.cfg.dead_ms
            };
            if silent >= limit {
                self.drop_transport(now);
                return;
            }
            if self.welcomed
                && self
                    .last_ping
                    .is_none_or(|at| now.saturating_sub(at) >= self.cfg.ping_ms)
            {
                self.last_ping = Some(now);
                if self.ping_at.is_none() {
                    self.ping_at = Some(now);
                }
                let _ = self.send_at(now, &PartyClientMsg::Ping);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Internals

    fn is_final(&self) -> bool {
        matches!(
            self.state,
            PartySessionState::Left | PartySessionState::Kicked | PartySessionState::Failed(_)
        )
    }

    fn send(&mut self, msg: &PartyClientMsg) -> Result<(), NotConnected> {
        let now = self.last_sent;
        self.send_at(now, msg)
    }

    fn send_at(&mut self, now: u64, msg: &PartyClientMsg) -> Result<(), NotConnected> {
        if !self.welcomed {
            return Err(NotConnected);
        }
        let Some(t) = &mut self.t else {
            return Err(NotConnected);
        };
        if t.send(&encode(msg)).is_err() {
            self.send_failed = true;
            return Err(NotConnected);
        }
        self.last_sent = self.last_sent.max(now);
        Ok(())
    }

    fn open(&mut self, now: u64) {
        self.t = Some((self.connect)(&self.code));
        self.hello_sent = false;
        self.send_failed = false;
        self.welcomed = false;
        self.welcomed_at = None;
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
        let msg = PartyClientMsg::Hello {
            proto: PARTY_PROTO_VERSION,
            code: self.code.clone(),
            token: self.token.clone(),
            secret: self.secret.clone(),
            name: self.name.clone(),
        };
        if let Some(t) = &mut self.t
            && t.send(&encode(&msg)).is_err()
        {
            self.send_failed = true;
            return;
        }
        self.last_sent = now;
    }

    fn receive(&mut self, now: u64, msg: PartyServerMsg) {
        match msg {
            PartyServerMsg::Welcome {
                conn,
                member_id,
                token,
                secret,
                state,
            } => {
                let reconnected = self.ever_welcomed;
                let code_changed = self.code != state.code;
                self.conn = Some(conn);
                self.member_id = Some(member_id);
                self.token = Some(token);
                self.secret = Some(secret);
                self.code = state.code.clone();
                self.party = Some(state.clone());
                self.welcomed = true;
                self.welcomed_at = Some(now);
                self.ever_welcomed = true;
                self.draining = false;
                self.state = PartySessionState::Connected;
                if code_changed {
                    self.events.push(PartyEvent::CodeRotated {
                        code: state.code.clone(),
                    });
                }
                if reconnected {
                    self.events.push(PartyEvent::Reconnected);
                }
                self.events.push(PartyEvent::Welcome { member_id, state });
            }
            PartyServerMsg::State(state) => {
                self.code = state.code.clone();
                self.party = Some(state.clone());
                self.events.push(PartyEvent::State(state));
            }
            PartyServerMsg::ActivityResolved {
                kind,
                room,
                accepted,
            } => {
                self.events.push(PartyEvent::ActivityResolved {
                    kind,
                    room,
                    accepted,
                });
            }
            PartyServerMsg::CodeRotated { code, secret } => {
                self.code = code.clone();
                self.secret = Some(secret);
                if let Some(p) = &mut self.party {
                    p.code = code.clone();
                    // Even a poll split before the new State must not reuse
                    // an old room for the newly rotated invitation.
                    p.lab = None;
                    p.practice = None;
                }
                self.events.push(PartyEvent::CodeRotated { code });
            }
            PartyServerMsg::Kicked => {
                if let Some(mut t) = self.t.take() {
                    t.close();
                }
                self.welcomed = false;
                self.welcomed_at = None;
                self.rapid_welcome_drops = 0;
                self.hello_sent = false;
                self.token = None;
                self.secret = None;
                self.state = PartySessionState::Kicked;
                self.events.push(PartyEvent::Kicked);
            }
            PartyServerMsg::Draining => {
                self.draining = true;
                self.events.push(PartyEvent::Draining);
            }
            PartyServerMsg::Error { code } => {
                self.events.push(PartyEvent::Error(code));
                if is_fatal_error(code) {
                    self.fatal = Some(code);
                }
            }
            PartyServerMsg::WatchProof {
                room,
                nonce,
                member,
                name,
                mac,
            } => self.events.push(PartyEvent::WatchProof {
                room,
                nonce,
                member,
                name,
                mac,
            }),
            PartyServerMsg::Pong => {
                if let Some(at) = self.ping_at.take() {
                    self.rtt = Some(now.saturating_sub(at));
                }
            }
        }
    }

    fn drop_transport(&mut self, now: u64) {
        if let Some(mut t) = self.t.take() {
            t.close();
        }
        self.lost(now);
    }

    fn lost(&mut self, now: u64) {
        if self.welcomed
            && self
                .welcomed_at
                .is_some_and(|at| now.saturating_sub(at) >= STABLE_WELCOME_MS)
        {
            self.attempts = 0;
            self.lost_at = None;
            self.rapid_welcome_drops = 0;
        }
        let short_lived_welcome = self.welcomed
            && !self.draining
            && self
                .welcomed_at
                .is_some_and(|at| now.saturating_sub(at) < STABLE_WELCOME_MS);
        self.welcomed = false;
        self.welcomed_at = None;
        self.hello_sent = false;
        self.draining = false;
        if self.is_final() || self.state == PartySessionState::IdleHidden {
            return;
        }
        if let Some(code) = self.fatal {
            return self.fail(PartyFailure::Refused(code));
        }
        if short_lived_welcome {
            self.rapid_welcome_drops = self.rapid_welcome_drops.saturating_add(1);
            if self.rapid_welcome_drops >= MAX_RAPID_WELCOME_DROPS {
                return self.fail(PartyFailure::ReplacedByAnotherTab);
            }
        }
        let initial = !self.ever_welcomed;
        let give_up = if initial {
            self.cfg.give_up_ms.min(INITIAL_JOIN_GIVE_UP_MS)
        } else {
            self.cfg.give_up_ms
        };
        let lost_at = *self.lost_at.get_or_insert(now);
        if now.saturating_sub(lost_at) >= give_up {
            return self.fail(PartyFailure::GaveUp);
        }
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
            .or_else(|| self.cfg.backoff_ms.last())
            .copied()
            .unwrap_or(1_000);
        self.attempts += 1;
        self.retry_at = now.saturating_add(delay);
        if !initial && self.state != PartySessionState::Reconnecting {
            self.state = PartySessionState::Reconnecting;
            self.events.push(PartyEvent::Reconnecting);
        }
    }

    fn fail(&mut self, reason: PartyFailure) {
        if let Some(mut t) = self.t.take() {
            t.close();
        }
        self.state = PartySessionState::Failed(reason.clone());
        self.events.push(PartyEvent::Failed(reason));
    }
}

fn is_fatal_error(code: PartyErrorCode) -> bool {
    matches!(
        code,
        PartyErrorCode::VersionMismatch
            | PartyErrorCode::PartyNotFound
            | PartyErrorCode::PartyFull
            | PartyErrorCode::PartyClosed
            | PartyErrorCode::BadToken
            | PartyErrorCode::BadRevivalProof
    )
}

// ---------------------------------------------------------------------------------------------
// Unit tests over Loopback

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::Loopback;

    fn entropy_gen(start: u8) -> Box<dyn FnMut() -> [u8; 16]> {
        let mut n = start;
        Box::new(move || {
            n = n.wrapping_add(1);
            let mut b = [0u8; 16];
            for (i, slot) in b.iter_mut().enumerate() {
                *slot = n.wrapping_mul(17).wrapping_add(i as u8);
            }
            b
        })
    }

    #[test]
    fn hidden_tab_idle_disconnect_and_silent_auto_rejoin() {
        let secret = PartySecret([7u8; 16]);
        let cfg = PartyConfig::from_secret(secret);
        let code = cfg.code.clone();
        let host = Rc::new(RefCell::new(PartyHost::<Loopback>::new(
            cfg,
            entropy_gen(1),
        )));

        let h1 = Rc::clone(&host);
        let mut s_cfg = PartySessionConfig::new(code.clone(), "Ada");
        s_cfg.hidden_idle_ms = 500;
        let mut alice = PartySession::new(
            s_cfg,
            Box::new(move |_c| {
                let (client, server) = Loopback::pair();
                h1.borrow_mut().accept(server);
                client
            }),
        );

        let h2 = Rc::clone(&host);
        let mut bob = PartySession::new(
            PartySessionConfig::new(code, "Bo"),
            Box::new(move |_c| {
                let (client, server) = Loopback::pair();
                h2.borrow_mut().accept(server);
                client
            }),
        );

        // Connect both.
        for t in (0..=50).step_by(10) {
            alice.pump(t);
            bob.pump(t);
            host.borrow_mut().pump(t);
        }
        assert_eq!(alice.state(), &PartySessionState::Connected);
        assert_eq!(bob.state(), &PartySessionState::Connected);
        let orig_token = alice.token().cloned().unwrap();
        let orig_id = alice.member_id().unwrap();

        // Hide Alice's tab at t=100; before 500 ms elapsed she stays connected.
        alice.on_hidden(100);
        alice.pump(599);
        host.borrow_mut().pump(599);
        assert_eq!(alice.state(), &PartySessionState::Connected);

        // At t=600 (500 ms elapsed) Alice drops cleanly to IdleHidden; Bob sees Alice as Away.
        alice.pump(600);
        host.borrow_mut().pump(600);
        bob.pump(600);
        assert_eq!(alice.state(), &PartySessionState::IdleHidden);
        assert!(alice.drain_events().contains(&PartyEvent::IdleDisconnected));
        let alice_view = bob
            .party()
            .unwrap()
            .members
            .iter()
            .find(|m| m.id == orig_id)
            .unwrap();
        assert!(!alice_view.online);
        assert_eq!(alice_view.presence, Presence::Away);

        // While hidden for 20 s, Alice stays IdleHidden without reconnecting.
        alice.pump(20_000);
        assert_eq!(alice.state(), &PartySessionState::IdleHidden);

        // Tab becomes visible again: Alice silently rejoins with her original token & slot!
        alice.on_visible(20_100);
        for t in (20_100..=20_200).step_by(20) {
            alice.pump(t);
            host.borrow_mut().pump(t);
            bob.pump(t);
        }
        assert_eq!(alice.state(), &PartySessionState::Connected);
        assert_eq!(alice.member_id(), Some(orig_id));
        assert_eq!(alice.token(), Some(&orig_token));
        let evs = alice.drain_events();
        assert!(evs.contains(&PartyEvent::Reconnected));
    }

    #[test]
    fn kick_updates_remaining_member_code_for_future_reconnects() {
        let secret = PartySecret([9u8; 16]);
        let cfg = PartyConfig::from_secret(secret);
        let initial_code = cfg.code.clone();
        let host = Rc::new(RefCell::new(PartyHost::<Loopback>::new(
            cfg,
            entropy_gen(5),
        )));
        let last_dialed = Rc::new(RefCell::new(PartyCode(String::new())));

        let make = |name: &str, h: Rc<RefCell<PartyHost<Loopback>>>, d: Rc<RefCell<PartyCode>>| {
            PartySession::new(
                PartySessionConfig::new(initial_code.clone(), name),
                Box::new(move |c| {
                    *d.borrow_mut() = c.clone();
                    let (client, server) = Loopback::pair();
                    h.borrow_mut().accept(server);
                    client
                }),
            )
        };
        let mut leader = make("Leader", Rc::clone(&host), Rc::clone(&last_dialed));
        let mut target = make(
            "Target",
            Rc::clone(&host),
            Rc::new(RefCell::new(PartyCode(String::new()))),
        );
        let friend_dialed = Rc::new(RefCell::new(PartyCode(String::new())));
        let mut friend = make("Friend", Rc::clone(&host), Rc::clone(&friend_dialed));

        for t in (0..=60).step_by(10) {
            leader.pump(t);
            target.pump(t);
            friend.pump(t);
            host.borrow_mut().pump(t);
        }
        let target_id = target.member_id().unwrap();
        leader.kick(target_id).unwrap();

        let mut host_events = Vec::new();
        for t in (70..=120).step_by(10) {
            host_events.extend(host.borrow_mut().pump(t));
            leader.pump(t);
            target.pump(t);
            friend.pump(t);
        }
        assert_eq!(target.state(), &PartySessionState::Kicked);
        assert!(target.credentials().is_none());

        let new_code = host.borrow().party().code().clone();
        assert_ne!(new_code, initial_code);
        assert!(host_events.contains(&PartyHostEvent::CodeRotated {
            old_code: initial_code,
            new_code: new_code.clone(),
            evicted_code: None,
        }));
        assert_eq!(friend.code(), &new_code);
        assert!(friend.drain_events().contains(&PartyEvent::CodeRotated {
            code: new_code.clone()
        }));

        // Friend drops due to hidden idle and silently rejoins -> dials the NEW rotated code!
        friend.on_hidden(200);
        friend.pump(200 + DEFAULT_HIDDEN_IDLE_MS);
        assert_eq!(friend.state(), &PartySessionState::IdleHidden);
        friend.on_visible(200 + DEFAULT_HIDDEN_IDLE_MS + 10);
        for t in (200 + DEFAULT_HIDDEN_IDLE_MS + 10..=200 + DEFAULT_HIDDEN_IDLE_MS + 60).step_by(10)
        {
            friend.pump(t);
            host.borrow_mut().pump(t);
        }
        assert_eq!(*friend_dialed.borrow(), new_code);
        assert_eq!(friend.state(), &PartySessionState::Connected);
    }

    #[test]
    fn unwelcomed_connections_timeout_at_10s_cap_at_16_and_conn_id_wraps() {
        let cfg = PartyConfig::from_secret(PartySecret([11u8; 16]));
        let mut host = PartyHost::<Loopback>::new(cfg, entropy_gen(1));

        // H3 + R1: Accept 16 silent un-welcomed connections; the 17th evicts/closes the OLDEST
        // un-welcomed connection and is accepted so squatters cannot block real members!
        let mut clients = Vec::new();
        for _ in 0..MAX_UNWELCOMED_CONNS {
            let (c, s) = Loopback::pair();
            assert!(host.accept(s).is_some());
            clients.push(c);
        }
        let (mut seventeenth_c, seventeenth_s) = Loopback::pair();
        assert!(host.accept(seventeenth_s).is_some());
        // Oldest un-welcomed client (clients[0]) receives Closed immediately; 17th stays open!
        let mut oldest_closed = false;
        while let Some(ev) = clients[0].poll() {
            if matches!(ev, TransportEvent::Closed(_)) {
                oldest_closed = true;
            }
        }
        assert!(oldest_closed);
        assert!(!matches!(
            seventeenth_c.poll(),
            Some(TransportEvent::Closed(_))
        ));
        assert_eq!(host.connections(), MAX_UNWELCOMED_CONNS);

        // Stamp accepted_at at t=100; at t=10_099 still open; at t=10_100 all 16 time out & close!
        host.pump(100);
        host.pump(10_099);
        assert_eq!(host.connections(), MAX_UNWELCOMED_CONNS);
        host.pump(10_100);
        assert_eq!(host.connections(), 0);

        // L4: Force next_id to u16::MAX and verify wraparound assigns u16::MAX then 1 (skipping 0).
        host.next_id = u16::MAX;
        let (_c1, s1) = Loopback::pair();
        let (_c2, s2) = Loopback::pair();
        assert_eq!(host.accept(s1), Some(ConnId(u16::MAX)));
        assert_eq!(host.accept(s2), Some(ConnId(1)));
    }
}

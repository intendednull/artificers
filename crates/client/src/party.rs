//! Client integration for the global persistent party layer (`Party-2`, `docs/handoff/hub-spec.md` §4).
//!
//! - Drives [`net::PartySession`] on a second WebSocket (`/ws/party?party=<code>`) via
//!   `POST /api/parties`, independent of room/match WebSockets.
//! - Parses and immediately scrubs party invite links (`#p=<code>`, `?party=<code>`) via
//!   `history.replaceState` using an absolute same-origin URL, defensively stripping any stray
//!   `secret` parameter without ever accepting it from a link.
//! - Persists reconnect credentials (`{code, token, secret, origin, saved_at_ms}`) in tab-scoped
//!   `sessionStorage` (`artificers.party.v1`) with origin check, constant-time `verify_party_secret`,
//!   and 12-hour TTL; cleared on explicit Leave, Kick, or fatal auth refusal. Never logs tokens or
//!   secrets.
//! - Enforces five-minute visible inactivity and hidden-tab disconnects with silent rejoin via
//!   `party.js` (`visibilitychange` + wall-clock `Date.now()` + inline Blob Web Worker heartbeat),
//!   so hidden tabs reliably close their socket even when browsers freeze Bevy `Update` / rAF.

use std::cell::RefCell;

use bevy::prelude::*;
use net::{
    DEFAULT_HIDDEN_IDLE_MS, PartyCredentials, PartyEvent, PartyFailure, PartySession,
    PartySessionConfig, PartySessionState, Transport, TransportEvent,
};
use proto::{
    ActivityKind, MemberToken, PARTY_PROTO_VERSION, PartyClientMsg, PartyCode, PartyErrorCode,
    PartySecret, PartyServerMsg, decode_party_server, encode, normalize_party_code,
    verify_party_secret,
};
use serde_json::{Value, json};
use ui::shell::{LoopbackParty, PartyService};
use ui::{PartyOp, PartyUiEvent, UiAction};

use crate::play::Mode;
use crate::relay_link::AnyTransport;

#[cfg(target_arch = "wasm32")]
fn workshop_visibility(hidden: bool, timestamp: f64) {
    let now = timestamp.max(0.) as u64;
    crate::hub::shared::visibility(hidden, now);
    crate::play::practice::visibility(hidden, now);
}

/// Browser lifecycle signals for the party and its shared Lab and Practice sessions.
/// The ordinary match transport has an independent lifetime.
pub(crate) fn is_hidden() -> bool {
    web::party_is_hidden()
}

pub(crate) fn is_suspended() -> bool {
    web::party_is_suspended()
}

/// Maximum age of stored party credentials before automatic eviction (12 hours; hub-spec §0:
/// no storage of parties across days).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub const MAX_PARTY_CRED_AGE_MS: u64 = 12 * 60 * 60 * 1_000;

/// Minimum test-only hidden-tab idle timeout (ms). Never exceeds [`DEFAULT_HIDDEN_IDLE_MS`].
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub const MIN_HIDDEN_IDLE_MS: u64 = 200;

/// Maximum buffered UI events between frames.
const MAX_PENDING_EVENTS: usize = 64;

/// Hard upper bound (ms) for a best-effort `Leave` to an abandoned party during an invite-link
/// switch before closing and dropping the background socket silently.
const BEST_EFFORT_LEAVE_TIMEOUT_MS: u64 = 3_000;

// ---------------------------------------------------------------------------------------------
// Credential storage codec (pure, tested on native + wasm32; NEVER logs secrets or tokens)

/// Serialises `{code, token, secret, origin, saved_at_ms}` for device-local `sessionStorage`.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn format_party_record(creds: &PartyCredentials, origin: &str, saved_at_ms: u64) -> String {
    json!({
        "code": creds.code.0,
        "token": creds.token.to_hex(),
        "secret": creds.secret.to_hex(),
        "origin": origin,
        "saved_at_ms": saved_at_ms,
    })
    .to_string()
}

/// Validation result for a stored party credential record.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartyCredParse {
    Valid(PartyCredentials),
    /// Well-formed record belonging to a different origin (ignore; do not use).
    WrongOrigin,
    /// Past [`MAX_PARTY_CRED_AGE_MS`] (delete).
    Expired,
    /// Corrupt JSON, bad code/token/secret, or failed constant-time `verify_party_secret` (delete).
    Malformed,
}

/// Parses and validates a stored party credential record. Never logs token or secret values.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn parse_party_record(raw: &str, expected_origin: &str, now_ms: u64) -> PartyCredParse {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return PartyCredParse::Malformed;
    };
    let (Some(code_str), Some(tok_hex), Some(sec_hex), Some(origin), Some(saved_at_ms)) = (
        v.get("code").and_then(Value::as_str),
        v.get("token").and_then(Value::as_str),
        v.get("secret").and_then(Value::as_str),
        v.get("origin").and_then(Value::as_str),
        v.get("saved_at_ms").and_then(Value::as_u64),
    ) else {
        return PartyCredParse::Malformed;
    };
    if origin.is_empty() {
        return PartyCredParse::Malformed;
    }
    let Some(code) = normalize_party_code(code_str) else {
        return PartyCredParse::Malformed;
    };
    if code.0 != code_str {
        return PartyCredParse::Malformed;
    }
    let (Some(token), Some(secret)) = (
        MemberToken::from_hex(tok_hex),
        PartySecret::from_hex(sec_hex),
    ) else {
        return PartyCredParse::Malformed;
    };
    if !verify_party_secret(&code, &secret) {
        return PartyCredParse::Malformed;
    }
    if origin != expected_origin {
        return PartyCredParse::WrongOrigin;
    }
    if now_ms.saturating_sub(saved_at_ms) > MAX_PARTY_CRED_AGE_MS {
        return PartyCredParse::Expired;
    }
    PartyCredParse::Valid(PartyCredentials {
        code,
        token,
        secret,
    })
}

/// Parses the JSON returned by `party_take_url_invite()` (`{"party":"..."}`).
/// Invite links never carry or grant `PartySecret` (`hub-spec.md` §4.3); any stray `secret`
/// field is ignored.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn parse_boot_invite_json(raw: &str) -> Option<PartyCode> {
    if raw.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    v.get("party")
        .and_then(Value::as_str)
        .and_then(normalize_party_code)
}

/// Parses `POST /api/parties` `201` body (`{"party":"<13-char>","secret":"<32-hex>"}`), verifying
/// constant-time `verify_party_secret(&code, &secret)` before accepting.
pub fn parse_create_party_body(body: &str) -> Option<(PartyCode, PartySecret)> {
    let v: Value = serde_json::from_str(body).ok()?;
    let code = normalize_party_code(v.get("party")?.as_str()?)?;
    let secret = PartySecret::from_hex(v.get("secret")?.as_str()?)?;
    verify_party_secret(&code, &secret).then_some((code, secret))
}

/// Formats a shareable party invite link as `{origin}/#p={code}` (hub-spec §4.3; never carries
/// `PartySecret` in shareable links so closed parties cannot be bypassed and secrets never hit
/// HTTP logs or browser history).
#[cfg(target_arch = "wasm32")]
pub fn invite_link(code: &str) -> String {
    let origin = web::origin();
    if origin.is_empty() {
        format!("#p={code}")
    } else {
        format!("{origin}/#p={code}")
    }
}

/// `http(s)://host` → `ws(s)://host/ws/party?party=CODE`.
pub fn party_ws_url(base: &str, code: &PartyCode) -> String {
    let base = base.trim_end_matches('/');
    let ws = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{base}")
    };
    format!("{ws}/ws/party?party={}", code.0)
}

// ---------------------------------------------------------------------------------------------
// PartyEndpoint (real relay HTTP + WS, or test loopback endpoint)

pub trait PartyEndpoint {
    fn create(&mut self);
    fn poll_create(&mut self) -> Option<Result<(PartyCode, PartySecret), String>>;
    fn connect(&mut self, code: &PartyCode) -> AnyTransport;
}

thread_local! {
    static PARTY_ENDPOINT: RefCell<Option<Box<dyn PartyEndpoint>>> = const { RefCell::new(None) };
    static PARTY: RefCell<PartyRuntime> = RefCell::new(PartyRuntime::new());
}

/// Identity and announcement known to the authenticated party socket. No
/// bearer credentials or private invite material cross into a room command.
#[derive(Clone)]
pub(crate) struct WorkshopTicket {
    party: PartyCode,
    member: proto::MemberId,
    pub kind: ActivityKind,
    pub name: String,
    pub slot: Option<proto::RoomCode>,
}

impl WorkshopTicket {
    fn read(s: &PartySession<AnyTransport>, kind: ActivityKind) -> Option<Self> {
        if !matches!(s.state(), PartySessionState::Connected) || s.draining() {
            return None;
        }
        let p = s.party()?;
        let member = s.member_id()?;
        let me = p.members.iter().find(|m| m.id == member && m.online)?;
        let slot = match kind {
            ActivityKind::Lab => &p.lab,
            ActivityKind::Practice => &p.practice,
            ActivityKind::Game => return None,
        };
        Some(Self {
            party: p.code.clone(),
            member,
            kind,
            name: me.name.clone(),
            slot: slot.clone(),
        })
    }

    pub fn current(kind: ActivityKind) -> Option<Self> {
        if is_suspended() {
            return None;
        }
        PARTY.with(|p| Self::read(p.borrow().session.as_ref()?, kind))
    }

    pub fn same_member(&self, other: &Self) -> bool {
        self.party == other.party && self.member == other.member && self.kind == other.kind
    }

    /// Compare with the latest membership *again* at the point of publishing.
    /// A late HTTP / websocket result never replaces another party's room.
    pub fn announce(&self, room: proto::RoomCode) -> bool {
        PARTY.with(|p| {
            let mut p = p.borrow_mut();
            let Some(s) = p.session.as_mut() else {
                return false;
            };
            if is_suspended()
                || is_hidden()
                || !Self::read(s, self.kind)
                    .is_some_and(|live| self.same_member(&live) && live.slot == self.slot)
            {
                return false;
            }
            s.announce_activity(self.kind, room, self.slot.clone())
                .is_ok()
        })
    }
}

pub(crate) fn wall_ms() -> u64 {
    web::now_ms()
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn set_party_endpoint(e: Box<dyn PartyEndpoint>) {
    PARTY_ENDPOINT.with(|x| *x.borrow_mut() = Some(e));
}

fn with_party_endpoint<R>(f: impl FnOnce(&mut dyn PartyEndpoint) -> R) -> R {
    PARTY_ENDPOINT.with(|x| {
        let mut x = x.borrow_mut();
        let e = x.get_or_insert_with(|| Box::new(HttpPartyEndpoint::default()));
        f(e.as_mut())
    })
}

#[derive(Default)]
struct HttpPartyEndpoint {
    #[cfg(not(target_arch = "wasm32"))]
    created: Option<Result<(PartyCode, PartySecret), String>>,
}

impl HttpPartyEndpoint {
    #[cfg(target_arch = "wasm32")]
    fn base() -> String {
        web::origin()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn base() -> String {
        std::env::var("ARTIFICERS_RELAY")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "http://127.0.0.1:18080".into())
    }
}

#[cfg(target_arch = "wasm32")]
impl PartyEndpoint for HttpPartyEndpoint {
    fn create(&mut self) {
        web::create_fetch(&format!("{}/api/parties", Self::base()));
    }

    fn poll_create(&mut self) -> Option<Result<(PartyCode, PartySecret), String>> {
        let r = web::take_create();
        if r.is_empty() {
            return None;
        }
        Some(match r.strip_prefix("ok:") {
            Some(body) => parse_create_party_body(body)
                .ok_or_else(|| "Malformed response from party relay".to_owned()),
            None => Err(format!("Could not create party ({r})")),
        })
    }

    fn connect(&mut self, code: &PartyCode) -> AnyTransport {
        AnyTransport(Box::new(net::WsWeb::connect(&party_ws_url(
            &Self::base(),
            code,
        ))))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl PartyEndpoint for HttpPartyEndpoint {
    fn create(&mut self) {
        self.created = Some(
            native_post_party(&Self::base(), "/api/parties").and_then(|body| {
                parse_create_party_body(&body)
                    .ok_or_else(|| "Malformed response from party relay".to_owned())
            }),
        );
    }

    fn poll_create(&mut self) -> Option<Result<(PartyCode, PartySecret), String>> {
        self.created.take()
    }

    fn connect(&mut self, code: &PartyCode) -> AnyTransport {
        AnyTransport(Box::new(net::WsNative::connect(&party_ws_url(
            &Self::base(),
            code,
        ))))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native_post_party(base: &str, path: &str) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    let host = base
        .strip_prefix("http://")
        .ok_or_else(|| format!("native relay must be http://, got {base}"))?
        .trim_end_matches('/');
    let addr = host
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("no address")?;
    let t = Duration::from_secs(2);
    let mut s = TcpStream::connect_timeout(&addr, t).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(t));
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    let _ = s.take(64 * 1024).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("no response")?;
    if !head.starts_with("HTTP/1.1 201") {
        return Err(head.lines().next().unwrap_or("http error").to_owned());
    }
    Ok(body.to_owned())
}

// ---------------------------------------------------------------------------------------------
// PartyRuntime (thread-local real PartySession driver)

/// Fire-and-forget socket that reconnects to an abandoned party with the old [`MemberToken`]
/// (never [`PartySecret`], so an expired party is never cold-revived) solely to send `Leave`
/// when an invite link switches this tab to a different party.
struct PendingLeave {
    t: AnyTransport,
    code: PartyCode,
    token: MemberToken,
    name: String,
    started_at: u64,
    hello_sent: bool,
}

impl PendingLeave {
    /// Drives the background `Hello -> Welcome -> Leave` exchange.
    /// Returns `true` when finished (left, refused, closed, or timed out) and ready to drop.
    fn pump(&mut self, now: u64) -> bool {
        if now.saturating_sub(self.started_at) >= BEST_EFFORT_LEAVE_TIMEOUT_MS {
            self.t.close();
            return true;
        }
        for _ in 0..32 {
            match self.t.poll() {
                None => return false,
                Some(TransportEvent::Open) => {
                    if !self.hello_sent {
                        self.hello_sent = true;
                        let hello = PartyClientMsg::Hello {
                            proto: PARTY_PROTO_VERSION,
                            code: self.code.clone(),
                            token: Some(self.token.clone()),
                            secret: None,
                            name: self.name.clone(),
                        };
                        if self.t.send(&encode(&hello)).is_err() {
                            self.t.close();
                            return true;
                        }
                    }
                }
                Some(TransportEvent::Message(bytes)) => match decode_party_server(&bytes) {
                    Ok(PartyServerMsg::Welcome { .. }) => {
                        let _ = self.t.send(&encode(&PartyClientMsg::Leave));
                        self.t.close();
                        return true;
                    }
                    Ok(PartyServerMsg::Error { .. } | PartyServerMsg::Kicked) | Err(_) => {
                        self.t.close();
                        return true;
                    }
                    Ok(_) => {}
                },
                Some(TransportEvent::Closed(_)) => return true,
            }
        }
        false
    }
}

// Credentials stay in memory and are scoped to one party session. The
// room session independently checks room and outstanding nonce on return.
pub(crate) fn watch_ticket(room: proto::RoomCode, ticket: proto::WatchTicket) {
    PARTY.with(|p| {
        let mut p = p.borrow_mut();
        if p.announced.as_ref() == Some(&room) {
            p.offer = Some((room, ticket));
        }
    });
}
pub(crate) fn ticket_refused(room: &proto::RoomCode) {
    PARTY.with(|p| {
        let mut p = p.borrow_mut();
        if p.announced.as_ref() == Some(room) {
            p.announced = None;
            p.offer = None;
            #[cfg(target_arch = "wasm32")]
            web::party_store_room("", "");
        }
    });
}
pub(crate) fn challenge(room: proto::RoomCode, nonce: [u8; 16]) {
    PARTY.with(|p| p.borrow_mut().request = Some((room, nonce, None)));
}
struct PartyRuntime {
    next_offer: u64,
    next_ticket: u64,
    announced: Option<proto::RoomCode>,
    offer: Option<(proto::RoomCode, proto::WatchTicket)>,
    request: Option<(proto::RoomCode, [u8; 16], Option<u64>)>,
    creating_name: Option<String>,
    session: Option<PartySession<AnyTransport>>,
    pending_leave: Option<PendingLeave>,
    // Keep the previous tab credential intact until the new party welcomes us.
    switch_from: Option<PartyCredentials>,
    pending_events: Vec<PartyUiEvent>,
    last_now: u64,
    hidden_since: Option<u64>,
    hidden_idle_ms: u64,
    idle_disconnects: u32,
    rejoins: u32,
}

impl PartyRuntime {
    fn new() -> PartyRuntime {
        PartyRuntime {
            next_offer: 0,
            next_ticket: 0,
            announced: None,
            offer: None,
            request: None,
            creating_name: None,
            session: None,
            pending_leave: None,
            switch_from: None,
            pending_events: Vec::new(),
            last_now: 0,
            hidden_since: None,
            hidden_idle_ms: DEFAULT_HIDDEN_IDLE_MS,
            idle_disconnects: 0,
            rejoins: 0,
        }
    }

    fn monotonic_now(&mut self, raw: u64) -> u64 {
        let now = raw.max(self.last_now);
        self.last_now = now;
        now
    }

    fn push_event(&mut self, ev: PartyUiEvent) {
        use PartyUiEvent::*;
        // A background worker can receive a whole sequence of roster snapshots
        // between render frames. Only the latest of each kind is relevant.
        // Never let that backlog hide a revocation or a rotated invitation.
        match &ev {
            Welcome { .. } | Kicked | Left | Failed(_) => self.pending_events.clear(),
            Reconnecting | Reconnected | IdleDisconnected => {
                self.pending_events.retain(|pending| {
                    !matches!(pending, Reconnecting | Reconnected | IdleDisconnected)
                })
            }
            State(_) | CodeRotated { .. } | Error(_) => self
                .pending_events
                .retain(|pending| std::mem::discriminant(pending) != std::mem::discriminant(&ev)),
        }
        debug_assert!(self.pending_events.len() < MAX_PENDING_EVENTS);
        self.pending_events.push(ev);
    }

    fn sync_telemetry(&self) {
        let (state_str, in_party, count) = match &self.session {
            None if self.creating_name.is_some() => ("creating", false, 0),
            None => ("disconnected", false, 0),
            Some(s) => {
                let st = match s.state() {
                    PartySessionState::Connecting => "connecting",
                    PartySessionState::Connected => "connected",
                    PartySessionState::Reconnecting => "reconnecting",
                    PartySessionState::IdleHidden => "idle_hidden",
                    PartySessionState::Left => "left",
                    PartySessionState::Kicked => "kicked",
                    PartySessionState::Failed(_) => "failed",
                };
                let count = s.party().map_or(0, |p| p.members.len() as u32);
                let in_p = matches!(
                    s.state(),
                    PartySessionState::Connected
                        | PartySessionState::Reconnecting
                        | PartySessionState::IdleHidden
                );
                (st, in_p, count)
            }
        };
        web::update_telemetry(
            state_str,
            in_party,
            count,
            self.idle_disconnects,
            self.rejoins,
        );
    }

    fn start_create(&mut self, name: String) {
        self.switch_from = None;
        self.announced = None;
        self.offer = None;
        self.request = None;
        if let Some(mut old) = self.session.take() {
            old.leave();
        }
        web::storage_clear();
        self.creating_name = Some(name);
        with_party_endpoint(|e| e.create());
        self.sync_telemetry();
    }

    fn start_session(
        &mut self,
        code: PartyCode,
        name: String,
        token: Option<MemberToken>,
        secret: Option<PartySecret>,
        raw_now: u64,
    ) {
        self.announced = None;
        #[cfg(target_arch = "wasm32")]
        if token.is_some() {
            self.announced = proto::normalize_activity_room_code(&web::party_creator_room(&code.0));
        }
        self.next_ticket = 0;
        self.next_offer = 0;
        self.request = None;
        self.offer = None;
        if let Some(mut old) = self.session.take() {
            old.leave();
        }
        self.creating_name = None;
        let now = self.monotonic_now(raw_now);
        let mut cfg = PartySessionConfig::new(code, &name);
        cfg.token = token;
        cfg.secret = secret;
        // Clamp strictly to <= 5 minutes (DEFAULT_HIDDEN_IDLE_MS).
        cfg.hidden_idle_ms = self
            .hidden_idle_ms
            .clamp(MIN_HIDDEN_IDLE_MS, DEFAULT_HIDDEN_IDLE_MS);
        let mut session = PartySession::new(
            cfg,
            Box::new(|c: &PartyCode| with_party_endpoint(|e| e.connect(c))),
        );
        if let Some(since) = self.hidden_since {
            session.on_hidden(since);
            web::set_worker_active(true);
        }
        session.pump(now);
        self.session = Some(session);
        self.collect_session_events(now);
        self.sync_telemetry();
    }

    fn start_best_effort_leave(&mut self, creds: PartyCredentials, name: String, raw_now: u64) {
        if let Some(mut prev) = self.pending_leave.take() {
            prev.t.close();
        }
        let now = self.monotonic_now(raw_now);
        let t = with_party_endpoint(|e| e.connect(&creds.code));
        let mut leave = PendingLeave {
            t,
            code: creds.code,
            token: creds.token,
            name,
            started_at: now,
            hello_sent: false,
        };
        if !leave.pump(now) {
            self.pending_leave = Some(leave);
        }
    }

    fn pump_pending_leave(&mut self, now: u64) {
        if let Some(pl) = &mut self.pending_leave
            && pl.pump(now)
        {
            self.pending_leave = None;
        }
    }

    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    fn boot_join(
        &mut self,
        invite: Option<PartyCode>,
        stored: Option<PartyCredentials>,
        name: String,
        raw_now: u64,
    ) {
        if let Some(code) = invite {
            let (tok, sec) = match stored {
                Some(creds) if creds.code == code => (Some(creds.token), Some(creds.secret)),
                Some(old_creds) => {
                    // A rejected invite must not abandon the current membership.
                    self.switch_from = Some(old_creds);
                    (None, None)
                }
                None => (None, None),
            };
            self.start_session(code, name, tok, sec, raw_now);
            return;
        }

        if let Some(creds) = stored {
            self.start_session(
                creds.code,
                name,
                Some(creds.token),
                Some(creds.secret),
                raw_now,
            );
        }
    }

    fn leave(&mut self) {
        self.announced = None;
        self.request = None;
        self.offer = None;
        self.switch_from = None;
        self.creating_name = None;
        if let Some(mut s) = self.session.take() {
            s.leave();
        }
        if let Some(mut pl) = self.pending_leave.take() {
            pl.t.close();
        }
        web::storage_clear();
        web::set_worker_active(false);
        self.sync_telemetry();
    }

    fn send_op(&mut self, op: &PartyOp, raw_now: u64) {
        match op {
            PartyOp::Create { name } => self.start_create(name.clone()),
            PartyOp::Join {
                code,
                name,
                secret: _,
            } => {
                self.switch_from = None;
                // Invite links/inputs never supply a PartySecret (hub-spec §4.3). Only reuse our
                // own device-local sessionStorage creds if we already belonged to this exact code.
                let (tok, sec) = match web::storage_load(raw_now) {
                    Some(creds) if creds.code == *code => (Some(creds.token), Some(creds.secret)),
                    _ => (None, None),
                };
                self.start_session(code.clone(), name.clone(), tok, sec, raw_now);
            }
            PartyOp::Leave => self.leave(),
            _ => {
                let Some(s) = &mut self.session else {
                    return;
                };
                let _ = match op {
                    PartyOp::SetName(n) => s.set_name(n.clone()),
                    PartyOp::SetPresence(p) => s.set_presence(*p),
                    PartyOp::AnnounceGame { room, replacing } => {
                        self.announced = Some(room.clone());
                        #[cfg(target_arch = "wasm32")]
                        web::party_store_room(&s.code().0, &room.0);
                        self.next_ticket = 0;
                        self.next_offer = 0;
                        self.offer = None;
                        s.announce_activity(ActivityKind::Game, room.clone(), replacing.clone())
                    }
                    PartyOp::ClearGame { room } => {
                        s.clear_activity(ActivityKind::Game, room.clone())
                    }
                    PartyOp::Kick(id) => s.kick(*id),
                    PartyOp::TransferLeader(id) => s.transfer_leader(*id),
                    PartyOp::SetOpen(open) => s.set_open(*open),
                    PartyOp::SetMembersCanLaunch(allow) => s.set_members_can_launch(*allow),
                    PartyOp::Create { .. } | PartyOp::Join { .. } | PartyOp::Leave => Ok(()),
                };
            }
        }
    }

    /// Pumps HTTP create completion and the live [`PartySession`].
    /// Returns `true` when any hidden-tab heartbeat worker can safely stop (idle-disconnected or
    /// no active session).
    fn pump(&mut self, raw_now: u64) -> bool {
        let afk =
            self.session.is_some() && self.hidden_since.is_none() && is_suspended() && !is_hidden();
        self.pump_session(raw_now, afk)
    }

    fn pump_session(&mut self, raw_now: u64, afk: bool) -> bool {
        let now = self.monotonic_now(raw_now);

        if self.creating_name.is_some()
            && let Some(res) = with_party_endpoint(|e| e.poll_create())
        {
            let name = self
                .creating_name
                .take()
                .unwrap_or_else(|| "Artificer".into());
            match res {
                Ok((code, secret)) => {
                    self.start_session(code, name, None, Some(secret), now);
                }
                Err(why) => {
                    self.push_event(PartyUiEvent::Failed(why));
                    self.sync_telemetry();
                }
            }
        }

        self.pump_pending_leave(now);

        if let Some(s) = &mut self.session {
            // The visible deadline has already elapsed. Use the same one-shot
            // idle transition as a frozen tab, preserving the membership token.
            // Only the browser's trusted input / visibility callback resumes it.
            if afk {
                s.on_hidden(now.saturating_sub(self.hidden_idle_ms));
            }
            s.pump(now);
            if let Some(room) = &self.announced
                && s.party()
                    .is_some_and(|p| p.game.as_ref() == Some(room) && !p.watchable)
            {
                let ask = self.offer.is_none() && now >= self.next_ticket;
                let playing = crate::play::creator_room(room, ask);
                if ask {
                    self.next_ticket = now.saturating_add(10_000);
                }
                if playing
                    && now >= self.next_offer
                    && let Some((code, ticket)) = &self.offer
                    && room == code
                    && s.offer_watch(room.clone(), ticket.clone()).is_ok()
                {
                    self.next_offer = now.saturating_add(10_000);
                }
            }
            if self
                .request
                .as_ref()
                .is_some_and(|(room, nonce, _)| !crate::play::watch_request_current(room, *nonce))
            {
                self.request = None;
            }
            if let Some((room, nonce, last)) = &mut self.request
                && last.is_none_or(|t| now.saturating_sub(t) >= 5000)
                && s.sign_watch(room.clone(), *nonce).is_ok()
            {
                *last = Some(now);
            }
            self.collect_session_events(now);
        }

        let stop_worker = match &self.session {
            None => true,
            Some(s) => matches!(
                s.state(),
                PartySessionState::IdleHidden
                    | PartySessionState::Left
                    | PartySessionState::Kicked
                    | PartySessionState::Failed(_)
            ),
        };
        self.sync_telemetry();
        stop_worker
    }

    /// Called immediately from `document.addEventListener('visibilitychange') -> hidden`.
    /// Returns `true` if the hidden-tab Web Worker should start ticking.
    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    fn on_hidden(&mut self, raw_now: u64) -> bool {
        let now = self.monotonic_now(raw_now);
        let since = *self.hidden_since.get_or_insert(now);
        let Some(s) = &mut self.session else {
            return false;
        };
        s.on_hidden(since);
        let need_worker = matches!(
            s.state(),
            PartySessionState::Connecting
                | PartySessionState::Connected
                | PartySessionState::Reconnecting
        );
        self.sync_telemetry();
        need_worker
    }

    /// Called immediately from `document.addEventListener('visibilitychange') -> visible`.
    ///
    /// Handles BOTH normal desktop hidden-tab idle (already in `IdleHidden`) AND OS-frozen
    /// mobile tabs where even the Web Worker was suspended past `hidden_idle_ms`: forces the
    /// idle transition first so any stale OS socket is dropped cleanly, then immediately opens a
    /// fresh socket via `PartySession::on_visible` to silently auto-rejoin (or cold-revive).
    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    fn on_visible(&mut self, raw_now: u64) {
        let now = self.monotonic_now(raw_now);
        let prev_hidden = self.hidden_since.take();
        if let Some(s) = &mut self.session {
            let idle_limit = self
                .hidden_idle_ms
                .clamp(MIN_HIDDEN_IDLE_MS, DEFAULT_HIDDEN_IDLE_MS);
            if let Some(since) = prev_hidden
                && now.saturating_sub(since) >= idle_limit
                && *s.state() != PartySessionState::IdleHidden
            {
                s.pump(now);
            }
            s.on_visible(now);
            s.pump(now);
            self.collect_session_events(now);
        }
        self.sync_telemetry();
    }

    /// Called on `pagehide`: closes the WebSocket cleanly while preserving `sessionStorage` so a
    /// reload/reopen silently rejoins.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    fn on_pagehide(&mut self, raw_now: u64) {
        // A cached page may resume this exact session. Keep the old
        // membership guarded until the replacement is accepted or refused.
        let now = self.monotonic_now(raw_now);
        if let Some(mut pl) = self.pending_leave.take() {
            pl.t.close();
        }
        if let Some(s) = &mut self.session {
            s.on_hidden(now.saturating_sub(self.hidden_idle_ms));
            s.pump(now);
        }
        self.sync_telemetry();
    }

    fn collect_session_events(&mut self, now: u64) {
        let Some(s) = &mut self.session else {
            return;
        };
        let events = s.drain_events();
        let creds = s.credentials();
        let mut clear_storage = false;
        let mut drop_session = false;
        let mut save_creds = false;

        for ev in events {
            match ev {
                PartyEvent::WatchProof {
                    room,
                    nonce,
                    member,
                    name,
                    mac,
                } => {
                    if self
                        .request
                        .as_ref()
                        .is_some_and(|(r, n, _)| *r == room && *n == nonce)
                    {
                        self.request = None;
                        crate::play::answer_watch(&room, nonce, member, name, mac);
                    }
                }
                PartyEvent::Error(PartyErrorCode::RateLimited) if self.request.is_some() => {
                    crate::play::watch_busy()
                }
                PartyEvent::Error(PartyErrorCode::CannotWatch) => {
                    if let Some((room, nonce, _)) = self.request.take()
                        && !crate::play::watch_refused(&room, nonce)
                    {
                        self.push_event(PartyUiEvent::Error(PartyErrorCode::CannotWatch));
                    }
                }
                PartyEvent::Welcome { member_id, state } => {
                    save_creds = true;
                    self.push_event(PartyUiEvent::Welcome {
                        member_id,
                        state: Box::new(state),
                    });
                }
                PartyEvent::State(state) => {
                    self.push_event(PartyUiEvent::State(Box::new(state)));
                }
                PartyEvent::CodeRotated { code } => {
                    #[cfg(target_arch = "wasm32")]
                    if let Some(room) = &self.announced {
                        web::party_store_room(&code.0, &room.0);
                    }
                    save_creds = true;
                    self.push_event(PartyUiEvent::CodeRotated { code });
                }
                PartyEvent::IdleDisconnected => {
                    self.idle_disconnects = self.idle_disconnects.saturating_add(1);
                    self.push_event(PartyUiEvent::IdleDisconnected);
                }
                PartyEvent::Reconnecting => {
                    self.push_event(PartyUiEvent::Reconnecting);
                }
                PartyEvent::Reconnected => {
                    self.rejoins = self.rejoins.saturating_add(1);
                    self.push_event(PartyUiEvent::Reconnected);
                }
                PartyEvent::Kicked => {
                    clear_storage = true;
                    drop_session = true;
                    self.push_event(PartyUiEvent::Kicked);
                }
                PartyEvent::Error(code) => {
                    self.push_event(PartyUiEvent::Error(code));
                }
                PartyEvent::Failed(reason) => {
                    drop_session = true;
                    match reason {
                        PartyFailure::Refused(code) => {
                            if matches!(
                                code,
                                PartyErrorCode::BadToken
                                    | PartyErrorCode::BadRevivalProof
                                    | PartyErrorCode::PartyNotFound
                                    | PartyErrorCode::PartyClosed
                                    | PartyErrorCode::PartyFull
                            ) {
                                clear_storage = true;
                            }
                            self.push_event(PartyUiEvent::Error(code));
                        }
                        PartyFailure::GaveUp => {
                            self.push_event(PartyUiEvent::Failed(
                                "Lost connection to party relay".into(),
                            ));
                        }
                        PartyFailure::ReplacedByAnotherTab => {
                            self.push_event(PartyUiEvent::Failed(
                                "Party is open in another tab".into(),
                            ));
                        }
                    }
                }
                PartyEvent::ActivityResolved { .. } | PartyEvent::Draining => {}
            }
        }

        if clear_storage {
            if self.switch_from.is_none() {
                web::storage_clear();
            }
        } else if save_creds && let Some(c) = creds {
            if self
                .switch_from
                .as_ref()
                .is_some_and(|old| old.code != c.code)
            {
                web::storage_clear();
            }
            web::storage_save(&c, now);
            if let Some(old) = self.switch_from.take()
                && old.code != c.code
            {
                // The old party may briefly see this name before Leave.
                // The new guest choice belongs only to the new party.
                self.start_best_effort_leave(old, "Artificer".into(), now);
            }
        }
        if drop_session {
            // A refused reconnect must not leave a previous party in the
            // UI after its authenticated session has already disappeared.
            if self
                .pending_events
                .iter()
                .any(|v| matches!(v, PartyUiEvent::Error(_)))
                && !self
                    .pending_events
                    .iter()
                    .any(|v| matches!(v, PartyUiEvent::Kicked | PartyUiEvent::Failed(_)))
            {
                self.pending_events
                    .retain(|e| matches!(e, PartyUiEvent::Error(_)));
                self.pending_events.insert(0, PartyUiEvent::Left);
            }
            self.switch_from = None;
            self.session = None;
            web::set_worker_active(false);
        }
    }

    fn drain_ui_events(&mut self) -> Vec<UiAction> {
        self.pending_events.drain(..).map(UiAction::Party).collect()
    }
}

// ---------------------------------------------------------------------------------------------
// ClientParty (ui::shell::PartyService)

pub struct ClientParty {
    pub mode: Mode,
    pub stub: LoopbackParty,
}

impl ClientParty {
    pub fn new(mode: Mode) -> ClientParty {
        ClientParty {
            mode,
            stub: LoopbackParty::default(),
        }
    }

    pub fn leave(&mut self) {
        self.stub.leave();
        if self.mode == Mode::Real {
            PARTY.with(|p| p.borrow_mut().leave());
        }
    }
}

impl PartyService for ClientParty {
    fn op(&mut self, op: &PartyOp) -> Vec<UiAction> {
        match self.mode {
            Mode::Stub => self.stub.op(op),
            Mode::Real => {
                let now = web::now_ms();
                PARTY.with(|p| {
                    let mut p = p.borrow_mut();
                    p.send_op(op, now);
                    p.drain_ui_events()
                })
            }
        }
    }

    fn tick(&mut self) -> Vec<UiAction> {
        match self.mode {
            Mode::Stub => self.stub.tick(),
            Mode::Real => {
                let now = web::now_ms();
                PARTY.with(|p| {
                    let mut p = p.borrow_mut();
                    let _ = p.pump(now);
                    p.drain_ui_events()
                })
            }
        }
    }

    fn busy(&self) -> bool {
        match self.mode {
            Mode::Stub => self.stub.busy(),
            Mode::Real => PARTY.with(|p| p.borrow().creating_name.is_some()),
        }
    }
}

/// Whether this tab watched a match when it was reloaded. Only until the party is back.
#[cfg(target_arch = "wasm32")]
pub(crate) fn was_watching() -> bool {
    web::party_was_watching()
}

/// This tab has a seat of its own now.
#[cfg(target_arch = "wasm32")]
pub(crate) fn forget_watch() {
    web::party_forget_watch();
}

/// Consume the scrubbed invitation before displaying anything. A known
/// party may silently resume. An unfamiliar party needs a deliberate choice.
#[cfg(target_arch = "wasm32")]
pub(crate) fn take_new_invite() -> Option<PartyCode> {
    let invite = web::take_url_invite()?;
    let stored = web::storage_load(web::now_ms());
    (!stored.is_some_and(|c| c.code == invite)).then_some(invite)
}

#[cfg(target_arch = "wasm32")]
fn connect_after_visit(name: String, invite: Option<PartyCode>) {
    let now = web::now_ms();
    let name = if proto::valid_party_name(&name) {
        name
    } else {
        "Artificer".to_owned()
    };
    let stored = web::storage_load(now);
    PARTY.with(|p| p.borrow_mut().boot_join(invite, stored, name, now));
}

// ---------------------------------------------------------------------------------------------
// Bevy PartyPlugin

pub struct PartyPlugin;

#[derive(Resource, Default)]
struct PartyBootState {
    frames: u8,
    done: bool,
}

impl Plugin for PartyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PartyBootState>()
            .add_systems(PreStartup, setup_party)
            .add_systems(Update, pump_party_into_ui);
    }
}

fn setup_party(_main: bevy::ecs::system::NonSendMarker) {
    web::init();
}

/// Pumps the real party socket even if the UI clock is manual (e.g. during E2E tests or pauses)
/// and forwards any events buffered while the tab was hidden into `UiModel`.
///
/// Defers initial URL-invite / `sessionStorage` auto-join until the 5th `Update` frame (after
/// Bevy's cold-start shader/pipeline compilation settles) so the WebSocket connect handshake
/// never races a cold-start main-thread stall. (URL secret scrubbing already happened synchronously
/// in `web/index.html` `<head>` before WASM downloaded.)
fn pump_party_into_ui(
    cfg: Res<crate::config::Config>,
    mut boot: ResMut<PartyBootState>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    if cfg.headless || cfg.bench {
        return;
    }
    if !boot.done {
        boot.frames = boot.frames.saturating_add(1);
        if boot.frames >= 5 {
            #[cfg(target_arch = "wasm32")]
            {
                let start = crate::ui_view::core::with(|c| {
                    if c.visit_waits
                        || c.visit_after_rejoin
                        || c.shell.rooms.rejoining_seat()
                        || c.shell.model.waiting_for_name()
                    {
                        return None;
                    }
                    let ok = c.mode == Mode::Real
                        && (c.party_invite.is_none() || c.shell.model.accepted_invite());
                    Some((
                        ok,
                        c.shell.model.profile_name().to_owned(),
                        c.party_invite.take(),
                    ))
                });
                let Some((ok, name, invite)) = start else {
                    return;
                };
                if ok {
                    connect_after_visit(name, invite);
                }
            }
            boot.done = true;
        }
    }
    #[cfg(target_arch = "wasm32")]
    crate::ui_view::core::with(|c| {
        if c.mode == Mode::Real
            && let Some(p) = c.shell.model.party()
            && c.shell.model.party_conn() == ui::PartyConnStatus::Connected
        {
            let resume = web::party_resume_watch();
            if !resume.is_empty() && p.watchable && p.game.as_ref().is_some_and(|g| g.0 == resume) {
                c.act(UiAction::ResumeWatch);
            }
        }
        web::party_note_watch(c.shell.model.room_watched_without_seat().unwrap_or(""));
        web::party_watching(c.shell.model.watching_room().is_some());
    });
    let actions = crate::ui_view::core::with(|c| {
        if c.mode != Mode::Real {
            return Vec::new();
        }
        let now = web::now_ms();
        PARTY.with(|p| {
            let mut p = p.borrow_mut();
            let _ = p.pump(now);
            p.drain_ui_events()
        })
    });
    if !actions.is_empty() {
        crate::ui_view::core::with(|c| {
            for a in actions {
                c.act(a);
            }
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Platform bridge (`party.js` on wasm32; monotonic wall clock & no-op storage on native)

#[cfg(target_arch = "wasm32")]
mod web {
    use net::{DEFAULT_HIDDEN_IDLE_MS, PartyCredentials};
    use proto::PartyCode;
    use wasm_bindgen::prelude::*;

    use super::{
        MIN_HIDDEN_IDLE_MS, PARTY, PartyCredParse, format_party_record, parse_boot_invite_json,
        parse_party_record,
    };

    #[wasm_bindgen(module = "/src/party.js")]
    extern "C" {
        fn party_init(
            on_hidden: &Closure<dyn FnMut(f64) -> bool>,
            on_visible: &Closure<dyn FnMut(f64)>,
            on_timer_tick: &Closure<dyn FnMut(f64) -> bool>,
            on_page_hide: &Closure<dyn FnMut(f64)>,
        );
        fn party_set_worker_active(active: bool);
        fn party_update_telemetry(
            state: &str,
            in_party: bool,
            member_count: u32,
            idle_disconnects: u32,
            rejoins: u32,
        );
        fn party_now_ms() -> f64;
        fn party_idle_ms() -> f64;
        pub(super) fn party_is_hidden() -> bool;
        pub(super) fn party_note_watch(room: &str);
        pub(super) fn party_watching(looks_on: bool);
        pub(super) fn party_resume_watch() -> String;
        pub(super) fn party_was_watching() -> bool;
        pub(super) fn party_forget_watch();
        pub(super) fn party_store_room(party: &str, room: &str);
        pub(super) fn party_creator_room(party: &str) -> String;
        pub(super) fn party_is_suspended() -> bool;
        fn party_origin() -> String;
        fn party_take_url_invite() -> String;
        fn party_storage_save(raw: &str);
        fn party_storage_load() -> String;
        fn party_storage_clear();
        fn party_create_fetch(url: &str);
        fn party_take_create() -> String;
    }

    pub fn init() {
        let on_hidden = Closure::<dyn FnMut(f64) -> bool>::new(|ts: f64| {
            let active = PARTY
                .try_with(|p| {
                    p.try_borrow_mut()
                        .map(|mut p| p.on_hidden(ts.max(0.0) as u64))
                        .unwrap_or(false)
                })
                .unwrap_or(false);
            super::workshop_visibility(true, ts);
            active
        });
        let on_visible = Closure::<dyn FnMut(f64)>::new(|ts: f64| {
            let _ = PARTY.try_with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    p.on_visible(ts.max(0.0) as u64);
                }
            });
            super::workshop_visibility(false, ts);
        });
        let on_timer_tick = Closure::<dyn FnMut(f64) -> bool>::new(|ts: f64| {
            let stop = PARTY
                .try_with(|p| {
                    p.try_borrow_mut()
                        .map(|mut p| p.pump(ts.max(0.0) as u64))
                        .unwrap_or(true)
                })
                .unwrap_or(true);
            super::workshop_visibility(party_is_hidden(), ts);
            stop
        });
        let on_page_hide = Closure::<dyn FnMut(f64)>::new(|ts: f64| {
            crate::hub::shared::disconnect();
            crate::play::practice::disconnect();
            let _ = PARTY.try_with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    p.on_pagehide(ts.max(0.0) as u64);
                }
            });
        });
        party_init(&on_hidden, &on_visible, &on_timer_tick, &on_page_hide);
        on_hidden.forget();
        on_visible.forget();
        on_timer_tick.forget();
        on_page_hide.forget();

        let idle =
            (party_idle_ms().max(0.0) as u64).clamp(MIN_HIDDEN_IDLE_MS, DEFAULT_HIDDEN_IDLE_MS);
        let initially_hidden = party_is_hidden();
        let now = now_ms();
        PARTY.with(|p| {
            let mut p = p.borrow_mut();
            p.hidden_idle_ms = idle;
            if initially_hidden {
                p.hidden_since = Some(now);
            }
        });
    }

    pub fn now_ms() -> u64 {
        party_now_ms().max(0.0) as u64
    }

    pub fn origin() -> String {
        party_origin()
    }

    pub fn take_url_invite() -> Option<PartyCode> {
        parse_boot_invite_json(&party_take_url_invite())
    }

    pub fn set_worker_active(active: bool) {
        party_set_worker_active(active);
    }

    pub fn update_telemetry(
        state: &str,
        in_party: bool,
        member_count: u32,
        idle_disconnects: u32,
        rejoins: u32,
    ) {
        party_update_telemetry(state, in_party, member_count, idle_disconnects, rejoins);
    }

    pub fn create_fetch(url: &str) {
        party_create_fetch(url);
    }

    pub fn take_create() -> String {
        party_take_create()
    }

    pub fn storage_save(creds: &PartyCredentials, now_ms: u64) {
        let orig = origin();
        if orig.is_empty() {
            return;
        }
        party_storage_save(&format_party_record(creds, &orig, now_ms));
    }

    pub fn storage_load(now_ms: u64) -> Option<PartyCredentials> {
        let orig = origin();
        if orig.is_empty() {
            return None;
        }
        let raw = party_storage_load();
        if raw.is_empty() {
            return None;
        }
        match parse_party_record(&raw, &orig, now_ms) {
            PartyCredParse::Valid(c) => Some(c),
            PartyCredParse::WrongOrigin => None,
            PartyCredParse::Expired | PartyCredParse::Malformed => {
                party_storage_clear();
                None
            }
        }
    }

    pub fn storage_clear() {
        party_storage_clear();
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod web {
    use std::time::{SystemTime, UNIX_EPOCH};

    use net::PartyCredentials;
    use proto::PartyCode;

    pub fn init() {}

    pub(super) fn party_is_hidden() -> bool {
        false
    }

    pub(super) fn party_is_suspended() -> bool {
        false
    }

    pub fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }

    #[allow(dead_code)]
    pub fn take_url_invite() -> Option<PartyCode> {
        None
    }

    pub fn set_worker_active(_active: bool) {}

    pub fn update_telemetry(
        _state: &str,
        _in_party: bool,
        _member_count: u32,
        _idle_disconnects: u32,
        _rejoins: u32,
    ) {
    }

    pub fn storage_save(_creds: &PartyCredentials, _now_ms: u64) {}

    pub fn storage_load(_now_ms: u64) -> Option<PartyCredentials> {
        None
    }

    pub fn storage_clear() {}
}

// ---------------------------------------------------------------------------------------------
// Unit tests

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use net::{Loopback, PartyHost};
    use proto::{PartyConfig, derive_party_code};

    use super::*;

    #[test]
    fn frozen_ui_keeps_the_last_roster_deadline_rotation_and_revocation() {
        let mut rt = PartyRuntime::new();
        let state =
            proto::PartyCore::new(proto::PartyConfig::from_secret(PartySecret([12; 16]))).state();
        let rotated = derive_party_code(&PartySecret([15; 16]));
        for _ in 0..4 * MAX_PENDING_EVENTS {
            rt.push_event(PartyUiEvent::State(Box::new(state.clone())));
            rt.push_event(PartyUiEvent::Reconnected);
        }
        rt.push_event(PartyUiEvent::CodeRotated {
            code: rotated.clone(),
        });
        let mut latest = state;
        latest.code = rotated;
        rt.push_event(PartyUiEvent::State(Box::new(latest.clone())));
        rt.push_event(PartyUiEvent::IdleDisconnected);
        assert!(matches!(&rt.pending_events[..],
            [PartyUiEvent::CodeRotated{..},PartyUiEvent::State(s),PartyUiEvent::IdleDisconnected] if s.as_ref()==&latest));
        rt.push_event(PartyUiEvent::Kicked);
        assert!(matches!(
            &rt.drain_ui_events()[..],
            [UiAction::Party(PartyUiEvent::Kicked)]
        ));
        assert!(rt.pending_events.is_empty());
    }

    #[test]
    fn credential_storage_round_trips_and_enforces_origin_secret_and_ttl() {
        let secret = PartySecret([0x5A; 16]);
        let code = derive_party_code(&secret);
        let token = MemberToken([0xA5; 16]);
        let creds = PartyCredentials {
            code: code.clone(),
            token: token.clone(),
            secret: secret.clone(),
        };
        let t0 = 1_700_000_000_000u64;
        let json = format_party_record(&creds, "https://artificers.fly.dev", t0);

        // Valid within TTL & same origin.
        assert_eq!(
            parse_party_record(&json, "https://artificers.fly.dev", t0 + 60_000),
            PartyCredParse::Valid(creds.clone())
        );

        // Different origin refused.
        assert_eq!(
            parse_party_record(&json, "https://evil.invalid", t0 + 60_000),
            PartyCredParse::WrongOrigin
        );

        // Expired past 12h TTL.
        assert_eq!(
            parse_party_record(
                &json,
                "https://artificers.fly.dev",
                t0 + MAX_PARTY_CRED_AGE_MS + 1
            ),
            PartyCredParse::Expired
        );

        // Tampered secret fails constant-time `verify_party_secret`.
        let bad_creds = PartyCredentials {
            code,
            token,
            secret: PartySecret([0xFF; 16]),
        };
        let tampered = format_party_record(&bad_creds, "https://artificers.fly.dev", t0);
        assert_eq!(
            parse_party_record(&tampered, "https://artificers.fly.dev", t0),
            PartyCredParse::Malformed
        );

        // Debug redaction check: neither secret nor token hex ever leaks into Debug formatting.
        let dbg = format!("{creds:?}");
        assert!(!dbg.contains(&secret.to_hex()));
        assert!(!dbg.contains(&creds.token.to_hex()));
        assert!(dbg.contains("[REDACTED]"));
    }

    #[test]
    fn boot_invite_json_parses_code_and_ignores_secret() {
        let secret = PartySecret([0x77; 16]);
        let code = derive_party_code(&secret);
        let with_sec = json!({ "party": code.0, "secret": secret.to_hex() }).to_string();
        assert_eq!(parse_boot_invite_json(&with_sec), Some(code.clone()));

        let code_only = json!({ "party": code.0.to_lowercase() }).to_string();
        assert_eq!(parse_boot_invite_json(&code_only), Some(code));

        assert_eq!(parse_boot_invite_json(r#"{"party":"SHORT"}"#), None);
        assert_eq!(parse_boot_invite_json(""), None);
    }

    #[test]
    fn create_body_and_ws_url_parse_cleanly() {
        let secret = PartySecret([0x12; 16]);
        let code = derive_party_code(&secret);
        let body = format!(r#"{{"party":"{}","secret":"{}"}}"#, code.0, secret.to_hex());
        assert_eq!(
            parse_create_party_body(&body),
            Some((code.clone(), secret.clone()))
        );
        let bad_body = format!(
            r#"{{"party":"{}","secret":"{}"}}"#,
            code.0,
            PartySecret([0x99; 16]).to_hex()
        );
        assert_eq!(parse_create_party_body(&bad_body), None);
        assert_eq!(
            party_ws_url("https://artificers.fly.dev/", &code),
            format!("wss://artificers.fly.dev/ws/party?party={}", code.0)
        );
        assert_eq!(
            party_ws_url("http://127.0.0.1:18080", &code),
            format!("ws://127.0.0.1:18080/ws/party?party={}", code.0)
        );
    }

    #[test]
    fn hidden_tab_wall_clock_five_min_disconnect_and_silent_auto_rejoin() {
        struct MockEp {
            host: Rc<RefCell<PartyHost<Loopback>>>,
            created: Option<Result<(PartyCode, PartySecret), String>>,
            secret: PartySecret,
            code: PartyCode,
        }
        impl PartyEndpoint for MockEp {
            fn create(&mut self) {
                self.created = Some(Ok((self.code.clone(), self.secret.clone())));
            }
            fn poll_create(&mut self) -> Option<Result<(PartyCode, PartySecret), String>> {
                self.created.take()
            }
            fn connect(&mut self, _code: &PartyCode) -> AnyTransport {
                let (c, s) = Loopback::pair();
                self.host.borrow_mut().accept(s);
                AnyTransport(Box::new(c))
            }
        }

        let secret = PartySecret([0x21; 16]);
        let cfg = PartyConfig::from_secret(secret.clone());
        let code = cfg.code.clone();
        let mut n = 1u8;
        let host = Rc::new(RefCell::new(PartyHost::<Loopback>::new(
            cfg,
            Box::new(move || {
                n = n.wrapping_add(1);
                [n; 16]
            }),
        )));
        set_party_endpoint(Box::new(MockEp {
            host: Rc::clone(&host),
            created: None,
            secret,
            code,
        }));

        let mut rt = PartyRuntime::new();
        rt.start_create("Morgana".into());
        for t in (1_000..=1_100).step_by(20) {
            let _ = rt.pump(t);
            host.borrow_mut().pump(t);
        }
        let evs = rt.drain_ui_events();
        assert!(
            evs.iter()
                .any(|a| matches!(a, UiAction::Party(PartyUiEvent::Welcome { .. }))),
            "expected Welcome, got {evs:?}"
        );
        assert_eq!(
            rt.session.as_ref().unwrap().state(),
            &PartySessionState::Connected
        );
        let orig_id = rt.session.as_ref().unwrap().member_id().unwrap();

        // Hide tab at t = 2_000: Web Worker ticks every 1s (we step 1s here), keeping the socket
        // alive via keepalive Ping/Pong for the full 4m 59s window before the 5-min idle cutoff.
        assert!(rt.on_hidden(2_000));
        let mut t = 3_000;
        while t < 2_000 + DEFAULT_HIDDEN_IDLE_MS {
            assert!(!rt.pump(t), "disconnected early at t={t}");
            host.borrow_mut().pump(t);
            t += 1_000;
        }
        assert_eq!(
            rt.session.as_ref().unwrap().state(),
            &PartySessionState::Connected
        );

        // At exactly 5:00 wall-clock elapsed, worker tick closes socket cleanly and stops worker.
        let t_idle = 2_000 + DEFAULT_HIDDEN_IDLE_MS;
        assert!(rt.pump(t_idle));
        host.borrow_mut().pump(t_idle);
        assert_eq!(
            rt.session.as_ref().unwrap().state(),
            &PartySessionState::IdleHidden
        );
        assert_eq!(rt.idle_disconnects, 1);
        assert_eq!(host.borrow().welcomed_connections(), 0);

        // Tab returns at t = 5:10 -> silently auto-rejoins same MemberId!
        rt.on_visible(t_idle + 10_000);
        for ts in (t_idle + 10_000..=t_idle + 10_100).step_by(20) {
            let _ = rt.pump(ts);
            host.borrow_mut().pump(ts);
        }
        assert_eq!(
            rt.session.as_ref().unwrap().state(),
            &PartySessionState::Connected
        );
        assert_eq!(rt.session.as_ref().unwrap().member_id(), Some(orig_id));
        assert_eq!(rt.rejoins, 1);
        assert_eq!(host.borrow().welcomed_connections(), 1);

        // OS-frozen tab case: hidden at t_freeze, ZERO ticks delivered for 6 full minutes,
        // then visibility returns -> on_visible forces idle cleanup + silently auto-rejoins!
        let t_freeze = t_idle + 20_000;
        assert!(rt.on_hidden(t_freeze));
        let t_thaw = t_freeze + DEFAULT_HIDDEN_IDLE_MS + 60_000;
        rt.on_visible(t_thaw);
        for ts in (t_thaw..=t_thaw + 100).step_by(20) {
            let _ = rt.pump(ts);
            host.borrow_mut().pump(ts);
        }
        assert_eq!(
            rt.session.as_ref().unwrap().state(),
            &PartySessionState::Connected
        );
        assert_eq!(rt.session.as_ref().unwrap().member_id(), Some(orig_id));
        assert_eq!(rt.rejoins, 2);
        assert_eq!(host.borrow().welcomed_connections(), 1);

        // A visible AFK timeout disconnects only the party. Pumping background
        // events must never reconnect a suspended session or erase its token.
        let t_afk = t_thaw + 2_000;
        assert!(rt.pump_session(t_afk, true));
        host.borrow_mut().pump(t_afk);
        assert_eq!(host.borrow().welcomed_connections(), 0);
        assert!(rt.session.as_ref().unwrap().credentials().is_some());
        assert!(rt.pump_session(t_afk + 500, true));
        assert!(rt.pump(t_afk + 1_000));
        assert_eq!(rt.idle_disconnects, 3);
        assert_eq!(rt.rejoins, 2);
        rt.on_visible(t_afk + 1_500);
        for ts in (t_afk + 1_500..=t_afk + 1_600).step_by(20) {
            rt.pump(ts);
            host.borrow_mut().pump(ts);
        }
        assert_eq!(rt.session.as_ref().unwrap().member_id(), Some(orig_id));
        assert_eq!(rt.rejoins, 3);
        assert_eq!(host.borrow().welcomed_connections(), 1);
    }

    #[test]
    fn invite_link_party_switch_sends_leave_to_old_party() {
        use std::collections::BTreeMap;

        type SharedHost = Rc<RefCell<PartyHost<Loopback>>>;
        type HostMap = Rc<RefCell<BTreeMap<PartyCode, SharedHost>>>;

        struct MultiPartyEp {
            hosts: HostMap,
        }
        impl PartyEndpoint for MultiPartyEp {
            fn create(&mut self) {}
            fn poll_create(&mut self) -> Option<Result<(PartyCode, PartySecret), String>> {
                None
            }
            fn connect(&mut self, code: &PartyCode) -> AnyTransport {
                let (c, s) = Loopback::pair();
                if let Some(h) = self.hosts.borrow().get(code) {
                    h.borrow_mut().accept(s);
                }
                AnyTransport(Box::new(c))
            }
        }

        let make_host = |seed: u8| {
            let secret = PartySecret([seed; 16]);
            let cfg = PartyConfig::from_secret(secret);
            let code = cfg.code.clone();
            let mut n = seed;
            let host = Rc::new(RefCell::new(PartyHost::<Loopback>::new(
                cfg,
                Box::new(move || {
                    n = n.wrapping_add(1);
                    [n; 16]
                }),
            )));
            (code, host)
        };

        let (old_code, old_host) = make_host(0x31);
        let (new_code, new_host) = make_host(0x42);
        let hosts = Rc::new(RefCell::new(BTreeMap::from([
            (old_code.clone(), Rc::clone(&old_host)),
            (new_code.clone(), Rc::clone(&new_host)),
        ])));
        set_party_endpoint(Box::new(MultiPartyEp {
            hosts: Rc::clone(&hosts),
        }));

        // Alice (leader) and Bob both join the old party.
        let mut alice_old = PartyRuntime::new();
        alice_old.start_session(old_code.clone(), "Alice".into(), None, None, 1_000);
        let h_bob = Rc::clone(&old_host);
        let mut bob = PartySession::new(
            PartySessionConfig::new(old_code.clone(), "Bob"),
            Box::new(move |_c| {
                let (c, s) = Loopback::pair();
                h_bob.borrow_mut().accept(s);
                c
            }),
        );
        for t in (1_000..=1_100).step_by(20) {
            let _ = alice_old.pump(t);
            bob.pump(t);
            old_host.borrow_mut().pump(t);
        }
        assert_eq!(old_host.borrow().party().member_count(), 2);
        let alice_old_creds = alice_old
            .session
            .as_ref()
            .unwrap()
            .credentials()
            .expect("alice welcomed in old party");
        let alice_old_id = alice_old.session.as_ref().unwrap().member_id().unwrap();
        let bob_id = bob.member_id().unwrap();
        assert_eq!(old_host.borrow().party().state().leader, alice_old_id);

        // Simulate tab navigating to `#p=<new_code>`: old socket closes via pagehide (Alice becomes
        // Away in old_host, still occupying a member slot and holding leader for 10 min grace).
        alice_old.on_pagehide(1_200);
        old_host.borrow_mut().pump(1_200);
        assert_eq!(old_host.borrow().party().member_count(), 2);
        assert_eq!(old_host.borrow().party().state().leader, alice_old_id);

        // New page boots with invite for `new_code` while `sessionStorage` holds `alice_old_creds`.
        let mut rt = PartyRuntime::new();
        rt.boot_join(
            Some(new_code.clone()),
            Some(alice_old_creds),
            "Alice".into(),
            1_300,
        );
        assert!(rt.pending_leave.is_none() && rt.switch_from.is_some());
        rt.on_pagehide(1_301);
        assert!(rt.switch_from.is_some());
        rt.on_visible(1_302);
        for t in (1_300..=1_480).step_by(20) {
            let _ = rt.pump(t);
            if let Some(leave) = &rt.pending_leave {
                assert_eq!(leave.name, "Artificer");
            }
            old_host.borrow_mut().pump(t);
            new_host.borrow_mut().pump(t);
            bob.pump(t);
        }

        // Alice joined the new party cleanly AND old_host immediately dropped her + migrated leader.
        assert_eq!(
            rt.session.as_ref().unwrap().state(),
            &PartySessionState::Connected
        );
        assert_eq!(rt.session.as_ref().unwrap().code(), &new_code);
        assert!(
            rt.pending_leave.is_none(),
            "pending_leave should finish and drop"
        );
        assert_eq!(new_host.borrow().party().member_count(), 1);
        assert_eq!(
            old_host.borrow().party().member_count(),
            1,
            "old party must immediately drop the departing member instead of keeping a ghost"
        );
        assert_eq!(
            old_host.borrow().party().state().leader,
            bob_id,
            "leadership in old party must migrate immediately upon best-effort Leave"
        );
    }

    #[test]
    fn invite_link_party_switch_does_not_delay_when_old_party_unreachable_or_gone() {
        use std::cell::Cell;

        struct BlackholeTransport {
            closed: Rc<Cell<bool>>,
        }
        impl Transport for BlackholeTransport {
            fn send(&mut self, _bytes: &[u8]) -> Result<(), net::SendError> {
                Ok(())
            }
            fn poll(&mut self) -> Option<TransportEvent> {
                None
            }
            fn close(&mut self) {
                self.closed.set(true);
            }
        }

        struct RefusingOldTransport {
            opened: bool,
            refused: bool,
            expected_token: MemberToken,
            saw_hello_without_secret: Rc<Cell<bool>>,
        }
        impl Transport for RefusingOldTransport {
            fn send(&mut self, bytes: &[u8]) -> Result<(), net::SendError> {
                if let Ok(PartyClientMsg::Hello { token, secret, .. }) =
                    proto::decode_party_client(bytes)
                {
                    assert_eq!(token.as_ref(), Some(&self.expected_token));
                    assert!(
                        secret.is_none(),
                        "best-effort Leave must never send PartySecret (must not cold-revive)"
                    );
                    self.saw_hello_without_secret.set(true);
                    self.refused = true;
                }
                Ok(())
            }
            fn poll(&mut self) -> Option<TransportEvent> {
                if !self.opened {
                    self.opened = true;
                    return Some(TransportEvent::Open);
                }
                if self.refused {
                    self.refused = false;
                    return Some(TransportEvent::Message(encode(&PartyServerMsg::Error {
                        code: PartyErrorCode::PartyNotFound,
                    })));
                }
                None
            }
            fn close(&mut self) {}
        }

        enum OldMode {
            Blackhole(Rc<Cell<bool>>),
            RefuseNotFound {
                expected_token: MemberToken,
                saw_hello_without_secret: Rc<Cell<bool>>,
            },
        }
        struct SwitchEp {
            old_code: PartyCode,
            old_mode: OldMode,
            new_host: Rc<RefCell<PartyHost<Loopback>>>,
        }
        impl PartyEndpoint for SwitchEp {
            fn create(&mut self) {}
            fn poll_create(&mut self) -> Option<Result<(PartyCode, PartySecret), String>> {
                None
            }
            fn connect(&mut self, code: &PartyCode) -> AnyTransport {
                if *code == self.old_code {
                    match &self.old_mode {
                        OldMode::Blackhole(closed) => AnyTransport(Box::new(BlackholeTransport {
                            closed: Rc::clone(closed),
                        })),
                        OldMode::RefuseNotFound {
                            expected_token,
                            saw_hello_without_secret,
                        } => AnyTransport(Box::new(RefusingOldTransport {
                            opened: false,
                            refused: false,
                            expected_token: expected_token.clone(),
                            saw_hello_without_secret: Rc::clone(saw_hello_without_secret),
                        })),
                    }
                } else {
                    let (c, s) = Loopback::pair();
                    self.new_host.borrow_mut().accept(s);
                    AnyTransport(Box::new(c))
                }
            }
        }

        let old_secret = PartySecret([0x51; 16]);
        let old_code = derive_party_code(&old_secret);
        let old_creds = PartyCredentials {
            code: old_code.clone(),
            token: MemberToken([0xAB; 16]),
            secret: old_secret,
        };

        let make_new_host = |seed: u8| {
            let cfg = PartyConfig::from_secret(PartySecret([seed; 16]));
            let code = cfg.code.clone();
            let mut n = seed;
            let host = Rc::new(RefCell::new(PartyHost::<Loopback>::new(
                cfg,
                Box::new(move || {
                    n = n.wrapping_add(1);
                    [n; 16]
                }),
            )));
            (code, host)
        };

        // Case (a): old party/relay is completely unreachable (blackhole socket never opens).
        let (new_code_a, new_host_a) = make_new_host(0x61);
        let bh_closed = Rc::new(Cell::new(false));
        set_party_endpoint(Box::new(SwitchEp {
            old_code: old_code.clone(),
            old_mode: OldMode::Blackhole(Rc::clone(&bh_closed)),
            new_host: Rc::clone(&new_host_a),
        }));
        let mut rt = PartyRuntime::new();
        rt.boot_join(
            Some(new_code_a.clone()),
            Some(old_creds.clone()),
            "Alice".into(),
            1_000,
        );
        for t in (1_000..=1_100).step_by(20) {
            let _ = rt.pump(t);
            new_host_a.borrow_mut().pump(t);
        }
        // New party connects within 100ms — zero delay from the hanging old socket!
        assert_eq!(
            rt.session.as_ref().unwrap().state(),
            &PartySessionState::Connected
        );
        assert_eq!(rt.session.as_ref().unwrap().code(), &new_code_a);
        let evs = rt.drain_ui_events();
        assert!(
            evs.iter()
                .any(|a| matches!(a, UiAction::Party(PartyUiEvent::Welcome { .. }))),
            "expected Welcome, got {evs:?}"
        );
        assert!(
            !evs.iter().any(|a| matches!(
                a,
                UiAction::Party(PartyUiEvent::Error(_) | PartyUiEvent::Failed(_))
            )),
            "unreachable old party must not emit UI errors: {evs:?}"
        );
        assert!(rt.pending_leave.is_some());
        // Once BEST_EFFORT_LEAVE_TIMEOUT_MS elapses, the hanging background socket closes cleanly.
        let _ = rt.pump(1_100 + BEST_EFFORT_LEAVE_TIMEOUT_MS);
        assert!(rt.pending_leave.is_none());
        assert!(bh_closed.get());
        assert_eq!(
            rt.session.as_ref().unwrap().state(),
            &PartySessionState::Connected
        );

        // Case (b): old party is gone (`PartyNotFound`) — never sends secret, never emits error.
        let (new_code_b, new_host_b) = make_new_host(0x72);
        let saw_hello = Rc::new(Cell::new(false));
        set_party_endpoint(Box::new(SwitchEp {
            old_code,
            old_mode: OldMode::RefuseNotFound {
                expected_token: old_creds.token.clone(),
                saw_hello_without_secret: Rc::clone(&saw_hello),
            },
            new_host: Rc::clone(&new_host_b),
        }));
        let mut rt2 = PartyRuntime::new();
        rt2.boot_join(
            Some(new_code_b.clone()),
            Some(old_creds),
            "Alice".into(),
            2_000,
        );
        for t in (2_000..=2_100).step_by(20) {
            let _ = rt2.pump(t);
            new_host_b.borrow_mut().pump(t);
        }
        assert!(saw_hello.get());
        assert!(rt2.pending_leave.is_none());
        assert_eq!(
            rt2.session.as_ref().unwrap().state(),
            &PartySessionState::Connected
        );
        assert_eq!(rt2.session.as_ref().unwrap().code(), &new_code_b);
        let evs2 = rt2.drain_ui_events();
        assert!(
            !evs2.iter().any(|a| matches!(
                a,
                UiAction::Party(PartyUiEvent::Error(_) | PartyUiEvent::Failed(_))
            )),
            "gone old party must not emit UI errors: {evs2:?}"
        );
    }
}

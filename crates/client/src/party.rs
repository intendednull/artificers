//! Client integration for the global persistent party layer (`Party-2`, `docs/handoff/hub-spec.md` §4).
//!
//! - Drives [`net::PartySession`] on a second WebSocket (`/ws/party?party=<code>`) via
//!   `POST /api/parties`, independent of room/match WebSockets.
//! - Parses and immediately scrubs party invite links (`?party=<code>&secret=<hex>`, `?party=<code>`,
//!   `#p=<code>`) via `history.replaceState` so secrets never linger in browser history or screenshots.
//! - Persists reconnect credentials (`{code, token, secret, origin, saved_at_ms}`) in tab-scoped
//!   `sessionStorage` (`runebreak.party.v1`) with origin check, constant-time `verify_party_secret`,
//!   and 12-hour TTL; cleared on explicit Leave, Kick, or fatal auth refusal. Never logs tokens or
//!   secrets.
//! - Enforces the mandatory 5-minute hidden-tab idle disconnect + silent auto-rejoin via
//!   `party.js` (`visibilitychange` + wall-clock `Date.now()` + inline Blob Web Worker heartbeat),
//!   so hidden tabs reliably close their socket even when browsers freeze Bevy `Update` / rAF.

use std::cell::RefCell;

use bevy::prelude::*;
use net::{
    DEFAULT_HIDDEN_IDLE_MS, PartyCredentials, PartyEvent, PartyFailure, PartySession,
    PartySessionConfig, PartySessionState,
};
use proto::{
    ActivityKind, MemberToken, PartyCode, PartyErrorCode, PartySecret, normalize_party_code,
    valid_party_name, verify_party_secret,
};
use serde_json::{Value, json};
use ui::shell::{LoopbackParty, PartyService};
use ui::{PartyOp, PartyUiEvent, UiAction};

use crate::play::Mode;
use crate::relay_link::AnyTransport;

/// Maximum age of stored party credentials before automatic eviction (12 hours; hub-spec §0:
/// no storage of parties across days).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub const MAX_PARTY_CRED_AGE_MS: u64 = 12 * 60 * 60 * 1_000;

/// Minimum test-only hidden-tab idle timeout (ms). Never exceeds [`DEFAULT_HIDDEN_IDLE_MS`].
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub const MIN_HIDDEN_IDLE_MS: u64 = 200;

/// Maximum buffered UI events between frames.
const MAX_PENDING_EVENTS: usize = 64;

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

/// Parses the JSON returned by `party_take_url_invite()` (`{"party":"...","secret":"..."}`).
/// Verifies `secret` against `code` in constant time; drops mismatched secrets cleanly.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn parse_boot_invite_json(raw: &str) -> Option<(PartyCode, Option<PartySecret>)> {
    if raw.is_empty() {
        return None;
    }
    let v: Value = serde_json::from_str(raw).ok()?;
    let code = v
        .get("party")
        .and_then(Value::as_str)
        .and_then(normalize_party_code)?;
    let secret = v
        .get("secret")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .and_then(PartySecret::from_hex)
        .filter(|sec| verify_party_secret(&code, sec));
    Some((code, secret))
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
        std::env::var("RUNEBREAK_RELAY")
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| {
                std::env::var("BRIMSTROKE_RELAY")
                    .ok()
                    .filter(|v| !v.is_empty())
            })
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

struct PartyRuntime {
    creating_name: Option<String>,
    session: Option<PartySession<AnyTransport>>,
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
            creating_name: None,
            session: None,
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
        if self.pending_events.len() < MAX_PENDING_EVENTS {
            self.pending_events.push(ev);
        }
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

    fn leave(&mut self) {
        self.creating_name = None;
        if let Some(mut s) = self.session.take() {
            s.leave();
        }
        web::storage_clear();
        web::set_worker_active(false);
        self.sync_telemetry();
    }

    fn send_op(&mut self, op: &PartyOp, raw_now: u64) {
        match op {
            PartyOp::Create { name } => self.start_create(name.clone()),
            PartyOp::Join { code, name, secret } => {
                // If we already hold stored sessionStorage creds for this exact code, reuse the
                // token & secret so clicking/pasting our own invite link reclaims our slot cleanly.
                let (tok, sec) = match web::storage_load(raw_now) {
                    Some(creds) if creds.code == *code => {
                        (Some(creds.token), secret.clone().or(Some(creds.secret)))
                    }
                    _ => (None, secret.clone()),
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

        if let Some(s) = &mut self.session {
            s.pump(now);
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
        let now = self.monotonic_now(raw_now);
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
                    }
                }
                PartyEvent::ActivityResolved { .. } | PartyEvent::Draining => {}
            }
        }

        if clear_storage {
            web::storage_clear();
        } else if save_creds && let Some(c) = creds {
            web::storage_save(&c, now);
        }
        if drop_session {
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

/// Called once at browser startup (after `UiViewPlugin` creates `Core`):
/// 1. Consumes any `?party=<code>&secret=<hex>` or `#p=<code>` URL invite (already scrubbed from
///    the URL bar via `history.replaceState`) and auto-joins that party.
/// 2. Otherwise checks `sessionStorage` (`runebreak.party.v1`) and silently auto-rejoins with the
///    persisted `(code, token, secret)`.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn boot_auto_join(default_name: &str) {
    let now = web::now_ms();
    let name = if valid_party_name(default_name) {
        default_name.to_owned()
    } else {
        "Artificer".to_owned()
    };

    if let Some((code, secret)) = web::take_url_invite() {
        let (tok, sec) = match web::storage_load(now) {
            Some(creds) if creds.code == code => (Some(creds.token), secret.or(Some(creds.secret))),
            _ => (None, secret),
        };
        PARTY.with(|p| p.borrow_mut().start_session(code, name, tok, sec, now));
        return;
    }

    if let Some(creds) = web::storage_load(now) {
        PARTY.with(|p| {
            p.borrow_mut().start_session(
                creds.code,
                name,
                Some(creds.token),
                Some(creds.secret),
                now,
            );
        });
    }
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
/// Defers initial URL-invite / `sessionStorage` auto-join until the 2nd `Update` frame (after
/// Bevy's first-frame shader/pipeline compilation finishes) so the WebSocket connect handshake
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
        if boot.frames >= 2 {
            boot.done = true;
            #[cfg(target_arch = "wasm32")]
            {
                let (is_real, default_name) = crate::ui_view::core::with(|c| {
                    let name = c
                        .shell
                        .snapshot()
                        .nodes
                        .get(&ui::ids::BADGE_TITLE_PROFILE_PREVIEW.id())
                        .map(|n| n.label.clone())
                        .unwrap_or_else(|| "Artificer".to_owned());
                    (c.mode == Mode::Real, name)
                });
                if is_real {
                    boot_auto_join(&default_name);
                }
            }
        }
    }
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
    use proto::{PartyCode, PartySecret};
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
        fn party_is_hidden() -> bool;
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
            PARTY
                .try_with(|p| {
                    p.try_borrow_mut()
                        .map(|mut p| p.on_hidden(ts.max(0.0) as u64))
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        });
        let on_visible = Closure::<dyn FnMut(f64)>::new(|ts: f64| {
            let _ = PARTY.try_with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    p.on_visible(ts.max(0.0) as u64);
                }
            });
        });
        let on_timer_tick = Closure::<dyn FnMut(f64) -> bool>::new(|ts: f64| {
            PARTY
                .try_with(|p| {
                    p.try_borrow_mut()
                        .map(|mut p| p.pump(ts.max(0.0) as u64))
                        .unwrap_or(true)
                })
                .unwrap_or(true)
        });
        let on_page_hide = Closure::<dyn FnMut(f64)>::new(|ts: f64| {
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

    pub fn take_url_invite() -> Option<(PartyCode, Option<PartySecret>)> {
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
    use proto::{PartyCode, PartySecret};

    pub fn init() {}

    pub fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }

    #[allow(dead_code)]
    pub fn take_url_invite() -> Option<(PartyCode, Option<PartySecret>)> {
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
        let json = format_party_record(&creds, "https://runebreak.fly.dev", t0);

        // Valid within TTL & same origin.
        assert_eq!(
            parse_party_record(&json, "https://runebreak.fly.dev", t0 + 60_000),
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
                "https://runebreak.fly.dev",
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
        let tampered = format_party_record(&bad_creds, "https://runebreak.fly.dev", t0);
        assert_eq!(
            parse_party_record(&tampered, "https://runebreak.fly.dev", t0),
            PartyCredParse::Malformed
        );

        // Debug redaction check: neither secret nor token hex ever leaks into Debug formatting.
        let dbg = format!("{creds:?}");
        assert!(!dbg.contains(&secret.to_hex()));
        assert!(!dbg.contains(&creds.token.to_hex()));
        assert!(dbg.contains("[REDACTED]"));
    }

    #[test]
    fn boot_invite_json_parses_and_verifies_secret() {
        let secret = PartySecret([0x77; 16]);
        let code = derive_party_code(&secret);
        let ok_json = json!({ "party": code.0, "secret": secret.to_hex() }).to_string();
        assert_eq!(
            parse_boot_invite_json(&ok_json),
            Some((code.clone(), Some(secret)))
        );

        let wrong_sec = json!({
            "party": code.0,
            "secret": PartySecret([0x88; 16]).to_hex()
        })
        .to_string();
        assert_eq!(
            parse_boot_invite_json(&wrong_sec),
            Some((code.clone(), None))
        );

        let code_only = json!({ "party": code.0.to_lowercase(), "secret": "" }).to_string();
        assert_eq!(parse_boot_invite_json(&code_only), Some((code, None)));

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
            party_ws_url("https://runebreak.fly.dev/", &code),
            format!("wss://runebreak.fly.dev/ws/party?party={}", code.0)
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
    }
}

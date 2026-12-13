//! Relay party registry, sibling ownership/revival tie-breaking, drain handoff, and per-IP
//! rate limiting (`docs/handoff/hub-spec.md` §4).
//!
//! Each live party runs as a local task on a dedicated thread (`relay-parties`), mirroring
//! [`crate::rooms`]. HTTP/WS handlers on the main tokio runtime reach parties through [`Parties`].
//!
//! # Security notes (hub-spec §4.7)
//!
//! - Secrets, member tokens, and clear invite codes are NEVER logged: logs print only a
//!   non-reversible 8-hex-char BLAKE3 fingerprint (`party_code_log_id`).
//! - Party code verification against `PartySecret` uses `proto::verify_party_secret` (BLAKE3 +
//!   `subtle::ConstantTimeEq`).
//! - Per-IP rate limiters bucket IPv4 by `/32` and IPv6 by `/64`, never clear the table when full
//!   (evict oldest non-blocked entry or fail-closed), and allow valid-token reconnects through
//!   shared NAT without creating an enumeration oracle.
//! - Retired codes (up to 8 per party) remain registered as aliases in [`Parties`] so offline
//!   non-kicked members reclaim their slot and receive rotated credentials, while kicked members
//!   cannot hijack or revive the old code while the party is alive.
//! - Unjoined parties expire after 30 s (`UNJOINED_PARTY_TTL_MS`), and un-welcomed sockets time
//!   out after 10 s (`FIRST_MESSAGE_TIMEOUT`) with Ping/Pong NOT resetting the hello deadline.
//! - Private `/internal/owns?party=` and `/internal/adopt?party=` live ONLY on the private 6PN
//!   listener (`fly-local-6pn`).

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use net::{CloseReason, PartyHost, PartyHostEvent, SendError, Transport, TransportEvent};
use proto::{
    PARTY_MAX_MSG, PARTY_PROTO_VERSION, PartyClientMsg, PartyCode, PartyConfig, PartyCore,
    PartyErrorCode, PartySecret, PartyServerMsg, decode_party_client, decode_party_server,
    derive_party_code, encode, normalize_party_code, party_code_log_id, verify_party_secret,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinSet;

use crate::chan::{FIRST_MESSAGE_TIMEOUT, close_gracefully};
use crate::rooms::{AdoptRefuse, Clock, Entropy, ROOM_IDLE_TTL_MS};
use crate::siblings::{ADOPT_TIMEOUT, AdoptOutcome, Siblings};

/// Idle TTL for a party that had members and is now empty (hub-spec §4.2: 150 s).
pub const PARTY_IDLE_TTL_MS: u64 = ROOM_IDLE_TTL_MS;
/// Short TTL for a created/revived party that nobody ever joined (H2: 30 s).
pub const UNJOINED_PARTY_TTL_MS: u64 = 30_000;
/// Party tasks pump at least this often (leave/leader grace, idle expiry, tie-break).
const TICK: Duration = Duration::from_millis(100);
/// Per-sibling internal probe timeout (matches `siblings.rs`).
const ASK_TIMEOUT: Duration = Duration::from_millis(1500);
/// Sibling cache TTL and hard entry bound.
const CACHE_TTL: Duration = Duration::from_secs(30);
const CACHE_MAX: usize = 4096;
/// Largest internal HTTP response body read from a sibling.
const MAX_INTERNAL_RESPONSE: usize = 4096;
/// Bounded per-direction frame queue for one party WebSocket.
const WS_QUEUE: usize = 128;
/// Periodic post-revival sibling tie-break cadence (M4): first check at 250 ms, then every 3 s
/// during the first 30 s, and every 15 s thereafter.
const REVIVAL_FIRST_RECHECK_MS: u64 = 250;
const REVIVAL_FAST_RECHECK_MS: u64 = 3_000;
const REVIVAL_FAST_WINDOW_MS: u64 = 30_000;
const REVIVAL_STEADY_RECHECK_MS: u64 = 15_000;
/// Largest accepted `POST /api/parties/revive` JSON request body.
pub const MAX_REVIVE_BODY: usize = 1024;
/// Largest accepted `POST /internal/adopt?party=` handoff payload.
pub const MAX_PARTY_ADOPT_BODY: usize = 64 * 1024;
/// Default soft cap on parties per Machine.
pub const DEFAULT_MAX_PARTIES: usize = 300;
/// Max tracked IP keys per rate limiter (bounds memory under prefix floods).
pub const MAX_RATE_IPS: usize = 4096;

// ---------------------------------------------------------------------------------------------
// Per-IP rate limiting (IPv4 /32, IPv6 /64, evict-oldest / fail-closed)

/// Rate-limit key: IPv4 `/32` or IPv6 `/64` prefix (H2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum IpKey {
    V4([u8; 4]),
    V6Prefix([u8; 8]),
}

fn ip_key(ip: IpAddr) -> IpKey {
    match ip {
        IpAddr::V4(v4) => IpKey::V4(v4.octets()),
        IpAddr::V6(v6) => {
            let octets = v6.octets();
            let mut prefix = [0u8; 8];
            prefix.copy_from_slice(&octets[..8]);
            IpKey::V6Prefix(prefix)
        }
    }
}

/// Configurable per-IP fixed-window limits for party endpoints.
#[derive(Clone, Copy, Debug)]
pub struct PartyRateLimits {
    pub window: Duration,
    /// `POST /api/parties` + WS cold revivals per IP/64 per window.
    pub create_per_window: u32,
    /// `GET /ws/party` upgrades per IP/64 per window.
    pub connect_per_window: u32,
    /// Failed `PartyHello` / `POST /api/parties/revive` auth attempts per IP/64 per window.
    pub auth_failures_per_window: u32,
}

impl Default for PartyRateLimits {
    fn default() -> PartyRateLimits {
        PartyRateLimits {
            window: Duration::from_secs(60),
            create_per_window: 15,
            connect_per_window: 60,
            auth_failures_per_window: 10,
        }
    }
}

struct WindowEntry {
    count: u32,
    started: Instant,
}

struct IpWindowLimiter {
    max_entries: usize,
    entries: Mutex<BTreeMap<IpKey, WindowEntry>>,
}

impl IpWindowLimiter {
    fn new(max_entries: usize) -> IpWindowLimiter {
        IpWindowLimiter {
            max_entries: max_entries.max(1),
            entries: Mutex::new(BTreeMap::new()),
        }
    }

    fn is_blocked(&self, ip: IpAddr, limit: u32, window: Duration) -> bool {
        if limit == 0 {
            return true;
        }
        let key = ip_key(ip);
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = map.get(&key) {
            return e.started.elapsed() < window && e.count >= limit;
        }
        // Fail-closed if the table is completely saturated with active blocked attackers (H2).
        if map.len() >= self.max_entries {
            let all_active_blocked = map
                .values()
                .all(|e| e.started.elapsed() < window && e.count >= limit);
            if all_active_blocked {
                return true;
            }
        }
        false
    }

    /// Increments `ip`'s counter in the current window. Returns `true` if allowed (`<= limit`).
    /// Never clears the whole table when full: sweeps expired entries, then evicts only the
    /// oldest non-blocked entry, or fails closed if every slot is actively saturated (H2).
    fn check_and_record(&self, ip: IpAddr, limit: u32, window: Duration) -> bool {
        if limit == 0 {
            return false;
        }
        let key = ip_key(ip);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if !map.contains_key(&key) && map.len() >= self.max_entries {
            map.retain(|_, e| now.duration_since(e.started) < window);
            if map.len() >= self.max_entries {
                let evict = map
                    .iter()
                    .filter(|(_, e)| e.count < limit)
                    .min_by_key(|(_, e)| e.started)
                    .map(|(k, _)| *k);
                match evict {
                    Some(old) => {
                        map.remove(&old);
                    }
                    // All slots actively rate-limited: fail-closed so attackers cannot wipe blocks.
                    None => return false,
                }
            }
        }
        let entry = map.entry(key).or_insert(WindowEntry {
            count: 0,
            started: now,
        });
        if now.duration_since(entry.started) >= window {
            entry.count = 0;
            entry.started = now;
        }
        if entry.count >= limit {
            return false;
        }
        entry.count += 1;
        true
    }

    fn record_failure(&self, ip: IpAddr, limit: u32, window: Duration) {
        let key = ip_key(ip);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if !map.contains_key(&key) && map.len() >= self.max_entries {
            map.retain(|_, e| now.duration_since(e.started) < window);
            if map.len() >= self.max_entries {
                let evict = map
                    .iter()
                    .filter(|(_, e)| e.count < limit)
                    .min_by_key(|(_, e)| e.started)
                    .map(|(k, _)| *k);
                match evict {
                    Some(old) => {
                        map.remove(&old);
                    }
                    // Table is 100% actively blocked entries: keep them all (fail-closed).
                    None => return,
                }
            }
        }
        let entry = map.entry(key).or_insert(WindowEntry {
            count: 0,
            started: now,
        });
        if now.duration_since(entry.started) >= window {
            entry.count = 0;
            entry.started = now;
        }
        entry.count = entry.count.saturating_add(1);
    }
}

/// Combined per-IP rate limiters for all party endpoints.
pub struct PartyLimiter {
    limits: Mutex<PartyRateLimits>,
    creates: IpWindowLimiter,
    connects: IpWindowLimiter,
    auth_failures: IpWindowLimiter,
}

impl PartyLimiter {
    pub fn new(limits: PartyRateLimits) -> PartyLimiter {
        PartyLimiter::with_capacity(limits, MAX_RATE_IPS)
    }

    fn with_capacity(limits: PartyRateLimits, max_entries: usize) -> PartyLimiter {
        PartyLimiter {
            limits: Mutex::new(limits),
            creates: IpWindowLimiter::new(max_entries),
            connects: IpWindowLimiter::new(max_entries),
            auth_failures: IpWindowLimiter::new(max_entries),
        }
    }

    pub fn set_limits(&self, limits: PartyRateLimits) {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner()) = limits;
    }

    fn limits(&self) -> PartyRateLimits {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn allow_create(&self, ip: IpAddr) -> bool {
        let l = self.limits();
        self.creates
            .check_and_record(ip, l.create_per_window, l.window)
    }

    /// Bounds raw WebSocket connection rate per IP/64. Intentionally does NOT block on
    /// `auth_failures` so legitimate users on a shared NAT can always reconnect with a valid
    /// `MemberToken`; unauthenticated/failed attempts are throttled post-upgrade with zero
    /// existence oracle (L3).
    pub fn allow_connect(&self, ip: IpAddr) -> bool {
        let l = self.limits();
        self.connects
            .check_and_record(ip, l.connect_per_window, l.window)
    }

    pub fn is_auth_blocked(&self, ip: IpAddr) -> bool {
        let l = self.limits();
        self.auth_failures
            .is_blocked(ip, l.auth_failures_per_window, l.window)
    }

    pub fn record_auth_failure(&self, ip: IpAddr) {
        let l = self.limits();
        self.auth_failures
            .record_failure(ip, l.auth_failures_per_window, l.window);
    }
}

// ---------------------------------------------------------------------------------------------
// Minimal zero-dependency JSON parser for `POST /api/parties/revive`

/// Parses a flat JSON object `{"party":"<13-char>","secret":"<32-hex>"}`.
/// Rejects unknown/escaped/oversized payloads without adding any crate dependency to `relay`.
pub fn parse_revive_json(body: &[u8]) -> Option<(PartyCode, PartySecret)> {
    if body.len() > MAX_REVIVE_BODY {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?.trim();
    let inner = text.strip_prefix('{')?.strip_suffix('}')?.trim();
    let mut party_raw: Option<&str> = None;
    let mut secret_raw: Option<&str> = None;
    for part in inner.split(',') {
        let (k, v) = part.split_once(':')?;
        let k = parse_plain_json_string(k.trim())?;
        let v = parse_plain_json_string(v.trim())?;
        match k {
            "party" => {
                if party_raw.replace(v).is_some() {
                    return None;
                }
            }
            "secret" => {
                if secret_raw.replace(v).is_some() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let code = normalize_party_code(party_raw?)?;
    let secret = PartySecret::from_hex(secret_raw?)?;
    Some((code, secret))
}

fn parse_plain_json_string(s: &str) -> Option<&str> {
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    if inner
        .bytes()
        .any(|b| b == b'"' || b == b'\\' || b < 0x20 || b == 0x7f)
    {
        return None;
    }
    Some(inner)
}

// ---------------------------------------------------------------------------------------------
// PartyChanTransport / PartySocketEnds

pub struct PartyChanTransport {
    inbound: mpsc::Receiver<TransportEvent>,
    outbound: Option<mpsc::Sender<Vec<u8>>>,
    done: bool,
    closing: bool,
}

pub struct PartySocketEnds {
    inbound: mpsc::Sender<TransportEvent>,
    outbound: mpsc::Receiver<Vec<u8>>,
    wake: Arc<Notify>,
    hello_timeout: Duration,
}

fn party_channel(
    wake: Arc<Notify>,
    hello_timeout: Duration,
) -> (PartyChanTransport, PartySocketEnds) {
    let (in_tx, in_rx) = mpsc::channel(WS_QUEUE);
    let (out_tx, out_rx) = mpsc::channel(WS_QUEUE);
    (
        PartyChanTransport {
            inbound: in_rx,
            outbound: Some(out_tx),
            done: false,
            closing: false,
        },
        PartySocketEnds {
            inbound: in_tx,
            outbound: out_rx,
            wake,
            hello_timeout,
        },
    )
}

impl Transport for PartyChanTransport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        match &self.outbound {
            Some(tx) if !self.done => tx.try_send(bytes.to_vec()).map_err(|_| SendError),
            _ => Err(SendError),
        }
    }

    fn poll(&mut self) -> Option<TransportEvent> {
        if self.done {
            return None;
        }
        if self.closing {
            self.done = true;
            return Some(TransportEvent::Closed(CloseReason::Local));
        }
        match self.inbound.try_recv() {
            Ok(ev) => {
                if let TransportEvent::Closed(_) = ev {
                    self.done = true;
                }
                Some(ev)
            }
            Err(mpsc::error::TryRecvError::Empty) => None,
            Err(mpsc::error::TryRecvError::Disconnected) => {
                self.done = true;
                Some(TransportEvent::Closed(CloseReason::Remote))
            }
        }
    }

    fn close(&mut self) {
        self.outbound = None;
        if !self.done {
            self.closing = true;
        }
    }
}

impl PartySocketEnds {
    async fn deliver(&self, ev: TransportEvent) -> bool {
        let ok = self.inbound.send(ev).await.is_ok();
        self.wake.notify_one();
        ok
    }

    /// Pumps a party WebSocket, optionally injecting an already-read first binary frame.
    ///
    /// - **H3:** `heard` is set ONLY when a Binary or Text data frame arrives (NOT on Ping/Pong!),
    ///   so an idle connection spamming Ping frames is closed at `hello_timeout`.
    /// - **L3:** When `mask_auth_errors` is `true` (IP is auth-throttled on a shared NAT and only
    ///   allowed through to try a valid-token reconnect), any auth/existence refusal from
    ///   `PartyCore` is rewritten to `PartyErrorCode::RateLimited` so attackers get zero oracle.
    pub async fn run_with_hook(
        mut self,
        mut ws: WebSocket,
        initial_frame: Option<Vec<u8>>,
        mask_auth_errors: bool,
        mut on_first_outcome: impl FnMut(&PartyServerMsg),
    ) {
        if !self.deliver(TransportEvent::Open).await {
            return;
        }
        let mut heard = false;
        if let Some(frame) = initial_frame {
            heard = true;
            if !self.deliver(TransportEvent::Message(frame)).await {
                return;
            }
        }
        let mut logged = false;
        let hello_deadline = tokio::time::Instant::now() + self.hello_timeout;
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(hello_deadline), if !heard => {
                    close_gracefully(ws).await;
                    self.deliver(TransportEvent::Closed(CloseReason::Error("no hello".into())))
                        .await;
                    return;
                }
                m = ws.recv() => {
                    if matches!(m, Some(Ok(Message::Binary(_) | Message::Text(_)))) {
                        heard = true;
                    }
                    if !self.on_recv(m).await {
                        return;
                    }
                }
                out = self.outbound.recv() => match out {
                    Some(mut bytes) => {
                        if !logged
                            && let Ok(msg) = decode_party_server(&bytes)
                            && matches!(msg, PartyServerMsg::Welcome { .. } | PartyServerMsg::Error { .. })
                        {
                            logged = true;
                            on_first_outcome(&msg);
                            if mask_auth_errors
                                && matches!(
                                    msg,
                                    PartyServerMsg::Error {
                                        code: PartyErrorCode::PartyNotFound
                                            | PartyErrorCode::BadToken
                                            | PartyErrorCode::BadRevivalProof
                                            | PartyErrorCode::PartyClosed
                                            | PartyErrorCode::PartyFull,
                                    }
                                )
                            {
                                bytes = encode(&PartyServerMsg::Error {
                                    code: PartyErrorCode::RateLimited,
                                });
                            }
                        }
                        if let Err(e) = ws.send(Message::Binary(bytes.into())).await {
                            self.deliver(TransportEvent::Closed(CloseReason::Error(e.to_string())))
                                .await;
                            return;
                        }
                    }
                    None => return close_gracefully(ws).await,
                },
            }
        }
    }

    async fn on_recv(&mut self, m: Option<Result<Message, axum::Error>>) -> bool {
        match m {
            Some(Ok(Message::Binary(b))) => self.deliver(TransportEvent::Message(b.to_vec())).await,
            Some(Ok(Message::Text(t))) => {
                self.deliver(TransportEvent::Message(t.as_str().as_bytes().to_vec()))
                    .await
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => true,
            Some(Ok(Message::Close(_))) | None => {
                self.deliver(TransportEvent::Closed(CloseReason::Remote))
                    .await;
                false
            }
            Some(Err(e)) => {
                self.deliver(TransportEvent::Closed(CloseReason::Error(e.to_string())))
                    .await;
                false
            }
        }
    }
}

/// Reads the first data frame on a WebSocket within `timeout`, ignoring Ping/Pong frames (H3).
pub async fn read_first_data_frame(
    ws: &mut WebSocket,
    timeout: Duration,
) -> Option<Result<Vec<u8>, PartyErrorCode>> {
    let recv = tokio::time::timeout(timeout, async {
        loop {
            match ws.recv().await {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                other => return other,
            }
        }
    })
    .await;
    match recv {
        Ok(Some(Ok(Message::Binary(b)))) => {
            if b.len() > PARTY_MAX_MSG as usize {
                Some(Err(PartyErrorCode::TooLarge))
            } else {
                Some(Ok(b.to_vec()))
            }
        }
        Ok(Some(Ok(Message::Text(_)))) => Some(Err(PartyErrorCode::Malformed)),
        _ => None,
    }
}

/// Result of inspecting the first frame of a WebSocket connecting to a party not currently in memory.
pub enum FirstWsFrame {
    Revive {
        code: PartyCode,
        secret: PartySecret,
        raw: Vec<u8>,
    },
    Error(PartyErrorCode),
    Closed,
}

pub async fn read_first_revive_frame(
    ws: &mut WebSocket,
    expected_code: Option<&PartyCode>,
    timeout: Duration,
) -> FirstWsFrame {
    let raw = match read_first_data_frame(ws, timeout).await {
        Some(Ok(b)) => b,
        Some(Err(e)) => return FirstWsFrame::Error(e),
        None => return FirstWsFrame::Closed,
    };
    let msg = match decode_party_client(&raw) {
        Ok(m) => m,
        Err(e) => return FirstWsFrame::Error(e),
    };
    let PartyClientMsg::Hello {
        proto,
        code,
        secret,
        ..
    } = msg
    else {
        return FirstWsFrame::Error(PartyErrorCode::Malformed);
    };
    if proto != PARTY_PROTO_VERSION {
        return FirstWsFrame::Error(PartyErrorCode::VersionMismatch);
    }
    let Some(norm_code) = normalize_party_code(&code.0) else {
        return FirstWsFrame::Error(PartyErrorCode::PartyNotFound);
    };
    if let Some(url_code) = expected_code
        && *url_code != norm_code
    {
        return FirstWsFrame::Error(PartyErrorCode::PartyNotFound);
    }
    match secret {
        Some(sec) => {
            if verify_party_secret(&norm_code, &sec) {
                FirstWsFrame::Revive {
                    code: norm_code,
                    secret: sec,
                    raw,
                }
            } else {
                FirstWsFrame::Error(PartyErrorCode::BadRevivalProof)
            }
        }
        None => FirstWsFrame::Error(PartyErrorCode::PartyNotFound),
    }
}

/// Sends one `PartyServerMsg::Error` frame and closes the WebSocket gracefully.
pub async fn send_party_error_and_close(mut ws: WebSocket, code: PartyErrorCode) {
    let bytes = encode(&PartyServerMsg::Error { code });
    let _ = ws.send(Message::Binary(bytes.into())).await;
    close_gracefully(ws).await;
}

// ---------------------------------------------------------------------------------------------
// Sibling party ownership discovery & drain adoption (private 6PN ONLY)

async fn sibling_addrs(siblings: &Siblings) -> Vec<SocketAddr> {
    match siblings {
        Siblings::None => Vec::new(),
        Siblings::Static(list) => {
            let mut out = Vec::new();
            for a in list {
                if let Ok(it) = tokio::net::lookup_host(a.as_str()).await {
                    out.extend(it.take(1));
                }
            }
            out
        }
        Siblings::FlyDns { app, port } => {
            match tokio::net::lookup_host((format!("{app}.internal").as_str(), *port)).await {
                Ok(it) => it.collect(),
                Err(_) => Vec::new(),
            }
        }
    }
}

/// Posts an exported party payload to the first sibling that accepts `POST /internal/adopt?party=`.
/// Never logs `body` (contains member tokens and party secret).
pub async fn adopt_party_with_timeout(
    siblings: &Siblings,
    code: &str,
    body: &[u8],
    timeout: Duration,
) -> AdoptOutcome {
    let addrs = sibling_addrs(siblings).await;
    if addrs.is_empty() {
        return AdoptOutcome::Refused;
    }
    let path = format!("/internal/adopt?party={code}");
    for addr in addrs {
        match post_adopt(addr, &path, body, timeout).await {
            AdoptOutcome::Adopted => return AdoptOutcome::Adopted,
            AdoptOutcome::Ambiguous => return AdoptOutcome::Ambiguous,
            AdoptOutcome::Refused => continue,
        }
    }
    AdoptOutcome::Refused
}

async fn post_adopt(addr: SocketAddr, path: &str, body: &[u8], timeout: Duration) -> AdoptOutcome {
    let deadline = tokio::time::Instant::now() + timeout;
    let connect_budget = ASK_TIMEOUT.min(timeout);
    let Ok(Ok(mut s)) = tokio::time::timeout(connect_budget, TcpStream::connect(addr)).await else {
        return AdoptOutcome::Refused;
    };
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let write_res = tokio::time::timeout_at(deadline, async {
        s.write_all(head.as_bytes()).await?;
        s.write_all(body).await?;
        s.flush().await
    })
    .await;
    let status = read_http_status(&mut s, deadline).await;
    match (write_res, status) {
        (Ok(Ok(())), Some(200)) => AdoptOutcome::Adopted,
        (_, Some(code)) if code != 200 => AdoptOutcome::Refused,
        _ => AdoptOutcome::Ambiguous,
    }
}

async fn read_http_status(s: &mut TcpStream, deadline: tokio::time::Instant) -> Option<u16> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        if let Some(end) = buf.windows(2).position(|w| w == b"\r\n") {
            let line = std::str::from_utf8(&buf[..end]).ok()?;
            return line.split_whitespace().nth(1)?.parse().ok();
        }
        if buf.len() > MAX_INTERNAL_RESPONSE {
            return None;
        }
        let n = tokio::time::timeout_at(deadline, s.read(&mut chunk))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

struct CachedOwner {
    id: String,
    addr: SocketAddr,
    at: Instant,
}

/// Sibling party ownership lookup with confirmed cache and full-scan tie-breaking.
pub struct PartyOwners {
    siblings: Siblings,
    cache: Mutex<BTreeMap<String, CachedOwner>>,
}

impl PartyOwners {
    pub fn new(siblings: Siblings) -> PartyOwners {
        PartyOwners {
            siblings,
            cache: Mutex::new(BTreeMap::new()),
        }
    }

    fn cached(&self, code: &str) -> Option<(String, SocketAddr)> {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .get(code)
            .filter(|c| c.at.elapsed() < CACHE_TTL)
            .map(|c| (c.id.clone(), c.addr))
    }

    fn remember(&self, code: &str, id: &str, addr: SocketAddr) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= CACHE_MAX {
            cache.retain(|_, c| c.at.elapsed() < CACHE_TTL);
            if cache.len() >= CACHE_MAX
                && let Some(oldest) = cache
                    .iter()
                    .min_by_key(|(_, c)| c.at)
                    .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest);
            }
        }
        cache.insert(
            code.to_string(),
            CachedOwner {
                id: id.to_string(),
                addr,
                at: Instant::now(),
            },
        );
    }

    pub fn forget(&self, code: &str) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(code);
    }

    /// Queries every sibling for `/internal/owns?party=<code>` (no cache) and returns every
    /// owning machine id sorted ascending (lowest machine id first, hub-spec §4.5 tie-break).
    pub async fn find_all(&self, code: &str) -> Vec<(String, SocketAddr)> {
        if matches!(self.siblings, Siblings::None) {
            return Vec::new();
        }
        let addrs = sibling_addrs(&self.siblings).await;
        let mut asks = JoinSet::new();
        for addr in addrs {
            let path = format!("/internal/owns?party={code}");
            asks.spawn(async move {
                match tokio::time::timeout(ASK_TIMEOUT, crate::siblings::get(addr, &path)).await {
                    Ok(Some((200, body))) => {
                        let id = body.trim().to_string();
                        (!id.is_empty()).then_some((id, addr))
                    }
                    _ => None,
                }
            });
        }
        let mut owners = Vec::new();
        while let Some(res) = asks.join_next().await {
            if let Ok(Some(pair)) = res {
                owners.push(pair);
            }
        }
        owners.sort_by(|a, b| a.0.cmp(&b.0));
        owners
    }

    /// Finds an owning sibling for `code` (confirming any cached entry with one targeted probe,
    /// and choosing the lowest machine id if multiple copies temporarily exist).
    pub async fn find(&self, code: &str) -> Option<String> {
        if matches!(self.siblings, Siblings::None) {
            return None;
        }
        if let Some((_, addr)) = self.cached(code) {
            let path = format!("/internal/owns?party={code}");
            if let Ok(Some((200, body))) =
                tokio::time::timeout(ASK_TIMEOUT, crate::siblings::get(addr, &path)).await
            {
                let id = body.trim().to_string();
                if !id.is_empty() {
                    self.remember(code, &id, addr);
                    return Some(id);
                }
            }
            self.forget(code);
        }
        let owners = self.find_all(code).await;
        if let Some((id, addr)) = owners.into_iter().next() {
            self.remember(code, &id, addr);
            Some(id)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Parties registry & dedicated task thread

#[derive(Clone)]
struct Handle {
    joins: mpsc::UnboundedSender<PartyChanTransport>,
    wake: Arc<Notify>,
    handoff_pending: Arc<AtomicBool>,
    evicted: Arc<AtomicBool>,
}

struct Entry {
    handle: Handle,
    /// `true` for retired kick-rotated code aliases (H1); aliases route to the live party and
    /// answer `/internal/owns` so old codes cannot be revived, without inflating `count()`.
    is_alias: bool,
}

struct Spawn {
    code: String,
    party: PartyCore,
    revived: bool,
    joins: mpsc::UnboundedReceiver<PartyChanTransport>,
    wake: Arc<Notify>,
    handoff_pending: Arc<AtomicBool>,
    evicted: Arc<AtomicBool>,
}

/// Every active party on this Machine.
pub struct Parties {
    map: Mutex<BTreeMap<String, Entry>>,
    spawn: mpsc::UnboundedSender<Spawn>,
    draining: AtomicBool,
    siblings: Siblings,
    party_owners: Arc<PartyOwners>,
    machine_id: String,
    idle_ttl_ms: AtomicU64,
    unjoined_ttl_ms: AtomicU64,
    hello_timeout_ms: AtomicU64,
    adopt_timeout_ms: AtomicU64,
    pub entropy: Entropy,
    pub clock: Clock,
}

impl Parties {
    pub fn start(
        entropy: Entropy,
        clock: Clock,
        siblings: Siblings,
        party_owners: Arc<PartyOwners>,
        machine_id: String,
    ) -> std::io::Result<Arc<Parties>> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Spawn>();
        let parties = Arc::new(Parties {
            map: Mutex::new(BTreeMap::new()),
            spawn: tx,
            draining: AtomicBool::new(false),
            siblings,
            party_owners,
            machine_id,
            idle_ttl_ms: AtomicU64::new(PARTY_IDLE_TTL_MS),
            unjoined_ttl_ms: AtomicU64::new(UNJOINED_PARTY_TTL_MS),
            hello_timeout_ms: AtomicU64::new(FIRST_MESSAGE_TIMEOUT.as_millis() as u64),
            adopt_timeout_ms: AtomicU64::new(ADOPT_TIMEOUT.as_millis() as u64),
            entropy,
            clock,
        });
        let weak = Arc::downgrade(&parties);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        std::thread::Builder::new()
            .name("relay-parties".into())
            .spawn(move || {
                let local = tokio::task::LocalSet::new();
                local.block_on(&rt, async move {
                    while let Some(s) = rx.recv().await {
                        let Some(parties) = weak.upgrade() else {
                            break;
                        };
                        tokio::task::spawn_local(party_task(parties, s));
                    }
                });
            })?;
        Ok(parties)
    }

    pub fn set_idle_ttl_ms(&self, ms: u64) {
        self.idle_ttl_ms.store(ms, Ordering::Relaxed);
    }

    pub fn set_unjoined_ttl_ms(&self, ms: u64) {
        self.unjoined_ttl_ms.store(ms, Ordering::Relaxed);
    }

    pub fn set_hello_timeout_ms(&self, ms: u64) {
        self.hello_timeout_ms.store(ms, Ordering::Relaxed);
    }

    pub fn hello_timeout(&self) -> Duration {
        Duration::from_millis(self.hello_timeout_ms.load(Ordering::Relaxed))
    }

    pub fn set_adopt_timeout_ms(&self, ms: u64) {
        self.adopt_timeout_ms.store(ms, Ordering::Relaxed);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Entry>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Number of distinct live parties (excluding retired code aliases).
    pub fn count(&self) -> usize {
        self.lock().values().filter(|e| !e.is_alias).count()
    }

    /// `true` for both active party codes and retained retired-code aliases (H1).
    pub fn owns(&self, code: &str) -> bool {
        self.lock().contains_key(code)
    }

    /// `true` when `code` is a retired kick-rotated alias (cannot be revived via HTTP).
    pub fn is_retired_alias(&self, code: &str) -> bool {
        self.lock().get(code).is_some_and(|e| e.is_alias)
    }

    pub fn handoffs_pending(&self) -> usize {
        self.lock()
            .values()
            .filter(|e| !e.is_alias && e.handle.handoff_pending.load(Ordering::SeqCst))
            .count()
    }

    pub fn draining(&self) -> bool {
        self.draining.load(Ordering::SeqCst)
    }

    /// Marks draining: refuses new parties and wakes every live party to hand off to a sibling.
    pub fn set_draining(&self) {
        let map = self.lock();
        if self.draining.swap(true, Ordering::SeqCst) {
            return;
        }
        for e in map.values() {
            if !e.is_alias {
                e.handle.handoff_pending.store(true, Ordering::SeqCst);
                e.handle.wake.notify_one();
            }
        }
    }

    /// Creates a new party for `(code, secret)` unless already owned or draining.
    pub fn create(
        &self,
        secret: PartySecret,
        revived: bool,
        max_parties: usize,
    ) -> Option<PartyCode> {
        let code = derive_party_code(&secret);
        let mut map = self.lock();
        let active = map.values().filter(|e| !e.is_alias).count();
        if self.draining() || active >= max_parties || map.contains_key(&code.0) {
            return None;
        }
        let party = PartyCore::new(PartyConfig::new(code.clone(), secret));
        let (joins_tx, joins_rx) = mpsc::unbounded_channel();
        let wake = Arc::new(Notify::new());
        let handoff_pending = Arc::new(AtomicBool::new(false));
        let evicted = Arc::new(AtomicBool::new(false));
        let spawn = Spawn {
            code: code.0.clone(),
            party,
            revived,
            joins: joins_rx,
            wake: Arc::clone(&wake),
            handoff_pending: Arc::clone(&handoff_pending),
            evicted: Arc::clone(&evicted),
        };
        if self.spawn.send(spawn).is_err() {
            return None;
        }
        map.insert(
            code.0.clone(),
            Entry {
                handle: Handle {
                    joins: joins_tx,
                    wake,
                    handoff_pending,
                    evicted,
                },
                is_alias: false,
            },
        );
        Some(code)
    }

    /// Revives (if absent) and joins a socket atomically under the map lock.
    pub fn revive_and_join(
        &self,
        secret: PartySecret,
        max_parties: usize,
    ) -> Option<(PartyCode, PartySocketEnds, bool)> {
        let code = derive_party_code(&secret);
        let hello_timeout = self.hello_timeout();
        let mut map = self.lock();
        if let Some(e) = map.get(&code.0) {
            let (t, ends) = party_channel(Arc::clone(&e.handle.wake), hello_timeout);
            e.handle.joins.send(t).ok()?;
            e.handle.wake.notify_one();
            return Some((code, ends, false));
        }
        let active = map.values().filter(|e| !e.is_alias).count();
        if self.draining() || active >= max_parties {
            return None;
        }
        let party = PartyCore::new(PartyConfig::new(code.clone(), secret));
        let (joins_tx, joins_rx) = mpsc::unbounded_channel();
        let wake = Arc::new(Notify::new());
        let handoff_pending = Arc::new(AtomicBool::new(false));
        let evicted = Arc::new(AtomicBool::new(false));
        let (t, ends) = party_channel(Arc::clone(&wake), hello_timeout);
        joins_tx.send(t).ok()?;
        let spawn = Spawn {
            code: code.0.clone(),
            party,
            revived: true,
            joins: joins_rx,
            wake: Arc::clone(&wake),
            handoff_pending: Arc::clone(&handoff_pending),
            evicted: Arc::clone(&evicted),
        };
        if self.spawn.send(spawn).is_err() {
            return None;
        }
        wake.notify_one();
        map.insert(
            code.0.clone(),
            Entry {
                handle: Handle {
                    joins: joins_tx,
                    wake,
                    handoff_pending,
                    evicted,
                },
                is_alias: false,
            },
        );
        Some((code, ends, true))
    }

    /// Registers an adopted party (and all of its retired-code aliases, H1) atomically before
    /// answering `200`.
    pub fn adopt(
        &self,
        code: &str,
        party: PartyCore,
        max_parties: usize,
    ) -> Result<(), AdoptRefuse> {
        let mut map = self.lock();
        if self.draining() {
            return Err(AdoptRefuse::Draining);
        }
        let active = map.values().filter(|e| !e.is_alias).count();
        if active >= max_parties {
            return Err(AdoptRefuse::AtCapacity);
        }
        if map.contains_key(code) {
            return Err(AdoptRefuse::AlreadyOwned);
        }
        let retired: Vec<String> = party.retired_codes().iter().map(|c| c.0.clone()).collect();
        let (joins_tx, joins_rx) = mpsc::unbounded_channel();
        let wake = Arc::new(Notify::new());
        let handoff_pending = Arc::new(AtomicBool::new(false));
        let evicted = Arc::new(AtomicBool::new(false));
        let spawn = Spawn {
            code: code.to_string(),
            party,
            revived: false,
            joins: joins_rx,
            wake: Arc::clone(&wake),
            handoff_pending: Arc::clone(&handoff_pending),
            evicted: Arc::clone(&evicted),
        };
        if self.spawn.send(spawn).is_err() {
            return Err(AdoptRefuse::Stopped);
        }
        let handle = Handle {
            joins: joins_tx,
            wake,
            handoff_pending,
            evicted,
        };
        map.insert(
            code.to_string(),
            Entry {
                handle: handle.clone(),
                is_alias: false,
            },
        );
        for old in retired {
            map.entry(old).or_insert_with(|| Entry {
                handle: handle.clone(),
                is_alias: true,
            });
        }
        Ok(())
    }

    /// Hands a new socket to party `code` (active code or retired alias), or `None` if not here.
    pub fn join(&self, code: &str) -> Option<PartySocketEnds> {
        let hello_timeout = self.hello_timeout();
        let map = self.lock();
        let e = map.get(code)?;
        let (t, ends) = party_channel(Arc::clone(&e.handle.wake), hello_timeout);
        e.handle.joins.send(t).ok()?;
        e.handle.wake.notify_one();
        Some(ends)
    }

    /// Evicts a duplicate revived party (when a sibling with a lower machine id won the tie-break).
    pub fn evict_duplicate(&self, code: &str) {
        let mut map = self.lock();
        if let Some(e) = map.remove(code) {
            e.handle.evicted.store(true, Ordering::SeqCst);
            e.handle.wake.notify_one();
        }
    }

    /// Keeps `old_code` as a retired alias (`is_alias = true`), registers `new_code` as primary,
    /// and removes `evicted_code` if the retired-code ring overflowed (H1).
    fn rotate_code(&self, old_code: &str, new_code: &str, evicted_code: Option<&str>) {
        let mut map = self.lock();
        if let Some(ev) = evicted_code {
            map.remove(ev);
        }
        let Some(handle) = map.get_mut(old_code).map(|e| {
            e.is_alias = true;
            e.handle.clone()
        }) else {
            return;
        };
        map.insert(
            new_code.to_string(),
            Entry {
                handle,
                is_alias: false,
            },
        );
    }

    fn remove_all(&self, code: &str, retired: &[PartyCode]) {
        let mut map = self.lock();
        map.remove(code);
        for rc in retired {
            map.remove(&rc.0);
        }
    }

    fn retire(
        &self,
        code: &str,
        retired: &[PartyCode],
        joins: &mut mpsc::UnboundedReceiver<PartyChanTransport>,
    ) -> Option<PartyChanTransport> {
        let mut map = self.lock();
        if let Ok(t) = joins.try_recv() {
            return Some(t);
        }
        map.remove(code);
        for rc in retired {
            map.remove(&rc.0);
        }
        None
    }
}

async fn try_party_handoff(
    parties: &Parties,
    code: &str,
    host: &mut PartyHost<PartyChanTransport>,
    joins: &mut mpsc::UnboundedReceiver<PartyChanTransport>,
    now: u64,
) -> bool {
    let bytes = host.party().export(now);
    let timeout = Duration::from_millis(parties.adopt_timeout_ms.load(Ordering::Relaxed));
    let outcome = adopt_party_with_timeout(&parties.siblings, code, &bytes, timeout).await;
    let log_id = party_code_log_id(code);
    match outcome {
        AdoptOutcome::Adopted | AdoptOutcome::Ambiguous => {
            let label = match outcome {
                AdoptOutcome::Adopted => "handed_off",
                AdoptOutcome::Ambiguous => "ambiguous_deleted",
                AdoptOutcome::Refused => unreachable!(),
            };
            println!(
                "relay: party_handoff machine={} party={log_id} outcome={label}",
                parties.machine_id
            );
            let retired: Vec<PartyCode> = host.party().retired_codes().to_vec();
            parties.remove_all(code, &retired);
            host.close_all();
            while let Ok(mut t) = joins.try_recv() {
                t.close();
            }
            true
        }
        AdoptOutcome::Refused => {
            println!(
                "relay: party_handoff machine={} party={log_id} outcome=refused(fallback)",
                parties.machine_id
            );
            false
        }
    }
}

async fn party_task(parties: Arc<Parties>, s: Spawn) {
    let Spawn {
        mut code,
        party,
        revived,
        mut joins,
        wake,
        handoff_pending,
        evicted,
    } = s;
    let entropy_parties = Arc::clone(&parties);
    let entropy = Box::new(move || entropy_parties.entropy.bytes16());
    let mut host = PartyHost::from_party(party, entropy);
    host.set_unwelcomed_timeout_ms(parties.hello_timeout_ms.load(Ordering::Relaxed));
    let started_at = parties.clock.now();
    let mut empty_since = started_at;
    let mut ever_joined = host.party().member_count() > 0;
    let mut drain_fallback = false;
    let has_siblings = !matches!(parties.siblings, Siblings::None);
    // M4: Periodic sibling tie-break checks for revived parties (250 ms, then 3 s up to 30 s,
    // then every 15 s) so late lower-id Machine revivals always converge cleanly.
    let mut next_tiebreak_at: Option<u64> =
        (revived && has_siblings).then_some(started_at.saturating_add(REVIVAL_FIRST_RECHECK_MS));

    loop {
        tokio::select! {
            j = joins.recv() => {
                if let Some(t) = j {
                    let _ = host.accept(t);
                }
            }
            _ = wake.notified() => {}
            _ = tokio::time::sleep(TICK) => {}
        }
        if evicted.load(Ordering::SeqCst) {
            let retired: Vec<PartyCode> = host.party().retired_codes().to_vec();
            parties.remove_all(&code, &retired);
            host.close_all();
            while let Ok(mut t) = joins.try_recv() {
                t.close();
            }
            return;
        }
        while let Ok(t) = joins.try_recv() {
            let _ = host.accept(t);
        }
        let now = parties.clock.now();

        if let Some(check_at) = next_tiebreak_at
            && now >= check_at
        {
            let siblings = parties.party_owners.find_all(&code).await;
            if siblings
                .iter()
                .any(|(other_id, _)| other_id.as_str() < parties.machine_id.as_str())
            {
                println!(
                    "relay: party_revive machine={} party={} outcome=yielded_to_lower_machine",
                    parties.machine_id,
                    party_code_log_id(&code)
                );
                let retired: Vec<PartyCode> = host.party().retired_codes().to_vec();
                parties.remove_all(&code, &retired);
                host.close_all();
                while let Ok(mut t) = joins.try_recv() {
                    t.close();
                }
                return;
            }
            let step = if now.saturating_sub(started_at) < REVIVAL_FAST_WINDOW_MS {
                REVIVAL_FAST_RECHECK_MS
            } else {
                REVIVAL_STEADY_RECHECK_MS
            };
            next_tiebreak_at = Some(now.saturating_add(step));
        }

        if parties.draining() {
            let _ = host.set_draining(now);
        }
        for ev in host.pump(now) {
            match ev {
                PartyHostEvent::CodeRotated {
                    old_code,
                    new_code,
                    evicted_code,
                } => {
                    parties.rotate_code(
                        &old_code.0,
                        &new_code.0,
                        evicted_code.as_ref().map(|c| c.0.as_str()),
                    );
                    println!(
                        "relay: party machine={} old={} new={} rotated",
                        parties.machine_id,
                        party_code_log_id(&old_code.0),
                        party_code_log_id(&new_code.0),
                    );
                    code = new_code.0;
                }
            }
        }
        if host.party().member_count() > 0 {
            ever_joined = true;
        }

        if parties.draining() && !drain_fallback {
            if host.connections() == 0 && host.party().member_count() == 0 {
                handoff_pending.store(false, Ordering::SeqCst);
            } else if try_party_handoff(&parties, &code, &mut host, &mut joins, now).await {
                return;
            } else {
                drain_fallback = true;
                handoff_pending.store(false, Ordering::SeqCst);
            }
        }

        if host.welcomed_connections() > 0 {
            empty_since = now;
            continue;
        }
        // Only count as truly empty once un-welcomed sockets are also gone (they time out in 10 s).
        if host.connections() > 0 {
            continue;
        }
        let idle = now.saturating_sub(empty_since);
        let ttl = if ever_joined {
            parties.idle_ttl_ms.load(Ordering::Relaxed)
        } else {
            parties.unjoined_ttl_ms.load(Ordering::Relaxed)
        };
        let can_retire_draining = parties.draining() && !handoff_pending.load(Ordering::SeqCst);
        if idle >= ttl || can_retire_draining {
            let retired: Vec<PartyCode> = host.party().retired_codes().to_vec();
            match parties.retire(&code, &retired, &mut joins) {
                Some(t) => {
                    let _ = host.accept(t);
                    empty_since = now;
                }
                None => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn parse_revive_json_accepts_valid_13char_and_rejects_junk() {
        let sec = PartySecret([0xab; 16]);
        let code = derive_party_code(&sec);
        assert_eq!(code.0.len(), 13);
        let json = format!(r#"{{"party":"{}","secret":"{}"}}"#, code.0, sec.to_hex());
        assert_eq!(
            parse_revive_json(json.as_bytes()),
            Some((code.clone(), sec.clone()))
        );

        let json2 = format!(
            r#" {{ "secret" : "{}" , "party" : "{}" }} "#,
            sec.to_hex(),
            code.0
        );
        assert_eq!(
            parse_revive_json(json2.as_bytes()),
            Some((code.clone(), sec.clone()))
        );

        let extra = format!(
            r#"{{"party":"{}","secret":"{}","x":"y"}}"#,
            code.0,
            sec.to_hex()
        );
        assert_eq!(parse_revive_json(extra.as_bytes()), None);
        assert_eq!(
            parse_revive_json(br#"{"party":"SHORT","secret":"00"}"#),
            None
        );
        assert_eq!(parse_revive_json(&vec![b' '; MAX_REVIVE_BODY + 1]), None);
    }

    #[test]
    fn ip_rate_limiter_buckets_ipv6_by_64_and_never_clears_active_blocks_on_overflow() {
        let lim = PartyLimiter::with_capacity(
            PartyRateLimits {
                window: Duration::from_secs(60),
                create_per_window: 2,
                connect_per_window: 5,
                auth_failures_per_window: 2,
            },
            3, // small cap to test overflow behavior deterministically
        );

        // H2: Two different IPv6 addresses in the SAME /64 share one bucket!
        let v6_a = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0x1234, 0x5678, 0, 0, 0, 1));
        let v6_b = IpAddr::V6(Ipv6Addr::new(
            0x2001, 0xdb8, 0x1234, 0x5678, 0xffff, 1, 2, 3,
        ));
        let v6_other = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0x1234, 0x5679, 0, 0, 0, 1));
        assert!(lim.allow_create(v6_a));
        assert!(lim.allow_create(v6_b));
        assert!(!lim.allow_create(v6_b)); // /64 bucket exhausted!
        assert!(lim.allow_create(v6_other)); // different /64 allowed

        // H2: Fill auth_failures capacity (3 entries) with blocked IPs; flooding more IPs MUST NOT
        // clear existing blocks (and fails closed when all 3 slots are actively blocked)!
        let a1 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
        let a2 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2));
        let a3 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 3));
        let a4 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 4));
        for ip in [a1, a2, a3] {
            lim.record_auth_failure(ip);
            lim.record_auth_failure(ip);
            assert!(lim.is_auth_blocked(ip));
        }
        // Flood from a4 cannot reset a1..a3, and fails closed!
        lim.record_auth_failure(a4);
        assert!(lim.is_auth_blocked(a1));
        assert!(lim.is_auth_blocked(a2));
        assert!(lim.is_auth_blocked(a3));
        assert!(lim.is_auth_blocked(a4));

        // L3: `allow_connect` is NOT locked out by `auth_failures` (shared NAT can reconnect).
        assert!(lim.allow_connect(a1));
    }

    #[test]
    fn ip_rate_limiter_evicts_oldest_non_blocked_entry_before_failing_closed() {
        let lim = PartyLimiter::with_capacity(
            PartyRateLimits {
                window: Duration::from_secs(60),
                create_per_window: 2,
                connect_per_window: 5,
                auth_failures_per_window: 2,
            },
            2,
        );
        let blocked = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
        let non_blocked = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 11));
        let fresh = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 12));

        // Slot 1: blocked (2/2 creates). Slot 2: non-blocked (1/2 creates).
        assert!(lim.allow_create(blocked));
        assert!(lim.allow_create(blocked));
        assert!(!lim.allow_create(blocked));
        assert!(lim.allow_create(non_blocked));

        // Fresh IP evicts `non_blocked` (count < limit), preserving `blocked`!
        assert!(lim.allow_create(fresh));
        assert!(!lim.allow_create(blocked));
    }
}

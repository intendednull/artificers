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
//! - Per-IP rate limiters and concurrent caps canonicalize IPv4-mapped IPv6 (`::ffff:a.b.c.d`)
//!   into IPv4 `/32`, bucket IPv6 by `/64` with an aggregate `/56` ceiling (R2), never clear the
//!   table when full (evict oldest non-blocked entry or fail-closed), and allow valid-token
//!   reconnects through shared NAT without creating an enumeration oracle.
//! - Retired codes (up to 8 per party) remain registered as aliases in [`Parties`] so offline
//!   non-kicked members reclaim their slot and receive rotated credentials, while kicked members
//!   cannot hijack or revive the old code while the party is alive.
//! - Two-Machine tie-breaks rank `RetiredAlias` > `Existing` > `EstablishedRevival` >
//!   `FreshRevival` before comparing `machine_id`, so an existing party or retired alias always
//!   beats a revival on a lower Machine ID (R3).
//! - Unjoined parties expire after 30 s (`UNJOINED_PARTY_TTL_MS`) with a hard retirement bound
//!   (`ttl + hello_timeout`) so chained un-welcomed WebSockets cannot keep a party alive forever.
//!   Un-welcomed sockets time out after 10 s (`FIRST_MESSAGE_TIMEOUT`), Ping/Pong do NOT reset
//!   the hello deadline, and pre-hello control frames are capped at `MAX_PRE_HELLO_CONTROL_FRAMES`.
//! - Private `/internal/owns?party=` and `/internal/adopt?party=` live ONLY on the private 6PN
//!   listener (`fly-local-6pn`).

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use axum::http::HeaderMap;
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
/// Max tracked IP keys per rate limiter / concurrent tracker (bounds memory under prefix floods).
pub const MAX_RATE_IPS: usize = 4096;
/// Max WebSocket Ping/Pong control frames tolerated before the first data frame arrives.
/// Stops pre-hello Ping floods from spinning CPU until `FIRST_MESSAGE_TIMEOUT`.
pub const MAX_PRE_HELLO_CONTROL_FRAMES: u32 = 32;
/// Private internal HTTP header carrying [`OwnerState`] on `GET /internal/owns?party=<code>`.
pub const PARTY_OWNER_STATE_HEADER: &str = "x-party-owner-state";

// ---------------------------------------------------------------------------------------------
// Client IP extraction & canonicalization (IPv4-mapped IPv6, Fly-Client-IP)

/// Canonicalizes IPv4-mapped IPv6 addresses (`::ffff:a.b.c.d`) to plain IPv4 so dual-stack
/// sockets never collapse distinct IPv4 peers into one `::/64` IPv6 prefix bucket.
pub fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
    }
}

/// Extracts the canonical client IP for per-address rate limits and concurrent caps.
///
/// - Never trusts `X-Forwarded-For` (client-spoofable).
/// - Trusts `Fly-Client-IP` ONLY when `trust_fly_client_ip` is `true` (`FLY_APP_NAME` set).
/// - Reads the **rightmost** `Fly-Client-IP` header so a client-prepended spoof header cannot
///   override a proxy-appended value; malformed values fall back to `peer.ip()`.
pub fn extract_client_ip(
    trust_fly_client_ip: bool,
    headers: &HeaderMap,
    peer: SocketAddr,
) -> IpAddr {
    if trust_fly_client_ip
        && let Some(raw) = headers
            .get_all("fly-client-ip")
            .iter()
            .next_back()
            .and_then(|v| v.to_str().ok())
        && let Ok(ip) = raw.trim().parse::<IpAddr>()
    {
        return canonical_ip(ip);
    }
    canonical_ip(peer.ip())
}

// ---------------------------------------------------------------------------------------------
// Per-IP rate limiting & concurrent caps (IPv4 /32, IPv6 /64 + /56, evict-oldest / fail-closed)

/// Rate-limit / concurrent-cap key: IPv4 `/32` or IPv6 `/64` prefix (H2, R2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum IpKey {
    V4([u8; 4]),
    V6Prefix([u8; 8]),
}

/// Aggregate IPv6 `/56` prefix key (stops a residential `/56` from multiplying limits by 256x, R2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct V6Prefix56([u8; 7]);

pub(crate) fn ip_key(ip: IpAddr) -> IpKey {
    match canonical_ip(ip) {
        IpAddr::V4(v4) => IpKey::V4(v4.octets()),
        IpAddr::V6(v6) => {
            let octets = v6.octets();
            let mut prefix = [0u8; 8];
            prefix.copy_from_slice(&octets[..8]);
            IpKey::V6Prefix(prefix)
        }
    }
}

pub(crate) fn ip_v6_56_key(ip: IpAddr) -> Option<V6Prefix56> {
    match canonical_ip(ip) {
        IpAddr::V4(_) => None,
        IpAddr::V6(v6) => {
            let octets = v6.octets();
            let mut prefix = [0u8; 7];
            prefix.copy_from_slice(&octets[..7]);
            Some(V6Prefix56(prefix))
        }
    }
}

/// Configurable per-IP fixed-window limits for party endpoints.
/// For IPv6 addresses, an aggregate `/56` ceiling of `2x` each limit is also enforced (R2).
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

/// Configurable per-address concurrent resource caps for party endpoints (R2).
/// IPv4 `/32` defaults (`16` parties / `96` sockets) accommodate NATed offices and campuses while
/// keeping IPv6 `/64` (`8` / `32`) and `/56` (`16` / `64`) caps tight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartyConcurrentLimits {
    /// Max concurrent live parties created/revived by one IPv4 `/32`.
    pub parties_per_v4: u32,
    /// Max concurrent live parties created/revived by one IPv6 `/64`.
    pub parties_per_v6_64: u32,
    /// Max concurrent live parties created/revived across one IPv6 `/56`.
    pub parties_per_v6_56: u32,
    /// Max concurrent open party WebSockets from one IPv4 `/32`.
    pub sockets_per_v4: u32,
    /// Max concurrent open party WebSockets from one IPv6 `/64`.
    pub sockets_per_v6_64: u32,
    /// Max concurrent open party WebSockets across one IPv6 `/56`.
    pub sockets_per_v6_56: u32,
}

impl Default for PartyConcurrentLimits {
    fn default() -> PartyConcurrentLimits {
        PartyConcurrentLimits {
            parties_per_v4: 16,
            parties_per_v6_64: 8,
            parties_per_v6_56: 16,
            sockets_per_v4: 96,
            sockets_per_v6_64: 32,
            sockets_per_v6_56: 64,
        }
    }
}

struct WindowEntry {
    count: u32,
    started: Instant,
}

struct WindowTables {
    by_ip: BTreeMap<IpKey, WindowEntry>,
    by_v6_56: BTreeMap<V6Prefix56, WindowEntry>,
}

fn table_is_blocked<K: Ord>(
    map: &BTreeMap<K, WindowEntry>,
    key: &K,
    limit: u32,
    window: Duration,
    max_entries: usize,
) -> bool {
    if limit == 0 {
        return true;
    }
    if let Some(e) = map.get(key) {
        return e.started.elapsed() < window && e.count >= limit;
    }
    // Fail-closed if the table is completely saturated with active blocked attackers (H2).
    if map.len() >= max_entries
        && map
            .values()
            .all(|e| e.started.elapsed() < window && e.count >= limit)
    {
        return true;
    }
    false
}

/// Checks whether `map` can admit one more event for `key` (after sweeping expired entries) without
/// mutating counts yet, returning an optional eviction victim key if the table is full.
fn table_can_admit<K: Ord + Copy>(
    map: &mut BTreeMap<K, WindowEntry>,
    key: K,
    limit: u32,
    window: Duration,
    max_entries: usize,
    now: Instant,
) -> Result<Option<K>, ()> {
    if limit == 0 {
        return Err(());
    }
    if let Some(e) = map.get(&key) {
        if now.duration_since(e.started) < window && e.count >= limit {
            return Err(());
        }
        return Ok(None);
    }
    if map.len() >= max_entries {
        map.retain(|_, e| now.duration_since(e.started) < window);
        if map.len() >= max_entries {
            let evict = map
                .iter()
                .filter(|(_, e)| e.count < limit)
                .min_by_key(|(_, e)| e.started)
                .map(|(k, _)| *k);
            return match evict {
                Some(old) => Ok(Some(old)),
                // All slots actively rate-limited: fail-closed so attackers cannot wipe blocks.
                None => Err(()),
            };
        }
    }
    Ok(None)
}

fn table_commit_admit<K: Ord + Copy>(
    map: &mut BTreeMap<K, WindowEntry>,
    key: K,
    evict: Option<K>,
    window: Duration,
    now: Instant,
) {
    if let Some(old) = evict {
        map.remove(&old);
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

/// Records one failure for `key` and returns `true` iff `key` was still below `limit` in the
/// active window before this increment (used by L1 so an already-blocked IPv6 `/64` cannot keep
/// incrementing its aggregate `/56` bucket and unfairly block unrelated `/64`s).
fn table_record_failure<K: Ord + Copy>(
    map: &mut BTreeMap<K, WindowEntry>,
    key: K,
    limit: u32,
    window: Duration,
    max_entries: usize,
    now: Instant,
) -> bool {
    if limit == 0 {
        return false;
    }
    if !map.contains_key(&key) && map.len() >= max_entries {
        map.retain(|_, e| now.duration_since(e.started) < window);
        if map.len() >= max_entries {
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
    let was_below_limit = entry.count < limit;
    entry.count = entry.count.saturating_add(1);
    was_below_limit
}

struct IpWindowLimiter {
    max_entries: usize,
    tables: Mutex<WindowTables>,
}

impl IpWindowLimiter {
    fn new(max_entries: usize) -> IpWindowLimiter {
        IpWindowLimiter {
            max_entries: max_entries.max(1),
            tables: Mutex::new(WindowTables {
                by_ip: BTreeMap::new(),
                by_v6_56: BTreeMap::new(),
            }),
        }
    }

    fn is_blocked(&self, ip: IpAddr, limit: u32, v6_56_limit: u32, window: Duration) -> bool {
        let key = ip_key(ip);
        let p56 = ip_v6_56_key(ip);
        let tables = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        if table_is_blocked(&tables.by_ip, &key, limit, window, self.max_entries) {
            return true;
        }
        if let Some(p56) = p56
            && table_is_blocked(
                &tables.by_v6_56,
                &p56,
                v6_56_limit,
                window,
                self.max_entries,
            )
        {
            return true;
        }
        false
    }

    /// Atomically checks and increments `ip`'s `/32` or `/64` counter AND (for IPv6) its `/56`
    /// aggregate counter. Returns `true` if allowed; if either tier refuses, neither is incremented.
    /// Never clears the whole table when full: sweeps expired entries, then evicts only the
    /// oldest non-blocked entry, or fails closed if every slot is actively saturated (H2, R2).
    fn check_and_record(&self, ip: IpAddr, limit: u32, v6_56_limit: u32, window: Duration) -> bool {
        let key = ip_key(ip);
        let p56 = ip_v6_56_key(ip);
        let mut tables = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let Ok(evict_ip) =
            table_can_admit(&mut tables.by_ip, key, limit, window, self.max_entries, now)
        else {
            return false;
        };
        let evict_56 = if let Some(p56) = p56 {
            match table_can_admit(
                &mut tables.by_v6_56,
                p56,
                v6_56_limit,
                window,
                self.max_entries,
                now,
            ) {
                Ok(ev) => ev,
                Err(()) => return false,
            }
        } else {
            None
        };
        table_commit_admit(&mut tables.by_ip, key, evict_ip, window, now);
        if let Some(p56) = p56 {
            table_commit_admit(&mut tables.by_v6_56, p56, evict_56, window, now);
        }
        true
    }

    fn record_failure(&self, ip: IpAddr, limit: u32, v6_56_limit: u32, window: Duration) {
        let key = ip_key(ip);
        let p56 = ip_v6_56_key(ip);
        let mut tables = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        // L1: Only charge the aggregate IPv6 `/56` bucket while this `/64` is still below its own
        // per-`/64` limit. Once one `/64` hits its block, further failures from it cannot push
        // unrelated `/64`s in the same `/56` over the `/56` ceiling (matching `check_and_record`).
        let counted_for_ip =
            table_record_failure(&mut tables.by_ip, key, limit, window, self.max_entries, now);
        if counted_for_ip && let Some(p56) = p56 {
            table_record_failure(
                &mut tables.by_v6_56,
                p56,
                v6_56_limit,
                window,
                self.max_entries,
                now,
            );
        }
    }
}

struct ConcurrentTables {
    by_ip: BTreeMap<IpKey, u32>,
    by_v6_56: BTreeMap<V6Prefix56, u32>,
    total: u32,
}

/// Bounded per-address concurrent resource tracker (IPv4 `/32`, IPv6 `/64` + `/56`) with RAII
/// release guards (`SlotGuard`). Reusable for both parties and rooms (R2).
pub struct IpConcurrentCap {
    max_entries: usize,
    tables: Mutex<ConcurrentTables>,
}

/// Leak-proof RAII lease holding one concurrent slot in an [`IpConcurrentCap`].
/// Automatically decrements counters and removes zero-count entries on `Drop`.
pub struct SlotGuard {
    cap: Arc<IpConcurrentCap>,
    key: IpKey,
    v6_56: Option<V6Prefix56>,
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        let mut tables = self.cap.tables.lock().unwrap_or_else(|e| e.into_inner());
        tables.total = tables.total.saturating_sub(1);
        if let Some(c) = tables.by_ip.get_mut(&self.key) {
            *c = c.saturating_sub(1);
            if *c == 0 {
                tables.by_ip.remove(&self.key);
            }
        }
        if let Some(p56) = self.v6_56
            && let Some(c) = tables.by_v6_56.get_mut(&p56)
        {
            *c = c.saturating_sub(1);
            if *c == 0 {
                tables.by_v6_56.remove(&p56);
            }
        }
    }
}

impl IpConcurrentCap {
    pub fn new(max_entries: usize) -> Arc<IpConcurrentCap> {
        Arc::new(IpConcurrentCap {
            max_entries: max_entries.max(1),
            tables: Mutex::new(ConcurrentTables {
                by_ip: BTreeMap::new(),
                by_v6_56: BTreeMap::new(),
                total: 0,
            }),
        })
    }

    /// Atomically acquires one concurrent slot for `ip` if under both `per_ip_limit` and (for
    /// IPv6) `per_v6_56_limit`, failing closed if the active-IP table is full.
    pub fn acquire(
        self: &Arc<Self>,
        ip: IpAddr,
        per_ip_limit: u32,
        per_v6_56_limit: u32,
    ) -> Option<SlotGuard> {
        if per_ip_limit == 0 {
            return None;
        }
        let key = ip_key(ip);
        let v6_56 = ip_v6_56_key(ip);
        if v6_56.is_some() && per_v6_56_limit == 0 {
            return None;
        }
        let mut tables = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        let cur_ip = tables.by_ip.get(&key).copied().unwrap_or(0);
        if cur_ip >= per_ip_limit {
            return None;
        }
        if cur_ip == 0 && tables.by_ip.len() >= self.max_entries {
            return None;
        }
        if let Some(p56) = v6_56 {
            let cur_56 = tables.by_v6_56.get(&p56).copied().unwrap_or(0);
            if cur_56 >= per_v6_56_limit {
                return None;
            }
            if cur_56 == 0 && tables.by_v6_56.len() >= self.max_entries {
                return None;
            }
        }
        *tables.by_ip.entry(key).or_insert(0) += 1;
        if let Some(p56) = v6_56 {
            *tables.by_v6_56.entry(p56).or_insert(0) += 1;
        }
        tables.total = tables.total.saturating_add(1);
        Some(SlotGuard {
            cap: Arc::clone(self),
            key,
            v6_56,
        })
    }

    pub fn active_for(&self, ip: IpAddr) -> u32 {
        let key = ip_key(ip);
        self.tables
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_ip
            .get(&key)
            .copied()
            .unwrap_or(0)
    }

    pub fn active_v6_56_for(&self, ip: IpAddr) -> u32 {
        let Some(p56) = ip_v6_56_key(ip) else {
            return 0;
        };
        self.tables
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_v6_56
            .get(&p56)
            .copied()
            .unwrap_or(0)
    }

    pub fn total_active(&self) -> u32 {
        self.tables.lock().unwrap_or_else(|e| e.into_inner()).total
    }
}

/// Combined per-IP rate limiters and concurrent resource caps for all party endpoints.
pub struct PartyLimiter {
    limits: Mutex<PartyRateLimits>,
    concurrent_limits: Mutex<PartyConcurrentLimits>,
    creates: IpWindowLimiter,
    connects: IpWindowLimiter,
    auth_failures: IpWindowLimiter,
    concurrent_parties: Arc<IpConcurrentCap>,
    concurrent_sockets: Arc<IpConcurrentCap>,
}

impl PartyLimiter {
    pub fn new(limits: PartyRateLimits) -> PartyLimiter {
        PartyLimiter::with_capacity(limits, PartyConcurrentLimits::default(), MAX_RATE_IPS)
    }

    fn with_capacity(
        limits: PartyRateLimits,
        concurrent_limits: PartyConcurrentLimits,
        max_entries: usize,
    ) -> PartyLimiter {
        PartyLimiter {
            limits: Mutex::new(limits),
            concurrent_limits: Mutex::new(concurrent_limits),
            creates: IpWindowLimiter::new(max_entries),
            connects: IpWindowLimiter::new(max_entries),
            auth_failures: IpWindowLimiter::new(max_entries),
            concurrent_parties: IpConcurrentCap::new(max_entries),
            concurrent_sockets: IpConcurrentCap::new(max_entries),
        }
    }

    pub fn set_limits(&self, limits: PartyRateLimits) {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner()) = limits;
    }

    pub fn set_concurrent_limits(&self, limits: PartyConcurrentLimits) {
        *self
            .concurrent_limits
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = limits;
    }

    fn limits(&self) -> PartyRateLimits {
        *self.limits.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn concurrent_limits(&self) -> PartyConcurrentLimits {
        *self
            .concurrent_limits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub fn allow_create(&self, ip: IpAddr) -> bool {
        let l = self.limits();
        self.creates.check_and_record(
            ip,
            l.create_per_window,
            l.create_per_window.saturating_mul(2),
            l.window,
        )
    }

    /// Bounds raw WebSocket connection rate per IP/64 (and IPv6 `/56`). Intentionally does NOT
    /// block on `auth_failures` so legitimate users on a shared NAT can always reconnect with a
    /// valid `MemberToken`; unauthenticated/failed attempts are throttled post-upgrade with zero
    /// existence oracle (L3).
    pub fn allow_connect(&self, ip: IpAddr) -> bool {
        let l = self.limits();
        self.connects.check_and_record(
            ip,
            l.connect_per_window,
            l.connect_per_window.saturating_mul(2),
            l.window,
        )
    }

    pub fn is_auth_blocked(&self, ip: IpAddr) -> bool {
        let l = self.limits();
        self.auth_failures.is_blocked(
            ip,
            l.auth_failures_per_window,
            l.auth_failures_per_window.saturating_mul(2),
            l.window,
        )
    }

    pub fn record_auth_failure(&self, ip: IpAddr) {
        let l = self.limits();
        self.auth_failures.record_failure(
            ip,
            l.auth_failures_per_window,
            l.auth_failures_per_window.saturating_mul(2),
            l.window,
        );
    }

    /// Acquires a concurrent live-party slot for `ip` (R2). Released automatically on `Drop`.
    pub fn acquire_party_slot(&self, ip: IpAddr) -> Option<SlotGuard> {
        let c = self.concurrent_limits();
        let per_ip = match canonical_ip(ip) {
            IpAddr::V4(_) => c.parties_per_v4,
            IpAddr::V6(_) => c.parties_per_v6_64,
        };
        self.concurrent_parties
            .acquire(ip, per_ip, c.parties_per_v6_56)
    }

    /// Acquires a concurrent party WebSocket slot for `ip` (R2). Released automatically on `Drop`.
    pub fn acquire_socket_slot(&self, ip: IpAddr) -> Option<SlotGuard> {
        let c = self.concurrent_limits();
        let per_ip = match canonical_ip(ip) {
            IpAddr::V4(_) => c.sockets_per_v4,
            IpAddr::V6(_) => c.sockets_per_v6_64,
        };
        self.concurrent_sockets
            .acquire(ip, per_ip, c.sockets_per_v6_56)
    }

    pub fn active_parties_for(&self, ip: IpAddr) -> u32 {
        self.concurrent_parties.active_for(ip)
    }

    pub fn active_sockets_for(&self, ip: IpAddr) -> u32 {
        self.concurrent_sockets.active_for(ip)
    }

    pub fn total_active_parties(&self) -> u32 {
        self.concurrent_parties.total_active()
    }

    pub fn total_active_sockets(&self) -> u32 {
        self.concurrent_sockets.total_active()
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
        let mut pre_hello_controls: u32 = 0;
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
                    } else if !heard
                        && matches!(m, Some(Ok(Message::Ping(_) | Message::Pong(_))))
                    {
                        pre_hello_controls = pre_hello_controls.saturating_add(1);
                        if pre_hello_controls > MAX_PRE_HELLO_CONTROL_FRAMES {
                            close_gracefully(ws).await;
                            self.deliver(TransportEvent::Closed(CloseReason::Error(
                                "pre-hello ping flood".into(),
                            )))
                            .await;
                            return;
                        }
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

/// Reads the first data frame on a WebSocket within `timeout`, ignoring up to
/// [`MAX_PRE_HELLO_CONTROL_FRAMES`] Ping/Pong frames (H3; bounds pre-hello Ping floods).
pub async fn read_first_data_frame(
    ws: &mut WebSocket,
    timeout: Duration,
) -> Option<Result<Vec<u8>, PartyErrorCode>> {
    let recv = tokio::time::timeout(timeout, async {
        let mut control_frames: u32 = 0;
        loop {
            match ws.recv().await {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {
                    control_frames = control_frames.saturating_add(1);
                    if control_frames > MAX_PRE_HELLO_CONTROL_FRAMES {
                        return None;
                    }
                }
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

/// Precedence tier of a Machine's ownership claim for a party code (R3).
/// Lower discriminant = higher precedence (`RetiredAlias < Existing < EstablishedRevival < FreshRevival`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum OwnerState {
    /// Live party kicked a member and rotated away from this code; beats any revival attempt.
    RetiredAlias = 0,
    /// Originally created or drain-adopted party; beats any revival attempt.
    Existing = 1,
    /// Revived party that has already hosted members past the initial settling window.
    EstablishedRevival = 2,
    /// Brand-new revival still in its initial tie-break window.
    FreshRevival = 3,
}

impl OwnerState {
    pub fn as_header_value(self) -> &'static str {
        match self {
            OwnerState::RetiredAlias => "retired",
            OwnerState::Existing => "existing",
            OwnerState::EstablishedRevival => "established",
            OwnerState::FreshRevival => "revival",
        }
    }

    /// Parses the `x-party-owner-state` header from `/internal/owns?party=`.
    /// Defaults to [`OwnerState::Existing`] when absent (rolling-deploy safety with older Machines).
    pub fn from_header(val: &str) -> OwnerState {
        match val.trim().to_ascii_lowercase().as_str() {
            "retired" => OwnerState::RetiredAlias,
            "existing" => OwnerState::Existing,
            "established" => OwnerState::EstablishedRevival,
            "revival" => OwnerState::FreshRevival,
            _ => OwnerState::Existing,
        }
    }
}

/// Discovered sibling owner of a party code, including its tie-break precedence [`OwnerState`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyOwner {
    pub id: String,
    pub addr: SocketAddr,
    pub state: OwnerState,
}

impl PartyOwner {
    /// Returns `true` if `self` wins tie-break over a local party on `local_id` with `local_state`.
    /// An existing party or retired alias ALWAYS beats a revival regardless of Machine ID; equal
    /// states tie-break by lower `machine_id` (R3 + hub-spec §4.5).
    pub fn beats(&self, local_state: OwnerState, local_id: &str) -> bool {
        if self.id == local_id {
            return false;
        }
        (self.state, self.id.as_str()) < (local_state, local_id)
    }
}

/// Minimal internal HTTP `GET /internal/owns?party=<code>` parser returning `(id, addr, state)`.
async fn get_party_owner(addr: SocketAddr, code: &str) -> Option<PartyOwner> {
    let mut s = TcpStream::connect(addr).await.ok()?;
    let path = format!("/internal/owns?party={code}");
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = s.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_INTERNAL_RESPONSE {
            return None;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let status: u16 = head.split_whitespace().nth(1)?.parse().ok()?;
    if status != 200 {
        return None;
    }
    let id = body.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let mut state = OwnerState::Existing;
    for line in head.split("\r\n").skip(1) {
        if let Some((name, val)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case(PARTY_OWNER_STATE_HEADER)
        {
            state = OwnerState::from_header(val);
            break;
        }
    }
    Some(PartyOwner { id, addr, state })
}

struct CachedOwner {
    id: String,
    addr: SocketAddr,
    state: OwnerState,
    at: Instant,
}

/// Sibling party ownership lookup with confirmed cache and precedence-aware tie-breaking (R3).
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

    fn cached(&self, code: &str) -> Option<(String, SocketAddr, OwnerState)> {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .get(code)
            .filter(|c| c.at.elapsed() < CACHE_TTL)
            .map(|c| (c.id.clone(), c.addr, c.state))
    }

    fn remember(&self, code: &str, owner: &PartyOwner) {
        // Never cache `FreshRevival` so a transient losing revival cannot mask a concurrent
        // `Existing` or `RetiredAlias` owner on another sibling (R3).
        if owner.state == OwnerState::FreshRevival {
            return;
        }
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
                id: owner.id.clone(),
                addr: owner.addr,
                state: owner.state,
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
    /// owning machine sorted by precedence `(state, machine_id)` ascending (R3 + hub-spec §4.5).
    pub async fn find_all(&self, code: &str) -> Vec<PartyOwner> {
        if matches!(self.siblings, Siblings::None) {
            return Vec::new();
        }
        let addrs = sibling_addrs(&self.siblings).await;
        let mut asks = JoinSet::new();
        for addr in addrs {
            let code_owned = code.to_string();
            asks.spawn(async move {
                tokio::time::timeout(ASK_TIMEOUT, get_party_owner(addr, &code_owned))
                    .await
                    .ok()
                    .flatten()
            });
        }
        let mut owners = Vec::new();
        while let Some(res) = asks.join_next().await {
            if let Ok(Some(owner)) = res {
                owners.push(owner);
            }
        }
        owners.sort_by(|a, b| (a.state, a.id.as_str()).cmp(&(b.state, b.id.as_str())));
        owners
    }

    /// Finds the highest-precedence sibling owner for `code` excluding `self_machine_id` (confirming
    /// any cached non-revival entry with one targeted probe, and falling back to a full scan).
    pub async fn find_other(&self, code: &str, self_machine_id: &str) -> Option<PartyOwner> {
        if matches!(self.siblings, Siblings::None) {
            return None;
        }
        if let Some((cached_id, addr, cached_state)) = self.cached(code)
            && cached_id != self_machine_id
            && cached_state != OwnerState::FreshRevival
        {
            if let Ok(Some(owner)) =
                tokio::time::timeout(ASK_TIMEOUT, get_party_owner(addr, code)).await
                && owner.id != self_machine_id
                && owner.state != OwnerState::FreshRevival
            {
                self.remember(code, &owner);
                return Some(owner);
            }
            self.forget(code);
        }
        let owners = self.find_all(code).await;
        if let Some(winner) = owners.into_iter().find(|o| o.id != self_machine_id) {
            self.remember(code, &winner);
            Some(winner)
        } else {
            None
        }
    }

    /// Finds the highest-precedence sibling owner machine id for `code`.
    pub async fn find(&self, code: &str) -> Option<String> {
        self.find_other(code, "").await.map(|o| o.id)
    }
}

// ---------------------------------------------------------------------------------------------
// Parties registry & dedicated task thread

#[derive(Clone)]
struct Handle {
    instance_id: u64,
    joins: mpsc::UnboundedSender<PartyChanTransport>,
    wake: Arc<Notify>,
    handoff_pending: Arc<AtomicBool>,
    evicted: Arc<AtomicBool>,
    revived: bool,
    established: Arc<AtomicBool>,
}

struct Entry {
    handle: Handle,
    /// `true` for retired kick-rotated code aliases (H1); aliases route to the live party and
    /// answer `/internal/owns` so old codes cannot be revived, without inflating `count()`.
    is_alias: bool,
}

impl Entry {
    fn owner_state(&self) -> OwnerState {
        if self.is_alias {
            OwnerState::RetiredAlias
        } else if !self.handle.revived {
            OwnerState::Existing
        } else if self.handle.established.load(Ordering::Acquire) {
            OwnerState::EstablishedRevival
        } else {
            OwnerState::FreshRevival
        }
    }
}

struct Spawn {
    instance_id: u64,
    code: String,
    party: PartyCore,
    revived: bool,
    established: Arc<AtomicBool>,
    joins: mpsc::UnboundedReceiver<PartyChanTransport>,
    wake: Arc<Notify>,
    handoff_pending: Arc<AtomicBool>,
    evicted: Arc<AtomicBool>,
    /// RAII concurrent-party slot guard (held for the full lifetime of `party_task`, R2).
    _slot_guard: Option<SlotGuard>,
}

/// Every active party on this Machine.
pub struct Parties {
    rooms: std::sync::OnceLock<Arc<crate::rooms::Rooms>>,
    room_owners: crate::siblings::Owners,
    pub(crate) clock_offset_ms: AtomicU64,
    map: Mutex<BTreeMap<String, Entry>>,
    spawn: mpsc::UnboundedSender<Spawn>,
    next_instance_id: AtomicU64,
    draining: AtomicBool,
    siblings: Siblings,
    party_owners: Arc<PartyOwners>,
    machine_id: String,
    idle_ttl_ms: AtomicU64,
    unjoined_ttl_ms: AtomicU64,
    hello_timeout_ms: AtomicU64,
    adopt_timeout_ms: AtomicU64,
    revival_first_recheck_ms: AtomicU64,
    established_after_ms: AtomicU64,
    pub entropy: Entropy,
    pub clock: Clock,
}

impl Parties {
    pub(crate) fn attach_rooms(&self, rooms: Arc<crate::rooms::Rooms>) {
        let _ = self.rooms.set(rooms);
    }
    async fn register_watch(&self, offer: &proto::WatchOffer) -> crate::rooms::WatchReply {
        if let Some(rooms) = self.rooms.get()
            && rooms.owns(&offer.room.0)
        {
            return rooms
                .register(&offer.room.0, offer.ticket.clone(), offer.key.clone())
                .await;
        }
        self.room_owners.register_watch(offer).await
    }
    pub fn start(
        entropy: Entropy,
        clock: Clock,
        siblings: Siblings,
        party_owners: Arc<PartyOwners>,
        machine_id: String,
    ) -> std::io::Result<Arc<Parties>> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Spawn>();
        let parties = Arc::new(Parties {
            rooms: std::sync::OnceLock::new(),
            room_owners: crate::siblings::Owners::new(siblings.clone()),
            clock_offset_ms: AtomicU64::new(0),
            map: Mutex::new(BTreeMap::new()),
            spawn: tx,
            next_instance_id: AtomicU64::new(1),
            draining: AtomicBool::new(false),
            siblings,
            party_owners,
            machine_id,
            idle_ttl_ms: AtomicU64::new(PARTY_IDLE_TTL_MS),
            unjoined_ttl_ms: AtomicU64::new(UNJOINED_PARTY_TTL_MS),
            hello_timeout_ms: AtomicU64::new(FIRST_MESSAGE_TIMEOUT.as_millis() as u64),
            adopt_timeout_ms: AtomicU64::new(ADOPT_TIMEOUT.as_millis() as u64),
            revival_first_recheck_ms: AtomicU64::new(REVIVAL_FIRST_RECHECK_MS),
            established_after_ms: AtomicU64::new(REVIVAL_FAST_WINDOW_MS),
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

    pub fn set_revival_recheck_ms(&self, ms: u64) {
        self.revival_first_recheck_ms
            .store(ms.max(10), Ordering::Relaxed);
    }

    pub fn set_established_after_ms(&self, ms: u64) {
        self.established_after_ms.store(ms, Ordering::Relaxed);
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

    /// Returns this Machine's tie-break [`OwnerState`] for `code`, or `None` if not hosted here.
    pub fn owns_state(&self, code: &str) -> Option<OwnerState> {
        self.lock().get(code).map(Entry::owner_state)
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

    /// Starts draining if there is no party. Called by [`crate::rooms::Rooms::close_if_empty`]
    /// under the rooms' lock; nothing takes the two locks the other way round.
    pub(crate) fn close_if_empty(&self) -> bool {
        let map = self.lock();
        map.is_empty() && !self.draining.swap(true, Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn reopen_for_test(&self) {
        self.lock().clear();
        self.draining.store(false, Ordering::SeqCst);
    }

    /// Creates a new party for `(code, secret)` unless already owned or draining.
    /// On success returns `(code, instance_id)`; on failure returns the unused `slot_guard`.
    pub fn create(
        &self,
        secret: PartySecret,
        revived: bool,
        max_parties: usize,
        slot_guard: Option<SlotGuard>,
    ) -> Result<(PartyCode, u64), Option<SlotGuard>> {
        let code = derive_party_code(&secret);
        let mut map = self.lock();
        let active = map.values().filter(|e| !e.is_alias).count();
        if self.draining() || active >= max_parties || map.contains_key(&code.0) {
            return Err(slot_guard);
        }
        let instance_id = self.next_instance_id.fetch_add(1, Ordering::Relaxed);
        let party = PartyCore::new(PartyConfig::new(code.clone(), secret));
        let (joins_tx, joins_rx) = mpsc::unbounded_channel();
        let wake = Arc::new(Notify::new());
        let handoff_pending = Arc::new(AtomicBool::new(false));
        let evicted = Arc::new(AtomicBool::new(false));
        let established = Arc::new(AtomicBool::new(!revived));
        let spawn = Spawn {
            instance_id,
            code: code.0.clone(),
            party,
            revived,
            established: Arc::clone(&established),
            joins: joins_rx,
            wake: Arc::clone(&wake),
            handoff_pending: Arc::clone(&handoff_pending),
            evicted: Arc::clone(&evicted),
            _slot_guard: slot_guard,
        };
        if let Err(send_err) = self.spawn.send(spawn) {
            return Err(send_err.0._slot_guard);
        }
        map.insert(
            code.0.clone(),
            Entry {
                handle: Handle {
                    instance_id,
                    joins: joins_tx,
                    wake,
                    handoff_pending,
                    evicted,
                    revived,
                    established,
                },
                is_alias: false,
            },
        );
        Ok((code, instance_id))
    }

    /// Revives (if absent) and joins a socket atomically under the map lock.
    /// Returns `(code, ends, Some(instance_id))` when a new revived party was created, or
    /// `(code, ends, None)` if it attached to an existing entry (dropping the unused `slot_guard`).
    pub fn revive_and_join(
        &self,
        secret: PartySecret,
        max_parties: usize,
        slot_guard: SlotGuard,
    ) -> Option<(PartyCode, PartySocketEnds, Option<u64>)> {
        let code = derive_party_code(&secret);
        let hello_timeout = self.hello_timeout();
        let mut map = self.lock();
        if let Some(e) = map.get(&code.0) {
            let (t, ends) = party_channel(Arc::clone(&e.handle.wake), hello_timeout);
            e.handle.joins.send(t).ok()?;
            e.handle.wake.notify_one();
            drop(slot_guard);
            return Some((code, ends, None));
        }
        let active = map.values().filter(|e| !e.is_alias).count();
        if self.draining() || active >= max_parties {
            return None;
        }
        let instance_id = self.next_instance_id.fetch_add(1, Ordering::Relaxed);
        let party = PartyCore::new(PartyConfig::new(code.clone(), secret));
        let (joins_tx, joins_rx) = mpsc::unbounded_channel();
        let wake = Arc::new(Notify::new());
        let handoff_pending = Arc::new(AtomicBool::new(false));
        let evicted = Arc::new(AtomicBool::new(false));
        let established = Arc::new(AtomicBool::new(false));
        let (t, ends) = party_channel(Arc::clone(&wake), hello_timeout);
        joins_tx.send(t).ok()?;
        let spawn = Spawn {
            instance_id,
            code: code.0.clone(),
            party,
            revived: true,
            established: Arc::clone(&established),
            joins: joins_rx,
            wake: Arc::clone(&wake),
            handoff_pending: Arc::clone(&handoff_pending),
            evicted: Arc::clone(&evicted),
            _slot_guard: Some(slot_guard),
        };
        if self.spawn.send(spawn).is_err() {
            return None;
        }
        wake.notify_one();
        map.insert(
            code.0.clone(),
            Entry {
                handle: Handle {
                    instance_id,
                    joins: joins_tx,
                    wake,
                    handoff_pending,
                    evicted,
                    revived: true,
                    established,
                },
                is_alias: false,
            },
        );
        Some((code, ends, Some(instance_id)))
    }

    /// Registers an adopted party (and all of its retired-code aliases, H1) atomically before
    /// answering `200`. If a retired alias collides with a stale local revival duplicate (R3),
    /// evicts the duplicate and installs the adopted party's alias cleanly.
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
        let instance_id = self.next_instance_id.fetch_add(1, Ordering::Relaxed);
        let retired: Vec<String> = party.retired_codes().iter().map(|c| c.0.clone()).collect();
        let (joins_tx, joins_rx) = mpsc::unbounded_channel();
        let wake = Arc::new(Notify::new());
        let handoff_pending = Arc::new(AtomicBool::new(false));
        let evicted = Arc::new(AtomicBool::new(false));
        let established = Arc::new(AtomicBool::new(true));
        let spawn = Spawn {
            instance_id,
            code: code.to_string(),
            party,
            revived: false,
            established: Arc::clone(&established),
            joins: joins_rx,
            wake: Arc::clone(&wake),
            handoff_pending: Arc::clone(&handoff_pending),
            evicted: Arc::clone(&evicted),
            _slot_guard: None,
        };
        if self.spawn.send(spawn).is_err() {
            return Err(AdoptRefuse::Stopped);
        }
        let handle = Handle {
            instance_id,
            joins: joins_tx,
            wake,
            handoff_pending,
            evicted,
            revived: false,
            established,
        };
        map.insert(
            code.to_string(),
            Entry {
                handle: handle.clone(),
                is_alias: false,
            },
        );
        for old in retired {
            let replace_stale_revival = map
                .get(&old)
                .is_some_and(|e| !e.is_alias && e.handle.revived);
            if replace_stale_revival && let Some(stale) = map.remove(&old) {
                stale.handle.evicted.store(true, Ordering::SeqCst);
                stale.handle.wake.notify_one();
            }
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

    /// Evicts a specific duplicate revived party instance (when a higher-precedence or lower-id
    /// sibling won the tie-break). Verifies `instance_id` so it can never evict another party.
    pub fn evict_duplicate(&self, code: &str, instance_id: u64) {
        let mut map = self.lock();
        let matches = map.get(code).is_some_and(|e| {
            e.handle.instance_id == instance_id && !e.is_alias && e.handle.revived
        });
        if matches && let Some(e) = map.remove(code) {
            e.handle.evicted.store(true, Ordering::SeqCst);
            e.handle.wake.notify_one();
        }
    }

    /// Keeps `old_code` as a retired alias (`is_alias = true`), registers `new_code` as primary,
    /// and removes `evicted_code` if owned by `instance_id` (H1).
    fn rotate_code(
        &self,
        instance_id: u64,
        old_code: &str,
        new_code: &str,
        evicted_code: Option<&str>,
    ) {
        let mut map = self.lock();
        if let Some(ev) = evicted_code {
            remove_if_owned(&mut map, ev, instance_id);
        }
        let Some(handle) = map
            .get_mut(old_code)
            .filter(|e| e.handle.instance_id == instance_id)
            .map(|e| {
                e.is_alias = true;
                e.handle.clone()
            })
        else {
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

    fn remove_all(&self, instance_id: u64, code: &str, retired: &[PartyCode]) {
        let mut map = self.lock();
        remove_if_owned(&mut map, code, instance_id);
        for rc in retired {
            remove_if_owned(&mut map, &rc.0, instance_id);
        }
    }

    fn retire(
        &self,
        instance_id: u64,
        code: &str,
        retired: &[PartyCode],
        joins: &mut mpsc::UnboundedReceiver<PartyChanTransport>,
    ) -> Option<PartyChanTransport> {
        let mut map = self.lock();
        if let Ok(t) = joins.try_recv() {
            return Some(t);
        }
        remove_if_owned(&mut map, code, instance_id);
        for rc in retired {
            remove_if_owned(&mut map, &rc.0, instance_id);
        }
        None
    }
}

fn remove_if_owned(map: &mut BTreeMap<String, Entry>, key: &str, instance_id: u64) {
    if map
        .get(key)
        .is_some_and(|e| e.handle.instance_id == instance_id)
    {
        map.remove(key);
    }
}

async fn try_party_handoff(
    parties: &Parties,
    instance_id: u64,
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
            parties.remove_all(instance_id, code, &retired);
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
        instance_id,
        mut code,
        party,
        revived,
        established,
        mut joins,
        wake,
        handoff_pending,
        evicted,
        _slot_guard,
    } = s;
    let entropy_parties = Arc::clone(&parties);
    let entropy = Box::new(move || entropy_parties.entropy.bytes16());
    let mut host = PartyHost::from_party(party, entropy);
    let mut pending: Option<
        tokio::sync::oneshot::Receiver<(proto::WatchOffer, crate::rooms::WatchReply)>,
    > = None;
    host.set_unwelcomed_timeout_ms(parties.hello_timeout_ms.load(Ordering::Relaxed));
    let started_at = parties.clock.now();
    let mut empty_since = started_at;
    let mut ever_joined = host.party().member_count() > 0;
    let mut drain_fallback = false;
    let has_siblings = !matches!(parties.siblings, Siblings::None);
    // M4 + R3: Periodic sibling tie-break checks for revived parties (default 250 ms, then 3 s up
    // to 30 s, then every 15 s) so an existing party, retired alias, or lower-id revival always
    // wins cleanly.
    let first_recheck_ms = parties.revival_first_recheck_ms.load(Ordering::Relaxed);
    let mut next_tiebreak_at: Option<u64> =
        (revived && has_siblings).then_some(started_at.saturating_add(first_recheck_ms));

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
            handoff_pending.store(false, Ordering::SeqCst);
            let retired: Vec<PartyCode> = host.party().retired_codes().to_vec();
            parties.remove_all(instance_id, &code, &retired);
            host.close_all();
            while let Ok(mut t) = joins.try_recv() {
                t.close();
            }
            return;
        }
        while let Ok(t) = joins.try_recv() {
            let _ = host.accept(t);
        }
        let now = parties
            .clock
            .now()
            .saturating_add(parties.clock_offset_ms.load(Ordering::Relaxed));
        if let Some(rx) = &mut pending {
            match rx.try_recv() {
                Ok((offer, (status, age))) => {
                    println!(
                        "relay: watch machine={} outcome={status}",
                        parties.machine_id
                    );
                    host.watch_result(now, &offer, status, age);
                    pending = None;
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => pending = None,
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
            }
        }

        if revived
            && ever_joined
            && !established.load(Ordering::Acquire)
            && now.saturating_sub(started_at)
                >= parties.established_after_ms.load(Ordering::Relaxed)
        {
            established.store(true, Ordering::Release);
        }

        if let Some(check_at) = next_tiebreak_at
            && now >= check_at
        {
            let local_state = if established.load(Ordering::Acquire) {
                OwnerState::EstablishedRevival
            } else {
                OwnerState::FreshRevival
            };
            let siblings = parties.party_owners.find_all(&code).await;
            if siblings
                .iter()
                .any(|other| other.beats(local_state, &parties.machine_id))
            {
                println!(
                    "relay: party_revive machine={} party={} outcome=yielded_to_higher_priority_owner",
                    parties.machine_id,
                    party_code_log_id(&code)
                );
                handoff_pending.store(false, Ordering::SeqCst);
                let retired: Vec<PartyCode> = host.party().retired_codes().to_vec();
                parties.remove_all(instance_id, &code, &retired);
                host.close_all();
                while let Ok(mut t) = joins.try_recv() {
                    t.close();
                }
                return;
            }
            let fast_step = parties
                .revival_first_recheck_ms
                .load(Ordering::Relaxed)
                .min(REVIVAL_FAST_RECHECK_MS);
            let step = if now.saturating_sub(started_at) < REVIVAL_FAST_WINDOW_MS {
                REVIVAL_FAST_RECHECK_MS.min(fast_step.saturating_mul(12).max(fast_step))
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
                        instance_id,
                        &old_code.0,
                        &new_code.0,
                        evicted_code.as_ref().map(|c| c.0.as_str()),
                    );
                    established.store(true, Ordering::Release);
                    // Newly generated CSPRNG code cannot collide with an old revival.
                    next_tiebreak_at = None;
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
        if pending.is_none()
            && !parties.draining()
            && let Some(offer) = host.next_watch_offer(now)
        {
            let (tx, rx) = tokio::sync::oneshot::channel();
            pending = Some(rx);
            let service = parties.clone();
            let wake = wake.clone();
            tokio::task::spawn_local(async move {
                let status = tokio::time::timeout(
                    Duration::from_millis(1500),
                    service.register_watch(&offer),
                )
                .await
                .unwrap_or((503, None));
                let _ = tx.send((offer, status));
                wake.notify_one();
            });
        }
        if host.party().member_count() > 0 {
            ever_joined = true;
        }

        if parties.draining() && !drain_fallback {
            if host.connections() == 0 && host.party().member_count() == 0 {
                handoff_pending.store(false, Ordering::SeqCst);
            } else if try_party_handoff(&parties, instance_id, &code, &mut host, &mut joins, now)
                .await
            {
                handoff_pending.store(false, Ordering::SeqCst);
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
        let idle = now.saturating_sub(empty_since);
        let ttl = if ever_joined {
            parties.idle_ttl_ms.load(Ordering::Relaxed)
        } else {
            parties.unjoined_ttl_ms.load(Ordering::Relaxed)
        };
        let hello_grace = parties.hello_timeout_ms.load(Ordering::Relaxed);
        let hard_ttl = ttl.saturating_add(hello_grace);
        let can_retire_draining = parties.draining() && !handoff_pending.load(Ordering::SeqCst);

        // Hard retirement bound: un-welcomed sockets get at most one `hello_timeout` grace beyond
        // `ttl` so chaining silent WebSockets can never hold an unjoined or empty party alive.
        if host.connections() > 0 {
            if idle >= hard_ttl || can_retire_draining {
                handoff_pending.store(false, Ordering::SeqCst);
                let retired: Vec<PartyCode> = host.party().retired_codes().to_vec();
                parties.remove_all(instance_id, &code, &retired);
                host.close_all();
                while let Ok(mut t) = joins.try_recv() {
                    t.close();
                }
                return;
            }
            continue;
        }
        if idle >= ttl || can_retire_draining {
            let retired: Vec<PartyCode> = host.party().retired_codes().to_vec();
            match parties.retire(instance_id, &code, &retired, &mut joins) {
                Some(t) => {
                    // Do NOT reset `empty_since`: this late socket must welcome before `hard_ttl`.
                    let _ = host.accept(t);
                }
                None => {
                    handoff_pending.store(false, Ordering::SeqCst);
                    return;
                }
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
            PartyConcurrentLimits::default(),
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
        assert!(lim.allow_create(v6_other)); // different /64 allowed (within /56 limit of 4)

        // R2: Exhausting the aggregate /56 ceiling (2 * 2 = 4) blocks further /64s in that /56,
        // while a different /56 is still allowed!
        let v6_same56_c = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0x1234, 0x567a, 0, 0, 0, 1));
        let v6_same56_d = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0x1234, 0x567b, 0, 0, 0, 1));
        let v6_diff56 = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0x1234, 0x5700, 0, 0, 0, 1));
        assert!(lim.allow_create(v6_same56_c)); // 4/4 in /56
        assert!(!lim.allow_create(v6_same56_d)); // blocked by /56 ceiling!
        assert!(lim.allow_create(v6_diff56)); // different /56 allowed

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
            PartyConcurrentLimits::default(),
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

    #[test]
    fn ipv4_mapped_ipv6_canonicalizes_and_extract_client_ip_hardens_headers() {
        use axum::http::HeaderValue;

        let v4 = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10));
        let v4_mapped = IpAddr::V6(Ipv4Addr::new(203, 0, 113, 10).to_ipv6_mapped());
        let v4_mapped_other = IpAddr::V6(Ipv4Addr::new(203, 0, 113, 11).to_ipv6_mapped());
        assert_eq!(canonical_ip(v4_mapped), v4);
        assert_eq!(ip_key(v4_mapped), ip_key(v4));
        assert_ne!(ip_key(v4_mapped), ip_key(v4_mapped_other));
        assert_eq!(ip_v6_56_key(v4_mapped), None);

        let peer = SocketAddr::new(v4_mapped, 12345);
        let mut h = HeaderMap::new();
        h.append("x-forwarded-for", HeaderValue::from_static("198.51.100.1"));
        // X-Forwarded-For is never trusted regardless of `trust_fly_client_ip`.
        assert_eq!(extract_client_ip(false, &h, peer), v4);
        assert_eq!(extract_client_ip(true, &h, peer), v4);

        // Multiple Fly-Client-IP headers: rightmost wins when trusted; ignored when untrusted.
        h.append("fly-client-ip", HeaderValue::from_static("198.51.100.99"));
        h.append(
            "fly-client-ip",
            HeaderValue::from_static("::ffff:192.0.2.77"),
        );
        assert_eq!(extract_client_ip(false, &h, peer), v4);
        assert_eq!(
            extract_client_ip(true, &h, peer),
            IpAddr::V4(Ipv4Addr::new(192, 0, 2, 77))
        );

        // Malformed rightmost Fly-Client-IP falls back safely to canonical peer IP.
        h.append("fly-client-ip", HeaderValue::from_static("not-an-ip"));
        assert_eq!(extract_client_ip(true, &h, peer), v4);
    }

    #[test]
    fn concurrent_cap_enforces_ipv4_ipv6_64_and_56_and_releases_on_drop() {
        let lim = PartyLimiter::with_capacity(
            PartyRateLimits::default(),
            PartyConcurrentLimits {
                parties_per_v4: 2,
                parties_per_v6_64: 2,
                parties_per_v6_56: 3,
                sockets_per_v4: 2,
                sockets_per_v6_64: 2,
                sockets_per_v6_56: 3,
            },
            2, // small max_entries to test fail-closed saturation
        );
        let ip1 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
        let ip1_mapped = IpAddr::V6(Ipv4Addr::new(192, 0, 2, 1).to_ipv6_mapped());
        let ip2 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2));
        let ip3 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 3));

        // IPv4 and IPv4-mapped IPv6 share one concurrent bucket.
        let g1 = lim.acquire_party_slot(ip1).unwrap();
        let g2 = lim.acquire_party_slot(ip1_mapped).unwrap();
        assert!(lim.acquire_party_slot(ip1).is_none());
        assert_eq!(lim.active_parties_for(ip1), 2);

        // Fill max_entries=2 with ip2; ip3 fails closed until a slot drops!
        let g3 = lim.acquire_party_slot(ip2).unwrap();
        assert!(lim.acquire_party_slot(ip3).is_none());
        drop(g3);
        let g4 = lim.acquire_party_slot(ip3).unwrap();
        drop(g1);
        drop(g2);
        drop(g4);
        assert_eq!(lim.total_active_parties(), 0);

        // IPv6 /64 + /56 concurrent cap: 2 per /64, 3 per /56.
        let v6_a = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0101, 0, 0, 0, 1));
        let v6_b = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0102, 0, 0, 0, 1));
        let v6_c = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0103, 0, 0, 0, 1));
        let lim2 = PartyLimiter::with_capacity(
            PartyRateLimits::default(),
            PartyConcurrentLimits {
                parties_per_v4: 16,
                parties_per_v6_64: 2,
                parties_per_v6_56: 3,
                sockets_per_v4: 96,
                sockets_per_v6_64: 2,
                sockets_per_v6_56: 3,
            },
            16,
        );
        let s1 = lim2.acquire_socket_slot(v6_a).unwrap();
        let s2 = lim2.acquire_socket_slot(v6_a).unwrap();
        assert!(lim2.acquire_socket_slot(v6_a).is_none()); // /64 full (2/2)
        let s3 = lim2.acquire_socket_slot(v6_b).unwrap(); // /56 now 3/3
        assert!(lim2.acquire_socket_slot(v6_c).is_none()); // /56 full!
        drop(s1);
        let s4 = lim2.acquire_socket_slot(v6_c).unwrap(); // slot freed!
        drop(s2);
        drop(s3);
        drop(s4);
        assert_eq!(lim2.total_active_sockets(), 0);

        // Default caps: IPv4 /32 (and IPv4-mapped IPv6) = 16 parties / 96 sockets;
        // IPv6 /64 = 8 / 32; IPv6 /56 = 16 / 64.
        let def = PartyLimiter::new(PartyRateLimits::default());
        let v4_parties: Vec<_> = (0..16)
            .map(|i| {
                let addr = if i % 2 == 0 { ip1 } else { ip1_mapped };
                def.acquire_party_slot(addr).expect("within IPv4 16 cap")
            })
            .collect();
        assert!(def.acquire_party_slot(ip1).is_none());
        let v4_socks: Vec<_> = (0..96)
            .map(|i| {
                let addr = if i % 2 == 0 { ip1 } else { ip1_mapped };
                def.acquire_socket_slot(addr).expect("within IPv4 96 cap")
            })
            .collect();
        assert!(def.acquire_socket_slot(ip1).is_none());
        drop(v4_parties);
        drop(v4_socks);

        let v6_p_a: Vec<_> = (0..8)
            .map(|_| def.acquire_party_slot(v6_a).expect("within IPv6 /64 8 cap"))
            .collect();
        assert!(def.acquire_party_slot(v6_a).is_none());
        let v6_p_b: Vec<_> = (0..8)
            .map(|_| {
                def.acquire_party_slot(v6_b)
                    .expect("within IPv6 /56 16 cap")
            })
            .collect();
        assert!(def.acquire_party_slot(v6_c).is_none());
        let v6_s_a: Vec<_> = (0..32)
            .map(|_| {
                def.acquire_socket_slot(v6_a)
                    .expect("within IPv6 /64 32 cap")
            })
            .collect();
        assert!(def.acquire_socket_slot(v6_a).is_none());
        let v6_s_b: Vec<_> = (0..32)
            .map(|_| {
                def.acquire_socket_slot(v6_b)
                    .expect("within IPv6 /56 64 cap")
            })
            .collect();
        assert!(def.acquire_socket_slot(v6_c).is_none());
        drop((v6_p_a, v6_p_b, v6_s_a, v6_s_b));
        assert_eq!(def.total_active_parties(), 0);
        assert_eq!(def.total_active_sockets(), 0);
    }

    #[test]
    fn l1_single_ipv6_64_auth_failures_cannot_block_neighbour_64_in_same_56() {
        let lim = PartyLimiter::new(PartyRateLimits::default());
        let attacker = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0101, 0, 0, 0, 1));
        let second_64 = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0102, 0, 0, 0, 1));
        let neighbour = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x01fe, 0, 0, 0, 1));
        let other56 = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0xaaaa, 0x0201, 0, 0, 0, 1));

        // One `/64` spamming 60 auth failures blocks itself at 10, but NEVER blocks unrelated
        // `/64`s in the same `/56`!
        for _ in 0..60 {
            lim.record_auth_failure(attacker);
            assert!(
                !lim.is_auth_blocked(neighbour),
                "single /64 must not exhaust the /56 auth-failure ceiling"
            );
            assert!(!lim.is_auth_blocked(other56));
        }
        assert!(lim.is_auth_blocked(attacker));

        // Same invariant holds for connects and creates.
        let mut connects_ok = 0;
        while lim.allow_connect(attacker) {
            connects_ok += 1;
        }
        assert_eq!(connects_ok, PartyRateLimits::default().connect_per_window);
        assert!(lim.allow_connect(neighbour));

        let mut creates_ok = 0;
        while lim.allow_create(attacker) {
            creates_ok += 1;
        }
        assert_eq!(creates_ok, PartyRateLimits::default().create_per_window);
        assert!(lim.allow_create(neighbour));

        // Two distinct `/64`s in the same `/56` exhausting their auth budgets DO trip the `/56`
        // aggregate ceiling (20), blocking a third `/64` in that `/56` while leaving other `/56`s
        // unaffected.
        for _ in 0..PartyRateLimits::default().auth_failures_per_window {
            lim.record_auth_failure(second_64);
        }
        assert!(lim.is_auth_blocked(second_64));
        assert!(lim.is_auth_blocked(neighbour));
        assert!(!lim.is_auth_blocked(other56));
    }

    #[test]
    fn owner_state_precedence_ranks_retired_and_existing_above_lower_id_revival() {
        let dummy: SocketAddr = "127.0.0.1:8081".parse().unwrap();
        let retired_hi = PartyOwner {
            id: "m-z".into(),
            addr: dummy,
            state: OwnerState::RetiredAlias,
        };
        let existing_hi = PartyOwner {
            id: "m-z".into(),
            addr: dummy,
            state: OwnerState::Existing,
        };
        let established_hi = PartyOwner {
            id: "m-z".into(),
            addr: dummy,
            state: OwnerState::EstablishedRevival,
        };
        let fresh_lo = PartyOwner {
            id: "m-a".into(),
            addr: dummy,
            state: OwnerState::FreshRevival,
        };
        let fresh_hi = PartyOwner {
            id: "m-z".into(),
            addr: dummy,
            state: OwnerState::FreshRevival,
        };

        // R3: Retired alias, Existing, and EstablishedRevival on higher ID ALL beat FreshRevival on lower ID!
        assert!(retired_hi.beats(OwnerState::FreshRevival, "m-a"));
        assert!(existing_hi.beats(OwnerState::FreshRevival, "m-a"));
        assert!(established_hi.beats(OwnerState::FreshRevival, "m-a"));
        assert!(retired_hi.beats(OwnerState::Existing, "m-a"));

        // Reverse: FreshRevival on lower ID NEVER beats Existing or RetiredAlias on higher ID!
        assert!(!fresh_lo.beats(OwnerState::RetiredAlias, "m-z"));
        assert!(!fresh_lo.beats(OwnerState::Existing, "m-z"));
        assert!(!fresh_lo.beats(OwnerState::EstablishedRevival, "m-z"));

        // Equal states tie-break by lower machine_id; self never beats self.
        assert!(fresh_lo.beats(OwnerState::FreshRevival, "m-z"));
        assert!(!fresh_hi.beats(OwnerState::FreshRevival, "m-a"));
        assert!(!fresh_lo.beats(OwnerState::FreshRevival, "m-a"));
    }
}

//! The room registry and room tasks.
//!
//! `RoomHost` is not `Send` (its entropy closure need not be), so every room runs as a local task
//! on one dedicated thread (`relay-rooms`) with a current-thread runtime. HTTP handlers on the
//! main runtime reach rooms through [`Rooms`] (a mutex-guarded map of channel handles).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use net::{RoomHost, Transport};
use proto::{RoomCode, RoomConfig, RoomCore, RoomKind, RoomPhase, Turn};
use tokio::sync::{Notify, Semaphore, mpsc};

use crate::chan::{ChanTransport, SocketEnds};
use crate::parties::Parties;
use crate::siblings::{ADOPT_TIMEOUT, AdoptOutcome, Siblings};

/// A room with no connections for this long is dropped (covers a created room nobody joined,
/// and a finished one everybody left). Above the 120 s `away_grace_ms` and 130 s client
/// `give_up_ms` so an all-away room survives mobile backgrounding.
pub const ROOM_IDLE_TTL_MS: u64 = 150_000;
/// A lobby whose players are only away lives this long instead: a link they have sent must lead
/// somewhere, and they may come back from another page or app. [`Rooms::may_wait`] has the limits.
/// Lobbies with large maps wait as long as before when space is short ([`Files::in_the_way`]).
pub const AWAY_LOBBY_TTL_MS: u64 = 600_000;
/// So many such lobbies of one address stay longer than [`ROOM_IDLE_TTL_MS`].
const AWAY_LOBBIES_PER_ADDRESS: usize = 3;
/// None stays longer while fewer places for rooms than this are free.
const PLACES_KEPT_FREE: usize = 50;
/// How often a room that waits for its players looks whether it still may.
const WAIT_LOOK_MS: u64 = 1_000;
/// An open session (shared Lab / Practice) has no away grace and auto-closes promptly once
/// every client leaves so Fly Machines scale to zero cleanly (`hub-spec.md` §5.3).
pub const OPEN_SESSION_EMPTY_TTL_MS: u64 = 5_000;
/// Maximum wait after SIGTERM before a room in play is handed off without waiting for the next
/// turn-hash quorum (tech §4.5).
pub const HANDOFF_DEADLINE_MS: u64 = 20_000;
/// Total byte budget for concurrent room handoffs exported or adopted per Machine.
pub(crate) const HANDOFF_BUDGET_BYTES: usize = 16 << 20;
// A page of the log has more in memory than on the way: 1 KiB, and two bytes for every entry.
const _: () = assert!(
    proto::room::MAX_ROOM_BLOB_BYTES + proto::room::MAX_TURN_LOG_BYTES / 16 * 15 + (64 << 10)
        <= crate::MAX_ADOPT_BODY
);
/// Minimum byte weight reserved for one room handoff.
pub(crate) const MIN_HANDOFF_BYTES: usize = 64 << 10;
/// Pause before retrying a room handoff after a sibling answered `429 Too Many Requests`.
const HANDOFF_BUSY_RETRY_MS: u64 = 500;
/// After this long receiving only `429` busy answers, fall back to running locally.
const HANDOFF_BUSY_LIMIT_MS: u64 = 60_000;
/// Room tasks pump at least this often (deadlines, silence) even without traffic.
const TICK: Duration = Duration::from_millis(100);

/// Crockford base32 (tech §4.5, UA §3.4 `?room=XXXXXX`), accepted by [`normalize_code`].
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Unambiguous 26-character subset of Crockford base32 used for newly generated room codes.
/// Excludes `0`, `1`, `2`, `5`, `I`, `L`, `O`, `S`, `U`, `Z` so spoken or pixel-rendered codes
/// are never misread (26^6 ≈ 308M codes). [`normalize_code`] still accepts full Crockford.
const ROOM_CODE_GEN: &[u8; 26] = b"346789ABCDEFGHJKMNPQRTVWXY";

/// Normalises a user-typed code: trims, uppercases, maps Crockford's aliases (`I`/`L` → `1`,
/// `O` → `0`). `None` unless the result is six Crockford characters.
pub fn normalize_code(raw: &str) -> Option<String> {
    let code: String = raw
        .trim()
        .chars()
        .map(|c| match c.to_ascii_uppercase() {
            'I' | 'L' => '1',
            'O' => '0',
            c => c,
        })
        .collect();
    (code.len() == 6 && code.bytes().all(|b| CROCKFORD.contains(&b))).then_some(code)
}

/// OS randomness: `/dev/urandom` (the relay runs on Linux). Checked at startup.
pub struct Entropy(Mutex<File>);

impl Entropy {
    pub fn open() -> std::io::Result<Entropy> {
        let mut f = File::open("/dev/urandom")?;
        let mut probe = [0u8; 16];
        f.read_exact(&mut probe)?;
        Ok(Entropy(Mutex::new(f)))
    }

    pub fn bytes16(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        let ok = self
            .0
            .lock()
            .map(|mut f| f.read_exact(&mut b).is_ok())
            .unwrap_or(false);
        if !ok {
            // Never panic; fall back to the std hasher's per-process random keys.
            use std::hash::{BuildHasher, Hasher};
            static N: AtomicU64 = AtomicU64::new(0);
            for half in b.chunks_mut(8) {
                let mut h = std::collections::hash_map::RandomState::new().build_hasher();
                h.write_u64(N.fetch_add(1, Ordering::Relaxed));
                half.copy_from_slice(&h.finish().to_le_bytes());
            }
        }
        b
    }

    pub fn room_code(&self) -> String {
        // Rejection-sample from [0, 234) (9 * 26) for uniform distribution across ROOM_CODE_GEN.
        let mut out = String::with_capacity(6);
        for _ in 0..4 {
            for b in self.bytes16() {
                if b < 234 {
                    out.push(ROOM_CODE_GEN[usize::from(b % 26)] as char);
                    if out.len() == 6 {
                        return out;
                    }
                }
            }
        }
        for b in self.bytes16() {
            out.push(ROOM_CODE_GEN[usize::from(b) % ROOM_CODE_GEN.len()] as char);
            if out.len() == 6 {
                break;
            }
        }
        out
    }
}

/// Milliseconds since the relay started: the rooms' `now`.
#[derive(Clone, Copy)]
pub struct Clock(Instant);

impl Clock {
    pub fn new() -> Clock {
        Clock(Instant::now())
    }
    pub fn now(&self) -> u64 {
        u64::try_from(self.0.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

impl Default for Clock {
    fn default() -> Self {
        Clock::new()
    }
}

/// Why [`Rooms::adopt`] refused to register an imported room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdoptRefuse {
    Draining,
    AtCapacity,
    AlreadyOwned,
    Stopped,
}

pub(crate) type WatchReply = (u16, Option<u64>);
type Registration = (
    proto::WatchTicket,
    proto::WatchKey,
    tokio::sync::oneshot::Sender<WatchReply>,
);
struct Handle {
    registration: mpsc::Sender<Registration>,
    _slot: Option<Arc<crate::parties::SlotGuard>>,
    joins: mpsc::Sender<ChanTransport>,
    wake: Arc<Notify>,
    /// A socket has written something and has space again.
    written: Arc<Notify>,
    /// The room is mid-match (draining waits for these if handoff falls back).
    playing: Arc<AtomicBool>,
    /// True while a drain handoff for this room has not yet completed or fallen back.
    handoff_pending: Arc<AtomicBool>,
}

use crate::shares::{Accounts, Files};
struct Spawn {
    registration: mpsc::Receiver<Registration>,
    files: Files,
    snapshots: Files,
    turn_logs: Files,
    code: String,
    /// `Some(room)` when adopted via `/internal/adopt`; `None` for a newly created room.
    adopted: Option<RoomCore>,
    origin: Option<proto::history::Origin>,
    /// Who made the room, as far as this Machine knows.
    address: Option<crate::parties::IpKey>,
    joins: mpsc::Receiver<ChanTransport>,
    wake: Arc<Notify>,
    written: Arc<Notify>,
    playing: Arc<AtomicBool>,
    handoff_pending: Arc<AtomicBool>,
}

/// A lobby that has outlived [`ROOM_IDLE_TTL_MS`] for the sake of its absent players.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    players: usize,
    since: u64,
    address: Option<crate::parties::IpKey>,
}

/// Whether the lobby `code` among these may go on waiting. Too many have to go: those with the
/// fewest players first, and of them the oldest.
fn stays(waiting: &BTreeMap<String, Waiting>, code: &str, rooms: usize, max_rooms: usize) -> bool {
    let Some(me) = waiting.get(code) else {
        return false;
    };
    let mine = (me.players, me.since, code);
    let sooner = |same: bool| {
        (waiting.iter())
            .filter(|(_, w)| !same || w.address == me.address)
            .filter(|(c, w)| (w.players, w.since, c.as_str()) < mine)
            .count()
    };
    let theirs = waiting.values().filter(|w| w.address == me.address);
    let too_many_here = (rooms + PLACES_KEPT_FREE).saturating_sub(max_rooms);
    let too_many_theirs = theirs.count().saturating_sub(AWAY_LOBBIES_PER_ADDRESS);
    sooner(false) >= too_many_here && (me.address.is_none() || sooner(true) >= too_many_theirs)
}

/// Every room on this Machine.
pub struct Rooms {
    pub(crate) history: proto::history::Pool,
    accounts: Accounts,
    handoff_out: Arc<Semaphore>,
    map: Mutex<BTreeMap<String, Handle>>,
    waiting: Mutex<BTreeMap<String, Waiting>>,
    max_rooms: AtomicUsize,
    spawn: mpsc::UnboundedSender<Spawn>,
    draining: AtomicBool,
    siblings: Siblings,
    machine_id: String,
    pub(crate) clock_offset_ms: AtomicU64,
    handoff_deadline_ms: AtomicU64,
    adopt_timeout_ms: AtomicU64,
    open_session_empty_ttl_ms: AtomicU64,
    fast_forward_max_ticks: AtomicU64,
    donor_begin_timeout_ms: AtomicU64,
    donor_finish_timeout_ms: AtomicU64,
    hidden_tab_leave_ms: AtomicU64,
    /// Live Trials that ended here, by their rules.
    pub trials: crate::trials::Trials,
    pub entropy: Entropy,
    pub clock: Clock,
}

impl Rooms {
    pub(crate) fn now_ms(&self) -> u64 {
        self.clock
            .now()
            .saturating_add(self.clock_offset_ms.load(Ordering::Relaxed))
    }

    /// Starts the room thread.
    pub fn start(
        entropy: Entropy,
        clock: Clock,
        siblings: Siblings,
        machine_id: String,
    ) -> std::io::Result<Arc<Rooms>> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Spawn>();
        let rooms = Arc::new(Rooms {
            history: proto::history::Pool::default(),
            accounts: Accounts::default(),
            handoff_out: Arc::new(Semaphore::new(HANDOFF_BUDGET_BYTES)),
            map: Mutex::new(BTreeMap::new()),
            waiting: Mutex::new(BTreeMap::new()),
            max_rooms: AtomicUsize::new(crate::DEFAULT_MAX_ROOMS),
            spawn: tx,
            draining: AtomicBool::new(false),
            siblings,
            machine_id,
            clock_offset_ms: AtomicU64::new(0),
            handoff_deadline_ms: AtomicU64::new(HANDOFF_DEADLINE_MS),
            adopt_timeout_ms: AtomicU64::new(ADOPT_TIMEOUT.as_millis() as u64),
            open_session_empty_ttl_ms: AtomicU64::new(OPEN_SESSION_EMPTY_TTL_MS),
            fast_forward_max_ticks: AtomicU64::new(u64::from(proto::FAST_FORWARD_LOG_TICKS)),
            donor_begin_timeout_ms: AtomicU64::new(proto::DONOR_BEGIN_TIMEOUT_MS),
            donor_finish_timeout_ms: AtomicU64::new(proto::DONOR_FINISH_TIMEOUT_MS),
            hidden_tab_leave_ms: AtomicU64::new(proto::HIDDEN_TAB_LEAVE_MS),
            trials: Default::default(),
            entropy,
            clock,
        });
        let weak = Arc::downgrade(&rooms);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        std::thread::Builder::new()
            .name("relay-rooms".into())
            .spawn(move || {
                let local = tokio::task::LocalSet::new();
                local.block_on(&rt, async move {
                    while let Some(s) = rx.recv().await {
                        let Some(rooms) = weak.upgrade() else { break };
                        tokio::task::spawn_local(room_task(rooms, s));
                    }
                });
            })?;
        Ok(rooms)
    }

    pub(crate) fn set_max_rooms(&self, n: usize) {
        self.max_rooms.store(n, Ordering::Relaxed);
    }

    /// Whether a lobby with these absent players may outlive [`ROOM_IDLE_TTL_MS`]. The room asks
    /// again and again, for others need the place more as it gets scarce.
    fn may_wait(&self, code: &str, me: Waiting) -> bool {
        let rooms = self.count();
        let max_rooms = self.max_rooms.load(Ordering::Relaxed);
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        waiting.insert(code.to_string(), me);
        stays(&waiting, code, rooms, max_rooms)
    }

    /// The room is gone, or somebody is there again.
    fn waits_no_more(&self, code: &str) {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        waiting.remove(code);
    }

    pub fn set_handoff_deadline_ms(&self, ms: u64) {
        self.handoff_deadline_ms.store(ms, Ordering::Relaxed);
    }

    pub fn set_adopt_timeout_ms(&self, ms: u64) {
        self.adopt_timeout_ms.store(ms, Ordering::Relaxed);
    }

    pub fn set_open_session_empty_ttl_ms(&self, ms: u64) {
        self.open_session_empty_ttl_ms.store(ms, Ordering::Relaxed);
    }

    pub fn set_live_timings(
        &self,
        fast_forward_max_ticks: u32,
        donor_begin_timeout_ms: u64,
        donor_finish_timeout_ms: u64,
        hidden_tab_leave_ms: u64,
    ) {
        self.fast_forward_max_ticks
            .store(u64::from(fast_forward_max_ticks), Ordering::Relaxed);
        self.donor_begin_timeout_ms
            .store(donor_begin_timeout_ms, Ordering::Relaxed);
        self.donor_finish_timeout_ms
            .store(donor_finish_timeout_ms, Ordering::Relaxed);
        self.hidden_tab_leave_ms
            .store(hidden_tab_leave_ms, Ordering::Relaxed);
    }

    pub(crate) fn shares(&self, ip: Option<std::net::IpAddr>) -> crate::shares::Shares {
        self.accounts.shares(ip)
    }

    pub(crate) fn room_config(&self, code: String) -> RoomConfig {
        let mut cfg = RoomConfig::new(RoomCode(code), RoomKind::Relay);
        cfg.fast_forward_max_ticks = self.fast_forward_max_ticks.load(Ordering::Relaxed) as u32;
        cfg.donor_begin_timeout_ms = self.donor_begin_timeout_ms.load(Ordering::Relaxed);
        cfg.donor_finish_timeout_ms = self.donor_finish_timeout_ms.load(Ordering::Relaxed);
        cfg.hidden_tab_leave_ms = self.hidden_tab_leave_ms.load(Ordering::Relaxed);
        cfg
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Handle>> {
        // A poisoned lock only means another thread panicked mid-update of a plain map.
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn count(&self) -> usize {
        self.lock().len()
    }

    pub fn owns(&self, code: &str) -> bool {
        self.lock().contains_key(code)
    }

    pub fn playing(&self) -> usize {
        self.lock()
            .values()
            .filter(|h| h.playing.load(Ordering::SeqCst))
            .count()
    }

    pub fn handoffs_pending(&self) -> usize {
        self.lock()
            .values()
            .filter(|h| h.handoff_pending.load(Ordering::SeqCst))
            .count()
    }

    pub fn draining(&self) -> bool {
        self.draining.load(Ordering::SeqCst)
    }

    /// No new rooms; every room tells its connections `Draining` and begins handoff (tech §4.5).
    pub fn set_draining(&self) {
        let map = self.lock();
        if self.draining.swap(true, Ordering::SeqCst) {
            return;
        }
        for h in map.values() {
            h.handoff_pending.store(true, Ordering::SeqCst);
            h.wake.notify_one();
        }
    }

    /// Starts draining if there is no room and no party. The check and the switch happen under both
    /// locks, so nobody can create, revive or hand over one in between.
    pub fn close_if_empty(&self, parties: &Parties) -> bool {
        let map = self.lock();
        if !map.is_empty() || self.draining() || !parties.close_if_empty() {
            return false;
        }
        self.draining.store(true, Ordering::SeqCst);
        true
    }

    /// No space for one more room beside `count`.
    fn full(&self, count: usize, max_rooms: usize) -> bool {
        count >= max_rooms || self.accounts.turn_logs_low()
    }
    pub(crate) fn at_capacity(&self, max_rooms: usize) -> bool {
        self.full(self.count(), max_rooms)
    }

    /// Creates a room with `code` unless it exists here or this Machine is draining.
    pub fn create(&self, code: &str) -> bool {
        self.create_with_slot(code, None, None, usize::MAX)
    }
    pub(crate) fn create_with_slot(
        &self,
        code: &str,
        slot: Option<Arc<crate::parties::SlotGuard>>,
        ip: Option<std::net::IpAddr>,
        max_rooms: usize,
    ) -> bool {
        let mut map = self.lock();
        if self.draining() || self.full(map.len(), max_rooms) || map.contains_key(code) {
            return false;
        }
        let (joins_tx, joins_rx) = mpsc::channel(32);
        let (register, registration) = mpsc::channel(8);
        let wake = Arc::new(Notify::new());
        let written = Arc::new(Notify::new());
        let playing = Arc::new(AtomicBool::new(false));
        let handoff_pending = Arc::new(AtomicBool::new(false));
        let spawn = Spawn {
            code: code.to_string(),
            adopted: None,
            origin: ip.map(history_origin),
            address: ip.map(crate::parties::ip_key),
            files: self.accounts.files(ip),
            snapshots: self.accounts.snapshots(ip),
            turn_logs: self.accounts.turn_logs(ip),
            joins: joins_rx,
            registration,
            wake: Arc::clone(&wake),
            written: Arc::clone(&written),
            playing: Arc::clone(&playing),
            handoff_pending: Arc::clone(&handoff_pending),
        };
        if self.spawn.send(spawn).is_err() {
            return false;
        }
        map.insert(
            code.to_string(),
            Handle {
                _slot: slot,
                joins: joins_tx,
                registration: register,
                wake,
                written,
                playing,
                handoff_pending,
            },
        );
        true
    }

    /// Registers an adopted room (from `POST /internal/adopt`) atomically before the HTTP handler
    /// answers `200`, refusing when draining, at capacity, or already owned.
    pub fn adopt(
        &self,
        code: &str,
        mut room: RoomCore,
        max_rooms: usize,
    ) -> Result<(), AdoptRefuse> {
        let mut map = self.lock();
        if self.draining() {
            return Err(AdoptRefuse::Draining);
        }
        if map.len() >= max_rooms {
            return Err(AdoptRefuse::AtCapacity);
        }
        if map.contains_key(code) {
            return Err(AdoptRefuse::AlreadyOwned);
        }
        let mut files = self.accounts.files(None);
        if files.reserve(room.file_bytes()) < room.file_bytes() {
            return Err(AdoptRefuse::AtCapacity);
        }
        let mut turn_logs = self.accounts.turn_logs(None);
        if turn_logs.reserve(room.turn_reserve()) < room.turn_reserve() {
            return Err(AdoptRefuse::AtCapacity);
        }
        room.account_history(self.history.clone(), None);
        let is_playing = matches!(
            room.phase(),
            RoomPhase::Playing { .. } | RoomPhase::Live { .. }
        );
        let (joins_tx, joins_rx) = mpsc::channel(32);
        let (register, registration) = mpsc::channel(8);
        let wake = Arc::new(Notify::new());
        let written = Arc::new(Notify::new());
        let playing = Arc::new(AtomicBool::new(is_playing));
        let handoff_pending = Arc::new(AtomicBool::new(false));
        let spawn = Spawn {
            code: code.to_string(),
            adopted: Some(room),
            origin: None,
            address: None,
            files,
            snapshots: self.accounts.snapshots(None),
            turn_logs,
            joins: joins_rx,
            registration,
            wake: Arc::clone(&wake),
            written: Arc::clone(&written),
            playing: Arc::clone(&playing),
            handoff_pending: Arc::clone(&handoff_pending),
        };
        if self.spawn.send(spawn).is_err() {
            return Err(AdoptRefuse::Stopped);
        }
        map.insert(
            code.to_string(),
            Handle {
                _slot: None,
                joins: joins_tx,
                registration: register,
                wake,
                written,
                playing,
                handoff_pending,
            },
        );
        Ok(())
    }

    pub(crate) async fn register(
        &self,
        code: &str,
        ticket: proto::WatchTicket,
        key: proto::WatchKey,
    ) -> WatchReply {
        if self.draining() {
            return (503, None);
        }
        let Some(sender) = self.lock().get(code).map(|r| r.registration.clone()) else {
            return (404, None);
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        if sender.try_send((ticket, key, tx)).is_err() {
            return (503, None);
        }
        tokio::time::timeout(Duration::from_millis(1500), rx)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or((503, None))
    }

    /// Hands a new socket to room `code`: the socket task's ends, or `None` if not here.
    pub fn join(&self, code: &str) -> Option<SocketEnds> {
        self.join_for(code, None)
    }
    pub(crate) fn join_for(&self, code: &str, ip: Option<std::net::IpAddr>) -> Option<SocketEnds> {
        let map = self.lock();
        let h = map.get(code)?;
        let (t, ends) = crate::chan::channel_for(
            Arc::clone(&h.wake),
            Arc::clone(&h.written),
            self.accounts.shares(ip),
        );
        // A busy handoff closes the new socket without a final refusal.
        // The session then retries against the current owner.
        if let Err(mpsc::error::TrySendError::Closed(_)) = h.joins.try_send(t) {
            return None;
        }
        h.wake.notify_one();
        Some(ends)
    }

    /// Unconditionally removes `code` from the registry (after handoff succeeded or timed out).
    fn remove(&self, code: &str) {
        self.lock().remove(code);
        self.waits_no_more(code);
    }

    /// Removes `code` if no join is in flight. Called by the room task under the map lock, so a
    /// concurrent [`Rooms::join`] either lands before (and is seen) or finds no room.
    fn retire(
        &self,
        code: &str,
        joins: &mut mpsc::Receiver<ChanTransport>,
    ) -> Option<ChanTransport> {
        let mut map = self.lock();
        if let Ok(t) = joins.try_recv() {
            return Some(t);
        }
        map.remove(code);
        drop(map);
        self.waits_no_more(code);
        None
    }
}

struct DrainState {
    since: u64,
    start_turn: Option<Turn>,
    fallback: bool,
    retry_at: u64,
    busy_since: Option<u64>,
}

enum HandoffResult {
    /// Handed off (or ambiguous); room task exits.
    Done,
    /// No sibling accepted; room keeps running locally until `kill_timeout`.
    Fallback,
    /// Outgoing handoff byte budget is full; room keeps running and retries next pump.
    Deferred,
    /// Receiver answered `429` busy before reading the body; pause before retrying.
    Busy,
}

/// Exports the room, posts it to a sibling, and on `Adopted` or `Ambiguous` deletes the room and
/// closes every socket (returning [`HandoffResult::Done`] so `room_task` exits). When the outgoing
/// handoff byte budget is full, returns [`HandoffResult::Deferred`] without blocking the room task.
async fn try_handoff(
    rooms: &Rooms,
    code: &str,
    host: &mut RoomHost<ChanTransport>,
    joins: &mut mpsc::Receiver<ChanTransport>,
    now: u64,
) -> HandoffResult {
    let weight = handoff_weight(host.room());
    let Ok(_permit) = rooms.handoff_out.try_acquire_many(weight) else {
        return HandoffResult::Deferred;
    };
    let bytes = host.room().export(now);
    let timeout = Duration::from_millis(rooms.adopt_timeout_ms.load(Ordering::Relaxed));
    let outcome = rooms
        .siblings
        .adopt_with_timeout(code, &bytes, timeout)
        .await;
    drop(bytes);
    match outcome {
        AdoptOutcome::Adopted | AdoptOutcome::Ambiguous => {
            let label = match outcome {
                AdoptOutcome::Adopted => "handed_off",
                AdoptOutcome::Ambiguous => "ambiguous_deleted",
                AdoptOutcome::Busy | AdoptOutcome::Refused => unreachable!(),
            };
            println!(
                "relay: handoff machine={} outcome={label}",
                rooms.machine_id
            );
            rooms.remove(code);
            host.close_all();
            while let Ok(mut t) = joins.try_recv() {
                t.close();
            }
            HandoffResult::Done
        }
        AdoptOutcome::Busy => {
            println!(
                "relay: handoff machine={} outcome=deferred(busy)",
                rooms.machine_id
            );
            HandoffResult::Busy
        }
        AdoptOutcome::Refused => {
            println!(
                "relay: handoff machine={} outcome=refused(fallback)",
                rooms.machine_id
            );
            HandoffResult::Fallback
        }
    }
}

/// What a move to another server is charged: everything large that a room stores.
fn handoff_weight(room: &RoomCore) -> u32 {
    (room.file_bytes())
        .saturating_add(room.history_bytes())
        .saturating_add(room.turn_log_bytes())
        .clamp(MIN_HANDOFF_BYTES, HANDOFF_BUDGET_BYTES) as u32
}

fn history_origin(ip: std::net::IpAddr) -> proto::history::Origin {
    use crate::parties::{IpKey, ip_key};
    match ip_key(ip) {
        IpKey::V4(octets) => proto::history::Origin {
            address: u32::from_be_bytes(octets).into(),
            prefix: None,
        },
        IpKey::V6Prefix(octets) => {
            let address = u64::from_be_bytes(octets);
            proto::history::Origin {
                address,
                prefix: Some(address >> 8),
            }
        }
    }
}

/// What a room may store for the moment: files, and snapshots for whoever joins late.
fn reserve(
    host: &RoomHost<ChanTransport>,
    files: &mut Files,
    snapshots: &mut Files,
) -> (usize, usize) {
    let file_limit = files.reserve(proto::room::MAX_ROOM_BLOB_BYTES);
    let snapshot_limit = if host.room().is_live() {
        snapshots.reserve(proto::MAX_SNAPSHOT_COMPRESSED_BYTES)
    } else {
        0
    };
    (file_limit, snapshot_limit)
}

async fn room_task(rooms: Arc<Rooms>, s: Spawn) {
    let Spawn {
        mut files,
        mut snapshots,
        mut turn_logs,
        mut registration,
        code,
        adopted,
        origin,
        address,
        mut joins,
        wake,
        written,
        playing,
        handoff_pending,
    } = s;
    let entropy_rooms = Arc::clone(&rooms);
    let entropy = Box::new(move || entropy_rooms.entropy.bytes16());
    let mut host: RoomHost<ChanTransport> = match adopted {
        Some(room) => RoomHost::from_room(room, entropy),
        None => {
            let mut room = RoomCore::new(rooms.room_config(code.clone()));
            room.account_history(rooms.history.clone(), origin);
            RoomHost::from_room(room, entropy)
        }
    };
    let mut empty_since = rooms.now_ms();
    // For a room that waits for absent players: when it asks the next time whether it still may.
    let mut look_at: Option<u64> = None;
    // Since when the room's time is over.
    let mut over_since: Option<u64> = None;
    let mut drain_state: Option<DrainState> = None;
    loop {
        let sleep_dur = match host.room().next_wake_ms(rooms.now_ms()) {
            Some(ms) => Duration::from_millis(ms.max(1)).min(TICK),
            None => TICK,
        };
        let due = tokio::time::Instant::now() + sleep_dur;
        loop {
            tokio::select! {
                j = joins.recv() => {
                    if let Some(t) = j {
                        host.accept(t);
                    }
                }
                Some((ticket,key,reply))=registration.recv()=>{
                    let result=if rooms.draining(){503}else{host.set_watch_key(&ticket,key)};
                    let now=rooms.now_ms();
                    let reply_value=if result!=200 { (result,None) } else {
                        match host.room().phase() {
                            RoomPhase::Live{open_session:false,..} => (200,host.room().live_watch_age(now)),
                            RoomPhase::Playing{..} => (200,None),
                            RoomPhase::Lobby => (425,None),
                            _ => (409,None),
                        }
                    };
                    let _=reply.send(reply_value);
                }
                _ = wake.notified() => {}
                // Written frames only make space for what waits. A whole pass could write the next
                // one, and wake itself with it. `due` stays, so they can't hold up a pass either.
                _ = written.notified() => {
                    let now = rooms.now_ms();
                    let (file_limit, snapshot_limit) =
                        reserve(&host, &mut files, &mut snapshots);
                    host.deliver_waiting(now, file_limit, snapshot_limit);
                    files.release_to(host.room().file_bytes());
                    snapshots.release_to(host.room().snapshot_bytes());
                    continue;
                }
                _ = tokio::time::sleep_until(due) => {}
            }
            break;
        }
        while let Ok(t) = joins.try_recv() {
            host.accept(t);
        }
        let now = rooms.now_ms();
        let turn_before = match host.room().phase() {
            RoomPhase::Playing { turn, .. } => Some(turn),
            RoomPhase::Live { tick, .. } => Some(tick / proto::LIVE_HASH_INTERVAL_TICKS),
            _ => None,
        };
        if rooms.draining() {
            host.set_draining(now);
        }
        // No await between taking the available allowance and returning the unused part.
        let (file_limit, snapshot_limit) = reserve(&host, &mut files, &mut snapshots);
        host.set_turn_space(turn_logs.reserve(host.room().max_turn_space()));
        host.pump_with_limits(now, file_limit, snapshot_limit);
        turn_logs.release_to(host.room().turn_reserve());
        files.release_to(host.room().file_bytes());
        snapshots.release_to(host.room().snapshot_bytes());
        if let Some(trial) = host.take_finished_trial() {
            rooms.trials.count(&trial);
        }
        let phase = host.room().phase();
        playing.store(
            matches!(phase, RoomPhase::Playing { .. } | RoomPhase::Live { .. }),
            Ordering::SeqCst,
        );

        if rooms.draining() {
            let ds = drain_state.get_or_insert_with(|| DrainState {
                since: now,
                start_turn: turn_before.or(match phase {
                    RoomPhase::Playing { turn, .. } => Some(turn),
                    RoomPhase::Live { tick, .. } => Some(tick / proto::LIVE_HASH_INTERVAL_TICKS),
                    _ => None,
                }),
                fallback: false,
                retry_at: 0,
                busy_since: None,
            });
            if !ds.fallback {
                let attempt = match phase {
                    RoomPhase::Over | RoomPhase::Desynced { .. } => {
                        handoff_pending.store(false, Ordering::SeqCst);
                        false
                    }
                    RoomPhase::Lobby
                        if host.room().player_connections() == 0
                            && host.room().lobby().seats.is_empty() =>
                    {
                        handoff_pending.store(false, Ordering::SeqCst);
                        false
                    }
                    RoomPhase::Lobby => true,
                    RoomPhase::Playing { turn, .. } => {
                        let quorum_reached = ds.start_turn.is_some_and(|t0| turn != t0);
                        let deadline_hit = now.saturating_sub(ds.since)
                            >= rooms.handoff_deadline_ms.load(Ordering::Relaxed);
                        quorum_reached || deadline_hit || host.room().player_connections() == 0
                    }
                    RoomPhase::Live { tick, .. } => {
                        let checkpoint_reached = ds
                            .start_turn
                            .is_some_and(|t0| tick / proto::LIVE_HASH_INTERVAL_TICKS != t0);
                        let deadline_hit = now.saturating_sub(ds.since)
                            >= rooms.handoff_deadline_ms.load(Ordering::Relaxed);
                        checkpoint_reached || deadline_hit || host.room().player_connections() == 0
                    }
                };
                if attempt && now >= ds.retry_at {
                    match try_handoff(&rooms, &code, &mut host, &mut joins, now).await {
                        HandoffResult::Done => return,
                        HandoffResult::Fallback => {
                            ds.fallback = true;
                            handoff_pending.store(false, Ordering::SeqCst);
                        }
                        HandoffResult::Deferred => {}
                        HandoffResult::Busy => {
                            let first = *ds.busy_since.get_or_insert(now);
                            if now.saturating_sub(first) >= HANDOFF_BUSY_LIMIT_MS {
                                ds.fallback = true;
                                handoff_pending.store(false, Ordering::SeqCst);
                            } else {
                                ds.retry_at = now.saturating_add(HANDOFF_BUSY_RETRY_MS);
                            }
                        }
                    }
                }
            }
        }

        if host.room().player_connections() > 0 {
            empty_since = now;
            over_since = None;
            if look_at.take().is_some() {
                rooms.waits_no_more(&code);
            }
            continue;
        }
        let idle = now.saturating_sub(empty_since);
        let idle_ttl = if host.room().is_open_session() {
            rooms.open_session_empty_ttl_ms.load(Ordering::Relaxed)
        } else if (ROOM_IDLE_TTL_MS..AWAY_LOBBY_TTL_MS).contains(&idle)
            && let Some(players) = host.room().away_players()
        {
            let me = Waiting {
                players,
                since: empty_since,
                address,
            };
            if look_at.is_some_and(|t| now < t) {
                AWAY_LOBBY_TTL_MS
            } else if !files.in_the_way() && rooms.may_wait(&code, me) {
                look_at = Some(now + WAIT_LOOK_MS);
                AWAY_LOBBY_TTL_MS
            } else {
                look_at = Some(now);
                ROOM_IDLE_TTL_MS
            }
        } else {
            ROOM_IDLE_TTL_MS
        };
        if idle >= idle_ttl {
            over_since.get_or_insert(now);
        } else {
            over_since = None;
        }
        // Draining: rooms nobody is connected to go at once (once any handoff resolved).
        let can_retire_draining = rooms.draining() && !handoff_pending.load(Ordering::SeqCst);
        if !host.room().is_open_session() && !can_retire_draining {
            if over_since.is_some_and(|t| now.saturating_sub(t) >= 10_000) {
                rooms.trials.abandoned(host.room());
                rooms.remove(&code);
                return;
            }
            if host.has_opening() {
                continue;
            }
        }
        if idle >= idle_ttl || can_retire_draining {
            match rooms.retire(&code, &mut joins) {
                Some(t) => {
                    host.accept(t);
                    if host.room().is_open_session() {
                        empty_since = now;
                    }
                }
                None => {
                    rooms.trials.abandoned(host.room());
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Of the waiting lobbies that have to go, those with the fewest players go first, then the oldest.
    #[test]
    fn the_emptiest_and_oldest_lobbies_stop_waiting_first() {
        let address = |n: u8| Some(crate::parties::ip_key([192, 0, 2, n].into()));
        let lobby = |players, since, address| Waiting {
            players,
            since,
            address,
        };
        let mut all = BTreeMap::new();
        for (code, w) in [
            ("OLD", lobby(1, 10, address(1))),
            ("NEW", lobby(1, 30, address(2))),
            ("TWO", lobby(2, 5, address(3))),
            ("ADOPTED", lobby(1, 20, None)),
        ] {
            all.insert(code.to_string(), w);
        }
        let left = |all: &BTreeMap<String, Waiting>, rooms, max| -> Vec<String> {
            let stay = |c: &&String| stays(all, c, rooms, max);
            all.keys().filter(stay).cloned().collect()
        };
        // 250 of 300 places taken: everybody may stay. Each one more costs one of them.
        assert_eq!(left(&all, 250, 300), ["ADOPTED", "NEW", "OLD", "TWO"]);
        assert_eq!(left(&all, 251, 300), ["ADOPTED", "NEW", "TWO"]);
        assert_eq!(left(&all, 252, 300), ["NEW", "TWO"]);
        assert_eq!(left(&all, 253, 300), ["TWO"]);
        assert!(left(&all, 254, 300).is_empty());
        assert!(left(&all, 900, 300).is_empty());
        // Three of one address may stay. Others don't count, nor do rooms from another server.
        all.insert("A".into(), lobby(1, 40, address(1)));
        all.insert("B".into(), lobby(3, 1, address(1)));
        all.insert("C".into(), lobby(1, 50, address(1)));
        for n in 0..5 {
            all.insert(format!("M{n}"), lobby(1, n, None));
        }
        let gone: Vec<_> = (all.keys()).filter(|c| !stays(&all, c, 12, 300)).collect();
        assert_eq!(gone, ["OLD"]);
        assert!(!stays(&all, "NOT THERE", 0, 300));
    }

    #[test]
    fn codes_are_crockford_and_normalised() {
        let e = Entropy::open().unwrap();
        for _ in 0..200 {
            let c = e.room_code();
            assert_eq!(normalize_code(&c).as_deref(), Some(c.as_str()));
        }
        assert_eq!(normalize_code(" abcio1 ").as_deref(), Some("ABC101"));
        assert_eq!(normalize_code("ABCDEU"), None); // U is not Crockford
        assert_eq!(normalize_code("ABCDE"), None);
        assert_eq!(normalize_code("ABCDEFG"), None);
        assert_eq!(normalize_code("ÄBCDEF"), None);
    }

    /// Whenever the socket has written something, the next portion follows at once. No time passes here for
    /// the room's clock to bring it: the task only gets its turn.
    #[test]
    fn the_next_portion_follows_as_soon_as_the_last_is_written() {
        const FILES: u8 = 4;
        const SIZE: usize = 1 << 20;
        let hello = proto::ClientMsg::Hello {
            proto: proto::PROTO_VERSION,
            sim_id: 1,
            room: proto::RoomCode("ABC123".into()),
            token: None,
            name: "Ada".into(),
            role: proto::Role::Player,
            resume_seq: None,
        };
        let rooms = Rooms::start(
            Entropy::open().unwrap(),
            Clock::new(),
            Siblings::None,
            "m-test".into(),
        )
        .unwrap();
        let mut room = RoomCore::new(rooms.room_config("ABC123".into()));
        let host = proto::ConnId(1);
        room.handle(0, host, hello.clone(), [1; 16]);
        for i in 0..FILES {
            let bytes = vec![i; SIZE];
            let hash = proto::BlobHash::of(&bytes);
            for (n, piece) in bytes.chunks(proto::room::BLOB_CHUNK).enumerate() {
                let piece = proto::ClientMsg::Blob {
                    hash,
                    offset: (n * proto::room::BLOB_CHUNK) as u32,
                    bytes: piece.to_vec(),
                };
                room.handle(0, host, piece, [0; 16]);
            }
        }
        let total = usize::from(FILES) * SIZE;
        assert_eq!(room.file_bytes(), total);
        let (wake, written) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let (joins_tx, joins) = mpsc::channel(1);
        let (_register, registration) = mpsc::channel(1);
        let spawn = Spawn {
            code: "ABC123".into(),
            adopted: Some(room),
            origin: None,
            address: None,
            files: rooms.accounts.files(None),
            snapshots: rooms.accounts.snapshots(None),
            turn_logs: rooms.accounts.turn_logs(None),
            joins,
            registration,
            wake: Arc::clone(&wake),
            written: Arc::clone(&written),
            playing: Arc::default(),
            handoff_pending: Arc::default(),
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        tokio::task::LocalSet::new().block_on(&rt, async {
            tokio::task::spawn_local(room_task(Arc::clone(&rooms), spawn));
            let (t, socket) = crate::chan::channel_for(wake, written, Default::default());
            assert!(joins_tx.send(t).await.is_ok());
            let hello = net::TransportEvent::Message(proto::encode(&hello));
            assert!(socket.deliver(hello).await);
            let (mut got, mut portions) = (0, 0);
            while got < total {
                for _ in 0..20 {
                    tokio::task::yield_now().await;
                }
                let frames = socket.write_all();
                assert!(!frames.is_empty(), "{got} bytes, then nothing");
                portions += 1;
                for f in frames {
                    if let Ok(proto::ServerMsg::Blob { bytes, .. }) = proto::decode_server(&f) {
                        got += bytes.len();
                    }
                }
            }
            assert!(portions > 5, "{portions} portions");
        });
    }

    fn hello(
        code: &str,
        token: Option<proto::SeatToken>,
        resume_seq: Option<u32>,
    ) -> proto::ClientMsg {
        proto::ClientMsg::Hello {
            proto: proto::PROTO_VERSION,
            sim_id: 1,
            room: RoomCode(code.into()),
            token,
            name: "Ada".into(),
            role: proto::Role::Player,
            resume_seq,
        }
    }

    fn input(turn: u32, seat: proto::SeatId) -> proto::ClientMsg {
        let aim = |aim| proto::TickInput {
            aim,
            ..Default::default()
        };
        proto::ClientMsg::Input {
            seat,
            turn,
            frames: proto::Frames::encode(&[50_001, 50_002, 50_003, 50_004].map(aim)),
        }
    }

    /// A match of two whose log has filled `bytes` in pages, but for the last twenty entries or so.
    pub(crate) fn long_match(cfg: RoomConfig, bytes: usize) -> RoomCore {
        use proto::{ClientMsg, ConnId, LobbyOp};
        let code = cfg.room.0.clone();
        let mut room = RoomCore::new(cfg);
        let mut now = 0;
        let mut say = |room: &mut RoomCore, conn: u16, msg| {
            now += 20;
            room.handle(now, ConnId(conn), msg, [conn as u8; 16]);
        };
        let level = proto::BlobHash(7);
        for conn in [1, 2] {
            say(&mut room, conn, hello(&code, None, None));
        }
        say(&mut room, 1, ClientMsg::Lobby(LobbyOp::SetLevel(level)));
        for conn in [1, 2] {
            say(&mut room, conn, ClientMsg::Lobby(LobbyOp::BlobOk(level)));
            say(&mut room, conn, ClientMsg::Lobby(LobbyOp::SetReady(true)));
        }
        say(&mut room, 1, ClientMsg::Lobby(LobbyOp::Start));
        let (mut sent, mut more) = (0, None);
        while more != Some(0) {
            let RoomPhase::Playing { turn, active } = room.phase() else {
                panic!()
            };
            say(&mut room, u16::from(active.0) + 1, input(turn, active));
            sent += 1;
            if sent % 200 == 0 {
                for conn in [1, 2] {
                    let hash = proto::TurnHash {
                        turn,
                        tick: turn,
                        hash: 7,
                        next_seat: Some(proto::SeatId(1 - active.0)),
                    };
                    say(&mut room, conn, ClientMsg::TurnHash(hash));
                }
            }
            more = match more {
                Some(n) => Some(n - 1),
                None if room.turn_log_bytes() < bytes => None,
                None => {
                    // An entry of a page has two bytes beside its own, and a page some for itself.
                    let entry = proto::encode(&proto::LogEntry::Input {
                        seat: active,
                        turn,
                        frames: match input(turn, active) {
                            ClientMsg::Input { frames, .. } => frames,
                            _ => panic!(),
                        },
                    });
                    Some((proto::history::PAGE_BYTES - 1024) / (entry.len() + 2) - 20)
                }
            };
        }
        assert_eq!(room.turn_log_bytes(), bytes);
        room
    }

    #[test]
    fn a_long_match_weighs_as_much_as_it_carries_to_another_server() {
        let cfg = RoomConfig::new(RoomCode("ABC123".into()), RoomKind::Relay);
        let room = long_match(cfg.clone(), proto::room::MAX_TURN_LOG_BYTES);
        let bytes = room.export(0);
        let weight = handoff_weight(&room) as usize;
        assert!(
            weight >= bytes.len() && weight < 2 * bytes.len(),
            "{weight} for {}",
            bytes.len()
        );
        let there = RoomCore::import(cfg, &bytes, 0).unwrap();
        assert!(there.export(0) == bytes);
    }

    /// A match that is on keeps its own part of the space for logs when others have the rest. Only one that
    /// outgrows that part ends, and everybody in it hears so. Until there is space again, no room opens.
    #[test]
    fn a_match_goes_on_in_its_own_space_when_the_rest_is_taken() {
        use proto::room::{HELD_INPUT_BYTES, MAX_TURN_LOG_BYTES, TURN_LOG_RESERVE};
        use proto::{ClientMsg, ServerMsg};
        let code = "ABC123";
        for full in [true, false] {
            let rooms = Rooms::start(
                Entropy::open().unwrap(),
                Clock::new(),
                Siblings::None,
                "m-test".into(),
            )
            .unwrap();
            let own = TURN_LOG_RESERVE - HELD_INPUT_BYTES;
            let room = long_match(rooms.room_config(code.into()), own);
            let last = room.log().len() as u32 - 1;
            let RoomPhase::Playing { turn, active } = room.phase() else {
                panic!()
            };
            let room = RoomCore::import(rooms.room_config(code.into()), &room.export(0), 0);
            let (wake, written) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
            let (joins_tx, joins) = mpsc::channel(1);
            let (_register, registration) = mpsc::channel(1);
            let mut turn_logs = rooms.accounts.turn_logs(None);
            assert_eq!(turn_logs.reserve(TURN_LOG_RESERVE), TURN_LOG_RESERVE);
            let spawn = Spawn {
                code: code.into(),
                adopted: Some(room.unwrap()),
                origin: None,
                address: None,
                files: rooms.accounts.files(None),
                snapshots: rooms.accounts.snapshots(None),
                turn_logs,
                joins,
                registration,
                wake: Arc::clone(&wake),
                written: Arc::clone(&written),
                playing: Arc::default(),
                handoff_pending: Arc::default(),
            };
            let mut others = Vec::new();
            while full && !others.last().is_some_and(|(_, got)| *got == 0) {
                let mut other = rooms.accounts.turn_logs(None);
                let got = other.reserve(MAX_TURN_LOG_BYTES);
                others.push((other, got));
            }
            assert_eq!(rooms.at_capacity(300), full);
            assert_eq!(rooms.create("DEF456"), !full);
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            tokio::task::LocalSet::new().block_on(&rt, async {
                tokio::task::spawn_local(room_task(Arc::clone(&rooms), spawn));
                let (t, socket) = crate::chan::channel_for(wake, written, Default::default());
                assert!(joins_tx.send(t).await.is_ok());
                let say = async |msg: &ClientMsg| {
                    let msg = net::TransportEvent::Message(proto::encode(msg));
                    assert!(socket.deliver(msg).await);
                };
                let token = proto::SeatToken([active.0 + 1; 16]);
                say(&hello(code, Some(token), Some(last))).await;
                let (mut logged, mut over) = (0, false);
                for _ in 0..80 {
                    say(&input(turn, active)).await;
                    for _ in 0..20 {
                        tokio::task::yield_now().await;
                    }
                    for f in socket.write_all() {
                        match proto::decode_server(&f) {
                            Ok(ServerMsg::Log { seq, .. }) if seq > last => logged += 1,
                            Ok(ServerMsg::Desync { .. }) => over = true,
                            _ => {}
                        }
                    }
                }
                // What the room doesn't use is there for others while it plays. The empty one beside it
                // asks for a moment, too.
                let all = crate::shares::TURN_LOG_BYTES;
                let used = TURN_LOG_RESERVE + proto::history::PAGE_BYTES;
                let free = || rooms.accounts.turn_logs(None).reserve(all) >= all - used;
                assert!(
                    full || (0..500).any(|_| {
                        std::thread::sleep(Duration::from_millis(2));
                        free()
                    })
                );
                assert_eq!(over, full, "{logged} logged");
                assert!(if full {
                    logged > 10 && logged < 60
                } else {
                    logged > 60
                });
            });
            others.clear();
            assert!(!rooms.at_capacity(300));
        }
    }

    /// A room or party asked for in the very moment the relay closes: either it exists and the
    /// relay stays, or the relay closes and it was refused.
    #[test]
    fn closing_and_creating_never_both_succeed() {
        let clock = Clock::new();
        let owners = Arc::new(crate::parties::PartyOwners::new(Siblings::None));
        let id = "m-a".to_string();
        let e = || Entropy::open().unwrap();
        let rooms = Rooms::start(e(), clock, Siblings::None, id.clone()).unwrap();
        let parties = Parties::start(e(), clock, Siblings::None, owners, id).unwrap();
        // Both sides start on a shared counter, a few nanoseconds apart, and each waits a little
        // longer than the other in turn.
        let rounds = 20_000usize;
        let (go, ready) = (AtomicU64::new(0), AtomicU64::new(0));
        let until = |a: &AtomicU64, n: u64| {
            let mut spins = 0u32;
            while a.load(Ordering::SeqCst) < n {
                spins += 1;
                if spins.is_multiple_of(4_096) {
                    std::thread::yield_now();
                }
                std::hint::spin_loop();
            }
        };
        let wait = |n: usize| (0..n).for_each(|_| std::hint::spin_loop());
        let made = AtomicBool::new(false);
        let (mut closed, mut kept, mut bad) = (0, 0, None);
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in 0..rounds {
                    until(&go, i as u64 + 1);
                    wait(i / 2 % 97);
                    let ok = if i % 2 == 0 {
                        // A code of its own: once the relay drains, the task of a room from an
                        // earlier round removes its code, which would be this round's room too.
                        rooms.create(&format!("R{i:05}"))
                    } else {
                        let secret = proto::PartySecret([7; 16]);
                        parties.create(secret, false, 9, None).is_ok()
                    };
                    made.store(ok, Ordering::SeqCst);
                    ready.store(i as u64 + 1, Ordering::SeqCst);
                }
            });
            for i in 0..rounds {
                go.store(i as u64 + 1, Ordering::SeqCst);
                wait(i / 2 % 89);
                let stops = rooms.close_if_empty(&parties);
                until(&ready, i as u64 + 1);
                if stops == made.load(Ordering::SeqCst) {
                    bad = bad.or(Some((i, stops)));
                }
                *(if stops { &mut closed } else { &mut kept }) += 1;
                rooms.lock().clear();
                parties.reopen_for_test();
                rooms.draining.store(false, Ordering::SeqCst);
            }
        });
        assert_eq!(bad, None, "(round, whether the relay closed)");
        assert!(closed > 0 && kept > 0, "never close: {closed} and {kept}");
    }

    #[test]
    fn generated_codes_exclude_ambiguous_characters() {
        const AMBIGUOUS: &[char] = &['0', '1', '2', '5', 'I', 'L', 'O', 'S', 'U', 'Z'];
        let e = Entropy::open().unwrap();
        for _ in 0..1000 {
            let code = e.room_code();
            assert_eq!(code.len(), 6, "{code}");
            assert_eq!(normalize_code(&code).as_deref(), Some(code.as_str()));
            for ch in code.chars() {
                assert!(
                    !AMBIGUOUS.contains(&ch),
                    "generated room code {code:?} contains ambiguous char {ch:?}"
                );
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod history_tests;

#[cfg(test)]
pub(crate) mod file_tests {
    use super::*;
    use proto::{
        BlobHash, ClientMsg, ConnId, Frames, LobbyOp, Out, PROTO_VERSION, Role, RoomPhase,
        ServerMsg, TickInput, decode_server, encode,
    };
    fn hello(code: &str, role: Role) -> ClientMsg {
        ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 1,
            room: RoomCode(code.into()),
            role,
            name: "Ada".into(),
            token: None,
            resume_seq: None,
        }
    }
    pub(crate) fn filled(code: &str) -> RoomCore {
        let mut r = RoomCore::new(RoomConfig::new(RoomCode(code.into()), RoomKind::Relay));
        r.handle(0, ConnId(1), hello(code, Role::Player), [1; 16]);
        for i in 0..8 {
            let bytes = vec![i; 1 << 20];
            let out = r.handle(
                0,
                ConnId(1),
                ClientMsg::Blob {
                    hash: BlobHash::of(&bytes),
                    offset: 0,
                    bytes,
                },
                [2; 16],
            );
            assert!(
                !out.iter()
                    .any(|o| matches!(o, Out::Send(_, ServerMsg::Error { .. })))
            );
        }
        r
    }
    /// Lobbies whose players are away: three with all the files a room may have, and one without any.
    #[test]
    fn lobbies_with_large_maps_wait_as_long_as_before_when_space_is_short() {
        let rooms = Rooms::start(
            Entropy::open().unwrap(),
            Clock::new(),
            Siblings::None,
            "m-a".into(),
        )
        .unwrap();
        let wait = |ms| rooms.clock_offset_ms.fetch_add(ms, Ordering::Relaxed);
        // Time enough for every room to look at the clock again, and for those that must to close.
        let settled = || {
            std::thread::sleep(Duration::from_millis(1_500));
            rooms.count()
        };
        for code in ["LARGE1", "LARGE2", "LARGE3", "SMALL1"] {
            let mut r = if code == "SMALL1" {
                let mut r = RoomCore::new(RoomConfig::new(RoomCode(code.into()), RoomKind::Relay));
                r.handle(0, ConnId(1), hello(code, Role::Player), [1; 16]);
                r
            } else {
                filled(code)
            };
            r.closed(0, ConnId(1));
            rooms.adopt(code, r, 300).unwrap();
        }
        wait(140_000);
        assert_eq!(settled(), 4);
        // After two and a half minutes one of them has to go. Then half of the space is free again.
        wait(15_000);
        assert_eq!(settled(), 3);
        assert!(rooms.owns("SMALL1"));
        // Somebody needs as much as a room can have, and gets it. Another one goes for it.
        rooms.adopt("LARGE4", filled("LARGE4"), 300).unwrap();
        assert_eq!(settled(), 3);
        assert!(rooms.owns("SMALL1") && rooms.owns("LARGE4"));
    }

    #[test]
    fn room_capacity_shared_storage_across_handoffs() {
        let rooms = Rooms::start(
            Entropy::open().unwrap(),
            Clock::new(),
            Siblings::None,
            "m-a".into(),
        )
        .unwrap();
        for i in 0..4 {
            let code = format!("A{i:05}");
            rooms.adopt(&code, filled(&code), 32).unwrap();
        }
        assert!(matches!(
            rooms.adopt("ABC123", filled("ABC123"), 32),
            Err(AdoptRefuse::AtCapacity)
        ));
    }
    #[test]
    fn room_capacity_files_precede_history_in_portions() {
        use net::{Loopback, TransportEvent};
        let mut r = filled("ABC123");
        r.handle(1, ConnId(2), hello("ABC123", Role::Player), [2; 16]);
        let level = BlobHash::of(&vec![0; 1 << 20]);
        r.handle(
            2,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetLevel(level)),
            [0; 16],
        );
        for c in [ConnId(1), ConnId(2)] {
            for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
                r.handle(3, c, ClientMsg::Lobby(op), [0; 16]);
            }
        }
        r.handle(4, ConnId(1), ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
        let RoomPhase::Playing { active, .. } = r.phase() else {
            panic!()
        };
        for i in 0..320 {
            r.handle(
                5 + i * 20,
                ConnId(u16::from(active.0) + 1),
                ClientMsg::Input {
                    seat: active,
                    turn: 0,
                    frames: Frames::encode(&[TickInput::default()]),
                },
                [0; 16],
            );
        }
        assert_eq!(r.log().len(), 321);
        let cfg = RoomConfig::new(RoomCode("ABC123".into()), RoomKind::Relay);
        let mut h = RoomHost::from_room(
            RoomCore::import(cfg.clone(), &r.export(6500), 0).unwrap(),
            Box::new(|| [9; 16]),
        );
        let (mut player, link) = Loopback::pair();
        h.accept(link).unwrap();
        let mut msg = hello("ABC123", Role::Player);
        if let ClientMsg::Hello {
            token, resume_seq, ..
        } = &mut msg
        {
            *token = Some(proto::SeatToken([active.0 + 1; 16]));
            *resume_seq = Some(320);
        }
        player.send(&encode(&msg)).unwrap();
        let (mut client, t) = Loopback::pair();
        h.accept(t).unwrap();
        let mut reload = hello("ABC123", Role::Player);
        if let ClientMsg::Hello { token, .. } = &mut reload {
            *token = Some(proto::SeatToken([2 - active.0; 16]));
        }
        client.send(&encode(&reload)).unwrap();
        let mut received = 0;
        let mut next = 0;
        let mut file = Vec::new();
        for now in 0..128 {
            if now == 2 {
                player
                    .send(&encode(&ClientMsg::Input {
                        seat: active,
                        turn: 0,
                        frames: Frames::encode(&[TickInput {
                            aim: 4321,
                            ..Default::default()
                        }]),
                    }))
                    .unwrap();
            }
            h.pump(now);
            if now == 3 {
                let exported = h.room().export(now);
                let imported = RoomCore::import(cfg.clone(), &exported, now).unwrap();
                assert_eq!(imported.log().len(), 322);
                h = RoomHost::from_room(imported, Box::new(|| [8; 16]));
                let (back, t) = Loopback::pair();
                client = back;
                h.accept(t).unwrap();
                client.send(&encode(&reload)).unwrap();
                assert!(received > 0);
                received = 0;
                file.clear();
                continue;
            }
            let mut bytes = 0;
            while let Some(ev) = client.poll() {
                let TransportEvent::Message(frame) = ev else {
                    continue;
                };
                bytes += frame.len();
                match decode_server(&frame).unwrap() {
                    ServerMsg::Blob {
                        hash,
                        offset,
                        bytes,
                    } => {
                        assert_eq!(offset as usize, file.len());
                        file.extend(bytes);
                        if file.len() == 1 << 20 {
                            assert_eq!(BlobHash::of(&file), hash);
                            received += 1;
                            file.clear();
                        }
                    }
                    ServerMsg::Log { seq, entry } => {
                        assert_eq!(entry, h.room().log()[seq as usize]);
                        assert_eq!(received, 8);
                        assert_eq!(seq, next);
                        next += 1;
                    }
                    _ => {}
                }
            }
            assert!(bytes <= 512 * 1024);
            if next == 322 {
                break;
            }
        }
        assert_eq!(next, 322);
    }
}

#[cfg(test)]
mod waiting_tests {
    use super::*;
    #[test]
    fn room_share_a_busy_join_is_retryable() {
        let rooms = Rooms::start(
            Entropy::open().unwrap(),
            Clock::new(),
            Siblings::None,
            "m-test".into(),
        )
        .unwrap();
        let (tx, _rx) = mpsc::channel(1);
        rooms.lock().insert(
            "ABC123".into(),
            Handle {
                _slot: None,
                joins: tx,
                registration: mpsc::channel(1).0,
                wake: Arc::default(),
                written: Arc::default(),
                playing: Arc::default(),
                handoff_pending: Arc::default(),
            },
        );
        let _first = rooms.join("ABC123").unwrap();
        assert!(rooms.join("ABC123").is_some());
        assert!(rooms.join("ABC124").is_none());
    }
}

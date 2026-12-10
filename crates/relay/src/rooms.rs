//! The room registry and room tasks.
//!
//! `RoomHost` is not `Send` (its entropy closure need not be), so every room runs as a local task
//! on one dedicated thread (`relay-rooms`) with a current-thread runtime. HTTP handlers on the
//! main runtime reach rooms through [`Rooms`] (a mutex-guarded map of channel handles).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use net::RoomHost;
use proto::{RoomCode, RoomConfig, RoomKind, RoomPhase};
use tokio::sync::{Notify, mpsc};

use crate::chan::{ChanTransport, SocketEnds, channel};

/// A room with no connections for this long is dropped (covers a created room nobody joined,
/// and a finished one everybody left). Well above the 10 s reconnect grace.
pub const ROOM_IDLE_TTL_MS: u64 = 120_000;
/// Room tasks pump at least this often (deadlines, silence) even without traffic.
const TICK: Duration = Duration::from_millis(100);

/// Crockford base32 (tech §4.5, UA §3.4 `?room=XXXXXX`).
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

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
        self.bytes16()[..6]
            .iter()
            .map(|b| CROCKFORD[usize::from(b & 31)] as char)
            .collect()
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

struct Handle {
    joins: mpsc::UnboundedSender<ChanTransport>,
    wake: Arc<Notify>,
    /// The room is mid-match (draining waits for these).
    playing: Arc<AtomicBool>,
}

struct Spawn {
    code: String,
    joins: mpsc::UnboundedReceiver<ChanTransport>,
    wake: Arc<Notify>,
    playing: Arc<AtomicBool>,
}

/// Every room on this Machine.
pub struct Rooms {
    map: Mutex<BTreeMap<String, Handle>>,
    spawn: mpsc::UnboundedSender<Spawn>,
    draining: AtomicBool,
    pub entropy: Entropy,
    pub clock: Clock,
}

impl Rooms {
    /// Starts the room thread.
    pub fn start(entropy: Entropy, clock: Clock) -> std::io::Result<Arc<Rooms>> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Spawn>();
        let rooms = Arc::new(Rooms {
            map: Mutex::new(BTreeMap::new()),
            spawn: tx,
            draining: AtomicBool::new(false),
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
            .filter(|h| h.playing.load(Ordering::Relaxed))
            .count()
    }

    pub fn draining(&self) -> bool {
        self.draining.load(Ordering::Relaxed)
    }

    /// No new rooms; every room tells its connections `Draining` (tech §4.5).
    pub fn set_draining(&self) {
        self.draining.store(true, Ordering::Relaxed);
        for h in self.lock().values() {
            h.wake.notify_one();
        }
    }

    /// Creates a room with `code` unless it exists here. `false` if it does.
    pub fn create(&self, code: &str) -> bool {
        let mut map = self.lock();
        if map.contains_key(code) {
            return false;
        }
        let (joins_tx, joins_rx) = mpsc::unbounded_channel();
        let wake = Arc::new(Notify::new());
        let playing = Arc::new(AtomicBool::new(false));
        let spawn = Spawn {
            code: code.to_string(),
            joins: joins_rx,
            wake: Arc::clone(&wake),
            playing: Arc::clone(&playing),
        };
        if self.spawn.send(spawn).is_err() {
            return false;
        }
        map.insert(
            code.to_string(),
            Handle {
                joins: joins_tx,
                wake,
                playing,
            },
        );
        true
    }

    /// Hands a new socket to room `code`: the socket task's ends, or `None` if not here.
    pub fn join(&self, code: &str) -> Option<SocketEnds> {
        let map = self.lock();
        let h = map.get(code)?;
        let (t, ends) = channel(Arc::clone(&h.wake));
        h.joins.send(t).ok()?;
        h.wake.notify_one();
        Some(ends)
    }

    /// Removes `code` if no join is in flight. Called by the room task under the map lock, so a
    /// concurrent [`Rooms::join`] either lands before (and is seen) or finds no room.
    fn retire(
        &self,
        code: &str,
        joins: &mut mpsc::UnboundedReceiver<ChanTransport>,
    ) -> Option<ChanTransport> {
        let mut map = self.lock();
        if let Ok(t) = joins.try_recv() {
            return Some(t);
        }
        map.remove(code);
        None
    }
}

async fn room_task(rooms: Arc<Rooms>, s: Spawn) {
    let Spawn {
        code,
        mut joins,
        wake,
        playing,
    } = s;
    let entropy_rooms = Arc::clone(&rooms);
    let mut host: RoomHost<ChanTransport> = RoomHost::new(
        RoomConfig::new(RoomCode(code.clone()), RoomKind::Relay),
        Box::new(move || entropy_rooms.entropy.bytes16()),
    );
    let mut empty_since = rooms.clock.now();
    loop {
        tokio::select! {
            j = joins.recv() => {
                if let Some(t) = j {
                    host.accept(t);
                }
            }
            _ = wake.notified() => {}
            _ = tokio::time::sleep(TICK) => {}
        }
        while let Ok(t) = joins.try_recv() {
            host.accept(t);
        }
        let now = rooms.clock.now();
        if rooms.draining() {
            host.set_draining(now);
        }
        host.pump(now);
        playing.store(
            matches!(host.room().phase(), RoomPhase::Playing { .. }),
            Ordering::Relaxed,
        );
        if host.connections() > 0 {
            empty_since = now;
            continue;
        }
        let idle = now.saturating_sub(empty_since);
        // Draining: rooms nobody is connected to go at once.
        if idle >= ROOM_IDLE_TTL_MS || rooms.draining() {
            match rooms.retire(&code, &mut joins) {
                Some(t) => {
                    host.accept(t);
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
}

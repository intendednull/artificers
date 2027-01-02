//! A room retains its allowance while active. Prefix entries disappear when
//! the last socket and room using them have gone.
use crate::parties::{IpKey, V6Prefix56, ip_key, ip_v6_56_key};
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, Weak};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The logs of all turn-based matches on a Machine, and of those from one address.
///
/// Everything a Machine of 256 MiB can hold at once, measured by `room_share_combined_resident_size`:
///
/// | MiB | |
/// | ---: | :--- |
/// | 32 | files |
/// | 9 | a small map for every other room |
/// | 12 | history of real-time rooms |
/// | 8 | snapshots |
/// | 24 | logs of matches in turns |
/// | 40 | waiting for 1,500 room sockets |
/// | 40 | their control messages, and 1,000 party sockets |
/// | 20 | the process itself |
/// | **185** | |
/// | 16 | rooms on the move ([`crate::rooms::HANDOFF_BUDGET_BYTES`]) |
/// | 12 | one of them being unpacked |
/// | **213** | |
pub(crate) const TURN_LOG_BYTES: usize = 24 << 20;
const TURN_LOG_MIB_PER_ADDRESS: usize = 8;
/// With less than this left there are no new rooms: it is for the matches that are on.
const TURN_LOG_LOW: usize = 4 << 20;
/// Files of all rooms on a Machine, and of those from one address, beside each room's own allowance.
const FILE_BYTES: usize = 32 << 20;
const FILE_BYTES_PER_ADDRESS: usize = 12 << 20;
/// Per-room baseline allowance for a map, independent of the shared file pool.
pub(crate) const ROOM_MAP_FLOOR: usize = 32 << 10;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Address(IpKey),
    Prefix(V6Prefix56),
}
struct Share {
    inbound: Arc<Semaphore>,
    outbound: Arc<Semaphore>,
    files: Arc<Semaphore>,
    snapshots: Arc<Semaphore>,
    turn_logs: Arc<Semaphore>,
}
impl Share {
    fn new() -> Self {
        let pool = |mib: usize| Arc::new(Semaphore::new(mib << 20));
        Self {
            inbound: pool(2),
            outbound: pool(8),
            files: Arc::new(Semaphore::new(FILE_BYTES_PER_ADDRESS)),
            snapshots: pool(2),
            turn_logs: pool(TURN_LOG_MIB_PER_ADDRESS),
        }
    }
}

pub(crate) struct Accounts {
    files: Arc<Semaphore>,
    snapshots: Arc<Semaphore>,
    turn_logs: Arc<Semaphore>,
    peers: Mutex<BTreeMap<Key, Weak<Share>>>,
}
impl Default for Accounts {
    fn default() -> Self {
        Self {
            files: Arc::new(Semaphore::new(FILE_BYTES)),
            snapshots: Arc::new(Semaphore::new(8 << 20)),
            turn_logs: Arc::new(Semaphore::new(TURN_LOG_BYTES)),
            peers: Mutex::default(),
        }
    }
}
#[derive(Default)]
pub(crate) struct Shares(Vec<Arc<Share>>);
impl Accounts {
    pub fn shares(&self, ip: Option<IpAddr>) -> Shares {
        let Some(ip) = ip else {
            return Shares::default();
        };
        let mut peers = self.peers.lock().unwrap_or_else(|e| e.into_inner());
        peers.retain(|_, v| v.strong_count() != 0);
        let mut share = |key| {
            let slot = peers.entry(key).or_default();
            slot.upgrade().unwrap_or_else(|| {
                let new = Arc::new(Share::new());
                *slot = Arc::downgrade(&new);
                new
            })
        };
        let mut scopes = vec![share(Key::Address(ip_key(ip)))];
        if let Some(prefix) = ip_v6_56_key(ip) {
            scopes.push(share(Key::Prefix(prefix)));
        }
        Shares(scopes)
    }
    pub fn files(&self, ip: Option<IpAddr>) -> Files {
        let shares = self.shares(ip);
        let pools = std::iter::once(self.files.clone())
            .chain(shares.0.iter().map(|s| s.files.clone()))
            .map(|s| (s, None))
            .collect();
        Files {
            _shares: shares,
            pools,
            held: 0,
            floor: ROOM_MAP_FLOOR,
        }
    }
    pub fn snapshots(&self, ip: Option<IpAddr>) -> Files {
        let shares = self.shares(ip);
        let pools = std::iter::once(self.snapshots.clone())
            .chain(shares.0.iter().map(|s| s.snapshots.clone()))
            .map(|s| (s, None))
            .collect();
        Files {
            _shares: shares,
            pools,
            held: 0,
            floor: 0,
        }
    }
    pub fn turn_logs(&self, ip: Option<IpAddr>) -> Files {
        let shares = self.shares(ip);
        let pools = std::iter::once(self.turn_logs.clone())
            .chain(shares.0.iter().map(|s| s.turn_logs.clone()))
            .map(|s| (s, None))
            .collect();
        Files {
            _shares: shares,
            pools,
            held: 0,
            floor: 0,
        }
    }
    pub fn turn_logs_low(&self) -> bool {
        self.turn_logs.available_permits() < TURN_LOG_LOW
    }
}

impl Shares {
    pub fn origin(&self) -> Option<usize> {
        self.0.last().map(|s| Arc::as_ptr(s) as usize)
    }

    pub fn incoming(&self, len: u32) -> Option<Vec<OwnedSemaphorePermit>> {
        self.0
            .iter()
            .map(|s| s.inbound.clone().try_acquire_many_owned(len).ok())
            .collect()
    }
    pub fn outgoing(&self, len: u32) -> Option<Vec<OwnedSemaphorePermit>> {
        self.0
            .iter()
            .map(|s| s.outbound.clone().try_acquire_many_owned(len).ok())
            .collect()
    }
    pub fn spare(&self) -> usize {
        self.0
            .iter()
            .map(|s| s.outbound.available_permits().saturating_sub(512 << 10))
            .min()
            .unwrap_or(usize::MAX)
    }
}

pub(crate) struct Files {
    _shares: Shares,
    pools: Vec<(Arc<Semaphore>, Option<OwnedSemaphorePermit>)>,
    held: usize,
    floor: usize,
}
impl Files {
    pub fn reserve(&mut self, target: usize) -> usize {
        let base = target.min(self.floor);
        let shared_target = target.saturating_sub(self.floor);
        let more = self
            .pools
            .iter()
            .fold(shared_target.saturating_sub(self.held), |n, (s, _)| {
                n.min(s.available_permits())
            });
        if more == 0 {
            return base + self.held;
        }
        for (pool, slot) in &mut self.pools {
            let Ok(extra) = pool.clone().try_acquire_many_owned(more as u32) else {
                self.release_shared(self.held);
                return base + self.held;
            };
            if let Some(held) = slot {
                held.merge(extra);
            } else {
                *slot = Some(extra);
            }
        }
        self.held += more;
        base + self.held
    }
    /// For a room's files: whether they take space that others may need soon, because less than half
    /// of it is free on the Machine or for their address. A room that gets by with its own allowance
    /// takes none.
    pub fn in_the_way(&self) -> bool {
        let sizes = std::iter::once(FILE_BYTES).chain(std::iter::repeat(FILE_BYTES_PER_ADDRESS));
        let mut pools = self.pools.iter().zip(sizes);
        self.held > 0 && pools.any(|((pool, _), all)| pool.available_permits() < all / 2)
    }
    pub fn release_to(&mut self, used: usize) {
        self.release_shared(used.saturating_sub(self.floor));
    }
    fn release_shared(&mut self, shared_used: usize) {
        for (_, slot) in &mut self.pools {
            if let Some(held) = slot {
                drop(held.split(held.num_permits().saturating_sub(shared_used)));
            }
        }
        self.held = self.held.min(shared_used);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn room_capacity_shares_are_independent_and_returned() {
        let a = Accounts::default();
        let ip = Some("192.0.2.1".parse().unwrap());
        let peer = Some("192.0.2.2".parse().unwrap());
        let mut files = a.files(ip);
        let full = (12 << 20) + ROOM_MAP_FLOOR;
        assert_eq!(files.reserve(full), full);
        assert_eq!(a.files(ip).reserve(ROOM_MAP_FLOOR + 1), ROOM_MAP_FLOOR);
        assert_eq!(
            a.files(peer).reserve(ROOM_MAP_FLOOR + 1),
            ROOM_MAP_FLOOR + 1
        );
        files.release_to(0);
        assert_eq!(a.files(ip).reserve(ROOM_MAP_FLOOR + 1), ROOM_MAP_FLOOR + 1);
        let shares = a.shares(ip);
        let _full = shares.outgoing(8 << 20).unwrap();
        assert!(a.shares(ip).outgoing(1).is_none());
        assert!(a.shares(peer).outgoing(1).is_some());
        let _full = shares.incoming(2 << 20).unwrap();
        assert!(a.shares(ip).incoming(1).is_none());
        assert!(a.shares(peer).incoming(1).is_some());
    }

    #[test]
    fn files_are_in_the_way_while_less_than_half_of_the_space_is_free() {
        let a = Accounts::default();
        let from = |n: u8| Some(std::net::IpAddr::from([192, 0, 2, n]));
        let take = |n, bytes| {
            let mut f = a.files(from(n));
            assert_eq!(f.reserve(ROOM_MAP_FLOOR + bytes), ROOM_MAP_FLOOR + bytes);
            f
        };
        let (small, half, other) = (take(1, 0), take(1, 6 << 20), take(2, 1));
        assert!(!half.in_the_way());
        // More than half of one address's space: only its own rooms are, and of them not the small one.
        let more = take(1, 1);
        assert!(half.in_the_way() && more.in_the_way());
        assert!(!small.in_the_way() && !other.in_the_way());
        drop(more);
        assert!(!half.in_the_way());
        // More than half of the Machine's.
        let rest = [take(3, 6 << 20), take(4, 4 << 20)];
        assert!(half.in_the_way() && other.in_the_way() && rest[1].in_the_way());
        assert!(!small.in_the_way());
    }

    #[test]
    fn a_match_keeps_its_share_while_others_fill_the_rest() {
        use proto::room::{MAX_TURN_LOG_BYTES, TURN_LOG_RESERVE};
        let a = Accounts::default();
        let from = |n: u8| Some(std::net::IpAddr::from([192, 0, 2, n]));
        let mut ours = a.turn_logs(from(1));
        ours.reserve(MAX_TURN_LOG_BYTES);
        ours.release_to(TURN_LOG_RESERVE);
        // One address gets its eight, and nobody else notices.
        let mut theirs: Vec<Files> = (0..3).map(|_| a.turn_logs(from(2))).collect();
        let got = theirs.iter_mut().map(|f| f.reserve(MAX_TURN_LOG_BYTES));
        assert_eq!(got.sum::<usize>(), TURN_LOG_MIB_PER_ADDRESS << 20);
        assert_eq!(a.turn_logs(from(2)).reserve(TURN_LOG_RESERVE), 0);
        assert!(!a.turn_logs_low());
        // Several fill the Machine. No new rooms then, and ours still has what it had.
        for n in 3..9 {
            for _ in 0..2 {
                let mut f = a.turn_logs(from(n));
                f.reserve(MAX_TURN_LOG_BYTES);
                theirs.push(f);
            }
        }
        assert!(a.turn_logs_low());
        assert_eq!(a.turn_logs(from(9)).reserve(1), 0);
        assert_eq!(ours.reserve(MAX_TURN_LOG_BYTES), TURN_LOG_RESERVE);
        theirs.clear();
        assert!(!a.turn_logs_low());
        assert_eq!(ours.reserve(MAX_TURN_LOG_BYTES), MAX_TURN_LOG_BYTES);
        ours.release_to(0);
        assert_eq!(a.turn_logs.available_permits(), TURN_LOG_BYTES);
    }

    #[test]
    fn room_capacity_snapshot_budget_is_independent_of_files() {
        let a = Accounts::default();
        let ip = Some("192.0.2.1".parse().unwrap());
        let peer = Some("192.0.2.2".parse().unwrap());
        let mut files = a.files(ip);
        assert_eq!(
            files.reserve((12 << 20) + ROOM_MAP_FLOOR),
            (12 << 20) + ROOM_MAP_FLOOR
        );
        let mut snaps = a.snapshots(ip);
        assert_eq!(snaps.reserve(2 << 20), 2 << 20);
        assert_eq!(a.snapshots(ip).reserve(1 << 20), 0);
        assert_eq!(a.snapshots(peer).reserve(1 << 20), 1 << 20);
        snaps.release_to(0);
        assert_eq!(a.snapshots(ip).reserve(1 << 20), 1 << 20);
    }
}

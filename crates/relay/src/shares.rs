//! A room retains its allowance while active. Prefix entries disappear when
//! the last socket and room using them have gone.
use crate::parties::{IpKey, V6Prefix56, ip_key, ip_v6_56_key};
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, Weak};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Address(IpKey),
    Prefix(V6Prefix56),
}
struct Share {
    inbound: Arc<Semaphore>,
    outbound: Arc<Semaphore>,
    files: Arc<Semaphore>,
}
impl Share {
    fn new(scale: usize) -> Self {
        let pool = |mib: usize| Arc::new(Semaphore::new((mib * scale) << 20));
        Self {
            inbound: pool(4),
            outbound: Arc::new(Semaphore::new(8 << 20)),
            files: pool(16),
        }
    }
}

pub(crate) struct Accounts {
    files: Arc<Semaphore>,
    peers: Mutex<BTreeMap<Key, Weak<Share>>>,
}
impl Default for Accounts {
    fn default() -> Self {
        Self {
            files: Arc::new(Semaphore::new(64 << 20)),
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
        let mut share = |key, scale| {
            let slot = peers.entry(key).or_default();
            slot.upgrade().unwrap_or_else(|| {
                let new = Arc::new(Share::new(scale));
                *slot = Arc::downgrade(&new);
                new
            })
        };
        let mut scopes = vec![share(Key::Address(ip_key(ip)), 1)];
        if let Some(prefix) = ip_v6_56_key(ip) {
            scopes.push(share(Key::Prefix(prefix), 2));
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
        }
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
}
impl Files {
    pub fn reserve(&mut self, target: usize) -> usize {
        let more = self
            .pools
            .iter()
            .fold(target.saturating_sub(self.held), |n, (s, _)| {
                n.min(s.available_permits())
            });
        if more == 0 {
            return self.held;
        }
        for (pool, slot) in &mut self.pools {
            let Ok(extra) = pool.clone().try_acquire_many_owned(more as u32) else {
                self.release_to(self.held);
                return self.held;
            };
            if let Some(held) = slot {
                held.merge(extra);
            } else {
                *slot = Some(extra);
            }
        }
        self.held += more;
        self.held
    }
    pub fn release_to(&mut self, used: usize) {
        for (_, slot) in &mut self.pools {
            if let Some(held) = slot {
                drop(held.split(held.num_permits().saturating_sub(used)));
            }
        }
        self.held = used;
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
        assert_eq!(files.reserve(16 << 20), 16 << 20);
        assert_eq!(a.files(ip).reserve(1), 0);
        assert_eq!(a.files(peer).reserve(1), 1);
        files.release_to(0);
        assert_eq!(a.files(ip).reserve(1), 1);
        let shares = a.shares(ip);
        let _full = shares.outgoing(8 << 20).unwrap();
        assert!(a.shares(ip).outgoing(1).is_none());
        assert!(a.shares(peer).outgoing(1).is_some());
        let _full = shares.incoming(4 << 20).unwrap();
        assert!(a.shares(ip).incoming(1).is_none());
        assert!(a.shares(peer).incoming(1).is_some());
    }
}

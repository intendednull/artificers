//! Sibling Machines and room ownership lookup (tech §4.5 "Room affinity").
//!
//! Each relay serves `GET /internal/owns?room=<code>` on a private listener (`fly-local-6pn`
//! on Fly): `200` with its machine id if it owns the room, `404` otherwise. A relay that gets a
//! join for a code it does not own asks every sibling, caches the answer, and replies with
//! `fly-replay: instance=<id>`.
//!
//! Where the siblings are is abstracted: [`Siblings::Static`] (a fixed list, used by the local
//! two-relay test and `scripts/relay-local.sh`) or [`Siblings::FlyDns`] (`<app>.internal`).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinSet;

/// Per-sibling budget for one lookup (connect + request + response).
/// Generous enough for a cold first 6PN WireGuard handshake between freshly started Fly Machines.
const ASK_TIMEOUT: Duration = Duration::from_millis(1500);
/// Backoff delays between retries on a join lookup when siblings were unreachable or Fly DNS was
/// still warming up.
const STATIC_RETRY_DELAYS: &[Duration] = &[
    Duration::from_millis(150),
    Duration::from_millis(300),
    Duration::from_millis(600),
];
const FLY_RETRY_DELAYS: &[Duration] = &[
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_millis(750),
    Duration::from_millis(1000),
];
/// Single quick DNS re-check for FlyDns when all currently listed siblings answered 404, in case
/// a freshly started third Machine has not propagated into `<app>.internal` yet.
const FLY_DNS_RECHECK_DELAY: Duration = Duration::from_millis(300);
/// Warming retries in [`Owners::find_for_join`] only apply during this initial window after
/// process start; after that, one running Machine is the steady state and a single pass answers.
const WARMING_WINDOW: Duration = Duration::from_secs(15);
/// How long an ownership answer is trusted.
const CACHE_TTL: Duration = Duration::from_secs(30);
const CACHE_MAX: usize = 4096;
/// Largest response read from a sibling.
const MAX_RESPONSE: usize = 4096;

#[derive(Clone, Debug)]
pub enum Siblings {
    /// No siblings (a single relay).
    None,
    /// Fixed internal addresses (`host:port`).
    Static(Vec<String>),
    /// Every address `<app>.internal` resolves to, at `port` (Fly's private network).
    FlyDns { app: String, port: u16 },
}

impl Siblings {
    async fn addrs(&self) -> Vec<SocketAddr> {
        match self {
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
}

enum Probe {
    Owns(String),
    NotHere,
    Unreachable,
}

struct Lookup {
    owner: Option<String>,
    addrs: usize,
    unreachable: usize,
}

/// Ownership lookups with a small cache.
pub struct Owners {
    siblings: Siblings,
    cache: Mutex<BTreeMap<String, (String, Instant)>>,
    started_at: Instant,
}

impl Owners {
    pub fn new(siblings: Siblings) -> Owners {
        Owners::with_started_at(siblings, Instant::now())
    }

    fn with_started_at(siblings: Siblings, started_at: Instant) -> Owners {
        Owners {
            siblings,
            cache: Mutex::new(BTreeMap::new()),
            started_at,
        }
    }

    fn cached(&self, code: &str) -> Option<String> {
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .get(code)
            .filter(|(_, at)| at.elapsed() < CACHE_TTL)
            .map(|(id, _)| id.clone())
    }

    fn remember(&self, code: &str, id: &str) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= CACHE_MAX {
            cache.retain(|_, (_, at)| at.elapsed() < CACHE_TTL);
            if cache.len() >= CACHE_MAX {
                cache.clear();
            }
        }
        cache.insert(code.to_string(), (id.to_string(), Instant::now()));
    }

    /// Single-pass sibling ownership lookup.
    async fn find_once(&self, code: &str) -> Lookup {
        if let Some(id) = self.cached(code) {
            return Lookup {
                owner: Some(id),
                addrs: 0,
                unreachable: 0,
            };
        }
        let addrs = self.siblings.addrs().await;
        let total = addrs.len();
        let mut asks = JoinSet::new();
        for addr in addrs {
            let path = format!("/internal/owns?room={code}");
            asks.spawn(async move {
                match tokio::time::timeout(ASK_TIMEOUT, get(addr, &path)).await {
                    Ok(Some((200, body))) => {
                        let id = body.trim().to_string();
                        if id.is_empty() {
                            Probe::Unreachable
                        } else {
                            Probe::Owns(id)
                        }
                    }
                    Ok(Some((404, _))) => Probe::NotHere,
                    _ => Probe::Unreachable,
                }
            });
        }
        let mut found = None;
        let mut unreachable = 0;
        while let Some(r) = asks.join_next().await {
            match r {
                Ok(Probe::Owns(id)) => {
                    found = Some(id);
                    break;
                }
                Ok(Probe::NotHere) => {}
                Ok(Probe::Unreachable) | Err(_) => unreachable += 1,
            }
        }
        asks.abort_all();
        if let Some(id) = &found {
            self.remember(code, id);
        }
        Lookup {
            owner: found,
            addrs: total,
            unreachable,
        }
    }

    /// Single-pass lookup (fast path for room-code collision checks during `POST /api/rooms`).
    pub async fn find(&self, code: &str) -> Option<String> {
        self.find_once(code).await.owner
    }

    /// Join-path lookup: during the first [`WARMING_WINDOW`] after process start, retries with
    /// short bounded backoff when a sibling is unreachable or `<app>.internal` DNS is still
    /// warming up. After the warming window, a single pass is the answer (one running Machine is
    /// the normal steady state, so unknown or expired codes fail immediately without retry delay).
    pub async fn find_for_join(&self, code: &str, machine_id: &str) -> Option<String> {
        if matches!(self.siblings, Siblings::None) {
            return None;
        }
        let t0 = Instant::now();
        let mut res = self.find_once(code).await;
        if res.owner.is_some() {
            return res.owner;
        }
        let mut attempts = 1usize;
        let warming = self.started_at.elapsed() < WARMING_WINDOW;
        let delays = join_retry_delays(&self.siblings, &res, warming);
        for &delay in delays {
            tokio::time::sleep(delay).await;
            attempts += 1;
            res = self.find_once(code).await;
            if res.owner.is_some() {
                break;
            }
            if matches!(self.siblings, Siblings::Static(_)) && res.unreachable == 0 {
                break;
            }
        }
        if attempts > 1 || res.unreachable > 0 || t0.elapsed() >= Duration::from_millis(200) {
            println!(
                "relay: lookup machine={machine_id} room={code} attempts={attempts} addrs={} unreachable={} found={} ms={}",
                res.addrs,
                res.unreachable,
                res.owner.is_some(),
                t0.elapsed().as_millis()
            );
        }
        res.owner
    }

    /// Forgets a cached owner (it answered that it no longer has the room).
    pub fn forget(&self, code: &str) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(code);
    }
}

fn join_retry_delays(siblings: &Siblings, res: &Lookup, warming: bool) -> &'static [Duration] {
    if !warming {
        return &[];
    }
    match siblings {
        Siblings::None => &[],
        Siblings::Static(_) if res.unreachable > 0 => STATIC_RETRY_DELAYS,
        Siblings::Static(_) => &[],
        Siblings::FlyDns { .. } if res.unreachable > 0 || res.addrs < 2 => FLY_RETRY_DELAYS,
        Siblings::FlyDns { .. } => std::slice::from_ref(&FLY_DNS_RECHECK_DELAY),
    }
}

/// A minimal HTTP/1.1 `GET` (internal network only): `(status, body)`.
pub async fn get(addr: SocketAddr, path: &str) -> Option<(u16, String)> {
    let mut s = TcpStream::connect(addr).await.ok()?;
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
        if buf.len() > MAX_RESPONSE {
            return None;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    Some((status, body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    #[test]
    fn warming_retries_apply_only_within_initial_window() {
        let fly = Siblings::FlyDns {
            app: "brimstroke".into(),
            port: 8081,
        };
        let stat = Siblings::Static(vec!["127.0.0.1:8081".into()]);
        let one_addr = Lookup {
            owner: None,
            addrs: 1,
            unreachable: 0,
        };
        let two_addrs = Lookup {
            owner: None,
            addrs: 2,
            unreachable: 0,
        };
        let unreachable = Lookup {
            owner: None,
            addrs: 1,
            unreachable: 1,
        };

        // During the first ~15 s warming window, retries apply.
        assert_eq!(join_retry_delays(&fly, &one_addr, true), FLY_RETRY_DELAYS);
        assert_eq!(
            join_retry_delays(&fly, &two_addrs, true),
            std::slice::from_ref(&FLY_DNS_RECHECK_DELAY)
        );
        assert_eq!(
            join_retry_delays(&fly, &unreachable, true),
            FLY_RETRY_DELAYS
        );
        assert_eq!(
            join_retry_delays(&stat, &unreachable, true),
            STATIC_RETRY_DELAYS
        );
        assert!(join_retry_delays(&stat, &one_addr, true).is_empty());
        assert!(join_retry_delays(&Siblings::None, &one_addr, true).is_empty());

        // After the warming window, a single pass is the answer for every mode.
        assert!(join_retry_delays(&fly, &one_addr, false).is_empty());
        assert!(join_retry_delays(&fly, &two_addrs, false).is_empty());
        assert!(join_retry_delays(&fly, &unreachable, false).is_empty());
        assert!(join_retry_delays(&stat, &unreachable, false).is_empty());
        assert!(join_retry_delays(&stat, &one_addr, false).is_empty());
        assert!(join_retry_delays(&Siblings::None, &one_addr, false).is_empty());
    }

    #[tokio::test]
    async fn find_for_join_is_single_pass_after_warming_window() {
        // Listener that immediately drops every connection (simulating an unreachable sibling).
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let probes = Arc::new(AtomicUsize::new(0));
        let probes_bg = Arc::clone(&probes);
        let server = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                probes_bg.fetch_add(1, Ordering::Relaxed);
                drop(stream);
            }
        });

        // Past the 15 s warming window: Static with unreachable sibling does a single pass.
        let past = Instant::now() - WARMING_WINDOW - Duration::from_secs(1);
        let warm_done = Owners::with_started_at(Siblings::Static(vec![addr.to_string()]), past);
        let t0 = Instant::now();
        assert_eq!(warm_done.find_for_join("ZZZZZZ", "m-a").await, None);
        assert_eq!(probes.load(Ordering::Relaxed), 1);
        assert!(
            t0.elapsed() < Duration::from_millis(200),
            "unexpected retry delay after warming window: {:?}",
            t0.elapsed()
        );

        // Inside the warming window: retries are still applied.
        probes.store(0, Ordering::Relaxed);
        let fresh = Owners::new(Siblings::Static(vec![addr.to_string()]));
        assert_eq!(fresh.find_for_join("ZZZZZZ", "m-a").await, None);
        assert_eq!(
            probes.load(Ordering::Relaxed),
            1 + STATIC_RETRY_DELAYS.len()
        );

        server.abort();
    }
}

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

/// Default budget for one `POST /internal/adopt` handoff request (connect + body + status).
pub const ADOPT_TIMEOUT: Duration = Duration::from_secs(5);

/// Result of attempting to hand off a room to siblings via `POST /internal/adopt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdoptOutcome {
    /// A sibling adopted and registered the room before answering `200`.
    Adopted,
    /// At least one sibling answered `429 Too Many Requests` before reading the body, and none
    /// adopted; the sender keeps the room and retries after a short pause.
    Busy,
    /// No sibling was available, or every sibling refused cleanly without adopting.
    Refused,
    /// Request bytes were sent to a sibling, then timed out or broke before a status arrived.
    /// The draining Machine must still delete the room to avoid two owners.
    Ambiguous,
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

    /// Posts an exported room payload to the first sibling that accepts `POST /internal/adopt`.
    /// Never logs `body` (contains seat tokens).
    pub async fn adopt(&self, code: &str, body: &[u8]) -> AdoptOutcome {
        self.adopt_with_timeout(code, body, ADOPT_TIMEOUT).await
    }

    /// Like [`Siblings::adopt`], with an explicit per-sibling timeout.
    pub async fn adopt_with_timeout(
        &self,
        code: &str,
        body: &[u8],
        timeout: Duration,
    ) -> AdoptOutcome {
        let addrs = self.addrs().await;
        if addrs.is_empty() {
            return AdoptOutcome::Refused;
        }
        let path = format!("/internal/adopt?room={code}");
        let mut saw_busy = false;
        for addr in addrs {
            match post_adopt(addr, &path, body, timeout).await {
                AdoptOutcome::Adopted => return AdoptOutcome::Adopted,
                AdoptOutcome::Ambiguous => return AdoptOutcome::Ambiguous,
                AdoptOutcome::Busy => {
                    saw_busy = true;
                    continue;
                }
                AdoptOutcome::Refused => continue,
            }
        }
        if saw_busy {
            AdoptOutcome::Busy
        } else {
            AdoptOutcome::Refused
        }
    }
}

enum Probe {
    Owns(String, SocketAddr),
    NotHere,
    Unreachable,
}

struct Lookup {
    owner: Option<String>,
    addrs: usize,
    unreachable: usize,
}

struct CachedOwner {
    id: String,
    addr: SocketAddr,
    at: Instant,
}

/// Ownership lookups with a small cache. Every cached owner is confirmed with one
/// `/internal/owns` probe before use so a stale cache cannot replay to a Machine that handed the
/// room away (tech §4.5).
pub struct Owners {
    siblings: Siblings,
    cache: Mutex<BTreeMap<String, CachedOwner>>,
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
            if cache.len() >= CACHE_MAX {
                cache.clear();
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

    /// Single-pass sibling ownership lookup. Confirms any cached owner with one targeted
    /// `/internal/owns` probe before returning it; on 404 or error, invalidates the cache entry
    /// and scans every sibling.
    async fn find_once(&self, code: &str) -> Lookup {
        if let Some((_, addr)) = self.cached(code) {
            let path = format!("/internal/owns?room={code}");
            if let Ok(Some((200, body))) = tokio::time::timeout(ASK_TIMEOUT, get(addr, &path)).await
            {
                let id = body.trim().to_string();
                if !id.is_empty() {
                    self.remember(code, &id, addr);
                    return Lookup {
                        owner: Some(id),
                        addrs: 1,
                        unreachable: 0,
                    };
                }
            }
            self.forget(code);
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
                            Probe::Owns(id, addr)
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
                Ok(Probe::Owns(id, addr)) => {
                    found = Some((id, addr));
                    break;
                }
                Ok(Probe::NotHere) => {}
                Ok(Probe::Unreachable) | Err(_) => unreachable += 1,
            }
        }
        asks.abort_all();
        let owner = found.map(|(id, addr)| {
            self.remember(code, &id, addr);
            id
        });
        Lookup {
            owner,
            addrs: total,
            unreachable,
        }
    }

    /// Confirm ownership before sending the ticket and room key.
    pub(crate) async fn register_watch(
        &self,
        offer: &proto::WatchOffer,
    ) -> crate::rooms::WatchReply {
        let code = &offer.room.0;
        let Some(owner) = self.find(code).await else {
            return (404, None);
        };
        let Some((_, addr)) = self.cached(code).filter(|(id, _)| *id == owner) else {
            return (503, None);
        };
        let Ok(mut stream) = TcpStream::connect(addr).await else {
            return (503, None);
        };
        let head = format!(
            "POST /internal/watch-key?room={code} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: 32\r\n\r\n"
        );
        if stream.write_all(head.as_bytes()).await.is_err()
            || stream.write_all(&offer.ticket.0).await.is_err()
            || stream.write_all(&offer.key.0).await.is_err()
        {
            return (503, None);
        }
        read_watch_reply(
            &mut stream,
            tokio::time::Instant::now() + Duration::from_millis(1500),
        )
        .await
        .unwrap_or((503, None))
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
                "relay: lookup machine={machine_id} attempts={attempts} addrs={} unreachable={} found={} ms={}",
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

/// Minimal HTTP/1.1 `POST` (internal network only) for `/internal/adopt`. Never logs `body`.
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
    let (mut rd, mut wr) = s.split();
    let mut read_fut = std::pin::pin!(read_http_status(&mut rd, deadline));
    let write_fut = async {
        wr.write_all(head.as_bytes()).await?;
        wr.write_all(body).await?;
        wr.flush().await
    };
    // Read concurrently with writing so an immediate 429/503/413 reply is observed before a large
    // body write hits a peer close/RST.
    tokio::select! {
        biased;
        early = &mut read_fut => match early {
            Some(429) => AdoptOutcome::Busy,
            Some(code) if code != 200 => AdoptOutcome::Refused,
            _ => AdoptOutcome::Ambiguous,
        },
        write_res = tokio::time::timeout_at(deadline, write_fut) => {
            let status = read_fut.await;
            match (write_res, status) {
                (Ok(Ok(())), Some(200)) => AdoptOutcome::Adopted,
                (_, Some(429)) => AdoptOutcome::Busy,
                (_, Some(code)) if code != 200 => AdoptOutcome::Refused,
                _ => AdoptOutcome::Ambiguous,
            }
        }
    }
}

async fn read_watch_reply(
    s: &mut TcpStream,
    deadline: tokio::time::Instant,
) -> Option<crate::rooms::WatchReply> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let line = std::str::from_utf8(&buf[..end]).ok()?;
            let status = line.split_whitespace().nth(1)?.parse().ok()?;
            if status != 202 {
                return Some((status, None));
            }
            let age = line.lines().find_map(|h| {
                let (k, v) = h.split_once(':')?;
                k.eq_ignore_ascii_case("x-trial-age-ms")
                    .then(|| v.trim().parse().ok())
                    .flatten()
            })?;
            return Some((200, Some(age)));
        }
        if buf.len() > MAX_RESPONSE {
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

async fn read_http_status<R: tokio::io::AsyncRead + Unpin>(
    s: &mut R,
    deadline: tokio::time::Instant,
) -> Option<u16> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        if let Some(end) = buf.windows(2).position(|w| w == b"\r\n") {
            let line = std::str::from_utf8(&buf[..end]).ok()?;
            return line.split_whitespace().nth(1)?.parse().ok();
        }
        if buf.len() > MAX_RESPONSE {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    #[test]
    fn warming_retries_apply_only_within_initial_window() {
        let fly = Siblings::FlyDns {
            app: "artificers".into(),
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

    /// Starts a tiny mock internal HTTP server answering `/internal/owns` based on `owned`.
    async fn mock_owns_server(
        id: &'static str,
        owned: Arc<std::sync::atomic::AtomicBool>,
        probes: Arc<AtomicUsize>,
    ) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                probes.fetch_add(1, Ordering::Relaxed);
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf).await;
                let resp = if owned.load(Ordering::SeqCst) {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{id}",
                        id.len()
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                };
                let _ = s.write_all(resp.as_bytes()).await;
            }
        });
        (addr, handle)
    }

    #[tokio::test]
    async fn cached_owner_is_confirmed_before_use_and_invalidated_on_handoff() {
        use std::sync::atomic::AtomicBool;
        let a_owns = Arc::new(AtomicBool::new(true));
        let b_owns = Arc::new(AtomicBool::new(false));
        let a_probes = Arc::new(AtomicUsize::new(0));
        let b_probes = Arc::new(AtomicUsize::new(0));
        let (a_addr, ha) =
            mock_owns_server("m-a", Arc::clone(&a_owns), Arc::clone(&a_probes)).await;
        let (b_addr, hb) =
            mock_owns_server("m-b", Arc::clone(&b_owns), Arc::clone(&b_probes)).await;

        let owners = Owners::new(Siblings::Static(vec![
            a_addr.to_string(),
            b_addr.to_string(),
        ]));

        // First lookup discovers m-a and caches (m-a, a_addr).
        assert_eq!(owners.find("ABC234").await.as_deref(), Some("m-a"));

        // Second lookup confirms with ONE targeted probe to A, without probing B.
        let a_before = a_probes.load(Ordering::Relaxed);
        let b_before = b_probes.load(Ordering::Relaxed);
        assert_eq!(owners.find("ABC234").await.as_deref(), Some("m-a"));
        assert_eq!(a_probes.load(Ordering::Relaxed), a_before + 1);
        assert_eq!(b_probes.load(Ordering::Relaxed), b_before);

        // Room hands off from A to B. Next lookup probes A (gets 404), invalidates cache,
        // scans siblings, and returns m-b.
        a_owns.store(false, Ordering::SeqCst);
        b_owns.store(true, Ordering::SeqCst);
        assert_eq!(owners.find("ABC234").await.as_deref(), Some("m-b"));

        ha.abort();
        hb.abort();
    }

    #[tokio::test]
    async fn adopt_distinguishes_accepted_refused_and_ambiguous_timeout() {
        // Sibling 1: refuses with 503.
        let l_refuse = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_refuse = l_refuse.local_addr().unwrap();
        let h_refuse = tokio::spawn(async move {
            while let Ok((mut s, _)) = l_refuse.accept().await {
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf).await;
                let _ = s
                    .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            }
        });
        // Sibling 2: accepts with 200.
        let l_ok = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_ok = l_ok.local_addr().unwrap();
        let h_ok = tokio::spawn(async move {
            while let Ok((mut s, _)) = l_ok.accept().await {
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf).await;
                let _ = s
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nm-b",
                    )
                    .await;
            }
        });
        // Sibling 3: accepts connection and hangs after reading (ambiguous timeout).
        let l_hang = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_hang = l_hang.local_addr().unwrap();
        let second_hit = Arc::new(AtomicUsize::new(0));
        let h_hang = tokio::spawn(async move {
            while let Ok((mut s, _)) = l_hang.accept().await {
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf).await;
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        });
        let l_never = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a_never = l_never.local_addr().unwrap();
        let second_hit_bg = Arc::clone(&second_hit);
        let h_never = tokio::spawn(async move {
            while let Ok((_s, _)) = l_never.accept().await {
                second_hit_bg.fetch_add(1, Ordering::Relaxed);
            }
        });

        // Refusing sibling is skipped; next sibling adopts.
        let sibs = Siblings::Static(vec![a_refuse.to_string(), a_ok.to_string()]);
        assert_eq!(
            sibs.adopt_with_timeout("ABC234", b"payload", Duration::from_secs(1))
                .await,
            AdoptOutcome::Adopted
        );

        // Only refusing sibling -> Refused.
        let only_refuse = Siblings::Static(vec![a_refuse.to_string()]);
        assert_eq!(
            only_refuse
                .adopt_with_timeout("ABC234", b"payload", Duration::from_secs(1))
                .await,
            AdoptOutcome::Refused
        );

        // Hang after sending -> Ambiguous, and MUST NOT try a second sibling.
        let hang_first = Siblings::Static(vec![a_hang.to_string(), a_never.to_string()]);
        assert_eq!(
            hang_first
                .adopt_with_timeout("ABC234", b"payload", Duration::from_millis(150))
                .await,
            AdoptOutcome::Ambiguous
        );
        assert_eq!(second_hit.load(Ordering::Relaxed), 0);

        h_refuse.abort();
        h_ok.abort();
        h_hang.abort();
        h_never.abort();
    }
}

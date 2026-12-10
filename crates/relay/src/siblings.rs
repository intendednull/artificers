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
const ASK_TIMEOUT: Duration = Duration::from_millis(800);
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

/// Ownership lookups with a small cache.
pub struct Owners {
    siblings: Siblings,
    cache: Mutex<BTreeMap<String, (String, Instant)>>,
}

impl Owners {
    pub fn new(siblings: Siblings) -> Owners {
        Owners {
            siblings,
            cache: Mutex::new(BTreeMap::new()),
        }
    }

    /// The machine id of the sibling that owns `code`, if any answers yes.
    pub async fn find(&self, code: &str) -> Option<String> {
        {
            let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((id, at)) = cache.get(code)
                && at.elapsed() < CACHE_TTL
            {
                return Some(id.clone());
            }
        }
        let addrs = self.siblings.addrs().await;
        let mut asks = JoinSet::new();
        for addr in addrs {
            let path = format!("/internal/owns?room={code}");
            asks.spawn(async move {
                tokio::time::timeout(ASK_TIMEOUT, get(addr, &path))
                    .await
                    .ok()
                    .flatten()
            });
        }
        let mut found = None;
        while let Some(r) = asks.join_next().await {
            if let Ok(Some((200, body))) = r {
                let id = body.trim().to_string();
                if !id.is_empty() {
                    found = Some(id);
                    break;
                }
            }
        }
        asks.abort_all();
        if let Some(id) = &found {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() >= CACHE_MAX {
                cache.retain(|_, (_, at)| at.elapsed() < CACHE_TTL);
                if cache.len() >= CACHE_MAX {
                    cache.clear();
                }
            }
            cache.insert(code.to_string(), (id.clone(), Instant::now()));
        }
        found
    }

    /// Forgets a cached owner (it answered that it no longer has the room).
    pub fn forget(&self, code: &str) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(code);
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

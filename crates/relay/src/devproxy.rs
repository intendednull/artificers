//! A local stand-in for Fly Proxy's `fly-replay` handling (tech §4.5 "a stub that emulates the
//! replay header"). It forwards each TCP connection's first HTTP request to a backend chosen
//! round-robin; if the response carries `fly-replay: instance=<id>` (or `elsewhere=true`) it
//! drops that response and replays the request to the named (or another) backend, adding
//! `fly-replay-src`, as Fly does. After the first response the bytes are copied both ways, so
//! WebSocket upgrades work. Test and local use only; never deployed.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MAX_HEAD: usize = 16 * 1024;
const MAX_REPLAYS: usize = 3;

#[derive(Debug, Default)]
pub struct ProxyStats {
    pub requests: AtomicUsize,
    pub replays: AtomicUsize,
}

pub struct DevProxy {
    /// `(machine id, address)`.
    pub backends: Vec<(String, SocketAddr)>,
    next: AtomicUsize,
    pub stats: ProxyStats,
}

impl DevProxy {
    pub fn new(backends: Vec<(String, SocketAddr)>) -> Arc<DevProxy> {
        Arc::new(DevProxy {
            backends,
            next: AtomicUsize::new(0),
            stats: ProxyStats::default(),
        })
    }

    pub async fn run(self: Arc<Self>, listener: TcpListener) {
        loop {
            let Ok((client, _)) = listener.accept().await else {
                continue;
            };
            // Like Fly's proxy, forward small WebSocket frames at once (no Nagle delay).
            let _ = client.set_nodelay(true);
            let me = Arc::clone(&self);
            tokio::spawn(async move {
                let _ = me.handle(client).await;
            });
        }
    }

    async fn handle(&self, mut client: TcpStream) -> Option<()> {
        if self.backends.is_empty() {
            return None;
        }
        let (head, extra) = read_head(&mut client).await?;
        self.stats.requests.fetch_add(1, Ordering::Relaxed);
        let mut i = self.next.fetch_add(1, Ordering::Relaxed) % self.backends.len();
        let mut src: Option<String> = None;
        for _ in 0..=MAX_REPLAYS {
            let mut connected = None;
            let tries = if src.is_none() {
                self.backends.len()
            } else {
                1
            };
            for offset in 0..tries {
                let idx = (i + offset) % self.backends.len();
                let (_, addr) = &self.backends[idx];
                if let Ok(s) = TcpStream::connect(addr).await {
                    let _ = s.set_nodelay(true);
                    i = idx;
                    connected = Some(s);
                    break;
                }
            }
            let mut backend = connected?;
            let (id, _) = &self.backends[i];
            let mut req = head.clone();
            if let Some(src) = &src {
                // Insert before the blank line that ends the head.
                let at = req.len() - 2;
                req.splice(
                    at..at,
                    format!("fly-replay-src: instance={src}\r\n").into_bytes(),
                );
            }
            backend.write_all(&req).await.ok()?;
            backend.write_all(&extra).await.ok()?;
            let (res_head, res_extra) = read_head(&mut backend).await?;
            match replay_target(&res_head) {
                Some(Replay::Instance(target)) => {
                    let j = self.backends.iter().position(|(b, _)| *b == target)?;
                    self.stats.replays.fetch_add(1, Ordering::Relaxed);
                    src = Some(id.clone());
                    i = j;
                }
                Some(Replay::Elsewhere) => {
                    self.stats.replays.fetch_add(1, Ordering::Relaxed);
                    src = Some(id.clone());
                    i = (i + 1) % self.backends.len();
                }
                None => {
                    client.write_all(&res_head).await.ok()?;
                    client.write_all(&res_extra).await.ok()?;
                    tokio::io::copy_bidirectional(&mut client, &mut backend)
                        .await
                        .ok()?;
                    return Some(());
                }
            }
        }
        client
            .write_all(b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n")
            .await
            .ok()
    }
}

enum Replay {
    Instance(String),
    Elsewhere,
}

fn replay_target(head: &[u8]) -> Option<Replay> {
    let text = String::from_utf8_lossy(head);
    for line in text.split("\r\n").skip(1) {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        if !k.trim().eq_ignore_ascii_case("fly-replay") {
            continue;
        }
        for field in v.split(';') {
            match field.trim().split_once('=') {
                Some(("instance", id)) => return Some(Replay::Instance(id.trim().to_string())),
                Some(("elsewhere", "true")) => return Some(Replay::Elsewhere),
                _ => {}
            }
        }
    }
    None
}

/// Reads up to and including `\r\n\r\n`: `(head, bytes read past it)`.
async fn read_head(s: &mut TcpStream) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let extra = buf.split_off(end + 4);
            return Some((buf, extra));
        }
        if buf.len() > MAX_HEAD {
            return None;
        }
        let n = s.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

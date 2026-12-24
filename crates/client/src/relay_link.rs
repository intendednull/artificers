//! Where relay rooms live (Integration 2, tech §4.5, §4.6): the [`Endpoint`] that creates a room
//! (`POST /api/rooms`) and opens transports to it (`GET /ws?room=`), and [`AnyTransport`], the
//! boxed transport a [`net::Session`] runs over so local, relay and (later) P2P rooms share one
//! session type.
//!
//! The browser's endpoint is the page's own origin, so one build works behind
//! `scripts/relay-local.sh` (dev proxy on :18080) and on Fly. Natively it is
//! `$ARTIFICERS_RELAY` (default `http://127.0.0.1:18080`). Tests install their own per thread
//! with [`set_endpoint`].
//!
//! A third transport (P2P, I2b) is another [`AnyTransport`] maker: the session and `play::Net`
//! do not care which.

use std::cell::RefCell;

use net::{SendError, Transport, TransportEvent};

/// Any [`Transport`], boxed (the orphan rule rules out `impl Transport for Box<dyn Transport>`).
pub struct AnyTransport(pub Box<dyn Transport>);

impl Transport for AnyTransport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        self.0.send(bytes)
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        self.0.poll()
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// A relay deployment as the client sees it.
pub trait Endpoint {
    /// Starts creating a room. The answer comes from [`Endpoint::poll_create`].
    fn create(&mut self);
    /// `Some(Ok(code))` once the room exists, `Some(Err(why))` if it could not be created,
    /// `None` while waiting.
    fn poll_create(&mut self) -> Option<Result<String, String>>;
    /// A new connection to room `code` (called on every reconnect attempt too).
    fn connect(&mut self, code: &str) -> AnyTransport;
}

thread_local! {
    static ENDPOINT: RefCell<Option<Box<dyn Endpoint>>> = const { RefCell::new(None) };
}

/// Replaces this thread's endpoint (tests; a future `?relay=` option).
#[cfg_attr(not(test), allow(dead_code))]
pub fn set_endpoint(e: Box<dyn Endpoint>) {
    ENDPOINT.with(|x| *x.borrow_mut() = Some(e));
}

/// Runs `f` on this thread's endpoint, the page origin's unless one was set.
pub fn with_endpoint<R>(f: impl FnOnce(&mut dyn Endpoint) -> R) -> R {
    ENDPOINT.with(|x| {
        let mut x = x.borrow_mut();
        let e = x.get_or_insert_with(|| Box::new(HttpEndpoint::default()));
        f(e.as_mut())
    })
}

/// `http(s)://host` → `ws(s)://host/ws?room=CODE`.
fn ws_url(base: &str, code: &str) -> String {
    let base = base.trim_end_matches('/');
    let ws = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{base}")
    };
    format!("{ws}/ws?room={code}")
}

/// Parses `{"room":"ABC234"}` (the relay's `201` body) without a JSON dependency on the wire
/// format beyond this one field.
fn room_from_body(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let code = v.get("room")?.as_str()?;
    (code.len() == 6 && code.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| code.to_owned())
}

/// The real relay over HTTP + WebSocket.
#[derive(Default)]
pub struct HttpEndpoint {
    // Separate owner for each allocation. A late Lab response must never be
    // consumed as a match code, even across an invite or party switch.
    #[cfg(target_arch = "wasm32")]
    request: u32,
    /// Native: the finished create request.
    #[cfg(not(target_arch = "wasm32"))]
    created: Option<Result<String, String>>,
}

impl HttpEndpoint {
    #[cfg(target_arch = "wasm32")]
    fn base() -> String {
        web::origin()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn base() -> String {
        std::env::var("ARTIFICERS_RELAY")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "http://127.0.0.1:18080".into())
    }
}

#[cfg(target_arch = "wasm32")]
impl Endpoint for HttpEndpoint {
    fn create(&mut self) {
        web::cancel_create(self.request);
        self.request = web::create(&format!("{}/api/rooms", Self::base()));
    }

    fn poll_create(&mut self) -> Option<Result<String, String>> {
        let r = web::take_create(self.request);
        if r.is_empty() {
            return None;
        }
        self.request = 0;
        Some(match r.strip_prefix("ok:") {
            Some(body) => room_from_body(body).ok_or_else(|| format!("bad body {body:?}")),
            None => Err(r),
        })
    }

    fn connect(&mut self, code: &str) -> AnyTransport {
        AnyTransport(Box::new(net::WsWeb::connect(&ws_url(&Self::base(), code))))
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for HttpEndpoint {
    fn drop(&mut self) {
        if self.request != 0 {
            web::cancel_create(self.request);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Endpoint for HttpEndpoint {
    fn create(&mut self) {
        self.created =
            Some(native_post(&Self::base(), "/api/rooms").and_then(|body| {
                room_from_body(&body).ok_or_else(|| format!("bad body {body:?}"))
            }));
    }

    fn poll_create(&mut self) -> Option<Result<String, String>> {
        self.created.take()
    }

    fn connect(&mut self, code: &str) -> AnyTransport {
        AnyTransport(Box::new(net::WsNative::connect(&ws_url(
            &Self::base(),
            code,
        ))))
    }
}

/// A blocking `POST` with a short timeout (native dev only; the browser uses `fetch`).
#[cfg(not(target_arch = "wasm32"))]
fn native_post(base: &str, path: &str) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    let host = base
        .strip_prefix("http://")
        .ok_or_else(|| format!("native relay must be http://, got {base}"))?
        .trim_end_matches('/');
    let addr = host
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("no address")?;
    let t = Duration::from_secs(2);
    let mut s = TcpStream::connect_timeout(&addr, t).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(t));
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    let _ = s.take(64 * 1024).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("no response")?;
    if !head.starts_with("HTTP/1.1 201") {
        return Err(head.lines().next().unwrap_or("").to_owned());
    }
    Ok(body.to_owned())
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    // `fetch` through inline JS: the client has no direct web-sys dependency (Cargo contract).
    // The result waits in a page global until Rust polls it: "" pending, "ok:<body>", or an
    // error text.
    #[wasm_bindgen(inline_js = r#"
const allocations = new Map();
let serial = 0;
export function origin() { return window.location.origin; }
export function cancel_create(id) {
  const current = allocations.get(id);
  if (current) {
    allocations.delete(id);
    current.ctl.abort();
  }
}
// A relay that stops because nobody plays can miss a request that arrives in that moment, and the
// proxy then answers for it or drops it. The next request starts a relay, so ask once more.
async function post_twice(url, init) {
  const first = await fetch(url, init).catch((e) => { if (init.signal.aborted) throw e; });
  if (first && ![502, 503, 504].includes(first.status)) return first;
  await new Promise((r) => setTimeout(r, 1000));
  return fetch(url, init);
}
export function create(url) {
  do { serial = (serial + 1) >>> 0; } while (!serial || allocations.has(serial));
  const id = serial;
  const entry = { ctl: new AbortController(), result: '' };
  allocations.set(id, entry);
  const timer = setTimeout(() => entry.ctl.abort(), 8000);
  post_twice(url, { method: 'POST', signal: entry.ctl.signal })
    .then(async (r) => { entry.result = r.status === 201 ? 'ok:' + await r.text() : 'http ' + r.status; })
    .catch(() => { entry.result = 'fetch failed'; })
    .finally(() => clearTimeout(timer));
  return id;
}
export function take_create(id) {
  const entry = allocations.get(id);
  if (!entry || !entry.result) return '';
  allocations.delete(id);
  return entry.result;
}
"#)]
    extern "C" {
        pub fn origin() -> String;
        pub fn create(url: &str) -> u32;
        pub fn take_create(id: u32) -> String;
        pub fn cancel_create(id: u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_bodies() {
        assert_eq!(
            ws_url("http://127.0.0.1:18080", "ABC234"),
            "ws://127.0.0.1:18080/ws?room=ABC234"
        );
        assert_eq!(
            ws_url("https://artificers.fly.dev/", "ABC234"),
            "wss://artificers.fly.dev/ws?room=ABC234"
        );
        assert_eq!(
            room_from_body(r#"{"room":"ABC234"}"#).as_deref(),
            Some("ABC234")
        );
        assert_eq!(room_from_body(r#"{"room":"<script>"}"#), None);
        assert_eq!(room_from_body("nope"), None);
    }
}

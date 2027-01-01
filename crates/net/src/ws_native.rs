//! [`WsNative`]: a WebSocket client transport for native bots, the harness and tests (tech §4.1).
//!
//! Poll-based with no async runtime: a non-blocking `TcpStream` driven by the synchronous
//! `tungstenite` that `tokio-tungstenite` re-exports. The TCP connect blocks for at most
//! [`CONNECT_TIMEOUT`]; the WebSocket handshake and all I/O after it never block.
//!
//! `ws://` always; `wss://` with the `wss` feature (rustls, aws-lc-rs provider, webpki roots; no
//! OpenSSL). The relay leaves it off: Fly terminates TLS in front of it.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use tokio_tungstenite::tungstenite::{
    self, ClientHandshake, HandshakeError, Message, WebSocket,
    client::{IntoClientRequest, client_with_config},
    handshake::{MidHandshake, client::Request},
    http::header::{HeaderName, HeaderValue},
    protocol::WebSocketConfig,
    stream::MaybeTlsStream,
};

use crate::{CloseReason, SendError, Transport, TransportEvent};

/// Upper bound on the blocking TCP connect.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Frames queued while the handshake is still running, and bytes buffered for writing, before
/// `send` fails.
const MAX_PENDING: usize = 1024;
const MAX_WRITE_BUFFER: usize = 4 << 20;

/// Size caps for both ends of the relay's sockets: one `proto` frame per WebSocket message.
pub fn ws_config() -> WebSocketConfig {
    let max = proto::MAX_BLOB_MSG as usize + 1024;
    WebSocketConfig::default()
        .max_message_size(Some(max))
        .max_frame_size(Some(max))
        .max_write_buffer_size(MAX_WRITE_BUFFER)
}

/// The socket under the WebSocket: plain TCP for `ws://`, rustls over TCP for `wss://`.
type Stream = MaybeTlsStream<TcpStream>;

enum State {
    Handshaking(MidHandshake<ClientHandshake<Stream>>),
    Open(WebSocket<Stream>),
    /// Placeholder while moving between states; also the terminal state.
    Done,
}

/// A WebSocket client connection. Create with [`WsNative::connect`]; it yields `Open` once the
/// handshake completes, or `Closed(Error)` if it fails.
pub struct WsNative {
    state: State,
    /// Frames sent before `Open`, flushed when the handshake completes.
    pending: VecDeque<Vec<u8>>,
    events: VecDeque<TransportEvent>,
    closed: bool,
}

impl WsNative {
    /// Starts connecting to `url` (`ws://` or, with the `wss` feature, `wss://`
    /// `host[:port]/path?query`). Never fails: errors surface as
    /// `TransportEvent::Closed(CloseReason::Error(_))` from [`Transport::poll`].
    pub fn connect(url: &str) -> WsNative {
        WsNative::connect_with_headers(url, &[])
    }

    /// Like [`WsNative::connect`], adding extra HTTP upgrade headers (e.g. `Fly-Client-IP` in
    /// localhost tests).
    pub fn connect_with_headers(url: &str, headers: &[(&str, &str)]) -> WsNative {
        let mut ws = WsNative {
            state: State::Done,
            pending: VecDeque::new(),
            events: VecDeque::new(),
            closed: false,
        };
        match start(url, headers) {
            Ok(Ok(open)) => {
                ws.state = State::Open(open);
                ws.events.push_back(TransportEvent::Open);
            }
            Ok(Err(mid)) => ws.state = State::Handshaking(mid),
            Err(e) => ws.fail(e),
        }
        ws
    }

    /// Drops the underlying socket immediately without sending a WebSocket close frame.
    pub fn abort(mut self) {
        self.closed = true;
        self.state = State::Done;
        self.events.clear();
    }

    fn fail(&mut self, why: String) {
        if !self.closed {
            self.closed = true;
            self.state = State::Done;
            self.events
                .push_back(TransportEvent::Closed(CloseReason::Error(why)));
        }
    }

    fn remote_closed(&mut self) {
        if !self.closed {
            self.closed = true;
            self.state = State::Done;
            self.events
                .push_back(TransportEvent::Closed(CloseReason::Remote));
        }
    }

    /// Drives the handshake, flushes writes and reads every available frame into `events`.
    fn drive(&mut self) {
        if let State::Handshaking(_) = self.state {
            let State::Handshaking(mid) = std::mem::replace(&mut self.state, State::Done) else {
                return;
            };
            match mid.handshake() {
                Ok((open, _)) => {
                    self.state = State::Open(open);
                    self.events.push_back(TransportEvent::Open);
                    while let Some(b) = self.pending.pop_front() {
                        if self.write(b).is_err() {
                            return;
                        }
                    }
                }
                Err(HandshakeError::Interrupted(mid)) => {
                    self.state = State::Handshaking(mid);
                    return;
                }
                Err(HandshakeError::Failure(e)) => return self.fail(e.to_string()),
            }
        }
        let State::Open(ws) = &mut self.state else {
            return;
        };
        let mut result = Ok(());
        // Bounded: a peer flooding us cannot keep one poll busy forever.
        for _ in 0..1024 {
            match ws.read() {
                Ok(Message::Binary(b)) => {
                    self.events.push_back(TransportEvent::Message(b.to_vec()))
                }
                Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => {}
                Ok(Message::Text(_)) => {
                    result = Err(Some("text frame".to_string()));
                    break;
                }
                Ok(Message::Close(_)) => {
                    // tungstenite answers the close; keep flushing until it reports closed.
                }
                Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => break,
                Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                    result = Err(None);
                    break;
                }
                Err(e) => {
                    result = Err(Some(e.to_string()));
                    break;
                }
            }
        }
        if result.is_ok() {
            result = flush(ws);
        }
        match result {
            Ok(()) => {}
            Err(None) => self.remote_closed(),
            Err(Some(e)) => self.fail(e),
        }
    }

    fn write(&mut self, bytes: Vec<u8>) -> Result<(), SendError> {
        let State::Open(ws) = &mut self.state else {
            return Err(SendError);
        };
        let result = match ws.write(Message::binary(bytes)) {
            Ok(()) => flush(ws),
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                Err(None)
            }
            Err(e) => Err(Some(e.to_string())),
        };
        match result {
            Ok(()) => Ok(()),
            Err(why) => {
                match why {
                    None => self.remote_closed(),
                    Some(e) => self.fail(e),
                }
                Err(SendError)
            }
        }
    }
}

/// `Err(None)`: the connection is closed; `Err(Some)`: another error.
fn flush(ws: &mut WebSocket<Stream>) -> Result<(), Option<String>> {
    match ws.flush() {
        Ok(()) => Ok(()),
        Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(()),
        Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => Err(None),
        Err(e) => Err(Some(e.to_string())),
    }
}

type Started = Result<WebSocket<Stream>, MidHandshake<ClientHandshake<Stream>>>;

/// Where a WebSocket URL points.
#[derive(Debug, PartialEq, Eq)]
struct Target {
    host: String,
    port: u16,
    tls: bool,
}

/// Parses and checks `url`: `ws://` (default port 80) or `wss://` (default port 443, needs the
/// `wss` feature). Everything else is refused before any I/O.
fn target(url: &str) -> Result<(Request, Target), String> {
    let req = url.into_client_request().map_err(|e| e.to_string())?;
    let uri = req.uri();
    let (tls, default_port) = match uri.scheme_str() {
        Some("ws") => (false, 80),
        Some("wss") if cfg!(feature = "wss") => (true, 443),
        Some("wss") => return Err(format!("{url}: wss:// needs the net `wss` feature")),
        _ => return Err(format!("unsupported scheme in {url} (ws:// or wss://)")),
    };
    let host = uri.host().ok_or("no host")?.trim_matches(['[', ']']);
    if host.is_empty() {
        return Err(format!("{url}: no host"));
    }
    let t = Target {
        host: host.to_string(),
        port: uri.port_u16().unwrap_or(default_port),
        tls,
    };
    Ok((req, t))
}

/// Starts the client handshake on `tcp`. With TLS, rustls runs its handshake inside the
/// WebSocket one; on the non-blocking socket both surface `WouldBlock` as `Interrupted` and
/// resume from `drive`.
fn handshake(req: Request, tcp: TcpStream, tls: bool) -> Result<Started, String> {
    #[cfg(feature = "wss")]
    let result = if tls {
        use tokio_tungstenite::tungstenite::{Connector, client_tls_with_config};
        let connector = Connector::Rustls(tls_config()?);
        client_tls_with_config(req, tcp, Some(ws_config()), Some(connector))
    } else {
        client_with_config(req, MaybeTlsStream::Plain(tcp), Some(ws_config()))
    };
    #[cfg(not(feature = "wss"))]
    let result = {
        debug_assert!(!tls, "target() refuses wss:// without the `wss` feature");
        client_with_config(req, MaybeTlsStream::Plain(tcp), Some(ws_config()))
    };
    match result {
        Ok((ws, _)) => Ok(Ok(ws)),
        Err(HandshakeError::Interrupted(mid)) => Ok(Err(mid)),
        Err(HandshakeError::Failure(e)) => Err(e.to_string()),
    }
}

/// One rustls client config per process: the webpki roots and an explicit aws-lc-rs provider
/// (never the process default, which is ambiguous when another crate enables `ring`).
#[cfg(feature = "wss")]
pub(crate) fn tls_config() -> Result<std::sync::Arc<rustls::ClientConfig>, String> {
    use std::sync::{Arc, OnceLock};
    static CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_root_certificates(roots)
                .with_no_client_auth();
            Ok(Arc::new(config))
        })
        .clone()
}

/// Connects to the first reachable resolved address for `(host, port)`.
pub(crate) fn connect_tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let addrs: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .collect();
    if addrs.is_empty() {
        return Err("host did not resolve".into());
    }
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(tcp) => return Ok(tcp),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.map_or_else(|| "connect failed".into(), |e| e.to_string()))
}

fn start(url: &str, headers: &[(&str, &str)]) -> Result<Started, String> {
    let (mut req, t) = target(url)?;
    for &(name, val) in headers {
        let k = HeaderName::from_bytes(name.as_bytes()).map_err(|e| e.to_string())?;
        let v = HeaderValue::from_str(val).map_err(|e| e.to_string())?;
        req.headers_mut().insert(k, v);
    }
    let tcp = connect_tcp(&t.host, t.port, CONNECT_TIMEOUT)?;
    tcp.set_nodelay(true).map_err(|e| e.to_string())?;
    tcp.set_nonblocking(true).map_err(|e| e.to_string())?;
    handshake(req, tcp, t.tls)
}

impl Transport for WsNative {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        if self.closed {
            return Err(SendError);
        }
        match self.state {
            State::Handshaking(_) => {
                if self.pending.len() >= MAX_PENDING {
                    return Err(SendError);
                }
                self.pending.push_back(bytes.to_vec());
                Ok(())
            }
            State::Open(_) => self.write(bytes.to_vec()),
            State::Done => Err(SendError),
        }
    }

    fn poll(&mut self) -> Option<TransportEvent> {
        if self.events.is_empty() {
            self.drive();
        }
        self.events.pop_front()
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }
        if let State::Open(ws) = &mut self.state {
            // Best effort: queue a close frame and push it out once.
            let _ = ws.close(None);
            let _ = ws.flush();
        }
        self.closed = true;
        self.state = State::Done;
        self.events.clear();
        self.events
            .push_back(TransportEvent::Closed(CloseReason::Local));
    }
}

impl Drop for WsNative {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(url: &str) -> Result<Target, String> {
        target(url).map(|(_, t)| t)
    }

    fn at(host: &str, port: u16, tls: bool) -> Result<Target, String> {
        Ok(Target {
            host: host.to_string(),
            port,
            tls,
        })
    }

    #[test]
    fn ws_urls() {
        assert_eq!(
            t("ws://example.com/ws?room=AB12"),
            at("example.com", 80, false)
        );
        assert_eq!(t("ws://127.0.0.1:8080/ws"), at("127.0.0.1", 8080, false));
        assert_eq!(t("ws://[::1]:9000/ws"), at("::1", 9000, false));
    }

    #[test]
    fn other_schemes_are_refused() {
        for url in [
            "http://example.com/ws",
            "https://example.com/ws",
            "ftp://x/",
            "example.com",
        ] {
            assert!(t(url).is_err(), "{url} accepted");
        }
    }

    #[cfg(feature = "wss")]
    #[test]
    fn wss_urls() {
        assert_eq!(
            t("wss://brim.fly.dev/ws?room=AB12"),
            at("brim.fly.dev", 443, true)
        );
        assert_eq!(t("wss://localhost:8443/ws"), at("localhost", 8443, true));
        assert!(tls_config().is_ok());
    }

    #[cfg(not(feature = "wss"))]
    #[test]
    fn wss_needs_the_feature() {
        let err = t("wss://brim.fly.dev/ws").unwrap_err();
        assert!(err.contains("`wss` feature"), "{err}");
    }

    #[cfg(feature = "wss")]
    /// Drives `ws` until it closes or `limit` passes; returns the events seen.
    fn run(ws: &mut WsNative, limit: Duration) -> Vec<TransportEvent> {
        let end = std::time::Instant::now() + limit;
        let mut seen = Vec::new();
        while std::time::Instant::now() < end {
            match ws.poll() {
                Some(e) => {
                    let done = matches!(e, TransportEvent::Closed(_));
                    seen.push(e);
                    if done {
                        break;
                    }
                }
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        seen
    }

    /// A `wss://` connect really speaks TLS: a server answering in plain HTTP fails the
    /// handshake with a TLS error instead of upgrading.
    #[cfg(feature = "wss")]
    #[test]
    fn wss_speaks_tls() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut first = [0u8; 1];
            s.read_exact(&mut first).unwrap();
            let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\ncontent-length: 0\r\n\r\n");
            first[0]
        });
        let mut ws = WsNative::connect(&format!("wss://127.0.0.1:{}/ws", addr.port()));
        let seen = run(&mut ws, Duration::from_secs(5));
        // 0x16: a TLS handshake record (the ClientHello), not "GET".
        assert_eq!(server.join().unwrap(), 0x16);
        assert!(
            matches!(
                seen.last(),
                Some(TransportEvent::Closed(CloseReason::Error(_)))
            ),
            "{seen:?}"
        );
        assert!(!seen.contains(&TransportEvent::Open), "{seen:?}");
    }

    /// Manual: a real TLS + WebSocket handshake against a public server (network needed).
    /// `cargo nextest run -p net --features wss --run-ignored only wss_public`
    #[cfg(feature = "wss")]
    #[test]
    #[ignore = "needs the network"]
    fn wss_public() {
        let mut ws = WsNative::connect("wss://echo.websocket.org/");
        let seen = run(&mut ws, Duration::from_secs(10));
        assert_eq!(seen.first(), Some(&TransportEvent::Open), "{seen:?}");
    }
}

//! [`WsNative`]: a WebSocket client transport for native bots, the harness and tests (tech §4.1).
//!
//! Poll-based with no async runtime: a non-blocking `TcpStream` driven by the synchronous
//! `tungstenite` that `tokio-tungstenite` re-exports. The TCP connect blocks for at most
//! [`CONNECT_TIMEOUT`]; the WebSocket handshake and all I/O after it never block.
//!
//! `ws://` only. `wss://` (an `sp join` against the Fly relay) needs a TLS feature; see the
//! backlog in `docs/status.md`.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use tokio_tungstenite::tungstenite::{
    self, ClientHandshake, HandshakeError, Message, WebSocket,
    client::{IntoClientRequest, client_with_config},
    handshake::MidHandshake,
    protocol::WebSocketConfig,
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

enum State {
    Handshaking(MidHandshake<ClientHandshake<TcpStream>>),
    Open(WebSocket<TcpStream>),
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
    /// Starts connecting to `url` (`ws://host:port/path?query`). Never fails: errors surface as
    /// `TransportEvent::Closed(CloseReason::Error(_))` from [`Transport::poll`].
    pub fn connect(url: &str) -> WsNative {
        let mut ws = WsNative {
            state: State::Done,
            pending: VecDeque::new(),
            events: VecDeque::new(),
            closed: false,
        };
        match start(url) {
            Ok(Ok(open)) => {
                ws.state = State::Open(open);
                ws.events.push_back(TransportEvent::Open);
            }
            Ok(Err(mid)) => ws.state = State::Handshaking(mid),
            Err(e) => ws.fail(e),
        }
        ws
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
fn flush(ws: &mut WebSocket<TcpStream>) -> Result<(), Option<String>> {
    match ws.flush() {
        Ok(()) => Ok(()),
        Err(tungstenite::Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(()),
        Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => Err(None),
        Err(e) => Err(Some(e.to_string())),
    }
}

type Started = Result<WebSocket<TcpStream>, MidHandshake<ClientHandshake<TcpStream>>>;

fn start(url: &str) -> Result<Started, String> {
    let req = url.into_client_request().map_err(|e| e.to_string())?;
    let uri = req.uri();
    if uri.scheme_str() != Some("ws") {
        return Err(format!("unsupported scheme in {url} (ws:// only)"));
    }
    let host = uri.host().ok_or("no host")?.trim_matches(['[', ']']);
    let port = uri.port_u16().unwrap_or(80);
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("host did not resolve")?;
    let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| e.to_string())?;
    tcp.set_nodelay(true).map_err(|e| e.to_string())?;
    tcp.set_nonblocking(true).map_err(|e| e.to_string())?;
    match client_with_config(req, tcp, Some(ws_config())) {
        Ok((ws, _)) => Ok(Ok(ws)),
        Err(HandshakeError::Interrupted(mid)) => Ok(Err(mid)),
        Err(HandshakeError::Failure(e)) => Err(e.to_string()),
    }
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

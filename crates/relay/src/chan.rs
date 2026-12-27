//! [`ChanTransport`]: the room side of one WebSocket. The socket task (async, any thread) and
//! the room task (sync `RoomHost::pump`) talk through two bounded channels; the socket task
//! wakes the room on every inbound event.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use net::{CloseReason, SendError, Transport, TransportEvent};
use tokio::sync::{Notify, mpsc};

/// Frames buffered per direction. Inbound backpressure pauses reading the socket.
const QUEUE: usize = 256;
/// A connection that sends nothing (not even `Hello`) for this long is closed. After `Hello`
/// the room's own silence rule applies.
pub const FIRST_MESSAGE_TIMEOUT: Duration = Duration::from_secs(10);
/// Upper bound on sending a single frame over a stalled socket so a peer that stops reading is
/// dropped instead of wedging the socket task indefinitely.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

pub struct ChanTransport {
    inbound: mpsc::Receiver<TransportEvent>,
    outbound: Option<mpsc::Sender<Vec<u8>>>,
    /// `Closed` was yielded; nothing follows.
    done: bool,
    /// `close` was called; `Closed(Local)` is yielded next.
    closing: bool,
}

/// The socket task's ends of a [`ChanTransport`].
pub struct SocketEnds {
    inbound: mpsc::Sender<TransportEvent>,
    outbound: mpsc::Receiver<Vec<u8>>,
    wake: Arc<Notify>,
}

pub fn channel(wake: Arc<Notify>) -> (ChanTransport, SocketEnds) {
    let (in_tx, in_rx) = mpsc::channel(QUEUE);
    let (out_tx, out_rx) = mpsc::channel(QUEUE);
    (
        ChanTransport {
            inbound: in_rx,
            outbound: Some(out_tx),
            done: false,
            closing: false,
        },
        SocketEnds {
            inbound: in_tx,
            outbound: out_rx,
            wake,
        },
    )
}

impl Transport for ChanTransport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        match &self.outbound {
            Some(tx) if !self.done => tx.try_send(bytes.to_vec()).map_err(|_| SendError),
            _ => Err(SendError),
        }
    }

    fn poll(&mut self) -> Option<TransportEvent> {
        if self.done {
            return None;
        }
        if self.closing {
            self.done = true;
            return Some(TransportEvent::Closed(CloseReason::Local));
        }
        match self.inbound.try_recv() {
            Ok(ev) => {
                if let TransportEvent::Closed(_) = ev {
                    self.done = true;
                }
                Some(ev)
            }
            Err(mpsc::error::TryRecvError::Empty) => None,
            Err(mpsc::error::TryRecvError::Disconnected) => {
                self.done = true;
                Some(TransportEvent::Closed(CloseReason::Remote))
            }
        }
    }

    fn close(&mut self) {
        // Dropping the sender ends the socket task's writer, which sends a close frame after
        // flushing everything queued before it.
        self.outbound = None;
        if !self.done {
            self.closing = true;
        }
    }

    fn send_spare_capacity(&self) -> usize {
        self.outbound.as_ref().map_or(0, mpsc::Sender::capacity)
    }
}

impl SocketEnds {
    async fn deliver(&self, ev: TransportEvent) -> bool {
        let ok = self.inbound.send(ev).await.is_ok();
        self.wake.notify_one();
        ok
    }

    /// Pumps one upgraded WebSocket until either side closes.
    pub async fn run(self, ws: WebSocket) {
        self.run_with_hook(ws, |_| {}).await;
    }

    /// Pumps one upgraded WebSocket, calling `on_first_outcome` once when the room sends its first
    /// `Welcome` or `Error` response (for join logging, with no tokens or player names exposed).
    pub async fn run_with_hook(
        mut self,
        mut ws: WebSocket,
        mut on_first_outcome: impl FnMut(&proto::ServerMsg),
    ) {
        if !self.deliver(TransportEvent::Open).await {
            return;
        }
        let mut heard = false;
        let mut logged = false;
        let mut burst_draining = false;
        let hello_deadline = tokio::time::Instant::now() + FIRST_MESSAGE_TIMEOUT;
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(hello_deadline), if !heard => {
                    close_gracefully(ws).await;
                    self.deliver(TransportEvent::Closed(CloseReason::Error("no hello".into())))
                        .await;
                    return;
                }
                m = ws.recv() => {
                    if matches!(m, Some(Ok(Message::Binary(_) | Message::Text(_)))) {
                        heard = true;
                    }
                    if !self.on_recv(m).await {
                        return;
                    }
                }
                out = self.outbound.recv() => match out {
                    Some(bytes) => {
                        if self.outbound.len() >= QUEUE / 8 {
                            burst_draining = true;
                        }
                        if !logged
                            && let Ok(msg) = proto::decode_server(&bytes)
                            && matches!(msg, proto::ServerMsg::Welcome { .. } | proto::ServerMsg::Error { .. })
                        {
                            logged = true;
                            on_first_outcome(&msg);
                        }
                        match tokio::time::timeout(
                            WRITE_TIMEOUT,
                            ws.send(Message::Binary(bytes.into())),
                        )
                        .await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(e)) => {
                                self.deliver(TransportEvent::Closed(CloseReason::Error(
                                    e.to_string(),
                                )))
                                .await;
                                return;
                            }
                            Err(_) => {
                                self.deliver(TransportEvent::Closed(CloseReason::Error(
                                    "write timeout".into(),
                                )))
                                .await;
                                return;
                            }
                        }
                        // Wake the room task once a queued replay burst drains below the low
                        // watermark so the next page streams without waiting for the timer.
                        if burst_draining && self.outbound.len() < QUEUE / 8 {
                            burst_draining = false;
                            self.wake.notify_one();
                        }
                    }
                    None => return close_gracefully(ws).await,
                },
            }
        }
    }

    /// `false` when the socket is done.
    async fn on_recv(&mut self, m: Option<Result<Message, axum::Error>>) -> bool {
        match m {
            Some(Ok(Message::Binary(b))) => self.deliver(TransportEvent::Message(b.to_vec())).await,
            // Text is not part of the protocol: hand it to the room, which refuses it as
            // malformed and closes the connection.
            Some(Ok(Message::Text(t))) => {
                self.deliver(TransportEvent::Message(t.as_str().as_bytes().to_vec()))
                    .await
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => true,
            Some(Ok(Message::Close(_))) | None => {
                self.deliver(TransportEvent::Closed(CloseReason::Remote))
                    .await;
                false
            }
            Some(Err(e)) => {
                self.deliver(TransportEvent::Closed(CloseReason::Error(e.to_string())))
                    .await;
                false
            }
        }
    }
}

/// How long to wait for the peer's close reply.
const CLOSE_LINGER: Duration = Duration::from_secs(2);

/// Sends a close frame and reads until the peer answers (bounded). Dropping a socket with
/// unread input makes the kernel reset the connection, which can discard the last messages
/// (an `Error` explaining the close) before the client reads them.
pub async fn close_gracefully(mut ws: WebSocket) {
    if !matches!(
        tokio::time::timeout(CLOSE_LINGER, ws.send(Message::Close(None))).await,
        Ok(Ok(()))
    ) {
        return;
    }
    let _ = tokio::time::timeout(CLOSE_LINGER, async {
        while let Some(Ok(_)) = ws.recv().await {}
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn room_capacity_accounts_for_pending_frames() {
        let (mut t, _s) = channel(Arc::new(Notify::new()));
        let bytes = vec![1; 64 * 1024];
        for _ in 0..8 {
            assert!(t.send(&bytes).is_ok());
        }
        assert!(t.send(&[1]).is_err());
    }
    #[test]
    fn room_capacity_many_independent_queues() {
        let mut sockets: Vec<_> = (0..96).map(|_| channel(Arc::new(Notify::new()))).collect();
        let bytes = vec![1; 64 * 1024];
        for (t, _) in &mut sockets {
            for _ in 0..12 {
                if t.send(&bytes).is_err() {
                    break;
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            let status = std::fs::read_to_string("/proc/self/status").unwrap();
            let rss: usize = status
                .lines()
                .find(|l| l.starts_with("VmRSS:"))
                .unwrap()
                .split_whitespace()
                .nth(1)
                .unwrap()
                .parse()
                .unwrap();
            eprintln!("resident KiB {rss}");
            assert!(rss < 64 * 1024);
        }
        for (t, _) in &mut sockets {
            t.close();
        }
        let (mut other, _peer) = channel(Arc::new(Notify::new()));
        assert!(other.send(&bytes).is_ok());
    }
}

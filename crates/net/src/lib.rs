//! Transports (tech §4.1): the poll-based [`Transport`] trait and its `WsNative`
//! (tokio-tungstenite), `WsWeb` (web-sys WebSocket), `RtcWeb` (WebRTC data channel) and
//! [`Loopback`] implementations, plus [`RoomHost`], which serves a `proto::RoomCore` over any
//! transports (the relay's room task, the P2P host tab, local hot-seat).
//!
//! Depends on `proto` only; never on `sim` or Bevy.
//!
//! # Status (F1)
//!
//! `Transport`, `Loopback` and `RoomHost`. WebSockets are F2, WebRTC F3.

mod loopback;
mod room_host;

pub use loopback::Loopback;
pub use room_host::RoomHost;

/// Why a transport closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// This end called [`Transport::close`].
    Local,
    /// The other end closed.
    Remote,
    /// A transport error (text for logs only).
    Error(String),
}

/// What [`Transport::poll`] yields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransportEvent {
    /// The connection is usable. Yielded once, first.
    Open,
    /// One binary frame (one `proto` message).
    Message(Vec<u8>),
    /// The connection is gone; nothing follows.
    Closed(CloseReason),
}

/// `send` on a closed transport, or one whose buffer is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendError;

/// Reliable, ordered, message-oriented; poll-based, no async in the API (tech §4.1).
pub trait Transport {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError>;
    fn poll(&mut self) -> Option<TransportEvent>;
    fn close(&mut self);
}

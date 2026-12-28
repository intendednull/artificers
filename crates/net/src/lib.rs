//! Transports (tech §4.1): the poll-based [`Transport`] trait and its `WsNative`
//! (tokio-tungstenite), `WsWeb` (web-sys WebSocket), `RtcWeb` (WebRTC data channel) and
//! [`Loopback`] implementations, plus [`RoomHost`], which serves a `proto::RoomCore` over any
//! transports (the relay's room task, the P2P host tab, local hot-seat).
//!
//! Depends on `proto` only; never on `sim` or Bevy.
//!
//! [`Session`] is the client side of the room protocol over any transport (tech §4.1).
//!
//! [`signal`] encodes the copy-paste WebRTC invite and answer codes (target-independent);
//! `RtcWeb` and `P2pHost` (wasm32) are the P2P fallback of tech §4.6.
//!
//! # Status (I2b)
//!
//! `Transport`, `Loopback`, `RoomHost`, `Session`, `WsNative` (native), `WsWeb`, `RtcWeb` and
//! `P2pHost` (wasm32). The client does not use the P2P pieces yet.

#[cfg(any(target_arch = "wasm32", test))]
mod guest_version;
#[cfg(not(target_arch = "wasm32"))]
mod http_native;
mod loopback;
#[cfg(target_arch = "wasm32")]
mod p2p_host;
pub mod party;
pub mod replay;
mod room_host;
#[cfg(target_arch = "wasm32")]
mod rtc_web;
pub mod session;
pub mod signal;
pub mod testkit;
#[cfg(not(target_arch = "wasm32"))]
mod ws_native;
#[cfg(target_arch = "wasm32")]
mod ws_web;

#[cfg(not(target_arch = "wasm32"))]
pub use http_native::http_post;
pub use loopback::Loopback;
#[cfg(target_arch = "wasm32")]
pub use p2p_host::{HostError, HostEvent, MAX_PENDING, P2pHost};
pub use party::{
    DEFAULT_HIDDEN_IDLE_MS, PartyCredentials, PartyEvent, PartyFailure, PartyHost, PartyHostEvent,
    PartySession, PartySessionConfig, PartySessionState,
};
pub use room_host::RoomHost;
#[cfg(target_arch = "wasm32")]
pub use rtc_web::{PUBLIC_STUN, RtcConfig, RtcWeb};
pub use session::{
    Badge, BlobStore, Failure, MatchFactory, NotConnected, P2P_LEAVE_GRACE_MS, Session,
    SessionConfig, SessionEvent, SessionState, TransportKind,
};
#[cfg(not(target_arch = "wasm32"))]
pub use ws_native::{CONNECT_TIMEOUT, WsNative, ws_config};
#[cfg(target_arch = "wasm32")]
pub use ws_web::WsWeb;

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
    /// Opaque group while this transport is open. Unknown peers count individually.
    fn origin(&self) -> Option<usize> {
        None
    }
    /// Shared allowance for bulk traffic, separate from local progress.
    fn shared_spare_bytes(&self) -> usize {
        usize::MAX
    }
    /// Free bytes on this socket.
    fn send_spare_bytes(&self) -> usize {
        usize::MAX
    }
    /// Free frames on this socket.
    fn send_spare_capacity(&self) -> usize {
        usize::MAX
    }
}

/// Mixed transports behind one `RoomHost` (the P2P host serves `RtcWeb` guests and its own
/// `Loopback` seat).
impl<T: Transport + ?Sized> Transport for Box<T> {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        (**self).send(bytes)
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        (**self).poll()
    }
    fn close(&mut self) {
        (**self).close();
    }
    fn origin(&self) -> Option<usize> {
        (**self).origin()
    }
    fn shared_spare_bytes(&self) -> usize {
        (**self).shared_spare_bytes()
    }
    fn send_spare_bytes(&self) -> usize {
        (**self).send_spare_bytes()
    }
    fn send_spare_capacity(&self) -> usize {
        (**self).send_spare_capacity()
    }
}

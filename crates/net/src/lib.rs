//! Transports (tech §4.1): the poll-based `Transport` trait and its `WsNative` (tokio-tungstenite),
//! `WsWeb` (web-sys WebSocket), `RtcWeb` (WebRTC data channel) and `Loopback` implementations.
//!
//! Depends on `proto` only; never on `sim` or Bevy.
//!
//! # Status (U0)
//!
//! Empty. Track F (F1 `Loopback`, F2 WebSockets, F3 WebRTC) fills it.

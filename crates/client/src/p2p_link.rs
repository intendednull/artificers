//! Browser WebRTC P2P runtime (Integration 2b-2, tech §4.6):
//!
//! - [`HostHandle`]: owns `Rc<RefCell<net::P2pHost>>`, pumps it from both Bevy's frame loop and a
//!   50 ms `setInterval` timer (so a hidden host tab does not stall guests), and registers a
//!   `pagehide` listener that calls [`net::P2pHost::shutdown`] so guests see `HostLeft` at once
//!   instead of waiting 10 s.
//! - [`GuestHandshake`]: holds a guest's pending [`net::RtcWeb`] from `GenerateAnswer` until its
//!   data channel opens (`is_open()`), enforcing the 3 s STUN gathering cap (`finish_gathering()`).
//!   The guest's [`net::Session`] is created only after `is_open()` so a slow copy-paste cannot
//!   trip the session's 8 s no-`Welcome` timeout.
//! - [`crypto_entropy`]: `crypto.getRandomValues` for `P2pHost` tokens and match seeds.
//! - [`invite_link`] / [`url_p2p_invite`]: `{origin}/#p2p={code}` fragment links and auto-fill.

/// Room code for P2P hosted rooms (same `[A-Z0-9]` code as the D1 stub; `badge.lobby.room_code`
/// displays `P2P HOST` on the host and `P2P GUEST` on guests).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub const P2P_ROOM: &str = "P2PH05";

/// Cap ICE gathering when STUN is configured so a dead or unreachable STUN server cannot hold an
/// invite or answer code back (handoff i2b §Phase 2).
#[cfg(target_arch = "wasm32")]
const GATHER_TIMEOUT_MS: u64 = 3_000;

/// Background timer cadence for pumping `P2pHost` + host `Session` while the tab is hidden
/// (`requestAnimationFrame` pauses in hidden tabs).
#[cfg(target_arch = "wasm32")]
const HOST_PUMP_INTERVAL_MS: i32 = 50;

/// Bound buffered `HostEvent`s between frames.
#[cfg(target_arch = "wasm32")]
const MAX_HOST_EVENTS: usize = 64;

/// Extracts the `p2p=<value>` parameter from a URL fragment (`#p2p=...`) or query (`?p2p=...`).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn extract_p2p_param(s: &str) -> Option<String> {
    extract_url_param(s, "p2p")
}

/// Extracts the `room=<CODE>` parameter from a URL query (`?room=...`) or fragment (`#room=...`)
/// for 1-tap relay room deep-links (mobile spec §2.3).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn extract_room_param(s: &str) -> Option<String> {
    let raw = extract_url_param(s, "room")?;
    let code: String = raw
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .take(16)
        .collect();
    (!code.is_empty()).then_some(code)
}

#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
fn extract_url_param(s: &str, key: &str) -> Option<String> {
    let body = s.trim_start_matches(['#', '?']);
    for kv in body.split('&') {
        if let Some((k, v)) = kv.split_once('=')
            && k == key
        {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_owned());
            }
        }
    }
    None
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::rc::Rc;

    use net::{
        HostError, HostEvent, Loopback, P2pHost, RtcConfig, RtcWeb, Transport, TransportEvent,
    };
    use proto::RoomCode;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};

    use crate::relay_link::AnyTransport;

    use super::{
        GATHER_TIMEOUT_MS, HOST_PUMP_INTERVAL_MS, MAX_HOST_EVENTS, extract_p2p_param,
        extract_room_param,
    };

    /// Cryptographic entropy from `window.crypto.getRandomValues` (tech §4.3, handoff i2b).
    pub fn crypto_entropy() -> Box<dyn FnMut() -> [u8; 16]> {
        Box::new(|| {
            let mut buf = [0u8; 16];
            let ok = web_sys::window()
                .and_then(|w| w.crypto().ok())
                .and_then(|c| c.get_random_values_with_u8_array(&mut buf).ok())
                .is_some();
            if !ok {
                for b in &mut buf {
                    *b = (js_sys::Math::random() * 256.0) as u8;
                }
            }
            buf
        })
    }

    /// Formats an invite code as `{origin}/#p2p={code}` (fragment: never sent to a server).
    pub fn invite_link(code: &str) -> String {
        match web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .filter(|o| !o.is_empty() && o != "null")
        {
            Some(origin) => format!("{origin}/#p2p={code}"),
            None => code.to_owned(),
        }
    }

    /// Formats a relay room deep-link as `{origin}/?room={code}` (mobile spec §2.3).
    pub fn room_link(code: &str) -> String {
        match web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .filter(|o| !o.is_empty() && o != "null")
        {
            Some(origin) => format!("{origin}/?room={code}"),
            None => format!("?room={code}"),
        }
    }

    /// Reads an invite code from `#p2p=...` or `?p2p=...` on the current page URL, if present.
    pub fn url_p2p_invite() -> Option<String> {
        let loc = web_sys::window()?.location();
        if let Ok(hash) = loc.hash()
            && let Some(v) = extract_p2p_param(&hash)
        {
            return Some(v);
        }
        if let Ok(search) = loc.search()
            && let Some(v) = extract_p2p_param(&search)
        {
            return Some(v);
        }
        None
    }

    /// Reads a relay room code from `?room=...` or `#room=...` on the current page URL, if present.
    pub fn url_room_code() -> Option<String> {
        let loc = web_sys::window()?.location();
        if let Ok(search) = loc.search()
            && let Some(v) = extract_room_param(&search)
        {
            return Some(v);
        }
        if let Ok(hash) = loc.hash()
            && let Some(v) = extract_room_param(&hash)
        {
            return Some(v);
        }
        None
    }

    /// Live P2P host runtime: `Rc<RefCell<P2pHost>>` shared with `pagehide` and a 50 ms
    /// `setInterval` pump closure. Cleans up timer and listener on drop.
    pub struct HostHandle {
        host: Rc<RefCell<P2pHost>>,
        events: Rc<RefCell<Vec<HostEvent>>>,
        gather_deadline: Option<u64>,
        interval_id: Option<i32>,
        _interval_cb: Option<Closure<dyn FnMut()>>,
        pagehide_cb: Option<Closure<dyn FnMut(JsValue)>>,
        shut_down: bool,
    }

    impl HostHandle {
        pub fn new(room: &str, pump_fn: impl FnMut() + 'static) -> (HostHandle, Loopback) {
            let (p2p_host, mine) =
                P2pHost::new(RoomCode(room.into()), RtcConfig::public(), crypto_entropy());
            let host = Rc::new(RefCell::new(p2p_host));
            let events = Rc::new(RefCell::new(Vec::new()));

            let mut interval_id = None;
            let mut interval_cb = None;
            let mut pagehide_cb = None;

            if let Some(win) = web_sys::window() {
                let weak = Rc::downgrade(&host);
                let on_hide = Closure::<dyn FnMut(JsValue)>::new(move |_: JsValue| {
                    if let Some(h) = weak.upgrade()
                        && let Ok(mut h) = h.try_borrow_mut()
                    {
                        h.shutdown();
                    }
                });
                if win
                    .add_event_listener_with_callback("pagehide", on_hide.as_ref().unchecked_ref())
                    .is_ok()
                {
                    pagehide_cb = Some(on_hide);
                }

                let on_tick = Closure::<dyn FnMut()>::new(pump_fn);
                if let Ok(id) = win.set_interval_with_callback_and_timeout_and_arguments_0(
                    on_tick.as_ref().unchecked_ref(),
                    HOST_PUMP_INTERVAL_MS,
                ) {
                    interval_id = Some(id);
                    interval_cb = Some(on_tick);
                }
            }

            (
                HostHandle {
                    host,
                    events,
                    gather_deadline: None,
                    interval_id,
                    _interval_cb: interval_cb,
                    pagehide_cb,
                    shut_down: false,
                },
                mine,
            )
        }

        pub fn invite(&mut self, now: u64) -> Result<u16, HostError> {
            let id = self.host.borrow_mut().invite()?;
            self.gather_deadline = Some(now.saturating_add(GATHER_TIMEOUT_MS));
            Ok(id)
        }

        pub fn accept(&mut self, answer: &str) -> Result<u16, HostError> {
            self.host.borrow_mut().accept(answer)
        }

        pub fn pump(&mut self, now: u64) {
            if let Ok(mut h) = self.host.try_borrow_mut() {
                if self.gather_deadline.is_some_and(|d| now >= d) {
                    self.gather_deadline = None;
                    h.finish_gathering();
                }
                let evs = h.pump(now);
                if !evs.is_empty()
                    && let Ok(mut q) = self.events.try_borrow_mut()
                {
                    for e in evs {
                        if q.len() < MAX_HOST_EVENTS {
                            q.push(e);
                        }
                    }
                }
            }
        }

        pub fn drain_events(&self) -> Vec<HostEvent> {
            self.events
                .try_borrow_mut()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default()
        }

        pub fn shutdown(&mut self) {
            if self.shut_down {
                return;
            }
            self.shut_down = true;
            if let Ok(mut h) = self.host.try_borrow_mut() {
                h.shutdown();
            }
        }
    }

    impl Drop for HostHandle {
        fn drop(&mut self) {
            self.shutdown();
            if let Some(win) = web_sys::window() {
                if let Some(id) = self.interval_id.take() {
                    win.clear_interval_with_handle(id);
                }
                if let Some(cb) = self.pagehide_cb.take() {
                    let _ = win.remove_event_listener_with_callback(
                        "pagehide",
                        cb.as_ref().unchecked_ref(),
                    );
                }
            }
        }
    }

    /// Result of polling a guest's pending [`RtcWeb`] handshake.
    pub enum GuestPoll {
        Pending,
        Answer(String),
        Open,
        Failed(String),
    }

    /// A guest's WebRTC link between `GenerateAnswer` and `is_open()`.
    pub struct GuestHandshake {
        link: RtcWeb,
        room: String,
        name: String,
        answer_sent: bool,
        gather_deadline: u64,
    }

    impl GuestHandshake {
        pub fn start(
            invite: &str,
            name: &str,
            now: u64,
        ) -> Result<GuestHandshake, net::signal::CodeError> {
            let (link, room) = RtcWeb::answer(&RtcConfig::public(), invite)?;
            Ok(GuestHandshake {
                link,
                room,
                name: name.to_owned(),
                answer_sent: false,
                gather_deadline: now.saturating_add(GATHER_TIMEOUT_MS),
            })
        }

        pub fn waiting_for_code(&self) -> bool {
            !self.answer_sent
        }

        pub fn poll(&mut self, now: u64) -> GuestPoll {
            if !self.answer_sent {
                if now >= self.gather_deadline {
                    self.link.finish_gathering();
                }
                if let Some(res) = self.link.local_code() {
                    return match res {
                        Ok(code) => {
                            self.answer_sent = true;
                            GuestPoll::Answer(code)
                        }
                        Err(e) => GuestPoll::Failed(format!("{e:?}")),
                    };
                }
            }
            // Check `is_open()` BEFORE `poll()` so we never consume `TransportEvent::Open`
            // before handing the link to `net::Session`.
            if self.link.is_open() {
                return GuestPoll::Open;
            }
            while let Some(ev) = self.link.poll() {
                if let TransportEvent::Closed(why) = ev {
                    return GuestPoll::Failed(format!("{why:?}"));
                }
            }
            GuestPoll::Pending
        }

        pub fn into_open(self) -> (AnyTransport, String, String) {
            (AnyTransport(Box::new(self.link)), self.room, self.name)
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::{
    GuestHandshake, GuestPoll, HostHandle, crypto_entropy, invite_link, room_link, url_p2p_invite,
    url_room_code,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_p2p_invite_from_hash_or_query() {
        assert_eq!(
            extract_p2p_param("#p2p=arp1-invite-abc123").as_deref(),
            Some("arp1-invite-abc123")
        );
        assert_eq!(
            extract_p2p_param("?foo=1&p2p=arp1-invite-xyz&bar=2").as_deref(),
            Some("arp1-invite-xyz")
        );
        assert_eq!(extract_p2p_param("#other=1"), None);
        assert_eq!(extract_p2p_param("#p2p="), None);
        assert_eq!(extract_p2p_param(""), None);
    }

    #[test]
    fn extracts_room_code_from_query_or_hash() {
        assert_eq!(
            extract_room_param("?room=TEST99&layout=compact_touch").as_deref(),
            Some("TEST99")
        );
        assert_eq!(
            extract_room_param("#room=abc234").as_deref(),
            Some("ABC234")
        );
        assert_eq!(extract_room_param("?room="), None);
        assert_eq!(extract_room_param("?p2p=arp1-invite-1"), None);
    }
}

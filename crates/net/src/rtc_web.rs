//! [`RtcWeb`]: a [`Transport`] over one reliable, ordered WebRTC data channel (tech §4.6),
//! with copy-paste signaling through [`crate::signal`] codes.
//!
//! Both ends create the same pre-negotiated channel (`negotiated: true, id: 0`), so there is no
//! `ondatachannel` step. ICE is gathered completely before a code is offered (non-trickle).
//!
//! ```text
//! host:  RtcWeb::offer(cfg, id, room)  → poll local_code() → invite text ─┐
//! guest: RtcWeb::answer(cfg, invite)   → poll local_code() → answer text ─┤
//! host:  rtc.accept(answer)                                               │
//! both:  Transport::poll() yields Open, then Messages                    ◄┘
//! ```
//!
//! The browser reports through callbacks; they only record into shared state, which the
//! poll-based API reads (single-threaded, `Rc<RefCell<…>>`, like `WsWeb`).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use js_sys::{Array, ArrayBuffer, Promise, Uint8Array};
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen::closure::Closure;
use web_sys::{
    MessageEvent, RtcConfiguration, RtcDataChannel, RtcDataChannelInit, RtcDataChannelState,
    RtcDataChannelType, RtcIceGatheringState, RtcIceServer, RtcPeerConnection,
    RtcPeerConnectionState, RtcSdpType, RtcSessionDescriptionInit,
};

use crate::signal::{CodeError, SdpCore, Signal, SignalKind};
use crate::{CloseReason, SendError, Transport, TransportEvent};

/// Bytes the channel may buffer for sending before `send` fails.
const MAX_BUFFERED: u32 = 4 << 20;

/// A public STUN server, for players on different networks (tech §4.6, O3). Not the default:
/// LAN and localhost need none, and a STUN query tells a third party the player's address.
pub const PUBLIC_STUN: &str = "stun:stun.l.google.com:19302";

/// ICE configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RtcConfig {
    /// STUN server URLs (`stun:host:port`). Empty: host candidates only (same LAN / machine).
    /// [`PUBLIC_STUN`] is the documented public option. There is no TURN (tech §4.6).
    pub stun: Vec<String>,
}

impl RtcConfig {
    /// The public-STUN configuration for internet play.
    pub fn public() -> RtcConfig {
        RtcConfig {
            stun: vec![PUBLIC_STUN.into()],
        }
    }
}

struct State {
    events: VecDeque<TransportEvent>,
    done: bool,
    kind: SignalKind,
    id: u16,
    room: String,
    /// `setLocalDescription` resolved.
    local_set: bool,
    /// The finished code (or why there is none).
    code: Option<Result<String, CodeError>>,
}

impl State {
    fn closed(&mut self, why: CloseReason) {
        if !self.done {
            self.done = true;
            self.events.push_back(TransportEvent::Closed(why));
        }
        if self.code.is_none() {
            self.code = Some(Err(CodeError::Sdp(
                "connection failed before the code was ready",
            )));
        }
    }
}

type Callback = Closure<dyn FnMut(JsValue)>;

struct Inner {
    pc: RtcPeerConnection,
    dc: RtcDataChannel,
    st: RefCell<State>,
    /// Callbacks the browser may still call. Cleared on detach (breaks the `Rc` cycle).
    keep: RefCell<Vec<Callback>>,
}

/// One WebRTC peer link. Host side: [`RtcWeb::offer`] then [`RtcWeb::accept`]; guest side:
/// [`RtcWeb::answer`].
pub struct RtcWeb {
    inner: Option<Rc<Inner>>,
    /// Kept when construction failed, so `poll` still reports why.
    failed: Option<TransportEvent>,
}

impl RtcWeb {
    /// Host: starts an offer for invite `id` of `room`. Poll [`RtcWeb::local_code`] for the
    /// invite text.
    pub fn offer(cfg: &RtcConfig, id: u16, room: &str) -> RtcWeb {
        let rtc = match RtcWeb::new(cfg, SignalKind::Invite, id, room) {
            Ok(r) => r,
            Err(e) => return RtcWeb::failed(e),
        };
        if let Some(inner) = &rtc.inner {
            let p = inner.pc.create_offer();
            on_promise(inner, p, set_local);
        }
        rtc
    }

    /// Guest: answers an invite. `Err` when the invite text is not a valid invite
    /// (`err.p2p.invalid_invite`). On success also returns the room code the `Hello` must name.
    pub fn answer(cfg: &RtcConfig, invite: &str) -> Result<(RtcWeb, String), CodeError> {
        let sig = Signal::decode(invite, SignalKind::Invite)?;
        let rtc = match RtcWeb::new(cfg, SignalKind::Answer, sig.id, "") {
            Ok(r) => r,
            Err(e) => return Ok((RtcWeb::failed(e), sig.room)),
        };
        if let Some(inner) = &rtc.inner {
            let p = set_remote(inner, RtcSdpType::Offer, &sig);
            on_promise(inner, p, |inner, _| {
                let p = inner.pc.create_answer();
                on_promise(inner, p, set_local);
            });
        }
        Ok((rtc, sig.room))
    }

    /// Host: completes the handshake with the guest's answer. `Err` when the text is not an
    /// answer to this invite (`err.p2p.invalid_answer`); ICE failure arrives later as
    /// `Closed(Error)` before any `Open` (`err.p2p.ice_failed`).
    pub fn accept(&mut self, answer: &str) -> Result<(), CodeError> {
        let sig = Signal::decode(answer, SignalKind::Answer)?;
        let Some(inner) = &self.inner else {
            return Err(CodeError::Sdp("connection closed"));
        };
        {
            let st = inner.st.borrow();
            if st.kind != SignalKind::Invite || sig.id != st.id {
                return Err(CodeError::Malformed);
            }
        }
        let p = set_remote(inner, RtcSdpType::Answer, &sig);
        on_promise(inner, p, |_, _| {});
        Ok(())
    }

    /// The invite or answer text once ICE gathering is complete; `Some(Err)` if it cannot be
    /// made.
    pub fn local_code(&self) -> Option<Result<String, CodeError>> {
        match &self.inner {
            Some(inner) => inner.st.borrow().code.clone(),
            None => Some(Err(CodeError::Sdp("connection failed"))),
        }
    }

    /// Makes the code now from the candidates gathered so far (a STUN server that never answers
    /// would otherwise hold gathering open). Call after a timeout; no-op once a code exists.
    pub fn finish_gathering(&mut self) {
        if let Some(inner) = &self.inner {
            make_code(inner, true);
        }
    }

    /// The data channel is open (does not consume `Open`). A guest creates its `Session` only
    /// now: the copy-paste handshake can take longer than the session's no-`Welcome` timeout.
    pub fn is_open(&self) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|i| i.dc.ready_state() == RtcDataChannelState::Open)
    }

    /// The invite number this link belongs to.
    pub fn invite_id(&self) -> Option<u16> {
        self.inner.as_ref().map(|i| i.st.borrow().id)
    }

    fn failed(why: String) -> RtcWeb {
        RtcWeb {
            inner: None,
            failed: Some(TransportEvent::Closed(CloseReason::Error(why))),
        }
    }

    fn new(cfg: &RtcConfig, kind: SignalKind, id: u16, room: &str) -> Result<RtcWeb, String> {
        let conf = RtcConfiguration::new();
        if !cfg.stun.is_empty() {
            let servers = Array::new();
            for url in &cfg.stun {
                let s = RtcIceServer::new();
                s.set_urls_str(url);
                servers.push(&s);
            }
            conf.set_ice_servers(&servers);
        }
        let pc = RtcPeerConnection::new_with_configuration(&conf).map_err(|e| format!("{e:?}"))?;
        let init = RtcDataChannelInit::new();
        init.set_negotiated(true);
        init.set_id(0);
        init.set_ordered(true);
        let dc = pc.create_data_channel_with_data_channel_dict("brimstroke", &init);
        dc.set_binary_type(RtcDataChannelType::Arraybuffer);
        let inner = Rc::new(Inner {
            pc,
            dc,
            st: RefCell::new(State {
                events: VecDeque::new(),
                done: false,
                kind,
                id,
                room: room.into(),
                local_set: false,
                code: None,
            }),
            keep: RefCell::new(Vec::new()),
        });
        let weak = Rc::downgrade(&inner);
        let cb = |f: fn(&Rc<Inner>, JsValue)| {
            let w = weak.clone();
            Closure::<dyn FnMut(JsValue)>::new(move |ev: JsValue| {
                if let Some(inner) = w.upgrade() {
                    f(&inner, ev);
                }
            })
        };
        let on_open = cb(|i, _| {
            let mut st = i.st.borrow_mut();
            if !st.done {
                st.events.push_back(TransportEvent::Open);
            }
        });
        let on_message = cb(|i, ev| {
            let Ok(ev) = ev.dyn_into::<MessageEvent>() else {
                return;
            };
            let mut st = i.st.borrow_mut();
            if st.done {
                return;
            }
            match ev.data().dyn_into::<ArrayBuffer>() {
                Ok(buf) => {
                    let bytes = Uint8Array::new(&buf).to_vec();
                    st.events.push_back(TransportEvent::Message(bytes));
                }
                Err(_) => st.closed(CloseReason::Error("text message".into())),
            }
        });
        let on_close = cb(|i, _| i.st.borrow_mut().closed(CloseReason::Remote));
        let on_error = cb(|i, _| {
            i.st.borrow_mut()
                .closed(CloseReason::Error("data channel error".into()))
        });
        let on_state = cb(|i, _| match i.pc.connection_state() {
            RtcPeerConnectionState::Failed => {
                i.st.borrow_mut()
                    .closed(CloseReason::Error("ice failed".into()))
            }
            RtcPeerConnectionState::Closed => i.st.borrow_mut().closed(CloseReason::Remote),
            _ => {}
        });
        let on_gather = cb(|i, _| make_code(i, false));
        inner.dc.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        inner
            .dc
            .set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        inner
            .dc
            .set_onclose(Some(on_close.as_ref().unchecked_ref()));
        inner
            .dc
            .set_onerror(Some(on_error.as_ref().unchecked_ref()));
        inner
            .pc
            .set_onconnectionstatechange(Some(on_state.as_ref().unchecked_ref()));
        inner
            .pc
            .set_onicegatheringstatechange(Some(on_gather.as_ref().unchecked_ref()));
        inner
            .keep
            .borrow_mut()
            .extend([on_open, on_message, on_close, on_error, on_state, on_gather]);
        Ok(RtcWeb {
            inner: Some(inner),
            failed: None,
        })
    }

    fn detach(&mut self) {
        if let Some(inner) = self.inner.take() {
            inner.dc.set_onopen(None);
            inner.dc.set_onmessage(None);
            inner.dc.set_onclose(None);
            inner.dc.set_onerror(None);
            inner.pc.set_onconnectionstatechange(None);
            inner.pc.set_onicegatheringstatechange(None);
            inner.dc.close();
            inner.pc.close();
            // Pending promise callbacks hold only a `Weak`; dropping them is safe because no
            // callback runs while Rust code does (single-threaded event loop).
            inner.keep.borrow_mut().clear();
        }
    }
}

/// Runs `ok` when `p` resolves; a rejection closes the link. Both closures are kept alive in
/// `inner.keep` and hold only a `Weak`.
fn on_promise(inner: &Rc<Inner>, p: Promise, ok: impl FnOnce(&Rc<Inner>, JsValue) + 'static) {
    let w = Rc::downgrade(inner);
    let mut ok = Some(ok);
    let resolve = Closure::<dyn FnMut(JsValue)>::new(move |v: JsValue| {
        if let (Some(inner), Some(f)) = (w.upgrade(), ok.take()) {
            f(&inner, v);
        }
    });
    let w = Rc::downgrade(inner);
    let reject = Closure::<dyn FnMut(JsValue)>::new(move |e: JsValue| {
        if let Some(inner) = w.upgrade() {
            let why = e
                .dyn_ref::<js_sys::Error>()
                .map(|e| String::from(e.message()))
                .unwrap_or_else(|| format!("{e:?}"));
            inner.st.borrow_mut().closed(CloseReason::Error(why));
        }
    });
    let _ = p.then2(&resolve, &reject);
    inner.keep.borrow_mut().extend([resolve, reject]);
}

fn set_local(inner: &Rc<Inner>, desc: JsValue) {
    let p = inner
        .pc
        .set_local_description(desc.unchecked_ref::<RtcSessionDescriptionInit>());
    on_promise(inner, p, |inner, _| {
        inner.st.borrow_mut().local_set = true;
        // Gathering may already be complete (no interfaces to wait on).
        make_code(inner, false);
    });
}

fn set_remote(inner: &Rc<Inner>, ty: RtcSdpType, sig: &Signal) -> Promise {
    let desc = RtcSessionDescriptionInit::new(ty);
    desc.set_sdp(&sig.sdp.to_sdp(u64::from(sig.id) + 1));
    inner.pc.set_remote_description(&desc)
}

/// Builds the code from the local description once gathering is complete (or `force`).
fn make_code(inner: &Rc<Inner>, force: bool) {
    let mut st = inner.st.borrow_mut();
    if st.code.is_some() || !st.local_set {
        return;
    }
    if !force && inner.pc.ice_gathering_state() != RtcIceGatheringState::Complete {
        return;
    }
    let Some(desc) = inner.pc.local_description() else {
        return;
    };
    let code = SdpCore::from_sdp(&desc.sdp()).map(|sdp| {
        Signal {
            kind: st.kind,
            id: st.id,
            room: st.room.clone(),
            sdp,
        }
        .encode()
    });
    st.code = Some(code);
}

impl Transport for RtcWeb {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        let Some(inner) = &self.inner else {
            return Err(SendError);
        };
        if inner.st.borrow().done
            || inner.dc.ready_state() != RtcDataChannelState::Open
            || inner.dc.buffered_amount() > MAX_BUFFERED
        {
            return Err(SendError);
        }
        inner.dc.send_with_u8_array(bytes).map_err(|_| SendError)
    }

    fn poll(&mut self) -> Option<TransportEvent> {
        if let Some(ev) = self.failed.take() {
            return Some(ev);
        }
        let ev = self.inner.as_ref()?.st.borrow_mut().events.pop_front();
        if let Some(TransportEvent::Closed(_)) = ev {
            self.detach();
        }
        ev
    }

    fn close(&mut self) {
        let Some(inner) = &self.inner else { return };
        {
            let mut st = inner.st.borrow_mut();
            if !st.done {
                st.events.clear();
                st.closed(CloseReason::Local);
            }
        }
        // The queued `Closed(Local)` is still yielded by the next `poll`, which detaches.
        inner.dc.close();
        inner.pc.close();
    }
}

impl Drop for RtcWeb {
    fn drop(&mut self) {
        self.detach();
    }
}

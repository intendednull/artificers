//! [`WsWeb`]: the browser WebSocket transport (tech §4.1), over `web-sys`.
//!
//! The browser delivers events through callbacks; they push into a queue shared with the
//! transport (single-threaded, `Rc<RefCell<…>>`) and [`Transport::poll`] pops it.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use js_sys::{ArrayBuffer, Uint8Array};
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen::closure::Closure;
use web_sys::{BinaryType, CloseEvent, MessageEvent, WebSocket};

use crate::{CloseReason, SendError, Transport, TransportEvent};

/// Bytes the browser may buffer for sending before `send` fails (a stalled socket must not grow
/// memory forever).
const MAX_BUFFERED: u32 = 4 << 20;

#[derive(Default)]
struct Shared {
    events: VecDeque<TransportEvent>,
    done: bool,
}

impl Shared {
    fn closed(&mut self, why: CloseReason) {
        if !self.done {
            self.done = true;
            self.events.push_back(TransportEvent::Closed(why));
        }
    }
}

/// A browser WebSocket. Create with [`WsWeb::connect`].
pub struct WsWeb {
    ws: Option<WebSocket>,
    shared: Rc<RefCell<Shared>>,
    // Kept alive as long as the socket may call them.
    _cbs: Vec<Closure<dyn FnMut(JsValue)>>,
}

impl WsWeb {
    /// Starts connecting to `url` (`ws://` or `wss://`). Errors surface as `Closed(Error)`.
    pub fn connect(url: &str) -> WsWeb {
        let shared = Rc::new(RefCell::new(Shared::default()));
        let ws = match WebSocket::new(url) {
            Ok(ws) => ws,
            Err(e) => {
                shared
                    .borrow_mut()
                    .closed(CloseReason::Error(format!("{e:?}")));
                return WsWeb {
                    ws: None,
                    shared,
                    _cbs: Vec::new(),
                };
            }
        };
        ws.set_binary_type(BinaryType::Arraybuffer);
        let on_open = {
            let s = Rc::clone(&shared);
            Closure::<dyn FnMut(JsValue)>::new(move |_| {
                s.borrow_mut().events.push_back(TransportEvent::Open);
            })
        };
        let on_message = {
            let s = Rc::clone(&shared);
            Closure::<dyn FnMut(JsValue)>::new(move |ev: JsValue| {
                let Ok(ev) = ev.dyn_into::<MessageEvent>() else {
                    return;
                };
                let mut s = s.borrow_mut();
                if s.done {
                    return;
                }
                match ev.data().dyn_into::<ArrayBuffer>() {
                    Ok(buf) => {
                        let bytes = Uint8Array::new(&buf).to_vec();
                        s.events.push_back(TransportEvent::Message(bytes));
                    }
                    // Text frames are not part of the protocol.
                    Err(_) => s.closed(CloseReason::Error("text frame".into())),
                }
            })
        };
        let on_close = {
            let s = Rc::clone(&shared);
            Closure::<dyn FnMut(JsValue)>::new(move |ev: JsValue| {
                let why = match ev.dyn_into::<CloseEvent>() {
                    Ok(c) if c.was_clean() => CloseReason::Remote,
                    Ok(c) => CloseReason::Error(format!("close code {}", c.code())),
                    Err(_) => CloseReason::Remote,
                };
                s.borrow_mut().closed(why);
            })
        };
        let on_error = {
            let s = Rc::clone(&shared);
            Closure::<dyn FnMut(JsValue)>::new(move |_| {
                s.borrow_mut()
                    .closed(CloseReason::Error("websocket error".into()));
            })
        };
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        ws.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        WsWeb {
            ws: Some(ws),
            shared,
            _cbs: vec![on_open, on_message, on_close, on_error],
        }
    }

    fn detach(&mut self) {
        if let Some(ws) = self.ws.take() {
            ws.set_onopen(None);
            ws.set_onmessage(None);
            ws.set_onclose(None);
            ws.set_onerror(None);
            let _ = ws.close();
        }
    }
}

impl Transport for WsWeb {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        let Some(ws) = &self.ws else {
            return Err(SendError);
        };
        if self.shared.borrow().done
            || ws.ready_state() != WebSocket::OPEN
            || ws.buffered_amount() > MAX_BUFFERED
        {
            return Err(SendError);
        }
        ws.send_with_u8_array(bytes).map_err(|_| SendError)
    }

    fn poll(&mut self) -> Option<TransportEvent> {
        let ev = self.shared.borrow_mut().events.pop_front();
        if let Some(TransportEvent::Closed(_)) = ev {
            self.detach();
        }
        ev
    }

    fn close(&mut self) {
        self.detach();
        let mut s = self.shared.borrow_mut();
        if !s.done {
            s.events.clear();
            s.closed(CloseReason::Local);
        }
    }
}

impl Drop for WsWeb {
    fn drop(&mut self) {
        self.detach();
    }
}

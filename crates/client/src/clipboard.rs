//! Real browser clipboard integration (`navigator.clipboard` + DOM `paste` events).
//!
//! - On wasm32:
//!   - [`write_text`] calls `navigator.clipboard.writeText(text)` and catches rejections cleanly
//!     (zero console errors), queuing [`ClipboardReply::Failed`] so the UI gives honest feedback.
//!   - [`read_text_into`] calls `navigator.clipboard.readText()` (triggered by clicking a visible
//!     Paste button) and queues [`ClipboardReply::Replace`] or [`ClipboardReply::Failed`].
//!   - [`install_listeners`] attaches a DOM `paste` listener (for real Ctrl/Cmd+V and browser menu
//!     Paste, using `ClipboardEvent.clipboardData` with no permission prompt) and a capture-phase
//!     `keydown` listener that stops propagation to winit on Ctrl/Cmd+V while a text input has focus
//!     so winit's `preventDefault()` never suppresses the native `paste` event. If an environment
//!     dispatches synthetic `Ctrl+V` keydown without firing a native `paste` event, a 0 ms fallback
//!     reads `navigator.clipboard.readText()`.
//! - On native: all functions are no-ops.

use ui::QaId;

/// Asynchronous clipboard results delivered to the UI core on the next frame.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub enum ClipboardReply {
    /// Replace the value of `id` (from a Paste button).
    Replace { id: QaId, text: String },
    /// Insert into the currently focused text input (from browser `paste` / Ctrl+V).
    InsertFocused { text: String },
    /// Clipboard write or read failed (permission denied, insecure context, or empty clipboard).
    Failed,
}

/// Strips CR/LF newlines from pasted text for single-line inputs.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn sanitise_single_line(text: &str) -> String {
    text.chars().filter(|&c| c != '\r' && c != '\n').collect()
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;

    use ui::QaId;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};

    use super::{ClipboardReply, sanitise_single_line};

    thread_local! {
        static REPLIES: RefCell<Vec<ClipboardReply>> = const { RefCell::new(Vec::new()) };
        static LAST_NATIVE_PASTE_MS: RefCell<f64> = const { RefCell::new(-1.0) };
        static LISTENERS_INSTALLED: RefCell<bool> = const { RefCell::new(false) };
    }

    fn push_reply(reply: ClipboardReply) {
        REPLIES.with(|q| {
            let mut q = q.borrow_mut();
            if q.len() < 32 {
                q.push(reply);
            }
        });
    }

    fn now_ms() -> f64 {
        web_sys::window()
            .and_then(|w| w.performance())
            .map_or(0.0, |p| p.now())
    }

    /// Returns `navigator.clipboard` only when defined and non-null (absent in insecure contexts).
    fn clipboard() -> Option<web_sys::Clipboard> {
        let nav = web_sys::window()?.navigator();
        let clip = nav.clipboard();
        let val: &JsValue = clip.as_ref();
        if val.is_undefined() || val.is_null() {
            None
        } else {
            Some(clip)
        }
    }

    fn on_promise(
        promise: js_sys::Promise,
        ok: impl FnOnce(JsValue) + 'static,
        err: impl FnOnce(JsValue) + 'static,
    ) {
        let on_ok = Closure::once(ok);
        let on_err = Closure::once(err);
        let _ = promise.then2(&on_ok, &on_err);
        on_ok.forget();
        on_err.forget();
    }

    pub fn write_text(text: &str) {
        let Some(clip) = clipboard() else {
            push_reply(ClipboardReply::Failed);
            return;
        };
        on_promise(
            clip.write_text(text),
            |_| {},
            |_| push_reply(ClipboardReply::Failed),
        );
    }

    pub fn read_text_into(id: QaId) {
        let Some(clip) = clipboard() else {
            push_reply(ClipboardReply::Failed);
            return;
        };
        on_promise(
            clip.read_text(),
            move |val| {
                let text = val
                    .as_string()
                    .map(|s| sanitise_single_line(s.trim()))
                    .unwrap_or_default();
                if text.is_empty() {
                    push_reply(ClipboardReply::Failed);
                } else {
                    push_reply(ClipboardReply::Replace { id, text });
                }
            },
            |_| push_reply(ClipboardReply::Failed),
        );
    }

    fn read_text_into_focused() {
        let Some(clip) = clipboard() else {
            return;
        };
        on_promise(
            clip.read_text(),
            |val| {
                if let Some(s) = val.as_string() {
                    let text = sanitise_single_line(&s);
                    if !text.is_empty() {
                        push_reply(ClipboardReply::InsertFocused { text });
                    }
                }
            },
            |_| {},
        );
    }

    fn is_paste_shortcut(ev: &web_sys::Event) -> bool {
        let v: &JsValue = ev.as_ref();
        let ctrl = js_sys::Reflect::get(v, &"ctrlKey".into())
            .ok()
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let meta = js_sys::Reflect::get(v, &"metaKey".into())
            .ok()
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let alt = js_sys::Reflect::get(v, &"altKey".into())
            .ok()
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let code = js_sys::Reflect::get(v, &"code".into())
            .ok()
            .and_then(|x| x.as_string())
            .unwrap_or_default();
        (ctrl || meta) && !alt && code == "KeyV"
    }

    fn is_in_kb_bar(ev: &web_sys::Event) -> bool {
        ev.target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .and_then(|el| el.closest("#artificers-kb-bar").ok().flatten())
            .is_some()
    }

    pub fn install_listeners() {
        let already = LISTENERS_INSTALLED.with(|f| {
            let prev = *f.borrow();
            *f.borrow_mut() = true;
            prev
        });
        if already {
            return;
        }
        let Some(win) = web_sys::window() else {
            return;
        };

        // 1. Native DOM `paste` event: works in all browsers without `clipboard-read` permission.
        //    Ignore events targeting `#artificers-kb-bar` so the virtual keyboard `<input>` owns
        //    its own native paste without double-pasting (mobile spec §7.4).
        let on_paste = Closure::<dyn FnMut(web_sys::Event)>::new(|ev: web_sys::Event| {
            if is_in_kb_bar(&ev) {
                return;
            }
            let focused = crate::ui_view::core::with(|c| c.focus.is_some());
            if !focused {
                return;
            }
            let Ok(ce) = ev.dyn_into::<web_sys::ClipboardEvent>() else {
                return;
            };
            let Some(dt) = ce.clipboard_data() else {
                return;
            };
            let raw = dt
                .get_data("text/plain")
                .or_else(|_| dt.get_data("text"))
                .unwrap_or_default();
            ce.prevent_default();
            LAST_NATIVE_PASTE_MS.with(|t| *t.borrow_mut() = now_ms());
            let text = sanitise_single_line(&raw);
            if !text.is_empty() {
                push_reply(ClipboardReply::InsertFocused { text });
            }
        });
        let _ = win.add_event_listener_with_callback("paste", on_paste.as_ref().unchecked_ref());
        on_paste.forget();

        // 2. Capture-phase `keydown` on Ctrl/Cmd+V while a text input has focus:
        //    stop propagation so winit does not `preventDefault()` and suppress the native `paste`
        //    event. If no native `paste` event follows (e.g. synthetic CDP key events on canvas),
        //    fall back to `navigator.clipboard.readText()`.
        let on_keydown = Closure::<dyn FnMut(web_sys::Event)>::new(|ev: web_sys::Event| {
            if is_in_kb_bar(&ev) || !is_paste_shortcut(&ev) {
                return;
            }
            let focused = crate::ui_view::core::with(|c| c.focus.is_some());
            if !focused {
                return;
            }
            ev.stop_propagation();
            let before = LAST_NATIVE_PASTE_MS.with(|t| *t.borrow());
            if let Some(w) = web_sys::window() {
                let fallback = Closure::once_into_js(move || {
                    let after = LAST_NATIVE_PASTE_MS.with(|t| *t.borrow());
                    let still_focused = crate::ui_view::core::with(|c| c.focus.is_some());
                    if still_focused && (after - before).abs() < f64::EPSILON {
                        read_text_into_focused();
                    }
                });
                let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                    fallback.unchecked_ref(),
                    0,
                );
            }
        });
        let _ = win.add_event_listener_with_callback_and_bool(
            "keydown",
            on_keydown.as_ref().unchecked_ref(),
            true,
        );
        on_keydown.forget();
    }

    pub fn drain_replies() -> Vec<ClipboardReply> {
        REPLIES.with(|q| std::mem::take(&mut *q.borrow_mut()))
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::{drain_replies, install_listeners, read_text_into, write_text};

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn write_text(_text: &str) {}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn read_text_into(_id: QaId) {}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn install_listeners() {}

#[cfg(not(target_arch = "wasm32"))]
pub fn drain_replies() -> Vec<ClipboardReply> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitises_multiline_clipboard_text() {
        assert_eq!(
            sanitise_single_line("arp1-invite-abc\r\n"),
            "arp1-invite-abc"
        );
        assert_eq!(sanitise_single_line("AB\nCD\rEF"), "ABCDEF");
    }
}

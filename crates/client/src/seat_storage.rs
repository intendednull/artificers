//! Relay seat-token persistence in `localStorage` (`artificers.seat.v1`).
//!
//! Stores only `{room, token, origin}` when a relay seat is granted so reloading the page mid-match
//! (or in the lobby) automatically rejoins via `Hello { token: Some(...) }`. Cleared on Leave,
//! Match Over, or relay refusal. Never logs the token; native builds are no-ops.

use proto::SeatToken;
use serde_json::{Value, json};

/// Versioned `localStorage` key holding the active relay seat.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub const STORAGE_KEY: &str = "artificers.seat.v1";

/// Holds the token of a seat whose player gave up the match. After a reload the page then says so before the
/// log has told it.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const GAVE_UP_KEY: &str = "artificers.seat.gave_up.v1";

/// Serialises `{room, token, origin}` for storage.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn format_record(room: &str, token: &SeatToken, origin: &str) -> String {
    json!({
        "room": room,
        "token": token.to_hex(),
        "origin": origin,
    })
    .to_string()
}

/// Result of parsing a stored seat record against the current page origin.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseResult {
    Valid {
        room: String,
        token: SeatToken,
    },
    /// Record is well-formed but belongs to a different relay origin (do not use).
    WrongOrigin,
    /// Corrupt JSON, invalid room code, or malformed hex token (safe to delete).
    Malformed,
}

/// Parses and validates a stored seat record. Never logs the token.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn parse_record(raw: &str, expected_origin: &str) -> ParseResult {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return ParseResult::Malformed;
    };
    let (Some(room), Some(tok_hex), Some(origin)) = (
        v.get("room").and_then(Value::as_str),
        v.get("token").and_then(Value::as_str),
        v.get("origin").and_then(Value::as_str),
    ) else {
        return ParseResult::Malformed;
    };
    let room_ok = room.len() == 6 && room.bytes().all(|b| b.is_ascii_alphanumeric());
    let Some(token) = SeatToken::from_hex(tok_hex) else {
        return ParseResult::Malformed;
    };
    if !room_ok || origin.is_empty() {
        return ParseResult::Malformed;
    }
    if origin != expected_origin {
        return ParseResult::WrongOrigin;
    }
    ParseResult::Valid {
        room: room.to_owned(),
        token,
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use proto::SeatToken;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(module = "/src/seat_lock.js")]
    extern "C" {
        fn seat_lock_hold(token: &str, take: bool);
        #[wasm_bindgen(js_name = seat_lock_release)]
        pub fn let_go();
        fn seat_lock_ask(token: &str) -> u8;
        /// Whether another tab did something about the stored seat since this was last asked.
        #[wasm_bindgen(js_name = seat_changed)]
        pub fn changed() -> bool;
        /// Whether another tab took the seat of this page on purpose.
        #[wasm_bindgen(js_name = seat_stolen)]
        pub fn stolen() -> bool;
        fn seat_has_locks() -> bool;
    }

    /// A seat is stored that the player can go on in. Without Web Locks the tab that plays could not be told, and
    /// the two would throw each other out.
    pub fn can_return() -> bool {
        seat_has_locks() && load().is_some()
    }

    pub fn take_now(token: &SeatToken) {
        seat_lock_hold(&token.to_hex(), true);
    }

    /// Whether this page may play in the seat of `token`, or another tab does. `None` while the browser has not
    /// said, a second at most: ask again on the next frame.
    pub fn may_take(token: &SeatToken) -> Option<bool> {
        let answer = seat_lock_ask(&token.to_hex());
        (answer < 2).then_some(answer == 0)
    }

    use super::{GAVE_UP_KEY, ParseResult, STORAGE_KEY, format_record, parse_record};

    fn storage_and_origin() -> Option<(web_sys::Storage, String)> {
        let win = web_sys::window()?;
        let storage = win.local_storage().ok()??;
        let origin = win.location().origin().ok()?;
        if origin.is_empty() || origin == "null" {
            return None;
        }
        Some((storage, origin))
    }

    /// The room has let this page in. `take`: also from a tab that plays in this seat.
    pub fn save(room: &str, token: &SeatToken, take: bool) {
        if let Some((storage, origin)) = storage_and_origin() {
            let body = format_record(room, token, &origin);
            let _ = storage.set_item(STORAGE_KEY, &body);
        }
        seat_lock_hold(&token.to_hex(), take);
    }

    pub fn load() -> Option<(String, SeatToken)> {
        let (storage, origin) = storage_and_origin()?;
        let raw = storage.get_item(STORAGE_KEY).ok()??;
        match parse_record(&raw, &origin) {
            ParseResult::Valid { room, token } => Some((room, token)),
            ParseResult::WrongOrigin => None,
            ParseResult::Malformed => {
                let _ = storage.remove_item(STORAGE_KEY);
                None
            }
        }
    }

    pub fn clear() {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = storage.remove_item(STORAGE_KEY);
            let _ = storage.remove_item(GAVE_UP_KEY);
        }
        let_go();
    }

    pub fn mark_gave_up(token: &SeatToken) {
        if let Some((storage, _)) = storage_and_origin() {
            let _ = storage.set_item(GAVE_UP_KEY, &token.to_hex());
        }
    }

    pub fn gave_up(token: &SeatToken) -> bool {
        storage_and_origin()
            .and_then(|(storage, _)| storage.get_item(GAVE_UP_KEY).ok()?)
            .is_some_and(|noted| noted == token.to_hex())
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::{
    can_return, changed, clear, gave_up, let_go, load, mark_gave_up, may_take, save, stolen, take_now,
};

#[cfg(not(target_arch = "wasm32"))]
pub fn can_return() -> bool {
    load().is_some()
}

/// The stored seat that a starting page takes. None if this tab watched a match without a seat before its reload:
/// then the stored one is another tab's, which would be thrown out.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn seat_to_take(was_watching: bool) -> Option<(String, SeatToken)> {
    if was_watching { None } else { load() }
}

/// A different tab can replace the stored seat even while this page is hidden.
pub fn matches_session(room: &str, token: Option<&SeatToken>, watching: bool) -> bool {
    !watching
        && load().is_some_and(|(saved_room, saved)| saved_room == room && Some(&saved) == token)
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub fn save(_room: &str, _token: &SeatToken, _take: bool) {}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
#[allow(dead_code)]
pub fn load() -> Option<(String, SeatToken)> {
    None
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub fn clear() {}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub fn changed() -> bool {
    false
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub fn stolen() -> bool {
    false
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub fn mark_gave_up(_token: &SeatToken) {}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub fn gave_up(_token: &SeatToken) -> bool {
    false
}

/// What a browser would remember, for the tests.
#[cfg(all(not(target_arch = "wasm32"), test))]
mod memory {
    use std::cell::{Cell, RefCell};

    use proto::SeatToken;

    thread_local! {
        static SEAT: RefCell<Option<(String, SeatToken)>> = const { RefCell::new(None) };
        pub static STOLEN: Cell<bool> = const { Cell::new(false) };
        /// How often this page took the seat from others.
        pub static TAKEN: Cell<u32> = const { Cell::new(0) };
        pub static CHANGED: Cell<bool> = const { Cell::new(false) };
        static GAVE_UP: RefCell<Option<SeatToken>> = const { RefCell::new(None) };
    }

    pub fn save(room: &str, token: &SeatToken, take: bool) {
        TAKEN.set(TAKEN.get() + u32::from(take));
        SEAT.set(Some((room.to_owned(), token.clone())));
    }

    pub fn load() -> Option<(String, SeatToken)> {
        SEAT.with_borrow(Clone::clone)
    }

    pub fn clear() {
        SEAT.set(None);
        GAVE_UP.set(None);
    }

    pub fn changed() -> bool {
        CHANGED.take()
    }

    pub fn stolen() -> bool {
        STOLEN.get()
    }

    pub fn mark_gave_up(token: &SeatToken) {
        GAVE_UP.set(Some(token.clone()));
    }

    pub fn gave_up(token: &SeatToken) -> bool {
        GAVE_UP.with_borrow(|noted| noted.as_ref() == Some(token))
    }
}

#[cfg(all(not(target_arch = "wasm32"), test))]
pub use memory::{
    CHANGED, STOLEN, TAKEN, changed, clear, gave_up, load, mark_gave_up, save, stolen,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn recovery_requires_this_tabs_playing_seat() {
        let mine = SeatToken([1; 16]);
        let other = SeatToken([2; 16]);
        save("ABC234", &mine, false);
        assert!(matches_session("ABC234", Some(&mine), false));
        assert!(!matches_session("ABC234", Some(&mine), true));
        assert!(!matches_session("DEF567", Some(&mine), false));
        assert!(!matches_session("ABC234", Some(&other), false));
        assert!(!matches_session("ABC234", None, false));
        clear();
        assert!(!matches_session("ABC234", Some(&mine), false));
    }

    #[test]
    fn stored_seat_round_trips_and_checks_origin() {
        let tok = SeatToken([
            0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab,
            0xcd, 0xef,
        ]);
        let s = format_record("ABC234", &tok, "https://example.invalid");
        assert_eq!(
            parse_record(&s, "https://example.invalid"),
            ParseResult::Valid {
                room: "ABC234".into(),
                token: tok.clone(),
            }
        );
        assert_eq!(
            parse_record(&s, "https://other.invalid"),
            ParseResult::WrongOrigin
        );
        assert_eq!(
            parse_record("not json", "https://example.invalid"),
            ParseResult::Malformed
        );
        assert_eq!(
            parse_record(
                r#"{"room":"BAD","token":"00000000000000000000000000000001","origin":"https://example.invalid"}"#,
                "https://example.invalid"
            ),
            ParseResult::Malformed
        );
        assert_eq!(
            parse_record(
                r#"{"room":"ABC234","token":"short","origin":"https://example.invalid"}"#,
                "https://example.invalid"
            ),
            ParseResult::Malformed
        );
    }
}

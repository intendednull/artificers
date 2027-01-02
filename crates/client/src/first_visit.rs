//! Who sees the signs and hints of a first visit, and what this device has already learned.
//!
//! Somebody who came back after a match sees none of them. Everything here is local to the device and
//! never synced in profiles, like the control mode.
use std::cell::Cell;

/// Set after the first real cast.
pub(crate) const CAST_KEY: &str = "artificers.has_cast.v1";
/// Set after the first match this player sat in to its end.
pub(crate) const PLAYED_KEY: &str = "artificers.played.v1";
/// Set on a visit before the first cast. Whoever had cast without it knew the game before there were signs.
const MET_KEY: &str = "artificers.first_visit.v1";

thread_local! {
    /// Decided once, when the page opens: a first visit stays one to its end.
    static NEWCOMER: Cell<Option<bool>> = const { Cell::new(None) };
}

fn decide(played: bool, cast: bool, met: bool) -> bool {
    !played && (met || !cast)
}

/// Whether nobody has played a match on this device before this visit.
pub(crate) fn newcomer() -> bool {
    NEWCOMER.with(|n| {
        n.get().unwrap_or_else(|| {
            let cast = device_knows(CAST_KEY);
            let new = decide(device_knows(PLAYED_KEY), cast, device_knows(MET_KEY));
            if new && !cast {
                device_learns(MET_KEY);
            }
            n.set(Some(new));
            new
        })
    })
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The desktop app keeps no device settings: what was learned holds until it closes.
    static LEARNED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether this device has got past what a hint explains.
pub(crate) fn device_knows(key: &'static str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        storage().is_some_and(|s| s.get_item(key).is_ok_and(|v| v.is_some()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        LEARNED.with_borrow(|l| l.contains(&key))
    }
}

pub(crate) fn device_learns(key: &'static str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(s) = storage() {
        let _ = s.set_item(key, "1");
    }
    #[cfg(not(target_arch = "wasm32"))]
    LEARNED.with_borrow_mut(|l| {
        if !l.contains(&key) {
            l.push(key);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_device_without_a_match_is_on_its_first_visit() {
        assert!(decide(false, false, false), "the very first page");
        assert!(decide(false, true, true), "cast in Practice, came back");
        assert!(!decide(false, true, false), "played before the signs");
        for (cast, met) in [(false, false), (true, false), (true, true)] {
            assert!(!decide(true, cast, met), "a match was played");
        }
    }

    #[test]
    fn a_first_visit_stays_one_until_the_page_is_opened_again() {
        assert!(newcomer());
        device_learns(CAST_KEY);
        device_learns(PLAYED_KEY);
        assert!(newcomer(), "still the same visit");
        NEWCOMER.with(|n| n.set(None));
        assert!(!newcomer(), "the next visit");
    }
}

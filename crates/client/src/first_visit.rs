//! Who sees the signs and hints for somebody new, and what this device has already learned.
//!
//! Each goes once its player has done what it is about, and all of them after [`ENOUGH`] matches.
//! Everything here is local to the device and never synced in profiles, like the control mode.
use std::cell::Cell;

/// Set after the first real cast.
pub(crate) const CAST_KEY: &str = "artificers.has_cast.v1";
/// How many matches this player sat in to their end.
const MATCHES_KEY: &str = "artificers.matches.v1";
/// Set on a visit before the first cast. Whoever had cast without it knew the game before there were
/// signs, and nobody counted their matches.
const MET_KEY: &str = "artificers.first_visit.v1";
/// After so many matches nobody is new any more.
const ENOUGH: u32 = 5;

thread_local! {
    /// Read from the device once.
    static NEWCOMER: Cell<Option<bool>> = const { Cell::new(None) };
    /// Kept here as well: a browser may refuse to store anything.
    static MATCHES: Cell<Option<u32>> = const { Cell::new(None) };
}

fn decide(matches: u32, cast: bool, met: bool) -> bool {
    matches < ENOUGH && (met || !cast)
}

fn matches() -> u32 {
    MATCHES.with(|m| {
        let played = m
            .get()
            .unwrap_or_else(|| (read(MATCHES_KEY).and_then(|n| n.parse().ok())).unwrap_or(0));
        m.set(Some(played));
        played
    })
}

/// Whether this player may still need to be shown something.
pub(crate) fn newcomer() -> bool {
    NEWCOMER.with(|n| {
        n.get().unwrap_or_else(|| {
            let cast = device_knows(CAST_KEY);
            let new = decide(matches(), cast, device_knows(MET_KEY));
            if new && !cast {
                device_learns(MET_KEY);
            }
            n.set(Some(new));
            new
        })
    })
}

/// A match of this player has ended.
pub(crate) fn count_match() {
    let new = newcomer();
    let played = matches().saturating_add(1);
    MATCHES.with(|m| m.set(Some(played)));
    write(MATCHES_KEY, &played.to_string());
    NEWCOMER.with(|n| n.set(Some(new && played < ENOUGH)));
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The desktop app keeps no device settings: what was learned holds until it closes.
    static LEARNED: std::cell::RefCell<std::collections::BTreeMap<&'static str, String>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

#[cfg(test)]
thread_local! {
    /// A browser that keeps nothing.
    static BLOCKED: Cell<bool> = const { Cell::new(false) };
}

fn read(key: &'static str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        storage()?.get_item(key).ok()?
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        LEARNED.with_borrow(|l| l.get(key).cloned())
    }
}

fn write(key: &'static str, value: &str) {
    #[cfg(test)]
    if BLOCKED.get() {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(s) = storage() {
        let _ = s.set_item(key, value);
    }
    #[cfg(not(target_arch = "wasm32"))]
    LEARNED.with_borrow_mut(|l| {
        l.insert(key, value.to_owned());
    });
}

/// Whether this device has got past what a hint explains.
pub(crate) fn device_knows(key: &'static str) -> bool {
    read(key).is_some()
}

pub(crate) fn device_learns(key: &'static str) {
    write(key, "1");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_new_after_five_matches_or_from_before_the_signs() {
        assert!(decide(0, false, false), "the very first page");
        assert!(decide(4, true, true), "the next day, after some matches");
        assert!(!decide(5, true, true));
        assert!(!decide(0, true, false), "played before the signs");
    }

    #[test]
    fn the_fifth_match_ends_it_at_once_and_for_good() {
        let open_again = || {
            NEWCOMER.with(|n| n.set(None));
            MATCHES.with(|m| m.set(None));
        };
        assert!(newcomer());
        device_learns(CAST_KEY);
        for _ in 0..4 {
            count_match();
            assert!(newcomer());
            open_again();
            assert!(newcomer(), "still new the next day");
        }
        count_match();
        assert!(!newcomer());
        open_again();
        assert!(!newcomer());
    }

    #[test]
    fn five_matches_are_enough_where_nothing_can_be_stored() {
        BLOCKED.set(true);
        assert!(newcomer());
        for _ in 0..4 {
            count_match();
            assert!(newcomer());
        }
        count_match();
        assert!(read(MATCHES_KEY).is_none() && !newcomer());
    }
}

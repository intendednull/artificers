//! The relay stops itself when nobody plays (tech §4.5). Fly's proxy starts the Machine again on
//! the next request.
//!
//! What counts as use is a room, a party or an open WebSocket. A room outlives its last connection
//! by its own time limit, so players who all dropped still find it. Page loads don't count: a
//! visitor who only reads the page costs one idle period. A download under way may hold the exit
//! back for at most [`DOWNLOAD_GRACE`], so a slow phone gets its file and a stuck one doesn't keep
//! the Machine up.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

/// How long answers still being sent may put off the exit.
pub const DOWNLOAD_GRACE: Duration = Duration::from_secs(120);
/// How long open answers get to finish once the relay has stopped accepting connections.
pub const CLOSE_GRACE: Duration = Duration::from_secs(5);
/// How often the relay looks whether it is in use.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Counts something for as long as the returned [`Open`] lives.
#[derive(Clone, Default)]
pub struct Gauge(Arc<AtomicUsize>);

impl Gauge {
    pub fn open(&self) -> Open {
        self.0.fetch_add(1, Ordering::SeqCst);
        Open(Arc::clone(&self.0))
    }

    pub fn get(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

pub struct Open(Arc<AtomicUsize>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What is open on this Machine besides rooms and parties, and for how long nothing was in use.
#[derive(Default)]
pub struct Activity {
    /// Open WebSockets, those of rooms and parties included.
    pub sockets: Gauge,
    /// Requests being answered, downloads included.
    pub answers: Gauge,
    idle_ms: AtomicU64,
}

impl Activity {
    /// How long there has been no room, party or socket.
    pub fn idle(&self) -> Duration {
        Duration::from_millis(self.idle_ms.load(Ordering::Relaxed))
    }

    pub(crate) fn set_idle(&self, d: Duration) {
        self.idle_ms.store(
            u64::try_from(d.as_millis()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }
}

/// Whether a relay that has been idle for `idle` should stop now.
pub(crate) fn due(idle: Duration, after: Option<Duration>, answers: usize) -> bool {
    after.is_some_and(|after| {
        idle >= after && (answers == 0 || idle >= after.saturating_add(DOWNLOAD_GRACE))
    })
}

pub(crate) fn look_every(after: Option<Duration>) -> Duration {
    after.map_or(LOOK_EVERY, |a| {
        (a / 10).clamp(Duration::from_millis(10), LOOK_EVERY)
    })
}

/// `RELAY_IDLE_EXIT_SECS`: whole seconds. Unset, empty or `0` means never. A value that is no
/// number is an error for the log, and also means never.
pub fn parse_after(value: Option<&str>) -> Result<Option<Duration>, String> {
    match value.map(str::trim) {
        None | Some("") => Ok(None),
        Some(v) => match v.parse::<u32>() {
            Ok(0) => Ok(None),
            Ok(s) => Ok(Some(Duration::from_secs(u64::from(s)))),
            Err(_) => Err(format!("RELAY_IDLE_EXIT_SECS is not a number: {v:?}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn never_is_the_default() {
        assert_eq!(parse_after(None), Ok(None));
        assert_eq!(parse_after(Some("")), Ok(None));
        assert_eq!(parse_after(Some("0")), Ok(None));
        assert_eq!(parse_after(Some("300")), Ok(Some(S(300))));
        assert!(parse_after(Some("5m")).is_err());
        assert!(parse_after(Some("-1")).is_err());
        assert!(!due(S(1_000_000), None, 0));
    }

    #[test]
    fn a_download_delays_the_exit_only_for_a_while() {
        let after = Some(S(300));
        assert!(!due(S(299), after, 0));
        assert!(due(S(300), after, 0));
        assert!(!due(S(300), after, 1));
        assert!(!due(S(419), after, 1));
        assert!(due(S(420), after, 1));
    }

    #[test]
    fn a_gauge_counts_what_is_open() {
        let g = Gauge::default();
        let a = g.open();
        let b = g.open();
        assert_eq!(g.get(), 2);
        drop(a);
        assert_eq!(g.get(), 1);
        drop(b);
        assert_eq!(g.get(), 0);
    }
}

//! Permanent regression tests for Party-2 security finding B1 (duplicate-tab reclaim storm):
//! duplicating a browser tab copies `sessionStorage`, causing two `PartySession` instances to
//! present the same `MemberToken`. `PartySession` must only reset backoff after a sustained
//! `Welcome` (`STABLE_WELCOME_MS`) and halt in `PartyFailure::ReplacedByAnotherTab` after
//! `MAX_RAPID_WELCOME_DROPS` rapid post-welcome drops so the pair never enters a reconnect storm.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use net::{Loopback, PartyFailure, PartyHost, PartySession, PartySessionConfig, PartySessionState};
use proto::{PartyConfig, PartySecret};

fn entropy_gen(start: u8) -> Box<dyn FnMut() -> [u8; 16]> {
    let mut n = start;
    Box::new(move || {
        n = n.wrapping_add(1);
        let mut b = [0u8; 16];
        for (i, slot) in b.iter_mut().enumerate() {
            *slot = n.wrapping_mul(17).wrapping_add(i as u8);
        }
        b
    })
}

fn run_duplicate_tab_scenario(duplicate_at_ms: u64) {
    let cfg = PartyConfig::from_secret(PartySecret([7u8; 16]));
    let code = cfg.code.clone();
    let host = Rc::new(RefCell::new(PartyHost::<Loopback>::new(
        cfg,
        entropy_gen(1),
    )));
    let dials = [Rc::new(Cell::new(0u32)), Rc::new(Cell::new(0u32))];

    let h = Rc::clone(&host);
    let d = Rc::clone(&dials[0]);
    let mut tab1 = PartySession::new(
        PartySessionConfig::new(code, "Ada"),
        Box::new(move |_c| {
            d.set(d.get() + 1);
            let (client, server) = Loopback::pair();
            h.borrow_mut().accept(server);
            client
        }),
    );

    let mut t = 0u64;
    while t < duplicate_at_ms {
        let step = if t < 100 { 10 } else { 500 };
        t = (t + step).min(duplicate_at_ms);
        tab1.pump(t);
        host.borrow_mut().pump(t);
    }
    assert_eq!(tab1.state(), &PartySessionState::Connected);
    let creds = tab1.credentials().expect("welcomed tab has credentials");

    // "Duplicate tab": same code, token and secret from the copied sessionStorage record.
    let h = Rc::clone(&host);
    let d = Rc::clone(&dials[1]);
    let mut tab2 = PartySession::new(
        PartySessionConfig::with_credentials(creds, "Ada"),
        Box::new(move |_c| {
            d.set(d.get() + 1);
            let (client, server) = Loopback::pair();
            h.borrow_mut().accept(server);
            client
        }),
    );

    // 60 s of simulated time at 50 ms per step.
    let end = duplicate_at_ms + 60_000;
    while t < end {
        t += 50;
        tab1.pump(t);
        host.borrow_mut().pump(t);
        tab2.pump(t);
        host.borrow_mut().pump(t);
        let _ = tab1.drain_events();
        let _ = tab2.drain_events();
    }

    let d1 = dials[0].get();
    let d2 = dials[1].get();
    assert!(
        d1 < 10 && d2 < 10,
        "duplicate-tab reconnect storm! tab1 dials={d1}, tab2 dials={d2}, states=({:?}, {:?})",
        tab1.state(),
        tab2.state()
    );

    let states = (tab1.state().clone(), tab2.state().clone());
    assert!(
        matches!(
            states,
            (
                PartySessionState::Connected,
                PartySessionState::Failed(PartyFailure::ReplacedByAnotherTab)
            ) | (
                PartySessionState::Failed(PartyFailure::ReplacedByAnotherTab),
                PartySessionState::Connected
            )
        ),
        "expected exactly one Connected tab and one ReplacedByAnotherTab tab, got {states:?}"
    );
    assert_eq!(host.borrow().party().state().members.len(), 1);
    assert_eq!(host.borrow().welcomed_connections(), 1);
}

#[test]
fn duplicate_tab_stops_reclaim_storm_in_single_digit_dials() {
    run_duplicate_tab_scenario(100);
}

#[test]
fn duplicate_tab_after_ten_minutes_still_halts_cleanly() {
    run_duplicate_tab_scenario(600_000);
}

#[test]
fn relay_draining_closes_do_not_trigger_replaced_by_another_tab() {
    let cfg = PartyConfig::from_secret(PartySecret([9u8; 16]));
    let code = cfg.code.clone();
    let host = Rc::new(RefCell::new(PartyHost::<Loopback>::new(
        cfg,
        entropy_gen(3),
    )));

    let h = Rc::clone(&host);
    let mut tab = PartySession::new(
        PartySessionConfig::new(code, "Ada"),
        Box::new(move |_c| {
            let (client, server) = Loopback::pair();
            h.borrow_mut().accept(server);
            client
        }),
    );

    let mut t = 0u64;
    for _ in 0..4 {
        // Connect and receive Welcome.
        for _ in 0..10 {
            t += 20;
            tab.pump(t);
            host.borrow_mut().pump(t);
        }
        assert_eq!(tab.state(), &PartySessionState::Connected);

        // Simulate a rapid graceful relay drain + socket close well under STABLE_WELCOME_MS.
        host.borrow_mut().set_draining(t);
        t += 20;
        tab.pump(t);
        host.borrow_mut().close_all();
        // Reset host draining flag on next accept cycle by rotating to a fresh host with same state.
        let snapshot_cfg = PartyConfig::from_secret(PartySecret([9u8; 16]));
        *host.borrow_mut() = PartyHost::<Loopback>::new(snapshot_cfg, entropy_gen(9));
        // Advance past backoff so tab reconnects cleanly.
        for _ in 0..100 {
            t += 50;
            tab.pump(t);
            host.borrow_mut().pump(t);
            if tab.state() == &PartySessionState::Connected {
                break;
            }
        }
        assert_eq!(
            tab.state(),
            &PartySessionState::Connected,
            "graceful Draining closes must never trip ReplacedByAnotherTab"
        );
    }
}

#[test]
fn stable_welcome_resets_before_lost_on_slow_tab() {
    let cfg = PartyConfig::from_secret(PartySecret([11u8; 16]));
    let code = cfg.code.clone();
    let host = Rc::new(RefCell::new(PartyHost::<Loopback>::new(
        cfg,
        entropy_gen(5),
    )));

    let h = Rc::clone(&host);
    let mut s_cfg = PartySessionConfig::new(code, "Ada");
    let give_up_ms = s_cfg.give_up_ms;
    s_cfg.backoff_ms = vec![0, 50, 100];
    let mut tab = PartySession::new(
        s_cfg,
        Box::new(move |_c| {
            let (client, server) = Loopback::pair();
            h.borrow_mut().accept(server);
            client
        }),
    );

    let mut t = 0u64;
    // Initial connect + Welcome.
    for _ in 0..10 {
        t += 20;
        tab.pump(t);
        host.borrow_mut().pump(t);
    }
    assert_eq!(tab.state(), &PartySessionState::Connected);

    // Trigger two rapid drops (< 3 s) so `lost_at` is set and `rapid_welcome_drops == 2`.
    for _ in 0..2 {
        host.borrow_mut().close_all();
        for _ in 0..20 {
            t += 20;
            tab.pump(t);
            host.borrow_mut().pump(t);
            if tab.state() == &PartySessionState::Connected {
                break;
            }
        }
        assert_eq!(tab.state(), &PartySessionState::Connected);
    }

    // Slow tab: no client `pump()` at all until well past both `STABLE_WELCOME_MS` (3 s) and
    // `give_up_ms`, and the socket closes before the tab pumps again.
    host.borrow_mut().close_all();
    t += give_up_ms + 5_000;
    tab.pump(t);
    assert_eq!(
        tab.state(),
        &PartySessionState::Reconnecting,
        "stable welcome must reset lost_at/attempts/rapid_welcome_drops at top of lost()"
    );

    // Pumping forward reconnects cleanly instead of giving up early.
    for _ in 0..20 {
        t += 20;
        tab.pump(t);
        host.borrow_mut().pump(t);
        if tab.state() == &PartySessionState::Connected {
            break;
        }
    }
    assert_eq!(tab.state(), &PartySessionState::Connected);

    // One more rapid drop (< 3 s) must NOT trip ReplacedByAnotherTab because the stable welcome
    // reset `rapid_welcome_drops` to 0.
    host.borrow_mut().close_all();
    t += 50;
    tab.pump(t);
    assert_eq!(tab.state(), &PartySessionState::Reconnecting);
}

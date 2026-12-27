//! A match can be restored from its own snapshot at any moment and goes on the same. In 45% of six-player Live
//! Trials there once was a moment when it could not (a shot's direction came out a little long, and
//! `Sim::restore` refused the whole match), so nobody could join. These matches had one early on.
//! The broad search is `cargo run --release -p harness --example restore_census`.
use harness::restores::{play, spec};

fn holds(map: &str, live: bool, n: u64) {
    let mut spec = spec(map, if live { 6 } else { 2 }, n).unwrap();
    spec.max_ticks = 1_200;
    let found = play(&spec, live, 15).unwrap();
    assert!(found.tried > 20, "{map} {n}: {found:?}");
    assert!(found.refused.is_empty(), "{map} {n}: {found:?}");
    assert!(found.strayed.is_empty(), "{map} {n}: {found:?}");
}

#[test]
fn a_live_trial_in_the_cistern_can_be_joined_at_any_moment() {
    holds("alchemists_cistern", true, 0);
}

#[test]
fn a_live_trial_in_the_catacombs_can_be_joined_at_any_moment() {
    holds("acid_catacombs", true, 6);
}

#[test]
fn a_duel_in_the_foundry_can_be_restored_at_any_moment() {
    holds("belltower_foundry", false, 9);
}

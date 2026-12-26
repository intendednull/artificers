//! The most expensive spells there are may not make more work than they do (operator, 2026-12-23:
//! a spell that split again and again made their game lag). Everything here is counted, so a busy
//! machine changes nothing. For times: `split_cost cascade` (natively, or on V8 with
//! `scripts/run-wasi.mjs`), and `scripts/perf-frame.mjs --scenarios cascade-cast-chain-fire` for
//! what a player's browser does.
use harness::cascade::{Scene, TICKS, WORST, Work, points, run, stage, tables, worst};

/// A balance change that makes one of these spells fly on for longer is no fault: read the table
/// that a failure prints, look at the times, and raise the number in the same commit.
struct Most {
    flown: u64,
    spawned: u32,
    explosions: u32,
    chunks: u64,
    cells: u64,
    snapshot: u32,
}

fn cast(name: &str) -> Work {
    let t = tables();
    let (_, recipe) = (worst().into_iter())
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("no spell {name}"));
    let points = points(&t, &recipe);
    assert!(points.is_some_and(|p| p <= 100), "{name}: {points:?}");
    let mut sim = stage(&t, Scene::Practice, &recipe).unwrap();
    let w = run(&mut sim, 300, TICKS, false, |tick| tick());
    assert_eq!(w.casts, 1, "{name}");
    assert!(w.peak <= 600, "{name}: {w:?}");
    w
}

fn hold(name: &str, most: Most) {
    let w = cast(name);
    for (what, now, most) in [
        ("Balls moved", w.flown, most.flown),
        ("Balls launched", w.spawned.into(), most.spawned.into()),
        ("explosions", w.explosions.into(), most.explosions.into()),
        ("chunks visited", w.chunks, most.chunks),
        ("cells to upload", w.cells, most.cells),
        ("snapshot bytes", w.snapshot.into(), most.snapshot.into()),
    ] {
        // A tenth more, so that the luck of one bounce doesn't count.
        assert!(
            now <= most + most / 10,
            "{name}: {now} {what}, {most} before\n{w:?}"
        );
    }
    // A new rule can make a spell cheap, as the shared Split did with the first six. Then
    // it guards nothing any more, and `WORST` needs another.
    assert!(
        w.flown >= most.flown / 2 && w.chunks >= most.chunks / 2,
        "{name} makes much less work than before: find a worse spell\n{w:?}"
    );
}

#[test]
fn a_chain_of_releases_that_pours_a_lake_of_oil() {
    hold(
        "oil lake",
        Most {
            flown: 67_751,
            spawned: 1_003,
            explosions: 6,
            chunks: 69_599,
            cells: 71_018_496,
            snapshot: 68_754,
        },
    );
}

#[test]
fn a_chain_of_releases_that_ends_in_exploding_jets() {
    hold(
        "oil jets",
        Most {
            flown: 139_263,
            spawned: 1_029,
            explosions: 680,
            chunks: 68_489,
            cells: 69_456_896,
            snapshot: 135_426,
        },
    );
}

#[test]
fn a_chain_of_releases_that_ends_in_exploding_balls() {
    hold(
        "oil balls",
        Most {
            flown: 60_255,
            spawned: 2_996,
            explosions: 2_270,
            chunks: 65_621,
            cells: 66_417_664,
            snapshot: 107_976,
        },
    );
}

#[test]
fn exploding_jets_that_split_and_buy_their_range_back() {
    hold(
        "split jets",
        Most {
            flown: 107_463,
            spawned: 783,
            explosions: 754,
            chunks: 57_917,
            cells: 58_574_848,
            snapshot: 70_404,
        },
    );
}

#[test]
fn balls_that_split_and_burn_at_every_bounce() {
    hold(
        "rebound",
        Most {
            flown: 28_133,
            spawned: 12_079,
            explosions: 15,
            chunks: 32_824,
            cells: 33_165_312,
            snapshot: 98_873,
        },
    );
}

#[test]
fn the_most_balls_in_the_air() {
    hold(
        "most balls",
        Most {
            flown: 68_163,
            spawned: 19_756,
            explosions: 0,
            chunks: 0,
            cells: 0,
            snapshot: 57_412,
        },
    );
}

#[test]
fn the_chain_of_splits_that_made_a_player_lag() {
    hold(
        "chain fire",
        Most {
            flown: 42_679,
            spawned: 8_378,
            explosions: 646,
            chunks: 17_580,
            cells: 17_696_768,
            snapshot: 62_459,
        },
    );
}

/// The browser benchmark has its own copy of the recipes.
#[test]
fn the_browser_benchmark_casts_the_same_spells() {
    let script = include_str!("../../../scripts/perf-frame.mjs");
    for (name, short) in WORST {
        let line = format!("  '{}': '{short}',\n", name.replace(' ', "-"));
        assert!(script.contains(&line), "perf-frame.mjs lacks {line}");
    }
}

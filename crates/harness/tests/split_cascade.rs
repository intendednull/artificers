//! The most expensive spells there are, which split and whose pieces split again, may not make more
//! work than they do (operator, 2026-12-23: one of them made their game lag). Everything here is
//! counted, so a busy machine changes nothing. For times: `split_cost cascade` (natively, or on V8
//! with `scripts/run-wasi.mjs`), and `scripts/perf-frame.mjs --scenarios cascade-cast-chain-blast`
//! for what a player's browser does.
use harness::cascade::{Scene, TICKS, Work, points, run, stage, tables, worst};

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

fn cast(n: usize) -> Work {
    let t = tables();
    let (name, recipe) = &worst()[n];
    assert_eq!(
        points(&t, recipe),
        Some(100),
        "{name} spends the whole book"
    );
    let mut sim = stage(&t, Scene::Practice, recipe).unwrap();
    let w = run(&mut sim, 300, TICKS, false, |tick| tick());
    assert_eq!(w.casts, 1, "{name}");
    assert!(
        w.peak <= 600 && w.peak > 500,
        "{name} fills the arena: {w:?}"
    );
    w
}

fn hold(n: usize, most: Most) {
    let w = cast(n);
    let name = worst()[n].0;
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
}

#[test]
fn balls_that_split_and_explode_at_every_bounce() {
    hold(
        0,
        Most {
            flown: 324_879,
            spawned: 18_775,
            explosions: 12_256,
            chunks: 76_736,
            cells: 75_937_792,
            snapshot: 178_626,
        },
    );
}

#[test]
fn a_chain_of_splits_that_ends_in_blasts() {
    hold(
        1,
        Most {
            flown: 153_164,
            spawned: 9_500,
            explosions: 8_876,
            chunks: 45_302,
            cells: 44_263_424,
            snapshot: 158_790,
        },
    );
}

#[test]
fn balls_that_only_split_at_every_bounce() {
    hold(
        2,
        Most {
            flown: 324_332,
            spawned: 31_268,
            explosions: 0,
            chunks: 0,
            cells: 0,
            snapshot: 67_188,
        },
    );
}

#[test]
fn a_chain_of_splits_alone() {
    hold(
        3,
        Most {
            flown: 198_472,
            spawned: 9_655,
            explosions: 0,
            chunks: 0,
            cells: 0,
            snapshot: 66_457,
        },
    );
}

#[test]
fn balls_of_burning_oil_that_split_at_every_bounce() {
    hold(
        4,
        Most {
            flown: 323_006,
            spawned: 15_822,
            explosions: 12_448,
            chunks: 88_135,
            cells: 87_751_680,
            snapshot: 171_556,
        },
    );
}

#[test]
fn a_chain_of_splits_that_ends_in_burning_oil() {
    hold(
        5,
        Most {
            flown: 92_697,
            spawned: 7_114,
            explosions: 6_259,
            chunks: 78_467,
            cells: 79_344_640,
            snapshot: 134_913,
        },
    );
}

/// The browser benchmark has its own copy of the recipes.
#[test]
fn the_browser_benchmark_casts_the_same_spells() {
    let t = tables();
    let script = include_str!("../../../scripts/perf-frame.mjs");
    for (name, recipe) in worst() {
        let key = format!("'{}': `", name.replace(' ', "-"));
        let line = script
            .split(&key)
            .nth(1)
            .unwrap_or_else(|| panic!("no {key}"));
        let text = line.split("`,").next().unwrap();
        let mut spell = String::new();
        for part in text.split("${") {
            let Some((call, rest)) = part.split_once('}') else {
                spell += part;
                continue;
            };
            let words = call.split('\'').nth(1).unwrap();
            let n: usize = call
                .rsplit(", ")
                .next()
                .unwrap()
                .trim_end_matches(')')
                .parse()
                .unwrap();
            spell += &vec![words; n].join(" ");
            spell += rest;
        }
        let rail = |r: &str| content::starter::recipe(&t, 0, r).unwrap();
        assert_eq!(rail(&spell), rail(&recipe), "{name}");
    }
}

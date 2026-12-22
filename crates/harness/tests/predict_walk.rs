//! `Sim::predict_walk` on the real maps (`docs/handoff/tick-stamped-inputs.md` §2): it lands
//! where the real tick lands, and a match that is predicted from every tick is the same match.

use agent::BotKind::Tactical;
use harness::live::run_live;
use harness::play::{MatchSpec, SeatKind, start};
use std::collections::BTreeMap;

use sim::{ArtificerView, MatchMode, Phase, PredictedWalk, SeatId, Sim, TickInput, buttons};

/// Ticks predicted at a time, about what 100 ms of round trip needs.
const AHEAD: usize = 12;

fn me(sim: &Sim) -> ArtificerView {
    sim.artificers()
        .into_iter()
        .find(|w| w.seat == Some(SeatId(0)))
        .expect("seat 0 plays")
}

/// The materials in reach of the Artificer: if one changes, the prediction may rightly differ.
fn around(sim: &Sim, at: sim::Px) -> Vec<u8> {
    let (w, h) = (i32::from(sim.size().0), i32::from(sim.size().1));
    let mut mats = Vec::new();
    for y in (at.y - 60).max(0)..(at.y + 60).min(h) {
        for x in (at.x - 40).max(0)..(at.x + 40).min(w) {
            mats.push(sim.cells()[(y * w + x) as usize].mat.0);
        }
    }
    mats
}

/// The pose `w` really has, to compare with a prediction. Nobody else sees whether it jumped.
fn pose(w: &ArtificerView, jumping: bool) -> PredictedWalk {
    PredictedWalk {
        pos: w.pos,
        vx: w.vx,
        vy: w.vy,
        facing: w.facing,
        grounded: w.grounded,
        hovering: w.hovering,
        jumping,
        hover: w.hover,
    }
}

/// Walking, hovering, falling and stopping, a different mix every few ticks.
fn script(tick: usize) -> u8 {
    let way = [buttons::RIGHT, buttons::LEFT][tick / 170 % 2];
    match tick / 17 % 8 {
        0 | 1 | 4 => way,
        2 | 5 => way | buttons::HOVER,
        3 => buttons::HOVER,
        6 => way | buttons::DOWN,
        _ => 0,
    }
}

#[derive(Debug, Default)]
struct Seen {
    compared: u32,
    hovering: u32,
    landings: u32,
    stepped: u32,
    in_liquid: u32,
}

#[test]
fn it_lands_where_the_real_tick_lands_on_every_built_in_map() {
    let mut all = Seen::default();
    let mut skipped = BTreeMap::new();
    let mut single_ticks = 0u32;
    for (map, _) in content::builtin::levels().expect("levels") {
        let mut spec = MatchSpec::duel(map, 7, SeatKind::Pass, SeatKind::Pass);
        spec.config.mode = MatchMode::Live;
        spec.config.hp = 5_000; // hazards on two maps knock a 120 HP walker out halfway
        let (tables, _, mut sim) = start(&spec).expect("match starts");
        let mut seen = 0;
        let mut out = Vec::new();
        for window in 0..90 {
            let plan: Vec<u8> = (0..AHEAD).map(|i| script(window * AHEAD + i)).collect();
            if !me(&sim).alive {
                // The rest of the script from the start again, at another point of it.
                (_, _, sim) = start(&spec).expect("match starts");
            }
            let from = me(&sim);
            let predicted = sim.predict_walk(from.id, &plan);
            let ground = around(&sim, from.pos);
            let mut skip = predicted.is_none().then_some("down when the window began");
            let mut hovered = false;
            for &b in &plan {
                let was = me(&sim);
                let next = sim.predict_walk(was.id, &[b]);
                let mine = TickInput {
                    buttons: b,
                    ..TickInput::default()
                };
                sim.tick_multi(&[mine, TickInput::default()], &mut out);
                let now = me(&sim);
                hovered |= now.hovering;
                if !now.alive || now.hp == 0 {
                    skip = skip.or(Some("knocked out during the window"));
                } else if let Some(next) = next {
                    // The real step reads the cells this prediction read, so one tick ahead is
                    // exact whatever the terrain does next. This covers the skipped windows too.
                    assert_eq!(
                        next,
                        pose(&now, next.jumping),
                        "{map}, one tick from {was:?}"
                    );
                    single_ticks += 1;
                }
                if around(&sim, from.pos) != ground {
                    skip = skip.or(Some("terrain nearby changed"));
                }
            }
            let now = me(&sim);
            if let Some(why) = skip {
                let count = skipped.entry((map, why)).or_insert((0u32, 0u32));
                count.0 += 1;
                count.1 += u32::from(predicted.is_some_and(|p| p == pose(&now, p.jumping)));
                continue;
            }
            let p = predicted.expect("not skipped");
            assert_eq!(
                p,
                pose(&now, p.jumping),
                "{map}, window {window}, from {from:?}"
            );
            seen += 1;
            all.hovering += u32::from(hovered);
            all.landings += u32::from(!from.grounded && now.grounded);
            all.stepped += u32::from(from.grounded && now.grounded && from.pos.y != now.pos.y);
            let cell = sim
                .cells()
                .get(from.pos.y.max(0) as usize * usize::from(sim.size().0) + from.pos.x as usize);
            all.in_liquid +=
                u32::from(cell.is_some_and(|c| {
                    tables.materials[usize::from(c.mat.0)].phase == Phase::Liquid
                }));
        }
        println!("{map}: {seen} of 90 windows compared");
        all.compared += seen;
    }
    println!("{all:?}, {single_ticks} single ticks exact");
    for ((map, why), (n, same)) in &skipped {
        println!("skipped {n} on {map}: {why} ({same} matched anyway)");
    }
    assert!(single_ticks > 14_000, "{single_ticks}");
    assert!(all.compared > 200, "{all:?}");
    assert!(all.hovering > 20 && all.landings > 5, "{all:?}");
    assert!(all.stepped > 5 && all.in_liquid > 0, "{all:?}");
}

/// Two bots fight the same match twice. The second time every seat is predicted from every tick,
/// several ways. Every checkpoint hash and the outcome must be the same.
#[test]
fn a_match_predicted_from_every_tick_is_the_same_match() {
    for (map, seed) in [("drowned_apothecary", 1), ("crystal_conduit", 2)] {
        let mut spec = MatchSpec::duel(map, seed, SeatKind::Bot(Tactical), SeatKind::Bot(Tactical));
        spec.max_ticks = 3_600;
        let plain = run_live(&spec, |_, _| true).expect("runs");
        let mut calls = 0u32;
        let mut moved = 0u32;
        let predicted = run_live(&spec, |sim, _| {
            for w in sim.artificers() {
                for b in [0, buttons::LEFT, buttons::RIGHT | buttons::HOVER] {
                    if let Some(p) = sim.predict_walk(w.id, &[b; AHEAD]) {
                        calls += 1;
                        moved += u32::from(p.pos != w.pos);
                    }
                }
            }
            true
        })
        .expect("runs");
        assert!(
            calls > 5_000 && moved > 2_000,
            "{map}: {calls} calls, {moved} moved"
        );
        assert_eq!(plain.trail, predicted.trail, "{map}: checkpoint hashes");
        assert_eq!(plain.outcome, predicted.outcome, "{map}");
        assert_eq!(plain.seats, predicted.seats, "{map}");
    }
}

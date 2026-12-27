//! How the Live Trial bots get along: on foot where there is ground, over a gap only with the fuel
//! for it, and never into a pit of their own accord.

use std::sync::Arc;

use agent::{BotKind, LiveBot, MatchInfo};
use sim::{
    Level, MatId, MatchInit, MatchMode, SeatId, Sim, SimEvent, Tables, TickInput, WindPreset,
};

const KINDS: [BotKind; 2] = [BotKind::Easy, BotKind::Tactical];

fn tables() -> Arc<Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

/// A bot at `x` 100 and somebody who stands still at `foe`, on ground at height 200 with nothing at
/// all in the given columns. Neither has a spell to cast.
fn arena(t: &Arc<Tables>, seed: u64, foe: u16, pit: std::ops::Range<usize>) -> (Sim, MatchInfo) {
    let (init, info) = setup(t, seed, foe, pit);
    (Sim::new(t.clone(), &init).unwrap(), info)
}

fn setup(
    t: &Arc<Tables>,
    seed: u64,
    foe: u16,
    pit: std::ops::Range<usize>,
) -> (MatchInit, MatchInfo) {
    let stone = (0..t.materials.len())
        .find(|&i| t.materials[i].name == "Stone")
        .map(|i| MatId(i as u8))
        .unwrap();
    let mut init = MatchInit::duel(seed, t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.config.sudden_death.calamity = None;
    init.level = Level::flat(640, 288);
    init.level.spawns = vec![(100, 192), (foe, 192)];
    for (i, cell) in init.level.cells.iter_mut().enumerate() {
        let (x, y) = (i % 640, i / 640);
        *cell = if y >= 200 && !pit.contains(&x) {
            stone
        } else {
            MatId::AIR
        };
    }
    for s in &mut init.seats {
        for i in 0..7 {
            *s.spellbook.slot_mut(i).unwrap().0 =
                content::starter::recipe(t, usize::from(i), "brush:Stone").unwrap();
        }
    }
    let info = MatchInfo::from_init(&init);
    (init, info)
}

/// Runs the bot for `ticks`: falls out of the map, the furthest it stood on the ground, and the
/// share of ticks on the ground in percent.
fn walk(sim: &mut Sim, info: &MatchInfo, kind: BotKind, ticks: u32) -> (u32, i32, u32) {
    let mut bot = LiveBot::new(kind, SeatId(0));
    let (mut out, mut far, mut ground, mut ev) = (0, 0, 0, vec![]);
    for _ in 0..ticks {
        let input = bot.input(sim, info);
        sim.tick_multi(&[input, TickInput::default()], &mut ev);
        out += ev
            .drain(..)
            .filter(|e| matches!(e, SimEvent::RingOut { artificer, .. } if artificer.0 == 0))
            .count() as u32;
        let me = sim.artificers()[0];
        if me.grounded {
            ground += 1;
            far = far.max(me.pos.x);
        }
    }
    (out, far, ground * 100 / ticks)
}

#[test]
fn a_bot_does_not_set_out_over_a_pit_it_cannot_cross() {
    let t = tables();
    for kind in KINDS {
        for seed in 1..=3 {
            let (mut sim, info) = arena(&t, seed, 600, 150..560);
            let (out, ..) = walk(&mut sim, &info, kind, 2400);
            assert_eq!(out, 0, "{kind:?} seed {seed} fell into the pit");
        }
    }
}

#[test]
fn a_bot_flies_over_a_gap_it_has_the_fuel_for() {
    let t = tables();
    for kind in KINDS {
        for seed in 1..=3 {
            let (mut sim, info) = arena(&t, seed, 600, 180..280);
            let (out, far, _) = walk(&mut sim, &info, kind, 1200);
            assert!(
                out == 0 && far > 290,
                "{kind:?} seed {seed}: {out} falls, came to {far}"
            );
        }
    }
}

#[test]
fn a_bot_walks_where_there_is_ground() {
    let t = tables();
    for kind in KINDS {
        let (mut sim, info) = arena(&t, 1, 600, 0..0);
        let (out, far, ground) = walk(&mut sim, &info, kind, 360);
        assert!(
            out == 0 && far > 300 && ground >= 90,
            "{kind:?}: came to {far}, {ground}% on foot"
        );
    }
}

/// A wall as high as a full tank just clears stands between the bot and somebody who doesn't move. Straight on there is no
/// way, and no shot either.
#[test]
fn a_bot_finds_its_way_over_a_wall_to_somebody_it_cannot_see() {
    let t = tables();
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    for kind in KINDS {
        let (init, info) = {
            let (mut init, _) = setup(&t, 1, 560, 0..0);
            for (i, cell) in init.level.cells.iter_mut().enumerate() {
                let (x, y) = (i % 640, i / 640);
                if (300..324).contains(&x) && y >= 70 {
                    *cell = stone;
                }
            }
            let info = MatchInfo::from_init(&init);
            (init, info)
        };
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let mut bot = LiveBot::new(kind, SeatId(0));
        let mut ev = vec![];
        let over = (0..1800).find(|_| {
            let input = bot.input(&sim, &info);
            sim.tick_multi(&[input, TickInput::default()], &mut ev);
            ev.clear();
            sim.artificers()[0].pos.x > 324
        });
        assert!(
            over.is_some(),
            "{kind:?} is still behind the wall after 30 s"
        );
    }
}

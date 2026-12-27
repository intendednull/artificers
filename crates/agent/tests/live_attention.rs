//! Whom the Live Trial bots have their mind on: nobody in the first seconds, and nobody is forgotten.

use std::sync::Arc;

use agent::{BotKind, LiveBot, MatchInfo};
use sim::{
    Level, MatId, MatchInit, MatchMode, SeatId, Sim, SimEvent, Tables, TeamId, TickInput,
    WindPreset,
};

const KINDS: [BotKind; 2] = [BotKind::Easy, BotKind::Tactical];

fn tables() -> Arc<Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

/// Open ground 1,024 px wide with a player at each of these places. Nobody can be knocked out, and all bring
/// the same spell, which hits and pushes nobody about.
fn arena(t: &Arc<Tables>, seed: u64, places: &[u16]) -> (Sim, MatchInfo) {
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    let mut init = MatchInit::duel(seed, t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.config.sudden_death.calamity = None;
    init.config.hp = 30_000;
    init.level = Level::flat(1024, 288);
    init.level.spawns = places.iter().map(|&x| (x, 192)).collect();
    for (i, cell) in init.level.cells.iter_mut().enumerate() {
        *cell = if i / 1024 >= 200 { stone } else { MatId::AIR };
    }
    while init.seats.len() < places.len() {
        init.seats.push(init.seats[0].clone());
    }
    for (i, s) in init.seats.iter_mut().enumerate() {
        s.team = TeamId(i as u8);
        for slot in 0..7 {
            *s.spellbook.slot_mut(slot).unwrap().0 =
                content::starter::recipe(t, usize::from(slot), "ball element:Acid").unwrap();
        }
    }
    let info = MatchInfo::from_init(&init);
    (Sim::new(t.clone(), &init).unwrap(), info)
}

#[test]
fn nobody_shoots_in_the_first_four_seconds() {
    let t = tables();
    for kind in KINDS {
        let (mut sim, info) = arena(&t, 1, &[400, 520]);
        let mut bots = [0, 1].map(|i| LiveBot::new(kind, SeatId(i)));
        let (mut first, mut ev) = (None, vec![]);
        while first.is_none() && sim.tick_count() < 600 {
            let now = sim.tick_count();
            let inputs = bots.each_mut().map(|b| b.input(&sim, &info));
            sim.tick_multi(&inputs, &mut ev);
            if ev.drain(..).any(|e| matches!(e, SimEvent::Cast { .. })) {
                first = Some(now);
            }
        }
        // And then they do.
        assert!(
            first.is_some_and(|tick| (240..360).contains(&tick)),
            "{kind:?}: first cast at {first:?}"
        );
    }
}

/// Two bots have each other at arm's length, and somebody stands still far away, out of sight. One
/// of the two goes there. The other stays where it is: a shot that strays that far is no company.
#[test]
fn one_bot_goes_looking_for_whoever_keeps_out_of_the_fight() {
    let t = tables();
    for kind in KINDS {
        let (mut sim, info) = arena(&t, 2, &[150, 230, 900]);
        let mut bots = [0, 1].map(|i| LiveBot::new(kind, SeatId(i)));
        let (mut ev, mut came) = (vec![], None);
        while came.is_none() && sim.tick_count() < 3_600 {
            let [a, b] = bots.each_mut().map(|b| b.input(&sim, &info));
            sim.tick_multi(&[a, b, TickInput::default()], &mut ev);
            ev.clear();
            let all = sim.artificers();
            let far = [0, 1].map(|i| (all[2].pos.x - all[i].pos.x).abs());
            if far.iter().any(|px| *px < 250) {
                came = Some((sim.tick_count(), far));
            }
        }
        let (tick, far) = came.unwrap_or_else(|| panic!("{kind:?}: nobody came in a minute"));
        println!("{kind:?}: one is there after {tick} ticks, {far:?} px away");
        // Four seconds of looking around and eight of quiet come first.
        assert!(tick >= 720, "{kind:?}: there after {tick} ticks already");
        assert!(
            far.iter().any(|px| *px > 450),
            "{kind:?}: both came, {far:?} px away after {tick} ticks"
        );
    }
}

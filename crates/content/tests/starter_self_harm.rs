//! A starter spell must not knock out a caster who aims it normally and then
//! walks away. Rules change under recipes that never move, so this casts every
//! starter spell. `cast_census` in the harness covers more angles and shows
//! the numbers.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, MatchMode, Sim, SimEvent, Tables, TickInput,
    WindPreset, buttons,
};
use std::sync::{Arc, OnceLock};

const ANGLES: [i32; 6] = [0, 10, 20, 30, 45, 60];
const POWERS: [u8; 2] = [60, 100];
/// Health of an ordinary player.
const KNOCKOUT: u32 = 120;
/// Starters that must also spare a caster who stands still: their danger
/// stays in one place for seconds.
const SPARE_STANDING: [&str; 1] = ["Caldera"];

fn tables() -> Arc<Tables> {
    static TABLES: OnceLock<Arc<Tables>> = OnceLock::new();
    TABLES
        .get_or_init(|| {
            Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
        })
        .clone()
}

/// Damage to the caster within eight seconds on level stone. They have more
/// health than any spell deals, so nothing is cut off.
fn self_harm(base: &Sim, degrees: i32, power: u8, walk: bool) -> u32 {
    let mut sim = base.clone();
    let mut events = vec![];
    for tick in 0..480 {
        let input = TickInput {
            aim: (degrees * 65536 / 360) as u16,
            buttons: if walk && tick >= 30 { buttons::LEFT } else { 0 },
            act: (tick == 0).then_some(Act::Cast { slot: 0, power }),
        };
        sim.tick_multi(&[input, TickInput::default()], &mut events);
    }
    let hurt = |e: &SimEvent| match e {
        SimEvent::InputRejected { reason, .. } => panic!("{reason:?}"),
        SimEvent::Damage {
            artificer: ArtificerId(0),
            amount,
            ..
        } => u32::from(*amount),
        _ => 0,
    };
    events.iter().map(hurt).sum()
}

fn check(book: usize) {
    let t = tables();
    let books = content::starter::books(&t).unwrap();
    let (book, names) = &books[book];
    let mut init = MatchInit::duel(11, &t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.config.hp = 1_000;
    init.level = Level::flat(512, 256);
    init.level.spawns = vec![(150, 199), (350, 199)];
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
        row.fill(if y >= 200 { stone } else { MatId::AIR });
    }
    let mut harsh = vec![];
    for (slot, name) in names.iter().enumerate() {
        // Alone in the first shortcut, so that every spell opens ready.
        let mut only = book.clone();
        for s in only.spells.iter_mut().chain(&mut only.ultimates) {
            s.0.clear();
        }
        let mut full = book.clone();
        only.spells[0] = full.slot_mut(slot as u8).unwrap().0.clone();
        init.seats[0].spellbook = only;
        let base = Sim::new(t.clone(), &init).unwrap();
        let walks: &[bool] = if SPARE_STANDING.contains(&name.as_str()) {
            &[true, false]
        } else {
            &[true]
        };
        for &walk in walks {
            for degrees in ANGLES {
                for power in POWERS {
                    let dealt = self_harm(&base, degrees, power, walk);
                    if dealt >= KNOCKOUT {
                        let how = if walk { "walking" } else { "standing" };
                        harsh.push(format!("{name} at {degrees} and {power}%, {how}: {dealt}"));
                    }
                }
            }
        }
    }
    assert!(harsh.is_empty(), "{harsh:#?}");
}

#[test]
fn ignis_spells_spare_a_caster_who_walks_away() {
    let books = content::starter::books(&tables()).unwrap();
    assert_eq!(books.len(), 5, "give a new starter book its own test");
    for name in SPARE_STANDING {
        assert!(books.iter().any(|b| b.1.iter().any(|n| n == name)));
    }
    check(0);
}

#[test]
fn volta_spells_spare_a_caster_who_walks_away() {
    check(1);
}

#[test]
fn vial_spells_spare_a_caster_who_walks_away() {
    check(2);
}

#[test]
fn geoclast_spells_spare_a_caster_who_walks_away() {
    check(3);
}

#[test]
fn zephyr_spells_spare_a_caster_who_walks_away() {
    check(4);
}

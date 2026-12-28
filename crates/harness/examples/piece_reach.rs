//! Which ready-made spells bring down which hanging pieces with one cast from a starting place?
//! Every spell of the five books, 24 directions, two powers, up to four starting places, twelve maps.
//! `cargo nextest run -p harness --example piece_reach --success-output final`
use sim::{Act, Needs, Sim, SimEvent, TickInput, TurnPhase};
use std::collections::{BTreeMap, BTreeSet};

fn main() {
    look(&std::env::args().nth(1).expect("the id of a map"));
}

fn look(id: &str) {
    let (tables, _) = harness::play::content().unwrap();
    let books = content::starter::books(&tables).unwrap();
    let levels = content::builtin::levels().unwrap();
    let map = &levels.iter().find(|(name, _)| *name == id).unwrap().1;
    // What fell, by the column where its last support gave way.
    let mut fell = BTreeMap::<i32, BTreeSet<String>>::new();
    let (mut casts, mut hits, mut hang, mut spells) = (0, 0, 0, BTreeSet::new());
    let mut places = BTreeSet::new();
    for (book, names) in &books {
        let mut worlds = BTreeMap::new();
        for seed in 0..12 {
            let seats = [0, 1].map(|i| content::LocalSeat {
                team: sim::TeamId(i),
                spellbook: book.clone(),
                skin: None,
            });
            let cfg = sim::MatchConfig::duel();
            let (start, blobs) = content::local_start(seed, cfg, map, &seats).unwrap();
            let init = content::resolve(&start, &blobs, &tables).unwrap();
            let mut s = Sim::new(tables.clone(), &init).unwrap();
            let mut events = vec![];
            while !matches!(s.needs(), Needs::Input(_)) || s.turn().phase != TurnPhase::Action {
                s.tick(TickInput::default(), &mut events);
            }
            let Needs::Input(seat) = s.needs() else {
                continue;
            };
            let me = s
                .artificers()
                .into_iter()
                .find(|a| a.seat == Some(seat))
                .unwrap();
            if worlds.len() < 4 {
                worlds.entry((me.pos.x, me.pos.y)).or_insert(s);
            }
        }
        for (place, world) in &worlds {
            places.insert(*place);
            hang = world.piece_counts()[0];
            for slot in 0..7u8 {
                for step in 0..24u32 {
                    for power in [50, 100] {
                        let mut s = world.clone();
                        let mut frame = TickInput {
                            aim: (step * 65536 / 24) as u16,
                            act: Some(Act::Cast { slot, power }),
                            ..Default::default()
                        };
                        casts += 1;
                        let mut events = vec![];
                        for _ in 0..420 {
                            if matches!(s.needs(), Needs::Finished(_)) {
                                break;
                            }
                            s.tick(frame, &mut events);
                            frame = TickInput::default();
                        }
                        let mut hit = false;
                        for e in &events {
                            if let SimEvent::SupportLost { at, .. } = e {
                                hit = true;
                                spells.insert(names[usize::from(slot)].clone());
                                fell.entry(i32::from(at.x) / 8 * 8)
                                    .or_default()
                                    .insert(names[usize::from(slot)].clone());
                            }
                        }
                        hits += usize::from(hit);
                    }
                }
            }
        }
    }
    println!(
        "REACH {id}: {hang} hang; {} places; {hits} of {casts} casts and {} of 35 spells bring something down",
        places.len(),
        spells.len()
    );
    for (x, names) in fell {
        println!("REACH   near x={x}: {names:?}");
    }
}

macro_rules! maps {
    ($($name:ident),*) => { $(#[test] fn $name() { look(stringify!($name)); })* };
}
maps!(
    gallows_bridges,
    drowned_apothecary,
    frozen_reliquary,
    powder_mill,
    crystal_conduit,
    alchemists_cistern,
    volcanic_forge,
    acid_catacombs,
    skyforge_aqueducts,
    obsidian_spire,
    belltower_foundry,
    sunken_orchard
);

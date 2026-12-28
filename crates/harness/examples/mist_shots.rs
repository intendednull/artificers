//! A duel in which one player casts one cloud of each kind, saved for the replay viewer.
#[path = "league/film.rs"]
mod film;

use sim::{Act, Needs, Sim, TickInput, TurnPhase};

const SPELLS: [&str; 7] = [
    "gas element:Slime",
    "gas element:ArcaneFlux",
    "gas element:Water",
    "gas element:Fire",
    "gas element:Acid",
    "gas",
    "gas element:Oil",
];

fn main() {
    let path = std::env::args().nth(1).unwrap();
    let (tables, _) = harness::play::content().unwrap();
    let map = content::builtin::levels().unwrap().into_iter().find(|(id, _)| *id == "gallows_bridges").unwrap().1;
    let mut book = tables.default_spellbook.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) { s.0.clear(); }
    for (i, spell) in SPELLS.iter().enumerate() {
        *book.slot_mut(i as u8).unwrap().0 = content::starter::recipe(&tables, i, spell).unwrap();
    }
    let seats = [0, 1].map(|i| content::LocalSeat { team: sim::TeamId(i), spellbook: book.clone(), skin: None });
    let mut cfg = sim::MatchConfig::duel();
    cfg.hp = 1000;
    cfg.wind = sim::WindPreset::Gusty;
    let (start, blobs) = content::local_start(4, cfg, &map, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &tables).unwrap();
    let mut s = Sim::new(tables.clone(), &init).unwrap();
    let (mut log, mut events, mut cast, mut wait) = (vec![], vec![], 0u8, 0);
    // The replay plays on until somebody has to act again, so stop exactly there.
    while s.tick_count() < 6000 && !(usize::from(cast) > SPELLS.len() && wait == 0 && matches!(s.needs(), Needs::Input(_))) {
        let mut frame = TickInput::default();
        if s.turn().phase == TurnPhase::Action {
            wait += 1;
            if wait == 30 {
                // Both players cast in turn, towards the middle, so that clouds meet.
                if usize::from(cast) < SPELLS.len() {
                    let right = s.turn().active_seat == Some(sim::SeatId(0));
                    frame.aim = if right { 3000 } else { 29768 };
                    frame.act = Some(Act::Cast { slot: cast, power: 100 });
                    println!("cue {} {}", s.tick_count(), SPELLS[usize::from(cast)]);
                } else {
                    frame.act = Some(Act::EndTurn);
                }
                cast += 1;
            }
        } else {
            wait = 0;
        }
        match s.needs() {
            Needs::Input(seat) => log.push((seat, s.turn().turn, frame)),
            Needs::Finished(_) => break,
            Needs::Nothing | Needs::All => {}
        }
        events.clear();
        s.tick(frame, &mut events);
        for e in &events {
            if matches!(e, sim::SimEvent::InputRejected { .. }) { println!("{} {e:?}", s.tick_count()); }
        }
        if s.tick_count() % 60 == 0
            && let Some(g) = s.gas_snapshot()
        {
            let sum = |v: &[u16]| v.iter().map(|&x| u64::from(x)).sum::<u64>();
            println!("t {} brine {} ether {} steam {} flame {} neutral {} miasma {} gust {}", s.tick_count(), sum(&g.brine), sum(&g.ether), sum(&g.steam), sum(&g.flame), sum(&g.neutral), sum(&g.miasma), sum(&g.gust));
        }
    }
    let bytes = film::save(&tables, &map, &init, &log, &["Pip", "Lark"], s.state_hash()).unwrap();
    std::fs::write(path, bytes).unwrap();
    println!("ticks {}", s.tick_count());
}

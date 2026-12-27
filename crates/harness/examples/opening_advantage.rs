//! Who wins when both Tactical books get to open on the same arena?
//! Simulations args: PART PARTS. Repeat with the same harness on both versions.
#[path = "damage_types/books.rs"]
mod books;
#[path = "league/shake.rs"]
mod shake;

use agent::{Bot, BotKind, Controller, MatchInfo};
use harness::play::{MatchSpec, SeatKind};
use sim::{MatchInit, Needs, Outcome, SeatId, Sim, SimEvent, Spellbook, Tables, TickInput};
use std::sync::Arc;

fn specialist(t: &Tables, spells: &[&str; 7], mixed: bool) -> Spellbook {
    let mut book = t.default_spellbook.clone();
    for (i, s) in spells.iter().enumerate() {
        let text = if mixed {
            s.to_string()
        } else {
            books::lava_only(s)
        };
        *book.slot_mut(i as u8).unwrap().0 = content::starter::recipe(t, i, &text).unwrap();
    }
    assert_eq!(sim::book_points(t, &book), 100);
    sim::validate_spellbook(t, &book).unwrap();
    book
}

// Each of the ten distinct book pairings appears 18 times across
// the 15 arenas. Both seat orders use the same seed and turn noise.
fn pairing(index: usize) -> (usize, usize) {
    let k = (index / 15 + 2 * (index % 15)) % 10;
    let a = k % 5;
    (a, (a + 1 + k / 5) % 5)
}

fn play(t: &Arc<Tables>, init: &MatchInit, shake: shake::Shake) -> (&'static str, u32, bool) {
    let mut sim = Sim::new(t.clone(), init).unwrap();
    let info = MatchInfo::from_init(init);
    let first = sim.turn().active_seat.unwrap();
    let team = init.seats[usize::from(first.0)].team;
    let mut controls: Vec<_> = (0..init.seats.len())
        .map(|i| Controller::new(SeatId(i as u8)))
        .collect();
    let mut events = vec![];
    let mut ko = false;
    let mut turns = 0;
    loop {
        if let Needs::Finished(outcome) = sim.needs() {
            let result = match outcome {
                Outcome::Win(w) if w == team => "first",
                Outcome::Win(_) => "second",
                Outcome::Draw => "draw",
            };
            return (result, turns, ko);
        }
        assert!(sim.tick_count() < 400_000, "unfinished duel");
        let turn = sim.turn().turn;
        turns = turns.max(turn + 1);
        events.clear();
        if let Needs::Input(s) = sim.needs() {
            let ctl = &mut controls[usize::from(s.0)];
            if ctl.wants_plan(&sim) {
                ctl.set_plan(&sim, &Bot::new(BotKind::Tactical, s).plan(&sim, &info));
            }
            // The league runner normally skips external shake for bots.
            let input = shake.apply(init.seed, u64::from(turn), ctl.input(&sim, &info));
            sim.tick(input, &mut events);
            ctl.observe(&events);
        } else {
            sim.tick(TickInput::default(), &mut events);
        }
        ko |= turn == 0
            && events
                .iter()
                .any(|e| matches!(e, SimEvent::Knockout { .. }));
    }
}

#[path = "opening_advantage/starts.rs"]
mod starts;
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let part: usize = args[1].parse().unwrap();
    let parts: usize = args[2].parse().unwrap();
    assert!(part < parts);
    if args.get(3).is_some_and(|x| x == "rosters") {
        return starts::rosters(part, parts, args[4].parse().unwrap());
    }
    if args.get(3).is_some_and(|x| x == "compare" || x == "hold") {
        return starts::compare(
            part,
            parts,
            args[4].parse().unwrap(),
            args[5].parse().unwrap(),
            &args[6..],
            args[3] == "hold",
        );
    }
    if args.get(3).is_some_and(|x| x == "starts") {
        return starts::scan(part, parts, args[4].parse().unwrap());
    }
    let (t, starters) = harness::play::content().unwrap();
    let bot = SeatKind::Bot(BotKind::Tactical);
    assert_eq!(starters.len(), 5);
    assert_eq!(content::builtin::LEVELS.len(), 15);
    for index in (part..180).step_by(parts) {
        let seed = 10401 + index as u64;
        let map = content::builtin::LEVELS[index % 15].0;
        let spec = MatchSpec::duel(map, seed, bot, bot);
        let (_, mut init, _) = harness::play::start(&spec).unwrap();
        let (a, b) = pairing(index);
        for (label, error, books) in [
            ("starter", "0,0", None),
            ("starter", "3,3", None),
            ("full", "0,0", Some(&books::FULL)),
            ("burst", "0,0", Some(&books::BURST)),
            ("full", "3,3", Some(&books::FULL)),
            ("burst", "3,3", Some(&books::BURST)),
        ] {
            if args.get(3).is_some_and(|s| s == "A") && (label == "starter" || error == "0,0") {
                continue;
            }
            if args.get(3).is_some_and(|s| s == "human") && error != "3,3" {
                continue;
            }
            let shake = shake::Shake::parse(error).unwrap();
            for swap in [false, true] {
                for (i, seat) in init.seats.iter_mut().enumerate() {
                    let left = (i == 0) != swap;
                    seat.spellbook = match books {
                        Some(rails) => specialist(&t, rails, left),
                        None => starters[if left { a } else { b }].clone(),
                    };
                }
                let (won, turns, ko) = play(&t, &init, shake);
                let opener = sim::first_seat(seed, 2).0;
                println!(
                    "open\t{label}\t{error}\t{seed}\t{map}\t{a}\t{b}\t{swap}\t{opener}\t{won}\t{turns}\t{ko}"
                );
            }
        }
    }
}

#[test]
fn every_pair_is_repeated_equally() {
    let mut counts = std::collections::BTreeMap::new();
    for index in 0..180 {
        let (a, b) = pairing(index);
        assert_ne!(a, b);
        *counts.entry((a.min(b), a.max(b))).or_insert(0) += 1;
    }
    assert_eq!(counts.len(), 10);
    assert!(counts.values().all(|n| *n == 18));
}

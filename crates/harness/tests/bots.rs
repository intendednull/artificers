//! E1: bot-versus-bot matches through `local_start` → `resolve` → `Lockstep` always end (no
//! softlock), replay to the same hash trail, and their controllers never send an input the sim
//! rejects. One test per (map, pairing) so nextest runs them in parallel.

use agent::BotKind::{Easy, Tactical};
use harness::play::{MatchSpec, SeatKind, run};

/// Per artificer, its casts that dealt no damage in a row: (spell, aim, power, position).
/// (spell, aim, power, caster position).
type Shot = (u8, u16, u8, [i32; 2]);

#[derive(Default)]
struct Shots {
    /// The cast of the current turn and whether it has dealt damage yet.
    open: Option<(sim::ArtificerId, Shot, bool)>,
    runs: Vec<(sim::ArtificerId, Shot, u32)>,
    turn: u32,
}

impl Shots {
    /// Returns the artificer that just completed a third identical fruitless cast.
    fn see(&mut self, sim: &sim::Sim, ev: &[sim::SimEvent]) -> Option<sim::ArtificerId> {
        let mut out = None;
        // Damage first: the tick that ends a turn still counts for its cast (as the bot's own
        // replay counts it).
        for e in ev {
            if let sim::SimEvent::Damage { artificer, .. } = *e
                && let Some(o) = self.open.as_mut()
                && o.0 != artificer
            {
                o.2 = true;
            }
        }
        if sim.turn().turn != self.turn {
            self.turn = sim.turn().turn;
            if let Some((w, key, dealt)) = self.open.take() {
                let k = self.runs.iter().position(|r| r.0 == w);
                match (k, dealt) {
                    (Some(k), false) if self.runs[k].1 == key => {
                        self.runs[k].2 += 1;
                        if self.runs[k].2 >= 3 {
                            out = Some(w);
                        }
                    }
                    (Some(k), false) => self.runs[k] = (w, key, 1),
                    (None, false) => self.runs.push((w, key, 1)),
                    (Some(k), true) => {
                        self.runs.remove(k);
                    }
                    (None, true) => {}
                }
            }
        }
        for e in ev {
            if let sim::SimEvent::Cast {
                artificer,
                slot,
                aim,
                power,
                ..
            } = *e
            {
                let pos = sim
                    .artificers()
                    .into_iter()
                    .find(|w| w.id == artificer)
                    .map_or([0, 0], |w| [w.pos.x, w.pos.y]);
                self.open = Some((artificer, (slot, aim, power, pos), false));
            }
        }
        out
    }
}

/// Turns of the Tactical bot, and those it spent on the spot without a cast.
#[derive(Default)]
struct Idle {
    /// Player, turn, where it began and whether it cast.
    open: Option<(sim::ArtificerId, u32, [i32; 2], bool)>,
    turns: u32,
    idle: u32,
}

impl Idle {
    fn see(&mut self, sim: &sim::Sim, ev: &[sim::SimEvent], tactical: impl Fn(u8) -> bool) {
        let t = sim.turn();
        let at = |id| {
            let all = sim.artificers();
            let found = all.into_iter().find(|w| w.id == id);
            found.map(|w| [w.pos.x, w.pos.y])
        };
        if let Some(open) = self.open.as_mut() {
            open.3 |= (ev.iter()).any(|e| matches!(e, sim::SimEvent::Cast { .. }));
        }
        if let Some((id, turn, from, cast)) = self.open
            && turn != t.turn
        {
            self.open = None;
            self.turns += 1;
            let near = |to: [i32; 2]| (0..2).all(|k| (to[k] - from[k]).abs() < 8);
            self.idle += u32::from(!cast && at(id).is_some_and(near));
        }
        if self.open.is_none()
            && t.phase == sim::TurnPhase::Action
            && let Some(id) = t.active_artificer.filter(|id| tactical(id.0))
            && let Some(from) = at(id)
        {
            self.open = Some((id, t.turn, from, false));
        }
    }
}

/// Per `matches` call (see the assertion there).
const MAX_N6_REPEATS: u32 = 10;
/// Turns in a hundred.
const MAX_IDLE_PCT: u32 = 35;

fn matches(map: &str, p1: SeatKind, p2: SeatKind, seeds: std::ops::Range<u64>) {
    let mut wins = [0u32; 2];
    let mut draws = 0;
    let mut repeats = 0u32;
    let mut idle = Idle::default();
    for seed in seeds {
        let spec = MatchSpec::duel(map, seed, p1, p2);
        let mut shots = Shots::default();
        idle.open = None;
        let r = run(&spec, |sim, ev, _| {
            let tactical = |seat: u8| [p1, p2][usize::from(seat)] == SeatKind::Bot(Tactical);
            idle.see(sim, ev, tactical);
            // INV-5/6/8 every tick (A4 fixed the INV-6 lava-crust finding; it fails again).
            if let Err(e) = sim.check_actors() {
                panic!("{map} seed {seed} tick {}: {e}", sim.tick_count());
            }
            // Tactical only: Easy aims with noise and never repositions by design.
            if let Some(w) = shots.see(sim, ev)
                && matches!([p1, p2][usize::from(w.0)], SeatKind::Bot(Tactical))
            {
                eprintln!(
                    "N6 {map} seed {seed} turn {}: {w:?} third identical fruitless shot",
                    sim.turn().turn + 1
                );
                repeats += 1;
            }
            true
        })
        .unwrap_or_else(|e| panic!("{map} seed {seed}: {e}"));
        let outcome = r
            .outcome
            .unwrap_or_else(|| panic!("{map} seed {seed}: no result after {} ticks", r.ticks));
        match outcome {
            sim::Outcome::Win(t) => wins[usize::from(t.0)] += 1,
            sim::Outcome::Draw => draws += 1,
        }
        assert!(r.replay_matches, "{map} seed {seed}: replay diverged");
        assert_eq!(
            r.trail.len() as u32,
            r.turns,
            "{map} seed {seed}: one hash per turn"
        );
        for (i, s) in r.seats.iter().enumerate() {
            // Regression (seat-0 bug): a bot seat with three or more turns casts at least once
            // (a single pass can be right: no cast beat passing that turn).
            if matches!([p1, p2][i], SeatKind::Bot(_)) && s.passes + s.casts >= 3 {
                assert!(s.casts > 0, "{map} seed {seed} seat {i} never cast: {s:?}");
            }
            assert_eq!(s.rejected_inputs, 0, "{map} seed {seed} seat {i}: {s:?}");
            assert_eq!(s.failed_steps, 0, "{map} seed {seed} seat {i}: {s:?}");
        }
    }
    eprintln!(
        "{map} {p1:?} vs {p2:?}: wins {wins:?}, draws {draws}, N6 repeats {repeats}, \
         idle {} of {} Tactical turns",
        idle.idle, idle.turns
    );
    // QA2 N6: Tactical fired the same fruitless shot from the same spot three turns running
    // 302 times over this suite before it learned to reposition (gallows Easy v Tactical: 115);
    // 17 after. A stateless bot with nowhere reachable to go may still repeat.
    assert!(
        repeats <= MAX_N6_REPEATS,
        "{map} {p1:?} vs {p2:?}: {repeats} third-in-a-row identical fruitless Tactical shots"
    );
    // It used to stand still for more than half of its turns, on every map: nothing reached, and it took a
    // walk that stopped short of its goal for a failure.
    assert!(
        idle.idle * 100 <= MAX_IDLE_PCT * idle.turns,
        "{map} {p1:?} vs {p2:?}: Tactical stood still for {} of {} turns",
        idle.idle,
        idle.turns
    );
}

#[test]
fn easy_vs_tactical_drowned_apothecary() {
    matches(
        "drowned_apothecary",
        SeatKind::Bot(Easy),
        SeatKind::Bot(Tactical),
        0..20,
    );
}

#[test]
fn easy_vs_tactical_gallows_bridges() {
    matches(
        "gallows_bridges",
        SeatKind::Bot(Easy),
        SeatKind::Bot(Tactical),
        0..20,
    );
}

#[test]
fn tactical_vs_easy_both_maps() {
    for map in ["drowned_apothecary", "gallows_bridges"] {
        matches(map, SeatKind::Bot(Tactical), SeatKind::Bot(Easy), 100..110);
    }
}

/// Regression (seat-0 bug): in mirror matches both seats fight. Per match, a seat with three or
/// more turns casts; over the seeds, each seat casts at least half as often as the other (seat
/// 0 never casting made seat 1 win every game).
#[test]
fn mirrors_both_seats_cast() {
    for map in ["drowned_apothecary", "gallows_bridges"] {
        for kind in [Easy, Tactical] {
            let mut totals = [0u32; 2];
            for seed in 0..6 {
                let spec = MatchSpec::duel(map, seed, SeatKind::Bot(kind), SeatKind::Bot(kind));
                let r = run(&spec, |_, _, _| true).expect("runs");
                for (i, s) in r.seats.iter().enumerate() {
                    totals[i] += s.casts;
                    assert!(
                        s.casts > 0 || s.casts + s.passes < 3,
                        "{map} {kind:?} seed {seed} seat {i} never cast: {:?}",
                        r.seats
                    );
                }
            }
            assert!(
                totals[0] * 2 >= totals[1] && totals[1] * 2 >= totals[0],
                "{map} {kind:?}: casts per seat {totals:?}"
            );
            eprintln!("{map} {kind:?} mirror: casts per seat {totals:?}");
        }
    }
}

#[test]
fn mirrors_and_passers_terminate() {
    for map in ["drowned_apothecary", "gallows_bridges"] {
        matches(map, SeatKind::Bot(Easy), SeatKind::Bot(Easy), 200..205);
        matches(
            map,
            SeatKind::Bot(Tactical),
            SeatKind::Bot(Tactical),
            300..305,
        );
        // A seat that never casts: the match still ends (sudden death or round limit).
        matches(map, SeatKind::Pass, SeatKind::Bot(Easy), 400..402);
        matches(map, SeatKind::Pass, SeatKind::Pass, 500..501);
    }
}

/// Same spec, same match: bots and controllers are deterministic.
#[test]
fn matches_are_reproducible() {
    let spec = MatchSpec::duel(
        "gallows_bridges",
        9,
        SeatKind::Bot(Tactical),
        SeatKind::Bot(Easy),
    );
    let a = run(&spec, |_, _, _| true).expect("runs");
    let b = run(&spec, |_, _, _| true).expect("runs");
    assert_eq!(a.trail, b.trail);
    assert_eq!(a.events.since(0), b.events.since(0));
    let other = run(&MatchSpec { seed: 10, ..spec }, |_, _, _| true).expect("runs");
    assert_ne!(a.trail, other.trail);
}

// Require the bots to actually combine components in each starter book.
// Stencils, Idle choices and a price threshold cannot manufacture coverage.
fn combined(t: &sim::Tables, book: &sim::Spellbook, slot: u8) -> bool {
    let (spell, _) = book.slot(slot).unwrap();
    assert!(!agent::aim::is_ultimate(t, book, slot));
    sim::rune_activity(t, &spell.0)
        .into_iter()
        .filter(|a| *a)
        .count()
        >= 3
}

/// Tactical plays all seven shortcuts with current starter recipes. Every
/// match must end with zero rejected inputs and matching replay trails.
#[test]
fn tactical_uses_combined_workshop_spells_across_starter_books() {
    let pairs = [
        ("Ignis", "Volta"),
        ("Volta", "Vial"),
        ("Vial", "Geoclast"),
        ("Geoclast", "Ignis"),
    ];
    let mut book_combos = [0u32; 4]; // Ignis, Volta, Vial, Geoclast
    let book_idx = |name: &str| match name {
        "Ignis" => 0,
        "Volta" => 1,
        "Vial" => 2,
        "Geoclast" => 3,
        _ => unreachable!(),
    };
    let (tables, books) = harness::play::content().unwrap();
    for (b1, b2) in pairs {
        let pair = [b1, b2].map(|name| books.iter().find(|b| b.name == name).unwrap());
        let mut pair_combos = [0u32; 2];
        // Use 240 HP across even & odd seeds so both books get Turn-1 starts and matches reach
        // later rounds where other shortcuts can cover a cooldown.
        for (map, seed) in [
            ("gallows_bridges", 2u64),
            ("gallows_bridges", 4),
            ("gallows_bridges", 5),
            ("drowned_apothecary", 8),
        ] {
            let mut spec =
                MatchSpec::duel(map, seed, SeatKind::Bot(Tactical), SeatKind::Bot(Tactical));
            spec.config.hp = 240;
            spec.books = vec![Some(b1.into()), Some(b2.into())];
            let mut combo_casts = [0u32; 2];
            let mut slot_casts = [0u32; sim::SLOTS];
            let r = run(&spec, |sim, ev, _| {
                if let Err(e) = sim.check_actors() {
                    panic!("{b1} vs {b2} seed {seed} tick {}: {e}", sim.tick_count());
                }
                for e in ev {
                    if let sim::SimEvent::Cast {
                        artificer, slot, ..
                    } = *e
                    {
                        let s = usize::from(slot);
                        if s < sim::SLOTS {
                            slot_casts[s] += 1;
                        }
                        let seat = usize::from(artificer.0); // One artificer per seat in this duel.
                        if combined(&tables, pair[seat], slot) {
                            combo_casts[seat] += 1;
                        }
                    }
                }
                true
            })
            .unwrap_or_else(|e| panic!("{b1} vs {b2} seed {seed}: {e}"));
            assert!(r.outcome.is_some(), "{b1} vs {b2} seed {seed}: no outcome");
            assert!(
                r.replay_matches,
                "{b1} vs {b2} seed {seed}: replay diverged"
            );
            for (i, s) in r.seats.iter().enumerate() {
                assert_eq!(
                    s.rejected_inputs, 0,
                    "{b1} vs {b2} seed {seed} seat {i}: {s:?}"
                );
                assert_eq!(
                    s.failed_steps, 0,
                    "{b1} vs {b2} seed {seed} seat {i}: {s:?}"
                );
            }
            pair_combos[0] += combo_casts[0];
            pair_combos[1] += combo_casts[1];
            book_combos[book_idx(b1)] += combo_casts[0];
            book_combos[book_idx(b2)] += combo_casts[1];
            eprintln!(
                "{b1} vs {b2} seed {seed}: outcome {:?}, turns {}, slot_casts {:?}, combo_casts {:?}",
                r.outcome, r.turns, slot_casts, combo_casts
            );
        }
        assert!(
            pair_combos[0] + pair_combos[1] >= 1,
            "{b1} vs {b2}: expected combined spells across seeds (got {pair_combos:?})"
        );
    }
    eprintln!("book combo totals [Ignis, Volta, Vial, Geoclast] = {book_combos:?}");
    for (i, name) in ["Ignis", "Volta", "Vial", "Geoclast"].iter().enumerate() {
        assert!(
            book_combos[i] >= 1,
            "{name} never cast a combined spell across Tactical matches ({book_combos:?})"
        );
    }
}

/// Tactical plays the reactive-gas `Zephyr` starter book cleanly: casts gas and combined spells
/// with zero invariant violations, zero rejected inputs, and matching replay trails.
#[test]
fn tactical_plays_zephyr_gas_and_combined_spells() {
    let (tables, books) = harness::play::content().unwrap();
    let zephyr = books
        .iter()
        .find(|b| b.name == "Zephyr")
        .expect("Zephyr starter book");
    let mut gas_casts = 0u32;
    let mut combo_casts = 0u32;
    for (opponent, map, seed, zephyr_seat) in [
        ("Ignis", "gallows_bridges", 2u64, 0usize),
        ("Volta", "drowned_apothecary", 5u64, 1usize),
        ("Vial", "gallows_bridges", 8u64, 0usize),
        ("Geoclast", "drowned_apothecary", 11u64, 1usize),
    ] {
        let mut spec = MatchSpec::duel(map, seed, SeatKind::Bot(Tactical), SeatKind::Bot(Tactical));
        spec.config.hp = 240;
        spec.books = if zephyr_seat == 0 {
            vec![Some("Zephyr".into()), Some(opponent.into())]
        } else {
            vec![Some(opponent.into()), Some("Zephyr".into())]
        };
        let mut slot_casts = [0u32; sim::SLOTS];
        let r = run(&spec, |sim, ev, _| {
            if let Err(e) = sim.check_actors() {
                panic!(
                    "Zephyr vs {opponent} seed {seed} tick {}: {e}",
                    sim.tick_count()
                );
            }
            for e in ev {
                if let sim::SimEvent::Cast {
                    artificer, slot, ..
                } = *e
                    && usize::from(artificer.0) == zephyr_seat
                {
                    let s = usize::from(slot);
                    if s < sim::SLOTS {
                        slot_casts[s] += 1;
                    }
                    if zephyr.slot(slot).is_some_and(|(spell, _)| {
                        spell
                            .0
                            .iter()
                            .any(|r| tables.modules[usize::from(r.module)].id == "gas")
                    }) {
                        gas_casts += 1;
                    }
                    if combined(&tables, zephyr, slot) {
                        combo_casts += 1;
                    }
                }
            }
            true
        })
        .unwrap_or_else(|e| panic!("Zephyr vs {opponent} seed {seed}: {e}"));
        assert!(
            r.outcome.is_some(),
            "Zephyr vs {opponent} seed {seed}: no outcome"
        );
        assert!(
            r.replay_matches,
            "Zephyr vs {opponent} seed {seed}: replay diverged"
        );
        for (i, s) in r.seats.iter().enumerate() {
            assert_eq!(
                s.rejected_inputs, 0,
                "Zephyr vs {opponent} seed {seed} seat {i}: {s:?}"
            );
            assert_eq!(
                s.failed_steps, 0,
                "Zephyr vs {opponent} seed {seed} seat {i}: {s:?}"
            );
        }
        eprintln!(
            "Zephyr vs {opponent} ({map} seed {seed}, seat {zephyr_seat}): outcome {:?}, turns {}, slot_casts {slot_casts:?}",
            r.outcome, r.turns
        );
    }
    assert!(
        gas_casts >= 1,
        "Zephyr never cast a gas rune spell across Tactical matches"
    );
    assert!(
        combo_casts >= 1,
        "Zephyr never cast a combined spell across Tactical matches"
    );
}

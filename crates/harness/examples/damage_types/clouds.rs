//! Matched SIM 43/44 panel. Positional arguments in damage_types:
//! clouds PART PARTS FIRST_SEED [shots|games|gates].
use super::*;
#[path = "books.rs"]
mod books;
#[path = "../league/shake.rs"]
mod shake;

const CLOUDS: [&str; 7] = [
    "ball on_impact gas element:Acid",
    "ball on_impact gas element:Electricity",
    "ball on_impact gas element:Slime",
    "ball on_impact gas element:Fire",
    "ball on_impact liquid:Lava gas element:Acid",
    "ball element:Acid on_impact gas element:Electricity",
    "line element:Electricity range_up",
];

fn book(t: &Tables, recipes: &[&str; 7], lava: bool) -> sim::Spellbook {
    let mut b = t.default_spellbook.clone();
    for (i, &s) in recipes.iter().enumerate() {
        let text = if lava {
            books::lava_only(s)
        } else {
            s.to_owned()
        };
        let r = content::starter::recipe(t, i, &text).unwrap();
        assert!(
            sim::rune_activity(t, &r.0)[..r.0.len()].iter().all(|a| *a),
            "{text}"
        );
        *b.slot_mut(i as u8).unwrap().0 = r;
    }
    assert_eq!(sim::book_points(t, &b), 100);
    sim::validate_spellbook(t, &b).unwrap();
    b
}

// First four themed books, then each of the five starters.
fn catalog(t: &Tables) -> Vec<sim::Spellbook> {
    let mut books = vec![
        book(t, &CLOUDS, false),
        book(t, &books::FULL, true),
        book(t, &books::BURST, false),
        book(t, &books::FULL, false),
    ];
    books.extend(content::starter::books(t).unwrap().into_iter().map(|b| b.0));
    books.push(book(t, &books::BURST, true));
    books
}

fn bout(
    t: &Arc<Tables>,
    init: &MatchInit,
    tag: &str,
    map: &str,
    turns: bool,
    side: usize,
    opponent: usize,
) {
    let info = MatchInfo::from_init(init);
    let mut sim = Sim::new(t.clone(), init).unwrap();
    let mut live = [SeatId(0), SeatId(1)].map(|s| agent::LiveBot::new(BotKind::Tactical, s));
    let mut ctl = [SeatId(0), SeatId(1)].map(Controller::new);
    let error = shake::Shake::parse("3,3").unwrap();
    let mut ev = vec![];
    let mut ko = false;
    let mut casts = [0; 2];
    let mut types = [[0u32; 6]; 2];
    let winner = loop {
        if let Needs::Finished(outcome) = sim.needs() {
            break match outcome {
                sim::Outcome::Draw => "draw",
                sim::Outcome::Win(team) if team == init.seats[side].team => "win",
                _ => "loss",
            };
        }
        assert!(sim.tick_count() < 400000);
        let turn = sim.turn().turn;
        ev.clear();
        if turns {
            if let Needs::Input(s) = sim.needs() {
                let c = &mut ctl[usize::from(s.0)];
                if c.wants_plan(&sim) {
                    c.set_plan(&sim, &Bot::new(BotKind::Tactical, s).plan(&sim, &info));
                }
                sim.tick(
                    error.apply(init.seed, u64::from(turn), c.input(&sim, &info)),
                    &mut ev,
                );
                c.observe(&ev);
            } else {
                sim.tick(TickInput::default(), &mut ev);
            }
        } else {
            let actions = live.each_mut().map(|b| b.input(&sim, &info));
            sim.tick_multi(&actions, &mut ev);
        }
        for e in &ev {
            match *e {
                SimEvent::Cast { artificer, .. } => casts[usize::from(artificer.0)] += 1,
                SimEvent::Damage {
                    artificer,
                    kind,
                    amount,
                    ..
                } => types[usize::from(artificer.0)][kind as usize] += u32::from(amount),
                SimEvent::Knockout { .. } if turns && turn == 0 => ko = true,
                _ => {}
            }
        }
    };
    let mode = if turns { "turns" } else { "live" };
    println!(
        "bout\t{tag}\t{mode}\t{}\t{map}\t{side}\t{opponent}\t{winner}\t{ko}\t{}\t{}\t{:?}\t{:?}",
        init.seed,
        casts[side],
        casts[1 - side],
        types[side],
        types[1 - side]
    );
}

fn shot_recipes(points: u16, set: &str, e: &str) -> Vec<(&'static str, String)> {
    // The paid Line starts during the stream, after the mist has formed.
    let count = match points {
        42 => 2,
        64 => 4,
        100 => 7,
        _ => unreachable!(),
    };
    let levels = (points - 16 - 10 * count) / 2;
    let mut bolt = "ball range_up on_impact".to_string();
    for i in 0..count {
        bolt.push_str(&format!(" gas element:{e}"));
        for _ in (i..levels).step_by(usize::from(count)) {
            bolt.push_str(" size_up");
        }
    }
    bolt.push_str(" short_fuse line element:Electricity");
    vec![
        ("alone", fill(set, &[e; 3])),
        ("bolt", bolt),
        ("pool", layers(points, false, "Lava", e)),
        ("steam", fill(&overlap(points), &[e, "Water", e])),
        ("flame", fill(&overlap(points), &[e, "Fire", e])),
    ]
}

fn panel(t: &Arc<Tables>, part: usize, parts: usize, seed: u64) {
    let mut idx = 0;
    for &(points, set) in SETS {
        for element in ["Acid", "Electricity", "Slime", "Fire"] {
            for (label, text) in shot_recipes(points, set, element) {
                let r = content::starter::recipe(t, 0, &text).unwrap();
                assert_eq!(sim::spell_points(t, &r.0), points, "{text}");
                for turns in [false, true] {
                    for s in seed..seed + 8 {
                        idx += 1;
                        if idx % parts != part {
                            continue;
                        }
                        let base = world(t, &text, 100, turns, s).unwrap();
                        let mut best = Dealt::default();
                        for (angle, power) in [
                            (0, 100),
                            (5, 100),
                            (10, 87),
                            (15, 74),
                            (20, 61),
                            (25, 61),
                            (45, 50),
                            (55, 48),
                            (70, 61),
                        ] {
                            let one = cast(&base, angle, power, turns, false).0;
                            if one.all() > best.all() {
                                best = one;
                            }
                        }
                        let vals = ["Blast", "Burn", "Corrode", "Shock", "Choke"]
                            .map(|k| best.world.get(k).copied().unwrap_or(0));
                        let mode = if turns { "turns" } else { "live" };
                        println!(
                            "cloud\t{s}\t{mode}\t{points}\t{element}\t{label}\t{}\t{vals:?}\t{text}",
                            best.all()
                        );
                    }
                }
            }
        }
    }
}

pub(super) fn run(t: &Arc<Tables>, part: usize, parts: usize, seed: u64, group: &str) {
    if group == "shots" {
        return panel(t, part, parts, seed);
    }
    let all = catalog(t);
    let levels = content::builtin::levels().unwrap();
    let mut i = 0;
    for n in 0..180 {
        let (map, level) = &levels[n % levels.len()];
        let mut init = MatchInit::duel(seed + n as u64, t);
        init.level = level.to_sim();
        let peer = |own: usize| 4 + (own + 1 + (n / levels.len() + n % levels.len()) % 4) % 5;
        for (tag, a, b) in [
            ("lava", 0, 1),
            ("burst", 0, 2),
            ("Volta", 5, peer(1)),
            ("Zephyr", 8, peer(4)),
            ("pool-gate", 3, 1),
            ("burst-gate", 2, 9),
        ] {
            if group != "all" && (tag.ends_with("gate") != (group == "gates")) {
                continue;
            }
            for turns in [true, false] {
                if !turns && (n >= 90 || tag.ends_with("gate")) {
                    continue;
                }
                i += 1;
                if i % parts != part {
                    continue;
                }
                init.config.mode = if turns {
                    MatchMode::Duel
                } else {
                    MatchMode::Live
                };
                for side in 0..2 {
                    init.seats[side].spellbook = all[a].clone();
                    init.seats[1 - side].spellbook = all[b].clone();
                    bout(t, &init, tag, map, turns, side, b);
                }
            }
        }
    }
}

#[test]
fn prices_and_peer_rotation() {
    let (t, _) = harness::play::content().unwrap();
    assert_eq!(catalog(&t).len(), 10);
    for &(points, set) in SETS {
        for e in ["Acid", "Electricity", "Slime", "Fire"] {
            for (_, text) in shot_recipes(points, set, e) {
                let rail = content::starter::recipe(&t, 0, &text).unwrap().0;
                assert!(
                    sim::rune_activity(&t, &rail)[..rail.len()]
                        .iter()
                        .all(|a| *a),
                    "{text}"
                );
                assert_eq!(sim::spell_points(&t, &rail), points, "{text}");
            }
        }
    }
}

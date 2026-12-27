//! The lobby's aiming tips, fired as the lobby shows them, from today's starting places on every map.
//!
//! `cargo run -p ui --example opening_tips` prints every shot, `-- --search` measures new tips after a change of
//! starting places, recipes or rules (about ten minutes on four cores). CI runs the tests in here: a tip hits from
//! both ledges, also a little beside, and never hurts the caster. docs/playtest/opening-guides.md has the results.

use sim::{Act, MatchConfig, Needs, Sim, SimEvent, TeamId, TickInput};
use std::sync::Arc;
use ui::{Catalog, UiAction, docs::LevelDoc, ids, model::OpeningMove, shell::HeadlessShell};

/// What a card tells the player to do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Advice {
    /// "Try 42° · 100%", or after a step towards the rival "Step in · 44° full".
    Lob { step: bool, degrees: i32, power: u8 },
    /// "Aim straight at them": with the pointer on the rival, however hard.
    Straight,
}

fn read(tip: &str) -> Option<Advice> {
    if tip == "Aim straight at them" {
        return Some(Advice::Straight);
    }
    if let Some(step) = tip.strip_prefix("Step in · ") {
        return Some(Advice::Lob {
            step: true,
            degrees: step.strip_suffix("° full")?.parse().ok()?,
            power: 100,
        });
    }
    let (degrees, power) = tip.strip_prefix("Try ")?.split_once("° · ")?;
    Some(Advice::Lob {
        step: false,
        degrees: degrees.parse().ok()?,
        power: power.strip_suffix('%')?.parse().ok()?,
    })
}

fn opening(
    t: &Arc<sim::Tables>,
    level: &content::LevelData,
    book: &sim::Spellbook,
    seed: u64,
    config: MatchConfig,
) -> Sim {
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, t).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut events = Vec::new();
    for _ in 0..180 {
        if matches!(sim.needs(), Needs::Input(_)) {
            return sim;
        }
        events.clear();
        sim.tick(TickInput::default(), &mut events);
    }
    panic!("opening turn unavailable");
}

/// Elevation in 65536ths of a turn, positive upwards.
const fn turn(degrees: i32) -> i32 {
    degrees * 65_536 / 360
}

/// One cast towards the rival and three seconds after it: damage to them and to the caster.
fn cast(sim: &Sim, slot: u8, elevation: i32, power: u8) -> (u32, u32) {
    let mut sim = sim.clone();
    let me = sim.turn().active_artificer.unwrap();
    let all = sim.artificers();
    let from = all.iter().find(|a| a.id == me).unwrap();
    let foe = all.iter().find(|a| a.id != me).unwrap();
    assert_eq!(from.cooldowns[usize::from(slot)], 0);
    let aim = if from.pos.x < foe.pos.x {
        elevation
    } else {
        32_768 - elevation
    } as u16;
    let (mut them, mut us) = (0, 0);
    let mut events = Vec::new();
    let mut fired = false;
    for tick in 0..180 {
        events.clear();
        sim.tick(
            TickInput {
                aim,
                act: (tick == 0).then_some(Act::Cast { slot, power }),
                ..TickInput::default()
            },
            &mut events,
        );
        for ev in &events {
            match *ev {
                SimEvent::Cast {
                    artificer, slot: s, ..
                } if artificer == me && s == slot => fired = true,
                SimEvent::Damage {
                    artificer, amount, ..
                } if artificer == me => us += u32::from(amount),
                SimEvent::Damage { amount, .. } => them += u32::from(amount),
                SimEvent::InputRejected { .. } => panic!("opening rejected"),
                _ => {}
            }
        }
    }
    assert!(fired);
    (them, us)
}

/// Walks towards the rival, 20 ticks as a card with Step says, and rests for six.
fn step_in(sim: &Sim, ticks: u32) -> Sim {
    let mut ready = sim.clone();
    let me = ready.turn().active_artificer.unwrap();
    let x = |mine: bool| {
        let all = ready.artificers();
        all.iter().find(|a| (a.id == me) == mine).unwrap().pos.x
    };
    let toward = if x(true) < x(false) {
        sim::buttons::RIGHT
    } else {
        sim::buttons::LEFT
    };
    let mut events = Vec::new();
    for tick in 0..ticks + 6 {
        events.clear();
        ready.tick(
            TickInput {
                buttons: if tick < ticks { toward } else { 0 },
                ..TickInput::default()
            },
            &mut events,
        );
    }
    ready
}

/// Seeds on which either ledge opens, then fresh ones for the best candidates.
const ENDS: [u64; 2] = [7, 42];
const FRESH: [u64; 6] = [500, 501, 620, 621, 622, 623];
/// How far beside the tip a shot must still hit, in degrees.
const ROOM: i32 = 2;
/// Arenas and books whose card names a shot. The others give advice or name something in the arena.
const TIPS: usize = 43;

/// The angle with the most room around it: it hits from both ledges and never hurts the caster, on the
/// fresh seeds as well. Full power first, which is the easiest to repeat, and standing still first.
fn search() {
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let books: Vec<_> = (content::starter::books(&t).unwrap().into_iter())
        .map(|(book, _)| book)
        .filter(|b| ["Ignis", "Volta", "Vial", "Geoclast"].contains(&b.name.as_str()))
        .collect();
    assert_eq!(books.len(), 4);
    let levels = content::builtin::levels().unwrap();
    std::thread::scope(|scope| {
        for (id, level) in &levels {
            let (t, books) = (&t, &books);
            scope.spawn(move || {
                for book in books {
                    let (cfg, _) = lobby(t, books, level, book);
                    println!("{}", best(t, id, level, book, &cfg));
                }
            });
        }
    });
}

fn best(
    t: &Arc<sim::Tables>,
    id: &str,
    level: &content::LevelData,
    book: &sim::Spellbook,
    cfg: &MatchConfig,
) -> String {
    // The spell the card names, standing, after a step, or after a longer walk; then the others.
    let mut ways: Vec<(u32, u8, u8)> = [100, 90, 80, 70].map(|p| (0, 2, p)).to_vec();
    ways.push((20, 2, 100));
    ways.extend([0, 1, 3, 4, 5, 6].map(|slot| (0, slot, 100)));
    ways.extend([40, 60, 80].map(|ticks| (ticks, 2, 100)));
    ways.extend([0, 1, 3, 4, 5, 6].map(|slot| (20, slot, 100)));
    for (walk, slot, power) in ways {
        let at = |seeds: &[u64]| -> Vec<Sim> {
            (seeds.iter())
                .map(|&seed| opening(t, level, book, seed, cfg.clone()))
                .map(|sim| step_in(&sim, walk))
                // Whoever fell into the lava has no shot, and their turn is over.
                .filter(|s| s.turn().active_artificer.is_some())
                .collect()
        };
        let (ends, fresh) = (at(&ENDS), at(&FRESH));
        if ends.len() < ENDS.len() || fresh.len() < FRESH.len() {
            continue;
        }
        let ready = |s: &Sim| {
            let me = s.turn().active_artificer.unwrap();
            let all = s.artificers();
            let me = all.iter().find(|a| a.id == me).unwrap();
            me.cooldowns[usize::from(slot)] == 0 && matches!(s.needs(), Needs::Input(_))
        };
        if !ends.iter().chain(&fresh).all(ready) {
            continue;
        }
        let side = |s: &Sim| s.turn().active_artificer.unwrap();
        assert_ne!(side(&ends[0]), side(&ends[1]), "both ledges open");
        // Damage, the smallest of all these openings; 0 for a miss or a hurt caster.
        let shot = |sims: &[Sim], angle, power| {
            let mut least = u32::MAX;
            for s in sims {
                match cast(s, slot, turn(angle), power) {
                    (them @ 1.., 0) => least = least.min(them),
                    _ => return 0,
                }
            }
            least
        };
        let (low, high) = (-10, 75);
        let hits: Vec<u32> = (low..=high).map(|a| shot(&ends, a, power)).collect();
        let good = |a: i32| a >= low && a <= high && hits[(a - low) as usize] > 0;
        let room = |a: i32| (0..12).take_while(|d| good(a - d) && good(a + d)).count() as i32 - 1;
        let mut found: Vec<_> = (low..=high)
            .filter(|&a| room(a) >= ROOM)
            .map(|a| (room(a).min(5), hits[(a - low) as usize], a))
            .collect();
        found.sort_by(|a, b| b.cmp(a));
        for &(room, damage, angle) in found.iter().take(12) {
            if (-ROOM..=ROOM).all(|d| shot(&fresh, angle + d, power) > 0)
                && shot(&fresh, angle, power - 4) > 0
            {
                return format!(
                    "TIP {id} {}: walk {walk}, shortcut {}, {angle} at {power}, room {room}, damage {damage}",
                    book.name,
                    slot + 1
                );
            }
        }
    }
    format!("NONE {id} {}", book.name)
}

/// What Quick Duel sets up for this arena, and the Attack card it shows with this book.
fn lobby(
    t: &Arc<sim::Tables>,
    books: &[sim::Spellbook],
    level: &content::LevelData,
    book: &sim::Spellbook,
) -> (MatchConfig, OpeningMove) {
    let mut catalog = Catalog::stub();
    catalog.tables = t.clone();
    catalog.presets = books.to_vec();
    catalog.arenas = vec![(level.meta.title.clone(), LevelDoc::from_level_data(level))];
    let mut sh = HeadlessShell::with_catalog(Arc::new(catalog));
    sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
    sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
    sh.act(UiAction::Select {
        id: ids::SELECT_LOBBY_MAP.id(),
        option: level.meta.title.clone(),
    });
    sh.act(UiAction::Select {
        id: ids::SELECT_LOBBY_SPELLBOOK.at(0).unwrap(),
        option: format!("{} · ready-made", book.name),
    });
    let cfg = sh.model.room().unwrap().lobby.config.clone();
    assert_eq!(cfg.gravity, level.meta.gravity().unwrap());
    assert_eq!(cfg.wind, level.meta.wind());
    assert_eq!(sh.model.lobby_book(), Some(book));
    (cfg, sh.model.lobby_openers().unwrap()[0])
}

/// Every way a player may follow the tip and still has to hit: `(walk, elevation, power)`.
fn ways(advice: Advice) -> Vec<(u32, i32, u8)> {
    match advice {
        // Across the arena the rival is less than two degrees tall.
        Advice::Straight => [100, 88, 76]
            .into_iter()
            .flat_map(|power| [0, turn(1) / 3, turn(1) * 2 / 3].map(|e| (0, e, power)))
            .collect(),
        Advice::Lob {
            step,
            degrees,
            power,
        } => {
            let walks: &[u32] = if step { &[20, 14, 26] } else { &[0] };
            let mut all: Vec<_> = (-ROOM..=ROOM)
                .map(|d| (walks[0], turn(degrees + d), power))
                .collect();
            all.push((walks[0], turn(degrees), power - 4));
            all.push((walks[0], turn(degrees), (power + 4).min(100)));
            all.extend(walks[1..].iter().map(|&w| (w, turn(degrees), power)));
            all
        }
    }
}

/// Fires every tip the lobby shows. Returns the misses and how many tips were fired.
fn verify(print: bool) -> (Vec<String>, usize) {
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let books: Vec<_> = (content::starter::books(&t).unwrap().into_iter())
        .map(|(book, _)| book)
        .collect();
    let levels = content::builtin::levels().unwrap();
    let done = std::thread::scope(|scope| {
        let one = |(id, level): &(String, content::LevelData)| {
            let (mut misses, mut fired) = (Vec::new(), 0);
            for book in &books {
                let (cfg, hint) = lobby(&t, &books, level, book);
                let Some(advice) = read(hint.tip) else {
                    assert!(!hint.tip.contains(['°', '%']), "malformed tip {}", hint.tip);
                    if print {
                        println!("{id} {}: {}", book.name, hint.tip);
                    }
                    continue;
                };
                fired += 1;
                // The first room of a visit has the Apothecary with more wind.
                let mut winds = vec![cfg.wind];
                if id == "drowned_apothecary" {
                    winds.push(sim::WindPreset::Gusty);
                }
                for wind in winds {
                    let cfg = MatchConfig {
                        wind,
                        ..cfg.clone()
                    };
                    let sims = [ENDS[0], ENDS[1], FRESH[0], FRESH[1]]
                        .map(|seed| (seed, opening(&t, level, book, seed, cfg.clone())));
                    let side = |s: &Sim| s.turn().active_artificer.unwrap();
                    assert_ne!(side(&sims[0].1), side(&sims[1].1), "both ledges open");
                    for (walk, elevation, power) in ways(advice) {
                        for (seed, sim) in &sims {
                            let (them, us) = cast(&step_in(sim, walk), hint.slot, elevation, power);
                            let shot = format!(
                                "{id} {}: {} with shortcut {}, seed {seed}, walk {walk}, {:.1} degrees, {power}%: {them} to them, {us} to the caster",
                                book.name,
                                hint.tip,
                                hint.slot + 1,
                                f64::from(elevation) * 360. / 65_536.
                            );
                            if print {
                                println!("{shot}");
                            }
                            if them == 0 || us > 0 {
                                misses.push(shot);
                            }
                        }
                    }
                }
            }
            (misses, fired)
        };
        let one = &one;
        let running: Vec<_> = (levels.iter())
            .map(|level| scope.spawn(move || one(level)))
            .collect();
        (running.into_iter())
            .map(|r| r.join().unwrap())
            .collect::<Vec<_>>()
    });
    let fired = done.iter().map(|(_, n)| n).sum();
    (done.into_iter().flat_map(|(m, _)| m).collect(), fired)
}

fn main() {
    if std::env::args().any(|v| v == "--search") {
        return search();
    }
    let (misses, fired) = verify(true);
    println!("{fired} tips, {} misses", misses.len());
}

/// Moving a starting place, a recipe or a rule turns this red: measure new tips with `--search`.
#[test]
fn every_tip_hits_from_both_ledges_and_spares_the_caster() {
    let (misses, fired) = verify(false);
    assert!(
        misses.is_empty(),
        "{} misses, first:\n{}",
        misses.len(),
        misses[..misses.len().min(200)].join("\n")
    );
    assert_eq!(fired, TIPS, "arenas and books with a shot to follow");
}

/// `cargo nextest run -p ui --example opening_tips --run-ignored only --no-capture` prints new tips.
#[test]
#[ignore = "a measurement: about ten minutes on four cores"]
fn search_for_new_tips() {
    search();
}

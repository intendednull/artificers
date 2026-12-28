//! The lobby's aiming tips, fired as the lobby shows them, from today's starting places on every map.
//!
//! `cargo run -p ui --example opening_tips` prints every shot, `-- --search` measures new tips after a change of
//! starting places, recipes or rules, `-- --search powder_mill` for one arena. CI runs the test in here: a tip hits
//! from both ledges, also a little beside, and never hurts the caster. docs/playtest/opening-guides.md has the results.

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

/// Openings to fire from. One ledge opens on the first, the other on the second.
const SEEDS: [u64; 4] = [7, 42, 500, 501];
/// How far beside the tip a shot must still hit, in degrees.
const ROOM: i32 = 2;

/// Prints the best tip for each arena and book, or for the arenas named: the angle with the most room around
/// it that keeps every promise of `ways`. Full power and standing still come first, the easiest to follow, and
/// the third shortcut before the others.
fn search(only: &[String]) {
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let books: Vec<_> = (content::starter::books(&t).unwrap().into_iter())
        .map(|(book, _)| book)
        .filter(|b| b.name != "Zephyr")
        .collect();
    let levels = content::builtin::levels().unwrap();
    let jobs: Vec<_> = (levels.iter())
        .filter(|(id, _)| only.is_empty() || only.iter().any(|o| o == id))
        .flat_map(|(id, level)| books.iter().map(move |b| (id, level, b)))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((id, level, book)) =
                    jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    println!("{id} {}: {}", book.name, best(&t, &books, level, book));
                }
            });
        }
    });
}

fn best(
    t: &Arc<sim::Tables>,
    books: &[sim::Spellbook],
    level: &content::LevelData,
    book: &sim::Spellbook,
) -> String {
    let (cfg, _) = lobby(t, books, level, book);
    let sims = SEEDS.map(|seed| opening(t, level, book, seed, cfg.clone()));
    // Two of them are enough to scan with: one for each ledge.
    let hits = |sims: &[Sim], slot, elevation, power| {
        (sims.iter()).all(|s| matches!(cast(s, slot, elevation, power), (1.., 0)))
    };
    let slots = [2, 0, 1, 3, 4, 5, 6];
    let me = sims[0].turn().active_artificer.unwrap();
    let all = sims[0].artificers();
    let wait = all.iter().find(|a| a.id == me).unwrap().cooldowns;
    let ready = || slots.into_iter().filter(|&s| wait[usize::from(s)] == 0);
    for (step, power) in [
        (false, 100),
        (true, 100),
        (false, 92),
        (false, 84),
        (false, 76),
    ] {
        let placed = sims
            .each_ref()
            .map(|s| step_in(s, if step { 20 } else { 0 }));
        for slot in ready() {
            let line: Vec<_> = (-10..=75)
                .map(|d| hits(&placed[..2], slot, turn(d), power))
                .collect();
            let good = |d: i32| line.get((d + 10) as usize).is_some_and(|hit| *hit);
            let room =
                |d: i32| (0..9).take_while(|r| good(d - r) && good(d + r)).count() as i32 - 1;
            let mut found: Vec<i32> = (-10..=75).filter(|&d| room(d) >= ROOM).collect();
            found.sort_by_key(|&d| -room(d));
            for degrees in found.into_iter().take(8) {
                let advice = Advice::Lob {
                    step,
                    degrees,
                    power,
                };
                let keeps = ways(advice).into_iter().all(|(walk, elevation, power)| {
                    let there = sims.each_ref().map(|s| step_in(s, walk));
                    hits(&there, slot, elevation, power)
                });
                if keeps {
                    return format!(
                        "{} {degrees}, {power}%, shortcut {}, room {}, damage {}",
                        if step { "step in" } else { "stand" },
                        slot + 1,
                        room(degrees),
                        cast(&placed[0], slot, turn(degrees), power).0
                    );
                }
            }
        }
    }
    let straight = |slot: &u8| {
        (ways(Advice::Straight).into_iter())
            .all(|(_, elevation, power)| hits(&sims, *slot, elevation, power))
    };
    ready().find(straight).map_or("nothing".into(), |slot| {
        format!("straight, shortcut {}", slot + 1)
    })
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
    // Zephyr's attack is the third card, after Gas and Mist.
    let index = if book.name == "Zephyr" { 2 } else { 0 };
    (cfg, sh.model.lobby_openers().unwrap()[index])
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
    let one = |(id, level): &(&str, content::LevelData)| {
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
            if *id == "drowned_apothecary" {
                winds.push(sim::WindPreset::Gusty);
            }
            for wind in winds {
                let cfg = MatchConfig {
                    wind,
                    ..cfg.clone()
                };
                let sims = SEEDS.map(|seed| (seed, opening(&t, level, book, seed, cfg.clone())));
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
    let done = std::thread::scope(|scope| {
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
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Some(("--search", arenas)) = args.split_first().map(|(a, rest)| (&**a, rest)) {
        return search(arenas);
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
    // The other cards give advice or name something in the arena.
    assert_eq!(fired, 45, "arenas and books with a shot to follow");
}

/// A pool tip must be playable on that map, from either starting ledge.
/// The angles are witnesses, not promises of a hit on another player.
#[test]
fn zephyr_can_charge_water_from_both_starts_where_the_card_suggests_it() {
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let books: Vec<_> = content::starter::books(&t)
        .unwrap()
        .into_iter()
        .map(|b| b.0)
        .collect();
    let book = books.iter().find(|b| b.name == "Zephyr").unwrap();
    let water = sim::MatId(t.materials.iter().position(|m| m.name == "Water").unwrap() as u8);
    let mut tested = 0;
    for (id, level) in content::builtin::levels().unwrap() {
        let (cfg, hint) = lobby(&t, &books, &level, book);
        if hint.tip != "Charge a pool" {
            continue;
        }
        tested += 1;
        assert!(level.cells.contains(&water), "{id} has no water");
        let (degrees, power) = match id {
            "crystal_conduit" => ([352, 186], 100),
            "drowned_apothecary" => ([346, 194], 100),
            "mossfall_vale" => ([84, 96], 100),
            "volcanic_forge" => ([6, 174], 85),
            _ => panic!("measure a first-turn shot on {id}"),
        };
        for seed in SEEDS {
            let mut sim = opening(&t, &level, book, seed, cfg.clone());
            let side = usize::from(sim.turn().active_artificer.unwrap().0);
            let mut events = Vec::new();
            let charged = (0..180).any(|tick| {
                events.clear();
                sim.tick(
                    TickInput {
                        aim: ((degrees[side] * 65536 + 180) / 360) as u16,
                        act: (tick == 0).then_some(Act::Cast {
                            slot: hint.slot,
                            power,
                        }),
                        ..TickInput::default()
                    },
                    &mut events,
                );
                tick % 5 == 4
                    && sim
                        .cells()
                        .iter()
                        .any(|c| c.mat == water && c.flags.contains(sim::CellFlags::CHARGED))
            });
            assert!(charged, "{id} from ledge {side} on seed {seed}");
        }
    }
    assert_eq!(tested, 4);
}

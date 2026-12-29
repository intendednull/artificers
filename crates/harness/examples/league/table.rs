//! Four scripts at a table, everyone for themselves (`--tables`).
//!
//! Ten entrants fill 15 tables. Each sits at six and meets each of the others twice. Every table is played
//! four times on one map and seed, moving everyone up one seat each time, so each of them acts first once.
//! Four entrants share one table on every map, which is handy for a trial. No other number works.
//!
//! The last one standing scores 3, the others 2, 1 and 0 in the order they fell. Those who fell in the same turn
//! share the points of their places.
use super::turns;
use super::{Entry, Options, Pilot, blame, explain, film, seat_input};
use serde_json::{Value, json};
use sim::{Act, SeatId, TickInput};
use sim::{MatchConfig, MatchInit, MatchMode, Needs, Outcome, Phase, SLOTS, Sim, SimEvent, Tables};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

pub const SEATS: usize = 4;

/// Entrants from 1.
const TEN: [[usize; SEATS]; 15] = [
    [1, 2, 3, 4],
    [1, 2, 5, 6],
    [1, 3, 5, 7],
    [1, 4, 8, 9],
    [1, 6, 8, 10],
    [1, 7, 9, 10],
    [2, 3, 8, 9],
    [2, 4, 7, 10],
    [2, 5, 8, 10],
    [2, 6, 7, 9],
    [3, 4, 6, 10],
    [3, 5, 9, 10],
    [3, 6, 7, 8],
    [4, 5, 6, 9],
    [4, 5, 7, 8],
];
/// Table seeds start here, clear of the duels of the same round.
const SEEDS: u64 = 5_000;
/// A shot that ends this close to a wall ended on it.
const ON_IT: i32 = 3;

/// One match: the map, the seed and who sits where.
type Job = (usize, u64, [usize; SEATS]);

/// Each repeat plays the same tables one map further on, and so does each round.
pub fn schedule(entrants: usize, maps: usize, round: u64, repeats: usize) -> Option<Vec<Job>> {
    let tables: Vec<_> = match entrants {
        SEATS => vec![[1, 2, 3, 4]; maps],
        10 => TEN.to_vec(),
        _ => return None,
    };
    let mut jobs = Vec::new();
    for again in 0..repeats {
        let shift = (round as usize - 1) * repeats + again;
        for (i, table) in tables.iter().enumerate() {
            let seed = round * 10_000 + SEEDS + (again * tables.len() + i) as u64;
            for up in 0..SEATS {
                let seats = [0, 1, 2, 3].map(|s| table[(s + up) % SEATS] - 1);
                jobs.push(((i + shift) % maps, seed, seats));
            }
        }
    }
    Some(jobs)
}

/// The match as Match Setup would start it: the arena's own gravity and wind, one life and the tide.
fn opening(
    t: &Tables,
    level: &content::LevelData,
    seed: u64,
    players: [&Entry; SEATS],
) -> MatchInit {
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::FreeForAll;
    config.gravity = level.meta.gravity().expect("validated arena gravity");
    config.wind = level.meta.wind();
    let seats: Vec<_> = players
        .iter()
        .zip(0..)
        .map(|(e, i)| content::LocalSeat {
            team: sim::TeamId(i),
            spellbook: e.book.clone(),
            skin: None,
        })
        .collect();
    let (start, blobs) = content::local_start(seed, config, level, &seats).expect("table start");
    content::resolve(&start, &blobs, t).expect("table init")
}

/// Twice the points of each seat, so that shared ones stay whole, and its place from 1.
/// `fell` is the turn each seat fell in, `None` for whoever still stands.
fn score(fell: [Option<u32>; SEATS]) -> [(u32, usize); SEATS] {
    let until = fell.map(|turn| turn.unwrap_or(u32::MAX));
    until.map(|mine| {
        let above = until.iter().filter(|u| **u > mine).count();
        let level = until.iter().filter(|u| **u == mine).count();
        let shared: usize = (above..above + level).map(|place| SEATS - 1 - place).sum();
        ((2 * shared / level) as u32, above + 1)
    })
}

fn health(sim: &Sim) -> [i32; SEATS] {
    [0, 1, 2, 3].map(|i| explain::health(sim, i))
}

fn firm(t: &Tables, sim: &Sim) -> Vec<bool> {
    let hard = |mat| {
        t.mat(mat)
            .is_some_and(|m| matches!(m.phase, Phase::Solid | Phase::Powder))
    };
    sim.cells().iter().map(|c| hard(c.mat)).collect()
}

/// A cast its script meant as a trap.
struct Trap {
    turn: u32,
    seat: usize,
    slot: usize,
    /// Something of it was still waiting after the turn it was laid in.
    armed: bool,
    /// The turn the last of those went off or ran out in.
    gone: Option<u32>,
    /// `[turn, victim, health]`
    hurt: Vec<[u32; 3]>,
}

/// A cast its script meant as a wall, and the ground it put up.
struct Wall {
    turn: u32,
    seat: usize,
    slot: usize,
    cells: BTreeSet<usize>,
    /// Pixels when it was new.
    size: usize,
    /// `[turn, seat, shortcut]` of each rival cast that ended on it. The ground there was open before, so
    /// the shot would have gone on.
    hits: Vec<[u32; 3]>,
}

/// Everyone's health when turn `until` starts, had the player to act passed at `start` instead. The scripts
/// carry on from there.
fn had_it_passed(
    start: &(Sim, Vec<Pilot>),
    until: u32,
    players: &[&Entry],
    info: &agent::MatchInfo,
    options: Options,
) -> [i32; SEATS] {
    let (mut sim, mut pilots) = start.clone();
    let (turn, mut events) = (sim.turn().turn, Vec::new());
    loop {
        let input = match sim.needs() {
            Needs::Finished(_) => break,
            Needs::Input(_) if sim.turn().turn >= until => break,
            Needs::Input(_) if sim.turn().turn == turn => explain::pass(&sim),
            Needs::Input(_) => seat_input(&sim, &mut pilots, players, info, options.shake),
            _ => TickInput::default(),
        };
        events.clear();
        sim.tick(input, &mut events);
    }
    health(&sim)
}

/// One match and everything the report needs from it. `init` is what [`opening`] made of the same players.
fn play(
    t: &Arc<Tables>,
    map: &str,
    level: &content::LevelData,
    init: &MatchInit,
    players: [&Entry; SEATS],
    options: Options,
    inputs: &mut film::Inputs,
) -> Value {
    let seed = init.seed;
    let mut sim = Sim::new(t.clone(), init).expect("valid table");
    let info = agent::MatchInfo::from_init(init);
    let mut pilots: Vec<_> = players
        .iter()
        .zip(0..)
        .map(|(e, i)| Pilot::new(e, SeatId(i)))
        .collect();
    let mut ledger = blame::Ledger::new(&sim);
    let mut log = turns::Log::new(options.times);
    let solid = |s: &Sim| {
        let hard = |mat| t.mat(mat).is_some_and(|m| m.phase == Phase::Solid);
        s.cells().iter().filter(|c| hard(c.mat)).count()
    };
    let ground = solid(&sim);

    let mut order: Vec<usize> = Vec::new();
    let mut casts = [[0u32; SLOTS]; SEATS];
    // By shortcut: what a trap does counts for the shortcut that laid it, anything else for its owner's
    // last cast.
    let mut damage = [[0u32; SLOTS]; SEATS];
    let mut own = [[0u32; SLOTS]; SEATS];
    let mut arena = [0u32; SEATS];
    // What each seat took from its rivals by type: all of it, and the part that came with the damage tick.
    let mut dealt: [[BTreeMap<String, u32>; 2]; SEATS] = Default::default();
    let mut by_type: BTreeMap<String, u32> = BTreeMap::new();
    let mut last: [Option<usize>; SEATS] = [None; SEATS];
    // Who hurt each seat last, with which shortcut and what.
    let mut last_hit: [(Option<usize>, Option<usize>, String); SEATS] = Default::default();
    let mut fell = [None; SEATS];
    let mut falls: Vec<Value> = Vec::new();
    let mut traps: Vec<Trap> = Vec::new();
    let mut walls: Vec<Wall> = Vec::new();
    // The wall going up this turn: its shortcut and the ground before it.
    let mut rising: Option<(usize, usize, Vec<bool>)> = None;
    // With `--effect`: the start of this turn, everyone's health at the start of each, and for each turn
    // spent on a job when to compare and what would have been.
    let mut start: Option<(Sim, Vec<Pilot>)> = None;
    let mut healths: Vec<(u32, [i32; SEATS])> = Vec::new();
    let mut passed: Vec<(u32, u32, [i32; SEATS])> = Vec::new();
    let mut denied = 0;
    let (mut asked, mut events) = (None, Vec::new());

    let mut slow=(0u64,0u32,0usize);
    let mut shots=0u32;
    let mut falls_of_pieces=0u32;
    let winner = loop {
        assert!(sim.tick_count() < 400_000, "stalled table {seed} {map}");
        let turn = sim.turn().turn;
        let fresh = match sim.needs() {
            Needs::Input(seat) if asked != Some(turn) => Some(usize::from(seat.0)),
            _ => None,
        };
        if fresh.is_some() || matches!(sim.needs(), Needs::Finished(_)) {
            log.close(&pilots, &players);
            if let Some((seat, slot, before)) = rising.take() {
                let now = firm(t, &sim);
                let cells: BTreeSet<_> =
                    (0..now.len()).filter(|i| now[*i] && !before[*i]).collect();
                walls.push(Wall {
                    turn: asked.unwrap_or(turn) + 1,
                    seat,
                    slot,
                    size: cells.len(),
                    cells,
                    hits: Vec::new(),
                });
            }
        }
        if let Some(seat) = fresh {
            asked = Some(turn);
            if !order.contains(&seat) {
                order.push(seat);
            }
            healths.push((turn, health(&sim)));
            start = options.effect.then(|| (sim.clone(), pilots.clone()));
            log.open(turn, seat);
            if !walls.is_empty() {
                let now = firm(t, &sim);
                for wall in &mut walls {
                    wall.cells.retain(|i| now[*i]);
                }
            }
        }
        let input = match sim.needs() {
            Needs::Input(seat) => {
                let from = options.times.then(Instant::now);
                let input = seat_input(&sim, &mut pilots, &players, &info, options.shake);
                if let Some(from) = from {
                    log.thought_for(from.elapsed());
                }
                inputs.push((seat, turn, input));
                input
            }
            Needs::Nothing => TickInput::default(),
            Needs::Finished(Outcome::Win(team)) => break Some(team.0),
            Needs::Finished(Outcome::Draw) => break None,
            Needs::All => unreachable!(),
        };
        // Read before the tick: a fall can end the turn it happened in, and a shot is gone once it lands.
        let acting = sim.turn().active_artificer.map(|a| usize::from(a.0));
        let job = match (input.act, acting) {
            (Some(Act::Cast { slot, .. } | Act::CastStroke { slot, .. }), Some(seat)) => {
                players[seat].script.job(slot)
            }
            _ => "shot",
        };
        let before = (job == "wall").then(|| firm(t, &sim));
        let owners: BTreeMap<_, _> = if walls.is_empty() {
            BTreeMap::new()
        } else {
            let bodies = sim.bodies();
            bodies.iter().map(|b| (b.id, b.owner.0)).collect()
        };
        events.clear();
        if matches!((seed,sim.tick_count()+1),(45011,1672)|(55009,28430)){
            let mut costs=Vec::new();
            let mut hashes=std::collections::BTreeSet::new();
            for _ in 0..61 {
                let mut copy=sim.clone();
                let mut emitted=Vec::with_capacity(256);
                let clock=std::time::Instant::now();
                copy.tick(input,&mut emitted);
                costs.push(clock.elapsed().as_nanos() as u64);
                hashes.insert((copy.state_hash(),emitted.len(),copy.stats().awake_chunks));
            }
            assert_eq!(hashes.len(),1);
            costs.sort_unstable();
            println!("check {map} {seed} {} {costs:?} {hashes:?}",sim.tick_count()+1);
        }
        let clock=std::time::Instant::now();
        sim.tick(input, &mut events);
        let elapsed=clock.elapsed().as_nanos() as u64;
        if elapsed>slow.0 {slow=(elapsed,sim.tick_count(),events.len());}
        for event in &events {
            if matches!(event,sim::SimEvent::Damage{ticked:true,kind:sim::DamageKind::Blast,..}){shots+=1;}
            if matches!(event,sim::SimEvent::SupportLost{..}){falls_of_pieces+=1;}
        }


        for ev in &events {
            match *ev {
                SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    let (seat, key) = (usize::from(artificer.0), usize::from(slot));
                    casts[seat][key] += 1;
                    last[seat] = Some(key);
                    log.cast(slot);
                    if job == "trap" && ledger.trap(seat).is_some() {
                        traps.push(Trap {
                            turn: turn + 1,
                            seat,
                            slot: key,
                            armed: false,
                            gone: None,
                            hurt: Vec::new(),
                        });
                    }
                    if let Some(before) = &before {
                        rising = Some((seat, key, before.clone()));
                    }
                    if job != "shot"
                        && let Some(start) = &start
                    {
                        // Until this player would be asked again.
                        let up = health(&start.0).iter().filter(|h| **h > 0).count();
                        let until = turn + up as u32;
                        passed.push((
                            turn,
                            until,
                            had_it_passed(start, until, &players, &info, options),
                        ));
                    }
                }
                SimEvent::Impact { body, at, .. } if !walls.is_empty() => {
                    let from = owners.get(&body).map(|o| usize::from(*o)).or(acting);
                    let width = i32::from(sim.size().0);
                    let near = |wall: &Wall| {
                        (-ON_IT..=ON_IT).any(|dy| {
                            (-ON_IT..=ON_IT).any(|dx| {
                                let (x, y) = (at.x + dx, at.y + dy);
                                (0..width).contains(&x)
                                    && usize::try_from(y * width + x)
                                        .is_ok_and(|i| wall.cells.contains(&i))
                            })
                        })
                    };
                    if let Some((from, slot)) = from.and_then(|f| Some((f, last[f]?))) {
                        let hit = [turn + 1, from as u32, slot as u32 + 1];
                        for wall in walls.iter_mut().filter(|w| w.seat != from) {
                            if !wall.hits.contains(&hit) && near(wall) {
                                wall.hits.push(hit);
                            }
                        }
                    }
                }
                SimEvent::Damage { amount, kind, .. } => {
                    *by_type.entry(format!("{kind:?}")).or_default() += u32::from(amount);
                }
                SimEvent::InputRejected { .. } => denied += 1,
                _ => {}
            }
        }
        let causes = ledger.saw(&sim, &events);
        for (harm, (_, cause, _)) in ledger.harm.iter().zip(causes) {
            let v = harm.victim;
            let trap = ledger.trap_of(harm).and_then(|i| traps.get_mut(i));
            let by = ledger.seat_of(harm);
            let slot = match (&trap, by) {
                (Some(trap), _) => Some(trap.slot),
                (None, Some(seat)) => last[seat],
                (None, None) => None,
            };
            if let Some(seat) = by.filter(|s| *s != v) {
                let kind = format!("{:?}", harm.kind);
                for part in dealt[seat].iter_mut().take(1 + usize::from(harm.ticked)) {
                    *part.entry(kind.clone()).or_default() += harm.amount;
                }
            }
            match (by, slot) {
                (Some(seat), Some(slot)) if seat == v => own[seat][slot] += harm.amount,
                (Some(seat), Some(slot)) => damage[seat][slot] += harm.amount,
                _ => arena[v] += harm.amount,
            }
            if let Some(trap) = trap {
                match trap.hurt.last_mut() {
                    Some([on, who, health]) if (*on, *who) == (turn + 1, v as u32) => {
                        *health += harm.amount;
                    }
                    _ => trap.hurt.push([turn + 1, v as u32, harm.amount]),
                }
            }
            let what = cause.split_once(':').map_or("", |(_, what)| what);
            last_hit[v] = (by, slot, what.to_owned());
        }
        for (i, trap) in traps.iter_mut().enumerate() {
            let waits = ledger.waiting(i);
            trap.armed |= waits && turn + 1 > trap.turn;
            if waits {
                trap.gone = None;
            } else if trap.armed {
                trap.gone.get_or_insert(turn + 1);
            }
        }
        for ev in &events {
            let (artificer, how) = match ev {
                SimEvent::Knockout { artificer, .. } => (artificer, "knockout"),
                SimEvent::RingOut { artificer, .. } => (artificer, "ring_out"),
                _ => continue,
            };
            let v = usize::from(artificer.0);
            if fell[v].is_none() {
                fell[v] = Some(turn + 1);
                let (by, slot, cause) = &last_hit[v];
                falls.push(json!({"turn": turn + 1, "seat": v, "how": how, "by": by,
                    "shortcut": slot.map(|s| s + 1), "cause": cause}));
            }
        }
    };
    healths.push((u32::MAX, health(&sim)));

    let result = score(fell);
    let mut row = json!({"slow":slow,"reaction_hits":shots,"pieces":falls_of_pieces,"table": SEATS, "map": map, "gravity_pct": level.meta.gravity_pct,
        "wind": level.meta.wind_profile, "seed": seed, "seats": players.map(|p| &p.book.name),
        "pilots": players.map(|p| p.pilot), "order": order, "winner": winner,
        "score": result.map(|(twice, _)| f64::from(twice) / 2.0), "places": result.map(|(_, place)| place),
        "turns": sim.turn().turn + 1, "ticks": sim.tick_count(), "hash": format!("{:016x}", sim.state_hash()),
        "tide": sim.turn().sudden_death, "turn_log": log.rows, "falls": falls,
        "casts": casts, "damage": damage, "self_damage": own, "uncredited_damage": arena,
        "damage_by_type": by_type,
        "dealt_by_type": dealt.each_ref().map(|d| &d[0]), "dealt_by_type_ticked": dealt.each_ref().map(|d| &d[1]),
        "denied": denied, "solid_loss_pct": 100 * ground.saturating_sub(solid(&sim)) / ground.max(1)});
    row["traps"] = traps
        .iter()
        .map(|t| {
            json!({"turn": t.turn, "seat": t.seat, "shortcut": t.slot + 1, "armed": t.armed,
                "gone": t.gone, "hurt": t.hurt})
        })
        .collect();
    row["walls"] = walls
        .iter()
        .map(|w| {
            json!({"turn": w.turn, "seat": w.seat, "shortcut": w.slot + 1, "px": w.size,
                "stopped": w.hits})
        })
        .collect();
    if options.effect {
        row["effect"] = passed
            .iter()
            .map(|(turn, until, without)| {
                let with = healths.iter().find(|(at, _)| at >= until).map(|(_, h)| h);
                json!([turn + 1, with, without])
            })
            .collect();
    }
    row
}

/// Plays the round, or only the match on line `replay.0` of its log (the first is 0) and save it to watch.
pub fn run(
    t: &Arc<Tables>,
    levels: &[(&str, content::LevelData)],
    entries: &[Entry],
    (round, repeats): (u64, usize),
    options: Options,
    part: Option<(usize, usize)>,
    replay: Option<(usize, String)>,
) -> Result<(), String> {
    let jobs = schedule(entries.len(), levels.len(), round, repeats)
        .ok_or("tables need ten entries, or four")?;
    let one = |&(map, seed, seats): &Job, inputs: &mut film::Inputs| {
        let (name, level) = &levels[map];
        let players = seats.map(|i| &entries[i]);
        let init = opening(t, level, seed, players);
        let row = play(t, name, level, &init, players, options, inputs);
        (init, row)
    };
    if let Some((index, file)) = replay {
        let job = jobs.get(index).ok_or("no such match")?;
        let mut inputs = Vec::new();
        let (init, row) = one(job, &mut inputs);
        let names = job.2.map(|i| entries[i].book.name.as_str());
        let end = u64::from_str_radix(row["hash"].as_str().unwrap_or_default(), 16);
        let end = end.map_err(|e| e.to_string())?;
        let bytes = film::save(t, &levels[job.0].1, &init, &inputs, &names, end)?;
        std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
        println!("{row}");
        return Ok(());
    }
    // Fixed output order regardless of wall clock and worker count.
    for batch in super::slice(&jobs, part).chunks(4) {
        std::thread::scope(|scope| {
            let one = &one;
            let matches: Vec<_> = batch
                .iter()
                .map(|job| scope.spawn(move || one(job, &mut Vec::new()).1))
                .collect();
            for row in matches {
                println!("{}", row.join().unwrap());
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure;

    #[test]
    fn every_entrant_meets_every_other_twice_and_acts_from_each_seat() {
        let jobs = schedule(10, 15, 4, 1).unwrap();
        assert_eq!(jobs.len(), 60);
        let (mut met, mut sat, mut maps) = ([[0; 10]; 10], [[0; SEATS]; 10], [0; 15]);
        for (map, _, seats) in &jobs {
            maps[*map] += 1;
            for (seat, a) in seats.iter().enumerate() {
                sat[*a][seat] += 1;
                for b in seats {
                    met[*a][*b] += 1;
                }
            }
        }
        assert_eq!(maps, [4; 15]);
        assert_eq!(sat, [[6; SEATS]; 10]);
        for (a, row) in met.iter().enumerate() {
            for (b, n) in row.iter().enumerate() {
                assert_eq!(*n, if a == b { 24 } else { 8 });
            }
        }
        // The four matches of a table share a map and a seed, and no two tables share a seed.
        let mut seeds = BTreeSet::new();
        for table in jobs.chunks(SEATS) {
            assert!(table.iter().all(|j| (j.0, j.1) == (table[0].0, table[0].1)));
            assert!(seeds.insert(table[0].1));
        }
        assert!(schedule(9, 15, 4, 1).is_none());
        assert_eq!(schedule(4, 15, 1, 1).unwrap().len(), 60);
    }

    #[test]
    fn places_pay_by_who_lasts_longest_and_a_shared_fall_shares_the_points() {
        let of = |fell| score(fell).map(|(twice, place)| (f64::from(twice) / 2.0, place));
        let (all, two) = (Some(9), Some(5));
        assert_eq!(
            of([Some(3), None, Some(7), two]),
            [(0.0, 4), (3.0, 1), (2.0, 2), (1.0, 3)]
        );
        assert_eq!(
            of([two, None, two, Some(8)]),
            [(0.5, 3), (3.0, 1), (0.5, 3), (2.0, 2)]
        );
        assert_eq!(of([all; SEATS]), [(1.5, 1); SEATS]);
    }

    fn entry(name: &str, spells: [&str; 3], jobs: Value) -> Value {
        json!({"name": name, "pilot": "guided-3", "near": 0, "lift": 20, "power": 80,
            "close": [1,2,3,4,5,6,7], "far": [1,2,3,4,5,6,7], "jobs": jobs,
            "spells": [spells[0], spells[1], spells[2], "", "", "", ""]})
    }

    /// The whole of a table match, and looking closer must not change it.
    #[test]
    fn a_table_plays_to_the_end_and_measuring_it_changes_nothing() {
        let (t, _) = harness::play::content().unwrap();
        let shot = "ball on_impact ball explosive";
        let wall = "ball create_terrain:Stone size_up size_up size_up";
        let trap = "ball sticky when_near ball explosive size_up size_up";
        let entries: Vec<_> = [
            entry("Shots", [shot, "", ""], json!({})),
            entry(
                "Walls",
                [shot, wall, ""],
                json!({"2": {"job": "wall", "when": "opening"}}),
            ),
            entry(
                "Traps",
                [shot, trap, ""],
                json!({"2": {"job": "trap", "when": "opening"}}),
            ),
            entry(
                "Moves",
                [shot, "ball warp", ""],
                json!({"2": {"job": "move", "when": "opening"}}),
            ),
        ]
        .iter()
        .map(|v| super::super::parse(&t, v).unwrap())
        .collect();
        let levels = content::builtin::levels().unwrap();
        let (name, level) = &levels[0];
        let players = [0, 1, 2, 3].map(|i| &entries[i]);
        let init = opening(&t, level, 7, players);
        let run = |options| play(&t, name, level, &init, players, options, &mut Vec::new());
        let plain = run(Options::default());
        let mut close = run(Options {
            effect: true,
            ..Options::default()
        });
        let effect = close.as_object_mut().unwrap().remove("effect").unwrap();
        assert_eq!(plain, close);

        assert_eq!(plain["order"].as_array().unwrap().len(), SEATS);
        let score: f64 = plain["score"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_f64)
            .sum();
        assert_eq!(score, 6.0);
        let log = plain["turn_log"].as_array().unwrap();
        let count = |what: &str| log.iter().filter(|r| r[2] == what).count();
        let jobs = count("wall") + count("trap") + count("move");
        assert!(jobs > 0, "{plain}");
        assert_eq!(effect.as_array().unwrap().len(), jobs);
        assert_eq!(plain["traps"].as_array().unwrap().len(), count("trap"));
        assert_eq!(plain["walls"].as_array().unwrap().len(), count("wall"));
        for row in log.iter().filter(|r| r[2] == "wall") {
            assert_eq!((&row[3], &row[4]), (&json!(2), &json!("opening")));
        }
    }

    /// Laid on one turn, set off two turns later, with another cast by the same player in between. It is still
    /// the trap that did it.
    #[test]
    fn a_trap_keeps_the_credit_after_its_owner_has_cast_something_else() {
        let (t, _) = harness::play::content().unwrap();
        let trap = content::starter::recipe(
            &t,
            0,
            "ball sticky when_near ball explosive size_up size_up",
        );
        let trap = trap.unwrap();
        let (mut sim, info) = measure::range_of(&t, &trap, 160);
        let mut ledger = blame::Ledger::new(&sim);
        let script = agent::LeagueStrategy::from_json(&json!({"pilot": "guided-3", "near": 0,
            "close": [1,2,3,4,5,6,7], "far": [1,2,3,4,5,6,7], "lift": 0, "power": 100,
            "aim": {"2": {"min_distance": 2048}, "3": {"min_distance": 2048},
                "4": {"min_distance": 2048}, "5": {"min_distance": 2048},
                "6": {"min_distance": 2048}, "7": {"min_distance": 2048}},
            "jobs": {"1": {"job": "trap"}}}))
        .unwrap();
        let mut pilot = agent::LeaguePilot::new(SeatId(0));
        let mut events = Vec::new();
        let step = |sim: &mut Sim, ledger: &mut blame::Ledger, input: TickInput, trap: bool| {
            let mut events = Vec::new();
            sim.tick(input, &mut events);
            if trap {
                assert_eq!(ledger.trap(0), Some(0));
            }
            ledger.saw(sim, &events);
        };
        while sim.turn().turn == 0 {
            let input = match sim.needs() {
                Needs::Input(_) => pilot.input(&sim, &info, &script),
                _ => TickInput::default(),
            };
            step(
                &mut sim,
                &mut ledger,
                input,
                input.act.is_some_and(|a| matches!(a, Act::Cast { .. })),
            );
        }
        assert!(ledger.waiting(0));
        // The rival passes, and the owner fires a free Ball straight up.
        while sim.turn().turn < 3 || !matches!(sim.needs(), Needs::Input(_)) {
            let act = match (sim.turn().phase, sim.turn().turn) {
                (sim::TurnPhase::Action, 2) => Some(Act::Cast {
                    slot: 1,
                    power: 100,
                }),
                (sim::TurnPhase::Action, _) => Some(Act::EndTurn),
                _ => None,
            };
            let aim = agent::angle_from_decideg(900);
            step(
                &mut sim,
                &mut ledger,
                TickInput {
                    aim,
                    act,
                    buttons: 0,
                },
                false,
            );
        }
        assert!(
            ledger.waiting(0),
            "a Ball is no longer in the air, the trap still waits"
        );
        let caught = [sim::buttons::LEFT, sim::buttons::RIGHT].map(|buttons| {
            let (mut sim, mut ledger) = (sim.clone(), blame::Ledger::clone(&ledger));
            let mut hurt = 0;
            for _ in 0..90 {
                events.clear();
                sim.tick(
                    TickInput {
                        buttons,
                        ..TickInput::default()
                    },
                    &mut events,
                );
                ledger.saw(&sim, &events);
                for harm in &ledger.harm {
                    assert_eq!(
                        (ledger.trap_of(harm), ledger.seat_of(harm)),
                        (Some(0), Some(0))
                    );
                    hurt += harm.amount;
                }
            }
            hurt
        });
        assert!(caught.into_iter().any(|hurt| hurt >= 10), "{caught:?}");
    }
}

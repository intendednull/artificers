//! Whole matches of bots, in turns and live, with either finale and with none: the summary, the cast log and the
//! replay have to tell the same.
use super::*;
use proto::{Lockstep, LockstepSim, LogEntry, TurnHash};
use sim::Calamity;

const FINALES: [Option<Calamity>; 3] = [
    None,
    Some(Calamity::LavaTide),
    Some(Calamity::AlchemicalStorm),
];
const MOST_TICKS: u32 = 60 * 60 * 8;

struct Played {
    room: RoomSim,
    recorded: crate::replay::RecordedStart,
    log: Vec<LogEntry>,
}

/// Two Tactical and Easy bots in turns, or three in a Live Trial. `each` sees the room after every tick.
fn play(
    map: usize,
    seed: u64,
    finale: Option<Calamity>,
    live: bool,
    mut each: impl FnMut(&RoomSim, &[SimEvent]),
) -> Played {
    let tables = real_catalog().tables.clone();
    let books = content::starter::books(&tables).unwrap();
    let crowd = seed >= 8_000;
    let n = if live {
        3
    } else if crowd {
        4
    } else {
        2
    };
    let seats: Vec<_> = (0..n)
        .map(|i| content::LocalSeat {
            team: sim::TeamId(if crowd && seed % 2 == 1 {
                i as u8 % 2
            } else {
                i as u8
            }),
            spellbook: books[(i + seed as usize) % books.len()].0.clone(),
            skin: None,
        })
        .collect();
    let mut config = sim::MatchConfig::duel();
    config.sudden_death.calamity = finale;
    if live {
        config.mode = MatchMode::Live;
        if seed.is_multiple_of(2) {
            config.live_rules = sim::LiveRules::Leader;
        }
    } else {
        if crowd {
            config.mode = if seed % 2 == 1 {
                MatchMode::Squad
            } else {
                MatchMode::FreeForAll
            };
        }
        // Most duels are over before the usual eighth round.
        config.sudden_death.start_round = 2;
        config.hp = if seed.is_multiple_of(2) { 120 } else { 400 };
    }
    let maps = built_in_maps();
    let (start, blobs) =
        content::local_start(seed, config, &maps[map % maps.len()].1, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &tables).unwrap();
    let recorded = crate::replay::RecordedStart {
        start,
        blobs: blobs.into_iter().collect(),
    };
    let info = MatchInfo::from_init(&init);
    let mut room = RoomSim::new(Sim::new(tables, &init).unwrap(), &init);
    let kind = |i: usize| [agent::BotKind::Tactical, agent::BotKind::Easy][i % 2];
    let seat = |i: usize| SeatId(i as u8);
    let bots: Vec<_> = (0..n).map(|i| Bot::new(kind(i), seat(i))).collect();
    let mut hands: Vec<_> = (0..n).map(|i| Controller::new(seat(i))).collect();
    let mut live_bots: Vec<_> = (0..n)
        .map(|i| agent::LiveBot::new(kind(i), seat(i)))
        .collect();
    let mut log = Vec::new();
    let mut given: Option<(SeatId, u32, Vec<TickInput>)> = None;
    let mut events = Vec::new();
    loop {
        events.clear();
        match room.world.needs() {
            Needs::Finished(_) => break,
            _ if room.world.tick_count() >= MOST_TICKS => break,
            Needs::All => {
                let first_tick = room.world.tick_count();
                let inputs: Vec<_> = live_bots
                    .iter_mut()
                    .map(|b| {
                        let first = b.input(&room.world, &info);
                        let mut ticks = [first; proto::BUNDLE_TICKS as usize];
                        ticks[1..].iter_mut().for_each(|t| t.act = None);
                        ticks
                    })
                    .collect();
                for t in 0..proto::BUNDLE_TICKS as usize {
                    if matches!(room.world.needs(), Needs::Finished(_)) {
                        break;
                    }
                    let now: Vec<_> = inputs.iter().map(|ticks| ticks[t]).collect();
                    events.clear();
                    room.tick_multi(&now, &mut events);
                    each(&room, &events);
                }
                log.push(LogEntry::Bundle {
                    first_tick,
                    ctl: Vec::new(),
                    inputs: inputs.iter().map(|t| proto::Frames::encode(t)).collect(),
                });
                continue;
            }
            Needs::Input(s) => {
                let i = usize::from(s.0);
                if hands[i].wants_plan(&room.world) {
                    let plan = bots[i].plan(&room.world, &info);
                    hands[i].set_plan(&room.world, &plan);
                }
                let input = hands[i].input(&room.world, &info);
                let turn = room.world.turn().turn;
                match &mut given {
                    Some((by, at, ticks)) if (*by, *at) == (s, turn) => ticks.push(input),
                    _ => {
                        log.extend(given.take().map(entry));
                        given = Some((s, turn, vec![input]));
                    }
                }
                room.tick(input, &mut events);
                hands[i].observe(&events);
            }
            Needs::Nothing => room.tick(TickInput::default(), &mut events),
        }
        each(&room, &events);
    }
    log.extend(given.map(entry));
    Played {
        room,
        recorded,
        log,
    }
}

fn entry((seat, turn, ticks): (SeatId, u32, Vec<TickInput>)) -> LogEntry {
    LogEntry::Input {
        seat,
        turn,
        frames: proto::Frames::encode(&ticks),
    }
}

/// The knockouts that the cast log shows, by seat.
fn logged(room: &RoomSim) -> Vec<u32> {
    let mut kos = vec![0; room.score.stats.len()];
    for line in room.casts.snapshot(room.world.tables()) {
        if let Some(n) = kos.get_mut(usize::from(line.seat.0)) {
            *n += u32::from(line.knockouts);
        }
    }
    kos
}

/// One line for each match, and one for each tick of its finale that moved a number without an owner in the
/// simulation. Run it before and after a change of the scoring, and compare:
/// `cargo nextest run -p client finale_bots --run-ignored only --success-output final`.
fn census(finale: Option<Calamity>, live: bool, part: u64) {
    let maps = built_in_maps().len();
    for n in 0..maps {
        let seed = 7_000 + part * 100 + n as u64;
        let name = format!(
            "{finale:?} {} {} {seed}",
            if live { "live" } else { "turns" },
            built_in_maps()[n].0
        );
        let numbers = |room: &RoomSim| {
            let s = &room.score;
            let rows: Vec<_> = (s.stats.iter())
                .map(|r| (r.dealt, r.env, r.self_dmg, r.kos, r.stolen))
                .collect();
            format!("{rows:?} storm {} {}", s.storm_damage, s.storm_kos)
        };
        let (mut before, mut last) = (None, String::new());
        let played = play(n, seed, finale, live, |room, events| {
            let works = room.world.lava_tide_px() > 0
                || (room.world.storm_ticks()).is_some_and(|t| t >= Sim::STORM_WARNING);
            let now = format!("{} log {:?}", numbers(room), logged_if(room, events));
            if works && before.is_none() {
                before = Some(last.clone());
            }
            if works {
                let told: Vec<_> = (events.iter())
                    .filter_map(|e| match e {
                        SimEvent::Damage {
                            artificer,
                            amount,
                            cause,
                            by,
                            ..
                        } => Some(format!("{}-{amount} {cause:?} {by:?}", artificer.0)),
                        SimEvent::Knockout { artificer, .. } => Some(format!("{} KO", artificer.0)),
                        SimEvent::RingOut { artificer, .. } => Some(format!("{} OUT", artificer.0)),
                        SimEvent::Cast { artificer, .. } => Some(format!("{} casts", artificer.0)),
                        _ => None,
                    })
                    .collect();
                if !told.is_empty() {
                    println!("TICK|{name}|{}|{told:?}|{now}", room.world.tick_count());
                }
            }
            last = now;
        });
        let mut room = played.room;
        let rows: Vec<_> = (room.score.stats.iter().enumerate())
            .map(|(i, s)| PostMatchRow {
                name: format!("P{i}"),
                team: sim::TeamId(i as u8),
                survived_ticks: 0,
                damage_dealt: s.dealt,
                env_damage: s.env,
                self_damage: s.self_dmg,
                kos: s.kos,
                stolen: s.stolen,
            })
            .collect();
        let casts = room.casts.snapshot(room.world.tables());
        println!(
            "MATCH|{name}|{:x}|{}|{}|log {:?}|{}",
            room.world.state_hash(),
            before.map_or("no finale".into(), |b| format!("before it: {b}")),
            numbers(&room),
            logged(&room),
            highlight(&rows, &casts)
        );
    }
}

/// The log is costly to read. It changes only with a knockout.
fn logged_if(room: &RoomSim, events: &[SimEvent]) -> Option<Vec<u32>> {
    let out = |e: &SimEvent| matches!(e, SimEvent::Knockout { .. } | SimEvent::RingOut { .. });
    events.iter().any(out).then(|| logged(room))
}

macro_rules! censuses {
    ($($name:ident: $finale:expr, $live:expr, $part:expr;)*) => {$(
        #[test]
        #[ignore = "prints numbers to compare"]
        fn $name() {
            census(FINALES[$finale], $live, $part);
        }
    )*};
}
censuses! {
    census_turns_none_0: 0, false, 0;
    census_turns_none_1: 0, false, 1;
    census_turns_none_2: 0, false, 2;
    census_turns_lava_0: 1, false, 0;
    census_turns_lava_1: 1, false, 1;
    census_turns_lava_2: 1, false, 2;
    census_turns_lava_3: 1, false, 3;
    census_turns_storm_0: 2, false, 0;
    census_turns_storm_1: 2, false, 1;
    census_turns_storm_2: 2, false, 2;
    census_turns_storm_3: 2, false, 3;
    census_live_none_0: 0, true, 0;
    census_live_none_1: 0, true, 1;
    census_live_lava_0: 1, true, 0;
    census_live_lava_1: 1, true, 1;
    census_live_storm_0: 2, true, 0;
    census_live_storm_1: 2, true, 1;
}

/// The saved file, opened and played again, and the viewer with the log and the total that it shows.
#[test]
fn a_replay_tells_what_the_summary_and_the_cast_log_told() {
    let tables = real_catalog().tables.clone();
    let (mut kos, mut finales) = (0, 0);
    for finale in &FINALES[1..] {
        for (map, seed) in [(0, 7_001), (3, 7_004), (6, 7_009)] {
            let at = format!("{finale:?}, map {map}");
            let mut played = play(map, seed, *finale, false, |_, _| {});
            finales += u32::from(played.room.score.finale);
            let Needs::Finished(outcome) = played.room.world.needs() else {
                panic!("{at}: no end");
            };
            let summary: Vec<_> =
                (played.room.score.stats.iter().map(|s| u32::from(s.kos))).collect();
            kos += summary.iter().sum::<u32>();

            let cast_log = played.room.casts.snapshot(&tables);
            let end = played.room.world.tick_count();
            let hash = played.room.world.state_hash();
            let hashes: &[TurnHash] = &[];
            let file = crate::replay::build_replay_file(
                &tables,
                &played.recorded,
                &played.log,
                hashes,
                "",
                &["A".into(), "B".into()],
                Some(outcome),
                end,
                played.room.world.turn().round,
                &cast_log,
            );
            let bytes = net::replay::encode_replay_file(&file).unwrap();
            let opened = crate::replay::decode_replay_bytes(&bytes, &tables).unwrap();

            let blobs: content::Blobs = opened.replay.blobs.iter().cloned().collect();
            let init = content::resolve(&opened.replay.start, &blobs, &tables).unwrap();
            let world = Sim::new(tables.clone(), &init).unwrap();
            let mut again = Lockstep::new(RoomSim::new(world, &init), 0, Vec::new());
            for (seq, e) in (1..).zip(&opened.replay.log) {
                again.on_log(seq, e.clone()).unwrap();
            }
            while again.advance(600, &mut Vec::new()) > 0 {}
            assert_eq!(again.sim_mut().world.state_hash(), hash, "{at}");
            assert_eq!(again.sim().score.stats, played.room.score.stats, "{at}");
            assert_eq!(again.sim().casts.snapshot(&tables), cast_log, "{at}");

            let (indirect, lines) = crate::replay::shown_at_the_end(opened, tables.clone());
            let total: u32 = played.room.score.stats.iter().map(|s| s.env).sum();
            assert_eq!(indirect, total, "{at}: the total above the log");
            assert!(!lines.is_empty(), "{at}");
            for line in &lines {
                let same = |e: &&ui::CastLogEntry| (e.tick, e.seat) == (line.tick, line.seat);
                let ours = cast_log.iter().filter(same);
                let found = ours.clone().any(|e| {
                    (e.damage, e.self_damage, e.knockouts)
                        == (line.damage, line.self_damage, line.knockouts)
                });
                assert!(
                    found,
                    "{at}: {line:?} is not in the log: {:?}",
                    ours.collect::<Vec<_>>()
                );
            }
        }
    }
    assert!(kos > 0 && finales > 2, "{kos} knockouts, {finales} finales");
}

/// One line for each knockout in turns: who gets it in the summary and in the log, and what led to it.
fn why(finale: Option<Calamity>, first: u64, part: u64) {
    for n in 0..built_in_maps().len() {
        let seed = first + part * 100 + n as u64;
        let name = format!("{finale:?} {} {seed}", built_in_maps()[n].0);
        let seats = if seed >= 8_000 { 4 } else { 2 };
        let (mut kos, mut log) = (vec![0u32; seats], vec![0u32; seats]);
        let (mut turn, mut turn_casts) = (0u32, String::new());
        let mut active = 9;
        let mut hits: Vec<Vec<(u32, u32, String)>> = vec![Vec::new(); seats];
        let mut casts: Vec<(u32, u32, bool)> = vec![(0, 0, false); seats];
        let mut last_by = vec![None; seats];
        play(n, seed, finale, false, |room, events| {
            let tick = room.world.tick_count();
            for e in events {
                match e {
                    SimEvent::TurnBegan { seat, .. } => {
                        turn += 1;
                        active = seat.0;
                        turn_casts.clear();
                    }
                    SimEvent::Cast { artificer, .. } => {
                        turn_casts.push('c');
                        casts[usize::from(artificer.0)] = (turn, tick, false);
                    }
                    SimEvent::SwiftCast { artificer, .. } => {
                        turn_casts.push('s');
                        casts[usize::from(artificer.0)] = (turn, tick, true);
                    }
                    SimEvent::Damage {
                        artificer,
                        amount,
                        cause,
                        by,
                        ..
                    } => hits[usize::from(artificer.0)].push((
                        turn,
                        tick,
                        format!("{amount} {cause:?} {:?}", by.map(|b| b.0)),
                    )),
                    _ => {}
                }
            }
            let out =
                |e: &SimEvent| matches!(e, SimEvent::Knockout { .. } | SimEvent::RingOut { .. });
            if events.iter().any(out) {
                let now: Vec<u32> = room.score.stats.iter().map(|s| u32::from(s.kos)).collect();
                let logs = logged(room);
                let gain = |a: &[u32], b: &[u32]| -> Vec<usize> {
                    (0..seats).filter(|&i| b[i] > a[i]).collect()
                };
                for e in events.iter().filter(|e| out(e)) {
                    let (SimEvent::Knockout { artificer, .. }
                    | SimEvent::RingOut { artificer, .. }) = e
                    else {
                        continue;
                    };
                    let v = usize::from(artificer.0);
                    let how = if matches!(e, SimEvent::RingOut { .. }) {
                        "OUT"
                    } else {
                        "KO"
                    };
                    let tail: Vec<_> = (hits[v].iter().rev().take(4))
                        .map(|(t, at, what)| format!("-{}turns -{}t {what}", turn - t, tick - at))
                        .collect();
                    let owned: Vec<_> = (hits[v]
                        .iter()
                        .rev()
                        .filter(|h| h.2.contains("Some"))
                        .take(1))
                    .map(|(t, at, what)| format!("-{}turns -{}t {what}", turn - t, tick - at))
                    .collect();
                    let summary = gain(&kos, &now);
                    let cast: Vec<_> = (summary.iter())
                        .map(|&k| {
                            (
                                turn - casts[k].0,
                                tick - casts[k].1,
                                if casts[k].2 { "swift" } else { "cast" },
                            )
                        })
                        .collect();
                    println!(
                        "KO|{name}|{how}|v{v}|active {active}|casts {turn_casts:?}|summary {summary:?}|log {:?}|last_by {:?}|owned {owned:?}|its cast {cast:?}|{tail:?}|finale {}",
                        gain(&log, &logs),
                        last_by[v],
                        room.score.finale
                    );
                }
                (kos, log) = (now, logs);
            }
            last_by = room.score.stats.iter().map(|s| s.last_by).collect();
        });
    }
}

macro_rules! whys {
    ($($name:ident: $finale:expr, $first:expr, $part:expr;)*) => {$(
        #[test]
        #[ignore = "prints causes"]
        fn $name() {
            why(FINALES[$finale], $first, $part);
        }
    )*};
}
whys! {
    why_duel_none_0: 0, 7_000, 0;
    why_duel_none_1: 0, 7_000, 1;
    why_duel_none_2: 0, 7_000, 2;
    why_duel_lava_0: 1, 7_000, 0;
    why_duel_lava_1: 1, 7_000, 1;
    why_duel_lava_2: 1, 7_000, 2;
    why_duel_lava_3: 1, 7_000, 3;
    why_duel_storm_0: 2, 7_000, 0;
    why_duel_storm_1: 2, 7_000, 1;
    why_duel_storm_2: 2, 7_000, 2;
    why_duel_storm_3: 2, 7_000, 3;
    why_crowd_none_0: 0, 8_000, 0;
    why_crowd_none_1: 0, 8_000, 1;
    why_crowd_none_2: 0, 8_000, 2;
    why_crowd_none_3: 0, 8_000, 3;
    why_crowd_lava_0: 1, 8_000, 0;
    why_crowd_lava_1: 1, 8_000, 1;
    why_crowd_storm_0: 2, 8_000, 0;
    why_crowd_storm_1: 2, 8_000, 1;
}

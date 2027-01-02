//! A trial by the leader's rules, saved as a file and opened again: the recorder, the file and the
//! viewer must agree with the match that was played.
use super::*;
use proto::{Lockstep, LogEntry};

const HP: u16 = 40;
/// Every match here ends long before this.
const MOST_TICKS: u32 = 60 * 60 * 6;
const NAMES: [&str; 3] = ["Leader", "Rival", "Cutter"];

struct Played {
    ls: Lockstep<RoomSim>,
    recorded: crate::replay::RecordedStart,
    events: Happened,
}

/// All that happened, each with its tick.
type Happened = Vec<(u32, SimEvent)>;

/// Runs whatever the log allows, one tick at a time, and notes what happens in each.
fn run(ls: &mut Lockstep<RoomSim>, all: &mut Happened) {
    run_until(ls, all, u32::MAX);
}

fn run_until(ls: &mut Lockstep<RoomSim>, all: &mut Happened, until: u32) {
    let mut events = Vec::new();
    while ls.sim().tick_count() < until && ls.advance(1, &mut events) > 0 {
        let tick = ls.sim().world.tick_count();
        all.extend(events.drain(..).map(|e| (tick, e)));
    }
}

/// Plays one trial of three to its end. What the players do goes through the room's log and nothing
/// else, as in a real match.
fn play(
    map: &str,
    seed: u64,
    books: [usize; 3],
    players: impl FnMut(&Sim, &MatchInfo) -> Vec<TickInput>,
) -> Played {
    play_with(map, seed, books, false, players)
}

fn play_with(
    map: &str,
    seed: u64,
    books: [usize; 3],
    storm: bool,
    mut players: impl FnMut(&Sim, &MatchInfo) -> Vec<TickInput>,
) -> Played {
    let tables = real_catalog().tables.clone();
    let (_, level) = built_in_maps().iter().find(|(id, _)| *id == map).unwrap();
    let ready_made = content::starter::books(&tables).unwrap();
    let seats: Vec<_> = (0..3u8)
        .map(|i| content::LocalSeat {
            team: sim::TeamId(i),
            spellbook: ready_made[books[usize::from(i)]].0.clone(),
            skin: None,
        })
        .collect();
    let mut config = sim::MatchConfig::duel();
    config.mode = MatchMode::Live;
    config.live_rules = sim::LiveRules::Leader;
    config.hp = HP;
    if storm {
        config.sudden_death.calamity = Some(sim::Calamity::AlchemicalStorm);
        config.hp = 400;
    }
    let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &tables).unwrap();
    let recorded = crate::replay::RecordedStart {
        start,
        blobs: blobs.into_iter().collect(),
    };
    let info = MatchInfo::from_init(&init);
    let world = Sim::new(tables, &init).unwrap();
    let mut ls = Lockstep::new(RoomSim::new(world, &init), 0, Vec::new());
    let mut all = Vec::new();
    for seq in 1.. {
        let first_tick = ls.sim().world.tick_count();
        assert!(first_tick < MOST_TICKS, "the trial never ended: {all:?}");
        let inputs = (players(&ls.sim().world, &info).into_iter())
            .map(|first| {
                let mut ticks = [first; proto::BUNDLE_TICKS as usize];
                ticks[1..].iter_mut().for_each(|t| t.act = None);
                proto::Frames::encode(&ticks)
            })
            .collect();
        let bundle = LogEntry::Bundle {
            first_tick,
            ctl: Vec::new(),
            inputs,
        };
        ls.on_log(seq, bundle).unwrap();
        run(&mut ls, &mut all);
        if ls.outcome().is_some() {
            break;
        }
    }
    Played {
        ls,
        recorded,
        events: all,
    }
}

/// Saves the match as the client does, opens the file as a player would, and plays it again: once in
/// the viewer and once in the room's own simulation, which counts for the summary.
fn assert_the_file_tells_the_same(mut played: Played, crush: Option<u32>) {
    let tables = real_catalog().tables.clone();
    let ls = &mut played.ls;
    let names = NAMES.map(String::from);
    let end = ls.sim().world.tick_count();
    let cast_log = ls.sim().casts.snapshot(&tables);
    let outcome = ls.outcome();
    assert!(outcome.is_some() && ls.desync().is_none() && ls.recording_complete());
    assert!(!cast_log.is_empty());
    let why = ls.sim().casts.why(&tables, &names);
    assert!(why.is_some());
    println!("{why:?}");
    let hash = ls.sim_mut().world.state_hash();
    let file = crate::replay::build_replay_file(
        &tables,
        &played.recorded,
        &ls.recording_log(),
        ls.hash_trail(),
        "",
        &names,
        outcome,
        end,
        ls.sim().turn().round,
        &cast_log,
    );
    let bytes = net::replay::encode_replay_file(&file).unwrap();
    let opened = crate::replay::decode_replay_bytes(&bytes, &tables).unwrap();
    assert_eq!(
        opened.replay.start.config.live_rules,
        sim::LiveRules::Leader
    );
    assert_eq!(opened.summary.total_ticks, end);
    assert_eq!(opened.summary.outcome, outcome);
    let world = crate::replay::build_sim_for_replay(&opened.replay, &tables).unwrap();

    if let Some(at) = crush {
        let total = ls.sim().score.stats.iter().map(|row| row.env).sum();
        crate::replay::check_crush_seek(opened.clone(), tables.clone(), at, total);
    }

    // From here on nothing but the opened file is used.
    let file = &opened.replay;
    let blobs: content::Blobs = file.blobs.iter().cloned().collect();
    let init = content::resolve(&file.start, &blobs, &tables).unwrap();
    let books = file.start.seats.iter().map(|s| s.spellbook.clone());
    let books: Vec<_> = books.collect();

    // The room's simulation, which counts for the summary.
    let mut again = Lockstep::new(RoomSim::new(world.clone(), &init), 0, Vec::new());
    for (seq, entry) in (1..).zip(&file.log) {
        again.on_log(seq, entry.clone()).unwrap();
    }
    let mut happened = Happened::new();
    if let Some(at) = crush {
        // A watcher already has the whole log but is still playing earlier ticks.
        // Both the summary and the cast line must follow the watcher's world.
        for (tick, n) in [(at - 1, 0), (at, 1)] {
            run_until(&mut again, &mut happened, tick);
            assert_eq!(again.sim().tick_count(), tick);
            let rival = &again.sim().score.stats[1];
            assert_eq!((rival.kos, rival.stolen), (n, n));
            let mut lines = again.sim().casts.snapshot(&tables);
            again.sim().casts.tell_steals(&mut lines, &names);
            let mine: Vec<_> = lines.iter().filter(|e| e.seat == SeatId(1)).collect();
            assert!(!mine.is_empty());
            assert_eq!(mine.iter().map(|e| e.knockouts).sum::<u8>(), n);
            assert_eq!(
                mine.iter().map(|e| e.stolen_from.len()).sum::<usize>(),
                usize::from(n)
            );
        }
    }
    run(&mut again, &mut happened);
    assert_same_events(&happened, &played.events);
    assert_eq!(again.sim().world.tick_count(), end);
    assert_eq!(again.sim_mut().world.state_hash(), hash);
    assert_eq!(again.outcome(), outcome);
    assert_eq!(again.sim().score.stats, ls.sim().score.stats);
    let lives = |s: &Sim| [0, 1, 2].map(|i| s.live_life(ArtificerId(i)));
    assert_eq!(lives(&again.sim().world), lives(&ls.sim().world));
    assert_eq!(again.sim().casts.snapshot(&tables), cast_log);
    assert_eq!(again.sim().casts.why(&tables, &names), why);

    // The viewer, with the cast log it shows.
    let teams = (opened.replay.start.seats.iter()).map(|s| s.team).collect();
    let config = opened.replay.start.config.clone();
    let mut shown = crate::replay::CastLogRecorder::new(Vec::new(), books, Vec::new());
    shown = shown.telling(&config, teams, 0);
    let budget = net::replay::KeyframeBudget::Desktop;
    let mut viewer = net::replay::ReplayPlayer::new(opened, world, budget);
    assert!(viewer.index_all().done);
    assert!(viewer.hash_mismatch().is_none());
    let mut happened = Happened::new();
    let mut events = Vec::new();
    while viewer.step_playback(1, &mut events) > 0 {
        shown.observe(&tables, viewer.sim(), &events);
        let tick = viewer.current_tick();
        happened.extend(events.drain(..).map(|e| (tick, e)));
    }
    assert_same_events(&happened, &played.events);
    assert_eq!(viewer.current_tick(), end);
    assert_eq!(viewer.sim_mut().state_hash(), hash);
    assert_eq!(shown.snapshot(&tables), cast_log);
    assert_eq!(shown.why(&tables, &names), why);
    let told = |casts: &crate::replay::CastLogRecorder| {
        let mut log = casts.snapshot(&tables);
        casts.tell_steals(&mut log, &names);
        log
    };
    let log = told(&shown);
    assert_eq!(log, told(&ls.sim().casts));
    let taken = |(_, e): &&(u32, SimEvent)| matches!(e, SimEvent::LifeTaken { .. });
    assert_eq!(
        log.iter().map(|e| e.stolen_from.len()).sum::<usize>(),
        played.events.iter().filter(taken).count()
    );
}

/// One by one, so that a difference names the first event that is not the same.
fn assert_same_events(replayed: &Happened, played: &Happened) {
    for (a, b) in replayed.iter().zip(played) {
        assert_eq!(a, b);
    }
    assert_eq!(replayed.len(), played.len());
}

/// Where a shot from `from` must point to reach `to` in a straight line.
fn towards(from: sim::Px, to: (i32, i32)) -> u16 {
    let (dx, dy) = (f64::from(to.0 - from.x), f64::from(from.y - 7 - to.1));
    (dy.atan2(dx) / std::f64::consts::TAU * 65536.).rem_euclid(65536.) as u16
}

/// Ordinary inputs that bring about the one knockout in which everything meets: a hanging bath, cut loose by
/// one rival, falls on the leader whom the other has just hurt, and so a life changes hands. Each step
/// waits for what the match shows, so new numbers in the spells don't break it.
struct Script {
    /// The leader's health when everybody stands in place.
    whole: Option<u16>,
    /// When the rival hurt it.
    hurt: Option<u32>,
    taken: bool,
}

impl Script {
    const LEADER: usize = 0;
    const RIVAL: usize = 1;
    const CUTTER: usize = 2;
    /// Below the West outer bath of the Acid Catacombs, a few steps from where the leader starts.
    const BELOW: i32 = 80;
    /// The middle of its left rope.
    const ROPE: (i32, i32) = (67, 31);
    /// Where they drop in: the leader where it stood, the rival a few steps behind it, and the cutter
    /// on the ledge beside the rope.
    const DROP: [(u16, u16); 3] = [(80, 137), (122, 133), (30, 77)];
    /// Ignis: Ember Dart, Firebomb and Fire Drill.
    const DART: u8 = 0;
    const BOMB: u8 = 2;
    const DRILL: u8 = 3;

    fn inputs(&mut self, sim: &Sim) -> Vec<TickInput> {
        let tick = sim.tick_count();
        let all = sim.artificers();
        let life = [0, 1, 2].map(|i| sim.live_life(ArtificerId(i)).unwrap());
        let leader = all[Self::LEADER];
        self.taken |= life[Self::RIVAL].lives == 3 && self.hurt.is_some();
        let set = sim.live_leads(ArtificerId(0)) && all.iter().all(|a| a.alive);
        if set {
            let whole = *self.whole.get_or_insert(leader.hp);
            if leader.hp < whole {
                self.hurt.get_or_insert(tick);
            }
        }
        (0..3)
            .map(|i| {
                let me = all[i];
                let mut input = TickInput::default();
                // Several tries a second: too early ones are refused.
                let try_now = tick.is_multiple_of(12);
                // A little higher or lower each time, until one hits.
                let nth = (tick / 60 % 6) as usize;
                if !me.alive {
                    let (x, y) = Self::DROP[i];
                    if life[i].lives > 0 && try_now {
                        input.act = Some(Act::Respawn { x, y });
                    }
                    return input;
                }
                let mut cast = |slot, aim| {
                    input.aim = aim;
                    if try_now {
                        input.act = Some(Act::Cast { slot, power: 100 });
                    }
                };
                let feet = 49_152;
                match i {
                    Self::LEADER => {
                        if me.pos.x < Self::BELOW - 1 {
                            input.buttons = sim::buttons::RIGHT;
                        } else if me.pos.x > Self::BELOW + 1 {
                            input.buttons = sim::buttons::LEFT;
                        }
                    }
                    // Once each at the start, and to the end when all is done.
                    _ if self.taken || life[i].lives == 3 => cast(Self::BOMB, feet),
                    Self::RIVAL if set && self.hurt.is_none() => {
                        let up = [0, 4, 8, 14, 20, -4][nth];
                        cast(
                            Self::DART,
                            towards(me.pos, (leader.pos.x, leader.pos.y - up)),
                        );
                    }
                    Self::CUTTER if set && self.hurt.is_some() => {
                        // The drill takes long to come back, so other spells follow it.
                        let since = (tick - self.hurt.unwrap_or(tick)) / 40 % 3;
                        let slot = [Self::DRILL, Self::BOMB, Self::DART][since as usize];
                        cast(slot, towards(me.pos, Self::ROPE));
                    }
                    _ => {}
                }
                input
            })
            .collect()
    }
}

#[test]
fn a_crush_that_takes_the_leaders_life_is_the_same_in_a_saved_replay() {
    let mut script = Script {
        whole: None,
        hurt: None,
        taken: false,
    };
    let played = play("acid_catacombs", 1, [0; 3], |sim, _| script.inputs(sim));
    let leader = ArtificerId(0);
    for (tick, e) in &played.events {
        match e {
            SimEvent::Damage {
                artificer,
                amount,
                cause,
                by,
                ..
            } if *artificer == leader => println!("{tick}: {amount} by {by:?}, {cause:?}"),
            SimEvent::Knockout { .. } | SimEvent::RingOut { .. } | SimEvent::LifeTaken { .. } => {
                println!("{tick}: {e:?}");
            }
            SimEvent::Cast { .. } | SimEvent::SupportLost { .. } if *tick < 2_000 => {
                println!("{tick}: {e:?}");
            }
            _ => {}
        }
    }
    let mut all = played.events.iter();
    assert!(
        all.any(|(_, e)| matches!(e, SimEvent::SupportLost { .. })),
        "no shot brings the bath down"
    );
    // One tick: the bath hits for more than the leader has left, knocks it out, and the life goes to
    // the rival who hurt it before.
    let (at, amount) = (played.events.iter())
        .find_map(|(tick, e)| match e {
            SimEvent::Damage {
                artificer,
                amount,
                cause: sim::DamageCause::Crush,
                ..
            } if *artificer == leader => Some((*tick, *amount)),
            _ => None,
        })
        .expect("the bath hits the leader");
    let mut left = HP;
    let mut claim = None;
    for (tick, e) in played.events.iter().filter(|(tick, _)| *tick < at) {
        match e {
            SimEvent::Damage {
                artificer,
                amount,
                by,
                ..
            } if *artificer == leader => {
                left = left.saturating_sub(*amount);
                claim = by.map(|by| (by, *tick)).or(claim);
            }
            SimEvent::Knockout { artificer, .. } => assert_ne!(*artificer, leader, "too early"),
            _ => {}
        }
    }
    assert!(left > 0 && amount >= left, "{amount} of {left}");
    let (by, hurt) = claim.expect("the rival hits first");
    assert_eq!(by, SeatId(1));
    assert!(at - hurt <= sim::KNOCKOUT_CREDIT_TICKS);
    let then = |wanted: &dyn Fn(&SimEvent) -> bool| {
        let mut now = played.events.iter().filter(|(tick, _)| *tick == at);
        now.any(|(_, e)| wanted(e))
    };
    assert!(then(
        &|e| matches!(e, SimEvent::Knockout { artificer, .. } if *artificer == leader)
    ));
    assert!(then(
        &|e| matches!(e, SimEvent::LifeTaken { artificer, from, .. }
        if (*artificer, *from) == (ArtificerId(1), leader))
    ));
    let lives = |(_, e): &&(u32, SimEvent)| matches!(e, SimEvent::LifeTaken { .. });
    assert_eq!(played.events.iter().filter(lives).count(), 1);
    let stats = &played.ls.sim().score.stats;
    assert_eq!((stats[1].kos, stats[1].stolen), (1, 1));
    assert_eq!((stats[2].kos, stats[2].stolen), (0, 0));
    assert_the_file_tells_the_same(played, Some(at));
}

/// An ordinary match of bots, whatever happens in it.
#[test]
fn a_leader_trial_of_bots_is_the_same_in_a_saved_replay() {
    let mut bots = [0, 1, 2].map(|i| agent::LiveBot::new(agent::BotKind::Tactical, SeatId(i)));
    let played = play("gallows_bridges", 1, [0, 1, 2], |sim, info| {
        bots.iter_mut().map(|b| b.input(sim, info)).collect()
    });
    assert_the_file_tells_the_same(played, None);
}

#[test]
fn usurp_storm_replays_weather_damage_without_crediting_a_bystander() {
    let played = play_with("gallows_bridges", 11, [0, 1, 2], true, |_, _| {
        vec![TickInput::default(); 3]
    });
    let room = played.ls.sim();
    assert!(room.score.storm_damage > 0 && room.score.storm_kos > 0);
    // Nobody cast, so nobody has hurt anybody, themselves included.
    for row in &room.score.stats {
        assert_eq!((row.dealt, row.env, row.self_dmg, row.kos), (0, 0, 0, 0));
    }
    assert!(
        room.casts
            .snapshot(room.world.tables())
            .iter()
            .any(|c| c.caster == "the Storm" && c.knockouts > 0)
    );
    assert_the_file_tells_the_same(played, None);
}

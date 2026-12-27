//! Measure six-seat Live Trials with the normal Sudden Death clock. Native
//! builds record the wire bundles. The browser replays them with no local seat.
use proto::{LogEntry, ServerMsg};
use sim::Sim;
use std::sync::Arc;

type Recording = (sim::MatchStart, content::Blobs, Vec<Vec<u8>>, u64);

fn tables() -> Arc<sim::Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    use sim::{MatchConfig, MatchMode, Needs, SeatId, TeamId, TickInput};
    let t = tables();
    let entries: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../playtests/league/sonnet-s1/round-4-entries.json"
    ))
    .unwrap();
    let league: Vec<_> = entries
        .iter()
        .map(|e| {
            let mut b = t.default_spellbook.clone();
            b.name = e["name"].as_str().unwrap().to_owned();
            for (i, s) in e["spells"].as_array().unwrap().iter().enumerate() {
                *b.slot_mut(i as u8).unwrap().0 =
                    content::starter::recipe(&t, i, s.as_str().unwrap()).unwrap();
            }
            sim::validate_spellbook(&t, &b).unwrap();
            b
        })
        .collect();
    let starters: Vec<_> = content::starter::books(&t)
        .unwrap()
        .into_iter()
        .map(|s| s.0)
        .collect();
    let maps: Vec<_> = content::builtin::levels()
        .unwrap()
        .into_iter()
        .filter(|(_, l)| l.meta.spawns.len() >= 6)
        .collect();
    let mut args = std::env::args().skip(1);
    let from: usize = args.next().unwrap().parse().unwrap();
    let count: usize = args.next().unwrap().parse().unwrap();
    let folder = std::env::var("JSON").unwrap_or_else(|_| ".".into());
    for seed in from..from + count {
        let (name, map) = &maps[seed % maps.len()];
        for (group, books) in [
            ("league", &league),
            ("starters", &starters),
            ("late", &starters),
        ] {
            // Separate long replay fixture. Two friends only start playing
            // after the first minute. Keep the normal Sudden Death clock.
            if group == "late" && map.w < 900 {
                continue;
            }
            let mut config = MatchConfig::duel();
            config.mode = MatchMode::Live;
            config.gravity = map.meta.gravity().unwrap();
            config.wind = map.meta.wind();
            let seats: Vec<_> = (0..6)
                .map(|i| content::LocalSeat {
                    team: TeamId(i),
                    skin: None,
                    spellbook: books[(seed / maps.len() + seed + usize::from(i)) % books.len()]
                        .clone(),
                })
                .collect();
            let (start, blobs) = content::local_start(seed as u64, config, map, &seats).unwrap();
            let init = content::resolve(&start, &blobs, &t).unwrap();
            let info = agent::MatchInfo::from_init(&init);
            let mut world = Sim::new(t.clone(), &init).unwrap();
            let mut bots: Vec<_> = (0..6)
                .map(|i| agent::LiveBot::new(agent::BotKind::Tactical, SeatId(i)))
                .collect();
            let mut inputs = [[TickInput::default(); 2]; 6];
            let mut events = vec![];
            let mut bundles = vec![];
            while !matches!(world.needs(), Needs::Finished(_)) && world.tick_count() < 36000 {
                let first_tick = world.tick_count();
                for k in 0..2 {
                    let mut step = [TickInput::default(); 6];
                    if matches!(world.needs(), Needs::Finished(_)) {
                        for seat in &mut inputs {
                            seat[k] = TickInput::default();
                        }
                        break;
                    }
                    for (i, b) in bots.iter_mut().enumerate() {
                        if group != "late" || i >= 2 || world.tick_count() >= 3600 {
                            step[i] = b.input(&world, &info);
                        }
                        inputs[i][k] = step[i];
                    }
                    events.clear();
                    world.tick_multi(&step, &mut events);
                }
                let entry = LogEntry::Bundle {
                    first_tick,
                    ctl: vec![],
                    inputs: inputs
                        .iter()
                        .map(|pair| proto::Frames::encode(pair))
                        .collect(),
                };
                bundles.push(proto::encode(&ServerMsg::Log {
                    seq: bundles.len() as u32 + 1,
                    entry,
                }));
            }
            let bytes: usize = bundles.iter().map(Vec::len).sum();
            let recording: Recording = (start, blobs, bundles, world.state_hash());
            let path = format!("{folder}/{group}-{seed}.bin");
            std::fs::write(path, proto::encode(&recording)).unwrap();
            println!(
                "trial {group} {seed} {name} {} {} {} {bytes}",
                map.w,
                world.tick_count(),
                world.turn().sudden_death
            );
        }
    }
}

#[cfg(target_family = "wasm")]
fn main() {}

#[cfg(target_family = "wasm")]
mod replay {
    use super::*;
    use std::cell::RefCell;
    struct Replay {
        driver: proto::Lockstep<Sim>,
        frames: Vec<Vec<u8>>,
        expected: u64,
    }
    thread_local! {
        static TABLES: Arc<sim::Tables> = tables();
        static DATA: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
        static RUN: RefCell<Option<Replay>> = const { RefCell::new(None) };
    }

    #[unsafe(no_mangle)]
    pub fn allocate_recording(len: u32) -> *mut u8 {
        DATA.with_borrow_mut(|data| {
            data.resize(len as usize, 0);
            data.as_mut_ptr()
        })
    }
    #[unsafe(no_mangle)]
    pub fn begin() -> u32 {
        let (start, blobs, frames, expected): Recording =
            DATA.with_borrow(|data| proto::decode(data).unwrap());
        let t = TABLES.with(Arc::clone);
        let init = content::resolve(&start, &blobs, &t).unwrap();
        let world = Sim::new(t, &init).unwrap();
        let driver = proto::Lockstep::new(world, 0, vec![]);
        let n = frames.len() * 2;
        RUN.with_borrow_mut(|r| {
            *r = Some(Replay {
                driver,
                frames,
                expected,
            })
        });
        n as u32
    }
    #[unsafe(no_mangle)]
    pub fn advance(ticks: u32) -> u32 {
        RUN.with_borrow_mut(|r| {
            let r = r.as_mut().unwrap();
            let driver = &mut r.driver;
            for _ in 0..ticks {
                let tick = driver.sim().tick_count();
                if tick.is_multiple_of(2) {
                    let ServerMsg::Log {
                        seq,
                        entry: entry @ LogEntry::Bundle { .. },
                    } = proto::decode_server(&r.frames[tick as usize / 2]).unwrap()
                    else {
                        panic!()
                    };
                    driver.on_log(seq, entry).unwrap();
                }
                assert_eq!(driver.advance(1, &mut Vec::new()), 1);
            }
            driver.drain_outgoing(&mut Vec::new());
            driver.sim().tick_count()
        })
    }
    #[unsafe(no_mangle)]
    pub fn agrees() -> bool {
        RUN.with_borrow_mut(|r| {
            let r = r.as_mut().unwrap();
            r.driver.sim_mut().state_hash() == r.expected
        })
    }
}

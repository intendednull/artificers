//! Measure six-seat Live Trials with the clock extended for timing. Native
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
        {
            let group = "starters";
            let books = &starters;
            let mut config = MatchConfig::duel();
            config.mode = MatchMode::Live;
            config.hp = 5000;
            config.sudden_death.calamity = None;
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
            while !matches!(world.needs(), Needs::Finished(_)) && world.tick_count() < 27000 {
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
                        step[i] = b.input(&world, &info);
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
            costs(name, &recording, false);
            costs(name, &recording, true);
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

// Measure the actual history allocator and handoff encoder at each checkpoint.
// Only this in-memory fixture sets a longer RoomConfig. Production is unchanged.
#[cfg(not(target_family = "wasm"))]
fn costs(name: &str, recording: &Recording, moving: bool) {
    use proto::*;
    let (start, blobs, items, _) = recording;
    let code = RoomCode("HST234".into());
    let mut cfg = RoomConfig::new(code.clone(), RoomKind::Relay);
    cfg.live_log_ring_ticks = 18000;
    let mut room = RoomCore::new(cfg.clone());
    let count = start.seats.len() as u16;
    for i in 1..=count {
        room.handle(0,ConnId(i),ClientMsg::Hello{proto:PROTO_VERSION,sim_id:1,room:code.clone(),role:Role::Player,name:"Ada".into(),token:None,resume_seq:None},[i as u8;16]);
    }
    let level = start.level;
    for (i,part) in blobs[&level].chunks(proto::room::BLOB_CHUNK).enumerate() {
        room.handle(0,ConnId(1),ClientMsg::Blob{hash:level,offset:(i*proto::room::BLOB_CHUNK) as u32,bytes:part.to_vec()},[1;16]);
    }
    for op in [LobbyOp::SetConfig(start.config.clone()),LobbyOp::SetLevel(level)] {
        room.handle(0,ConnId(1),ClientMsg::Lobby(op),[0;16]);
    }
    for i in 1..=count {
        let seat=SeatId(i as u8-1);
        let book=start.seats[usize::from(seat.0)].spellbook.clone();
        for op in [LobbyOp::SetSpellbook{seat,spellbook:book},LobbyOp::BlobOk(level),LobbyOp::SetReady(true)] {
            room.handle(5000,ConnId(i),ClientMsg::Lobby(op),[0;16]);
        }
    }
    let mut entropy = [0;16];
    entropy[..8].copy_from_slice(&start.seed.to_le_bytes());
    room.handle(5000,ConnId(1),ClientMsg::Lobby(LobbyOp::Start),entropy);
    assert!(room.is_live());
    let setup = room.export(5000).len();
    for (j,bytes) in items.iter().take(9000).enumerate() {
        let now = 5000 + (1000*(j as u64+1)).div_ceil(30);
        let ServerMsg::Log{entry:LogEntry::Bundle{inputs,..},..}=proto::decode_server(bytes).unwrap() else{panic!()};
        for (idx, recorded) in inputs.into_iter().enumerate() {
            let seat=SeatId(idx as u8);
            let frames = if moving {
                let f=|k:u64|TickInput{aim: ((now+k)%900) as u16,..Default::default()};
                Frames::encode(&[f(0),f(1)])
            } else {recorded};
            let out=room.handle(now,ConnId(idx as u16+1),ClientMsg::LiveInput{seat,frames},[0;16]);
            assert!(!out.iter().any(|o|matches!(o,Out::Send(_,ServerMsg::Error{..}))));
        }
        room.tick(now);
        if [5400,7200,8700,9000].contains(&(j+1)) {
            let data = room.export(now);
            let bytes=room.history_bytes();
            let old = RoomCore::import(RoomConfig::new(code.clone(),RoomKind::Relay),&data,now).is_ok();
            println!("cost {name} moving={moving} age={} entries={} start={} charge={bytes} address={} server={} setup={setup} map={} handoff={} imported_by_current={old}", (j+1)/30,room.live_ring_len(),room.live_ring_len()==j+2,history::ADDRESS_BYTES/bytes,history::SERVER_BYTES/bytes,room.file_bytes(),data.len());
        }
    }
}

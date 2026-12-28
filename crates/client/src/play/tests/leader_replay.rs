//! A trial by the leader's rules, saved as a file and opened again: the recorder, the file and the
//! viewer must agree with the match that was played.
use super::*;
use proto::{Lockstep, LogEntry};

const HP: u16 = 60;
/// Bots end a trial long before this.
const MOST_TICKS: u32 = 60 * 60 * 6;

struct Played {
    ls: Lockstep<RoomSim>,
    recorded: crate::replay::RecordedStart,
    init: MatchInit,
    crushes: u32,
}

impl Played {
    fn stolen(&self) -> u32 {
        let stats = &self.ls.sim().score.stats;
        stats.iter().map(|s| u32::from(s.stolen)).sum()
    }
}

/// Three bots with ready-made books on a shipped map. What they do goes through the room's log and
/// nothing else, as in a real match.
fn play(map: &str, seed: u64) -> Option<Played> {
    let tables = real_catalog().tables.clone();
    let (_, level) = built_in_maps().iter().find(|(id, _)| *id == map).unwrap();
    let books = content::starter::books(&tables).unwrap();
    let seats: Vec<_> = (0..3u8)
        .map(|i| content::LocalSeat {
            team: sim::TeamId(i),
            spellbook: books[usize::from(i)].0.clone(),
            skin: None,
        })
        .collect();
    let mut config = sim::MatchConfig::duel();
    config.mode = MatchMode::Live;
    config.live_rules = sim::LiveRules::Leader;
    config.hp = HP;
    let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &tables).unwrap();
    let recorded = crate::replay::RecordedStart {
        start,
        blobs: blobs.into_iter().collect(),
    };
    let info = agent::MatchInfo::from_init(&init);
    let world = Sim::new(tables, &init).unwrap();
    let mut ls = Lockstep::new(RoomSim::new(world, &init), 0, Vec::new());
    let mut bots: Vec<_> = (0..3)
        .map(|i| agent::LiveBot::new(agent::BotKind::Tactical, SeatId(i)))
        .collect();
    let (mut seq, mut crushes) = (0, 0);
    let mut events = Vec::new();
    while ls.outcome().is_none() {
        let first_tick = ls.sim().world.tick_count();
        if first_tick > MOST_TICKS {
            return None;
        }
        let inputs = (bots.iter_mut())
            .map(|bot| {
                let first = bot.input(ls.sim(), &info);
                let mut ticks = [first; proto::BUNDLE_TICKS as usize];
                ticks[1..].iter_mut().for_each(|t| t.act = None);
                proto::Frames::encode(&ticks)
            })
            .collect();
        seq += 1;
        let bundle = LogEntry::Bundle {
            first_tick,
            ctl: Vec::new(),
            inputs,
        };
        ls.on_log(seq, bundle).unwrap();
        events.clear();
        while ls.advance(proto::BUNDLE_TICKS, &mut events) > 0 {}
        let crush = |e: &&SimEvent| {
            matches!(
                e,
                SimEvent::Damage {
                    amount: 1..,
                    cause: sim::DamageCause::Crush,
                    ..
                }
            )
        };
        crushes += events.iter().filter(crush).count() as u32;
    }
    Some(Played {
        ls,
        recorded,
        init,
        crushes,
    })
}

#[test]
#[ignore = "prints how often a trial of bots has a stolen life and a crush"]
fn leader_replay_probe() {
    for map in [
        "gallows_bridges",
        "drowned_apothecary",
        "frozen_reliquary",
        "powder_mill",
        "acid_catacombs",
        "obsidian_spire",
        "belltower_foundry",
        "volcanic_forge",
    ] {
        let one = |seed| {
            play(map, seed).map_or("unfinished".into(), |p| {
                let end = p.ls.sim().world.tick_count();
                format!(
                    "{seed}: {} stolen, {} crushes, {end} ticks",
                    p.stolen(),
                    p.crushes
                )
            })
        };
        let lines: Vec<String> = std::thread::scope(|s| {
            let parts: Vec<_> = (0..4u64)
                .map(|n| s.spawn(move || (0..6).map(|k| one(n * 6 + k)).collect::<Vec<_>>()))
                .collect();
            parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
        });
        for line in lines {
            println!("PROBE {map} {line}");
        }
    }
}

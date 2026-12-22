//! Live Trials between the league books (`--live=PLAYERS`), played by the reactive Tactical bot.
//! The entrants' scripts are turn-based, so only their books carry over.
use super::{Entry, Options, blame};
use serde_json::{Value, json};
use sim::{MatchConfig, MatchMode, Needs, Outcome, Sim, SimEvent, Tables, TickInput};
use std::sync::Arc;

/// Longest trial, in ticks: ten minutes.
const STOP: u32 = 36_000;

pub fn trial(
    t: &Arc<Tables>,
    map: &str,
    level: &content::LevelData,
    seed: u64,
    players: &[&Entry],
    options: Options,
) -> Value {
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Live;
    config.gravity = level.meta.gravity().expect("validated arena gravity");
    config.wind = level.meta.wind();
    let seats: Vec<_> = players
        .iter()
        .enumerate()
        .map(|(i, e)| content::LocalSeat {
            team: sim::TeamId(i as u8),
            spellbook: e.book.clone(),
            skin: None,
        })
        .collect();
    let (start, blobs) = content::local_start(seed, config, level, &seats).expect("trial start");
    let init = content::resolve(&start, &blobs, t).expect("trial init");
    let mut sim = Sim::new(t.clone(), &init).expect("valid trial");
    let info = agent::MatchInfo::from_init(&init);
    let n = players.len();
    let mut bots: Vec<_> = players
        .iter()
        .zip(0..)
        .map(|(e, i)| {
            let kind = agent::BotKind::parse(e.pilot).unwrap_or(agent::BotKind::Tactical);
            agent::LiveBot::new(kind, sim::SeatId(i))
        })
        .collect();
    let (mut events, mut inputs) = (Vec::new(), vec![TickInput::default(); n]);
    let mut casts = vec![[0u32; sim::SLOTS]; n];
    let mut ledger = blame::Ledger::new(&sim);
    let mut falls: Vec<Value> = Vec::new();
    let outcome = loop {
        if let Needs::Finished(o) = sim.needs() {
            break match o {
                Outcome::Win(team) => json!(team.0),
                Outcome::Draw => json!("draw"),
            };
        }
        if sim.tick_count() >= STOP {
            break json!("stopped");
        }
        for (i, input) in inputs.iter_mut().enumerate() {
            let key = u64::from(sim.tick_count()) * 8 + i as u64 + 1;
            *input = options.shake.apply(seed, key, bots[i].input(&sim, &info));
        }
        events.clear();
        sim.tick_multi(&inputs, &mut events);
        let last = ledger.saw(&sim, &events);
        for ev in &events {
            match ev {
                SimEvent::Cast {
                    artificer, slot, ..
                } => casts[usize::from(artificer.0)][usize::from(*slot)] += 1,
                SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. } => {
                    let i = usize::from(artificer.0);
                    let by = last
                        .iter()
                        .rfind(|(v, ..)| *v == i)
                        .map(|(_, what, _)| what);
                    falls.push(json!({"tick": sim.tick_count(), "seat": i, "last": by,
                        "ring_out": matches!(ev, SimEvent::RingOut { .. }),
                        "lost_to": std::mem::take(&mut ledger.lost[i])}));
                }
                _ => {}
            }
        }
    };
    json!({"live": n, "map": map, "seed": seed, "outcome": outcome, "ticks": sim.tick_count(),
        "seats": players.iter().map(|p| &p.book.name).collect::<Vec<_>>(),
        "casts": casts, "falls": falls,
        "tide": sim.turn().sudden_death, "hash": format!("{:016x}", sim.state_hash())})
}

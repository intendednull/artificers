//! One league match as a replay file (`--replay=INDEX,FILE`), to watch in the game's own viewer.
use std::sync::Arc;

use proto::replay_file::{ReplayFile, ReplaySummary, SeatSummary, encode_replay_file};
use proto::{BlobHash, Frames, LogEntry, MatchStart, Replay, SeatStart};
use sim::{MatchInit, SIM_VERSION, SeatId, Sim, Tables, TickInput};

/// Every input a script gave: who, on which turn, and what. One per tick that asked for one.
pub type Inputs = Vec<(SeatId, proto::Turn, TickInput)>;

/// Encodes the match and plays the result once more, which must end in the same state.
pub fn save(
    t: &Arc<Tables>,
    level: &content::LevelData,
    init: &MatchInit,
    inputs: &Inputs,
    names: &[&str],
    end: u64,
) -> Result<Vec<u8>, String> {
    let blob = level.to_blob().map_err(|e| format!("{e:?}"))?;
    let start = MatchStart {
        seed: init.seed,
        config: init.config.clone(),
        level: BlobHash::of(&blob),
        seats: init
            .seats
            .iter()
            .map(|s| SeatStart {
                team: s.team,
                artificers: s.artificers,
                spellbook: s.spellbook.clone(),
                tombstone: s.tombstone,
                skin: None,
            })
            .collect(),
    };
    let log: Vec<LogEntry> = inputs
        .chunk_by(|a, b| (a.0, a.1) == (b.0, b.1))
        .map(|turn| LogEntry::Input {
            seat: turn[0].0,
            turn: turn[0].1,
            frames: Frames::encode(&turn.iter().map(|i| i.2).collect::<Vec<_>>()),
        })
        .collect();
    let blobs = content::Blobs::from([(start.level, blob.clone())]);
    let again = content::resolve(&start, &blobs, t).map_err(|e| format!("{e:?}"))?;
    let sim = Sim::new(t.clone(), &again).map_err(|e| format!("{e:?}"))?;
    let mut play = proto::Lockstep::new(sim, 0, Vec::new());
    for (i, entry) in log.iter().enumerate() {
        play.on_log(i as u32 + 1, entry.clone())
            .map_err(|e| format!("{e:?}"))?;
    }
    while play.advance(600, &mut Vec::new()) > 0 {}
    if play.sim().clone().state_hash() != end {
        return Err("the replay does not end like the match".into());
    }
    let seats = names
        .iter()
        .zip(&init.seats)
        .zip(0..)
        .map(|((name, seat), i)| SeatSummary {
            seat: SeatId(i),
            name: (*name).into(),
            team: seat.team,
            spellbook_name: (*name).into(),
        });
    encode_replay_file(&ReplayFile {
        sim_version: SIM_VERSION,
        content_hash: t.content_hash,
        summary: ReplaySummary {
            map_title: level.meta.title.clone(),
            seats: seats.collect(),
            outcome: play.outcome(),
            total_ticks: play.sim().tick_count(),
            ..ReplaySummary::default()
        },
        replay: Replay {
            sim_id: sim::sim_id(t.content_hash),
            start,
            blobs: vec![(BlobHash::of(&blob), blob)],
            log,
            turn_hashes: play.hash_trail().to_vec(),
        },
    })
    .map_err(|e| format!("{e:?}"))
}

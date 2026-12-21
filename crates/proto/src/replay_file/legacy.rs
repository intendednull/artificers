//! Read the pre-label seats from ARRP 1 with the existing allocation meter.
//! The replay viewer has always stored turn matches with a fixed roster.
//! Do not try a second schema on malformed input or inspect the match version
//! to guess a wire layout.

use super::*;
use sim::{
    MatchStart, STANDARD_SLOTS, SeatStart, SpellRef, TombstoneMask, ULTIMATE_SLOTS, UtilityId,
};

#[derive(Deserialize)]
pub(super) struct File {
    sim_version: u32,
    content_hash: u64,
    summary: ReplaySummary,
    replay: OldReplay,
}

#[derive(Deserialize)]
struct OldReplay {
    sim_id: u64,
    start: Start,
    blobs: Vec<(BlobHash, Vec<u8>)>,
    log: Vec<LogEntry>,
    turn_hashes: Vec<crate::TurnHash>,
}

#[derive(Deserialize)]
struct Start {
    seed: u64,
    config: MatchConfig,
    level: BlobHash,
    seats: Vec<UnnamedSeat>,
}

#[derive(Deserialize)]
struct UnnamedSeat {
    team: TeamId,
    artificers: u8,
    spellbook: (
        String,
        [SpellRef; STANDARD_SLOTS],
        [SpellRef; ULTIMATE_SLOTS],
        UtilityId,
    ),
    tombstone: TombstoneMask,
    skin: Option<BlobHash>,
}

impl File {
    pub(super) fn upgrade(self) -> ReplayFile {
        let start = self.replay.start;
        // Retain at most one excess seat to trigger the ordinary count
        // error. Never allocate label arrays for an unbounded old roster.
        let seats = start
            .seats
            .into_iter()
            .take(usize::from(MAX_SEATS) + 1)
            .map(|s| {
                let (name, spells, ultimates, swift) = s.spellbook;
                SeatStart {
                    team: s.team,
                    artificers: s.artificers,
                    skin: s.skin,
                    tombstone: s.tombstone,
                    spellbook: Spellbook {
                        name,
                        spells,
                        ultimates,
                        swift,
                        spell_names: Default::default(),
                    },
                }
            })
            .collect();
        ReplayFile {
            sim_version: self.sim_version,
            content_hash: self.content_hash,
            summary: self.summary,
            replay: Replay {
                sim_id: self.replay.sim_id,
                start: MatchStart {
                    seed: start.seed,
                    config: start.config,
                    level: start.level,
                    seats,
                },
                blobs: self.replay.blobs,
                log: self.replay.log,
                turn_hashes: self.replay.turn_hashes,
            },
        }
    }
}

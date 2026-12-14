//! Test helpers for sessions: a [`MatchFactory`] for `proto::testkit::FakeSim` and a bot that
//! plays one frame. Used by `net`'s and `relay`'s end-to-end tests.

use proto::testkit::{FakeRules, FakeSim, Gen};
use proto::{BlobHash, MatchStart};

use crate::{BlobStore, MatchFactory, Session, Transport};

/// Levels whose first byte is [`BAD_LEVEL`] fail validation; every other non-empty blob passes.
pub const BAD_LEVEL: u8 = 0xBA;

#[derive(Clone, Copy, Debug, Default)]
pub struct FakeFactory {
    pub rules: FakeRules,
}

impl MatchFactory<FakeSim> for FakeFactory {
    fn check_level(&mut self, _hash: BlobHash, bytes: &[u8]) -> bool {
        bytes.first().is_some_and(|&b| b != BAD_LEVEL)
    }

    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<FakeSim, String> {
        match blobs.get(start.level) {
            Some(b) if self.check_level(start.level, b) => {
                Ok(FakeSim::from_start(start, self.rules))
            }
            Some(_) => Err("level fails validation".into()),
            None => Err("level blob missing".into()),
        }
    }

    fn encode_snapshot(&mut self, sim: &FakeSim) -> Option<Vec<u8>> {
        Some(sim.snapshot())
    }

    fn restore_snapshot(&mut self, compressed: &[u8]) -> Result<FakeSim, String> {
        FakeSim::restore(compressed)
    }
}

/// One client frame: advance the sim, play one random tick if a local seat is active, flush.
pub fn play_frame<T: Transport, F: MatchFactory<FakeSim>>(
    s: &mut Session<T, FakeSim, F>,
    rng: &mut Gen,
) {
    if let Some(ls) = s.lockstep_mut() {
        let mut ev = Vec::new();
        ls.advance(256, &mut ev);
        if ls.local_turn().is_some() {
            ls.push_local(rng.input(), &mut ev);
            ls.advance(256, &mut ev);
        }
    }
    s.flush();
}

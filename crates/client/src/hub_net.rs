//! Match factory for Lab and Practice. Keep ordinary matches and their replay recorder
//! in `play`. An announced room code alone is insufficient to choose this client's map.

use std::rc::Rc;
use std::sync::Arc;

use net::{BlobStore, MatchFactory};
use proto::{BlobHash, LobbyState, MatchStart, SeatKind};
use sim::{MatchConfig, MatchMode, Sim, Tables};

/// Both creators and joiners pin a locally trusted, serialized level. Compare the actual
/// bytes as well as the hash, including on the late-join path which skips OpenStart.
#[derive(Clone)]
pub(crate) struct HubMap {
    pub(crate) blob: Rc<[u8]>,
    pub(crate) hash: BlobHash,
    pub(crate) size: (u16, u16),
}

impl HubMap {
    pub(crate) fn new(blob: Vec<u8>, tables: &Tables) -> Option<Self> {
        let level = content::LevelData::from_blob(&blob).ok()?;
        if !level.fits_open_session()
            // ResetEpoch puts every currently seated player in the initial Start.
            || level.meta.spawns.len() != usize::from(proto::MAX_SEATS)
            || level.cells.iter().any(|m| tables.mat(*m).is_none())
            || !level.validate(tables).ok()
        {
            return None;
        }
        Some(Self {
            hash: BlobHash::of(&blob),
            blob: blob.into(),
            size: (level.w, level.h),
        })
    }

    pub(crate) fn matches_lobby(&self, lobby: &LobbyState) -> bool {
        lobby.started
            && lobby.config == sandbox_config()
            && lobby.level == Some(self.hash)
            && lobby.seats.len() <= usize::from(proto::MAX_SEATS)
            && lobby.seats.iter().all(|seat| seat.kind == SeatKind::Human)
    }

    pub(crate) fn matches_blob(&self, blobs: &BlobStore) -> bool {
        blobs.get(self.hash) == Some(self.blob.as_ref())
    }
}

pub(crate) fn sandbox_config() -> MatchConfig {
    MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    }
}

pub(crate) struct HubMatchFactory {
    pub(crate) lab_walk: bool,
    pub(crate) tables: Arc<Tables>,
    pub(crate) map: HubMap,
}

impl MatchFactory<Sim> for HubMatchFactory {
    fn check_level(&mut self, hash: BlobHash, bytes: &[u8]) -> bool {
        hash == self.map.hash && bytes == self.map.blob.as_ref()
    }

    fn build(&mut self, _start: &MatchStart, _blobs: &BlobStore) -> Result<Sim, String> {
        Err("Expected a running open session".into())
    }

    fn build_open_sandbox(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<Sim, String> {
        if start.level != self.map.hash
            || start.config != sandbox_config()
            || !self.map.matches_blob(blobs)
        {
            return Err("Unexpected open session level or rules".into());
        }
        let blobs = content::Blobs::from([(start.level, self.map.blob.to_vec())]);
        let init = content::resolve_open_sandbox(start, &blobs, &self.tables)
            .map_err(|_| "Invalid open session start".to_owned())?;
        let make = if self.lab_walk {
            Sim::new_lab
        } else {
            Sim::new_open_sandbox
        };
        make(self.tables.clone(), &init).map_err(|_| "Invalid open session world".to_owned())
    }

    fn encode_snapshot(&mut self, world: &Sim) -> Option<Vec<u8>> {
        content::snapshot::encode_open(world, self.map.hash).ok()
    }

    fn restore_snapshot(&mut self, bytes: &[u8]) -> Result<Sim, String> {
        let world = content::snapshot::restore_open(
            self.tables.clone(),
            bytes,
            self.map.hash,
            self.map.size,
        )
        .map_err(|_| "Invalid open session snapshot".to_owned())?;
        if world.is_lab() != self.lab_walk {
            return Err("Mismatched Lab movement rules".to_owned());
        }
        Ok(world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn production_factory_pins_same_size_levels_and_rejects_regular_start() {
        let tables = crate::play::real_catalog().tables.clone();
        let (_, png) = content::builtin::LEVELS
            .iter()
            .find(|(id, _)| *id == "powder_mill")
            .unwrap();
        let mut level = content::LevelData::from_png(png).unwrap();
        let (start, _) = content::local_start(77, sandbox_config(), &level, &[]).unwrap();
        let original = level.to_blob().unwrap();
        let mut blobs = BlobStore::default();
        let hash = blobs.insert(original.clone());
        let mut factory = HubMatchFactory {
            lab_walk: false,
            tables: tables.clone(),
            map: HubMap::new(original.clone(), &tables).unwrap(),
        };
        assert!(factory.check_level(hash, &original));
        assert!(factory.build(&start, &blobs).is_err());
        let mut invalid = start.clone();
        invalid.config.mode = MatchMode::Duel;
        assert!(factory.build_open_sandbox(&invalid, &blobs).is_err());
        let mut source = factory.build_open_sandbox(&start, &blobs).unwrap();
        let bytes = factory.encode_snapshot(&source).unwrap();
        let mut recovered = factory.restore_snapshot(&bytes).unwrap();
        assert_eq!(source.state_hash(), recovered.state_hash());
        assert!(!recovered.is_lab());
        factory.lab_walk = true;
        assert!(factory.restore_snapshot(&bytes).is_err());
        let mut lab = factory.build_open_sandbox(&start, &blobs).unwrap();
        let snapshot = factory.encode_snapshot(&lab).unwrap();
        let mut resumed = factory.restore_snapshot(&snapshot).unwrap();
        assert!(resumed.is_lab());
        assert_eq!(lab.state_hash(), resumed.state_hash());
        factory.lab_walk = false;
        assert!(factory.restore_snapshot(&snapshot).is_err());

        level.meta.title = "A different arena".into();
        let other = level.to_blob().unwrap();
        assert!(!factory.check_level(hash, &other));
        assert!(!factory.check_level(BlobHash::of(&other), &original));
        let mut other_factory = HubMatchFactory {
            lab_walk: false,
            tables: tables.clone(),
            map: HubMap::new(other, &tables).unwrap(),
        };
        assert!(other_factory.build_open_sandbox(&start, &blobs).is_err());
        assert!(other_factory.restore_snapshot(&bytes).is_err());
        assert!(factory.restore_snapshot(&bytes[..bytes.len() - 1]).is_err());
    }
}

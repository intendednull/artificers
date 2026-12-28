//! `resolve`: logged [`MatchStart`] + blobs → decoded [`MatchInit`] (tech §4.4).
//!
//! The single start path: live matches, local matches, the harness and replays all build a
//! `MatchStart` plus blobs and call [`resolve`] ([`local_start`] builds them locally). Every peer
//! runs it on the same inputs and so gets the same `MatchInit`.

use std::collections::BTreeMap;

use sim::{
    BlobHash, MatchConfig, MatchInit, MatchStart, SeatInit, SeatStart, Sim, Spellbook, Tables,
    TeamId, TombstoneMask, validate_spellbook,
};

use crate::level::{LevelCodecError, LevelData, LevelRule};
use crate::skin::{Skin, SkinCodecError};

/// Blobs available to a peer, by content address. Bytes are the canonical form (`LevelBlob`,
/// skin), already checked against their hash on receipt.
pub type Blobs = BTreeMap<BlobHash, Vec<u8>>;

/// Most seats in a match (UA lobby: 2–6 players; Sandbox 1).
pub const MAX_SEATS: usize = 6;

/// Why a `MatchStart` could not be resolved.
///
/// After `Start` is logged this can only mean a peer acknowledged a level it cannot decode: that
/// peer reports a desync and leaves (tech §4.4). Invalid spellbooks are **not** errors; they are
/// replaced by `tables.default_spellbook`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// The level blob is not in `blobs`.
    MissingBlob(BlobHash),
    /// The bytes in `blobs` do not hash to their key.
    HashMismatch(BlobHash),
    /// The level blob does not decode (deflate, postcard, RLE, size, metadata).
    CorruptLevel(LevelCodecError),
    /// The level decodes but breaks the level rules of CD §4.2 (distinct rules, sorted).
    InvalidLevel(Vec<LevelRule>),
    /// The level has a material id that is not in `tables`.
    UnknownMaterial(u8),
    /// An open session must use Sandbox mode and a supported map size.
    InvalidOpenSession,
    /// Invalid seat or artificer count, or more artificers than spawns.
    BadSeats,
    /// `tables.default_spellbook` itself is invalid (a content bug, caught at compile time).
    BadDefaultSpellbook,
}

/// Resolves a logged match start on this peer (tech §4.4):
///
/// 1. fetch the level blob by hash and check the hash;
/// 2. decode it into cells and spawns, check every material exists, validate the level rules;
/// 3. check seat and artificer counts;
/// 4. check each seat with [`sim::match_book`] and replace an invalid or retired book
///    with `tables.default_spellbook` (deterministic: depends only on the inputs);
/// 5. build the [`MatchInit`] (`team`, `artificers`, `tombstone` carried over; skins stay out of
///    the sim, so skin blobs are not needed here).
///
/// Pure: no I/O, no clock. Never panics on any input.
pub fn resolve(
    start: &MatchStart,
    blobs: &Blobs,
    tables: &Tables,
) -> Result<MatchInit, ResolveError> {
    resolve_start(start, blobs, tables, false)
}

/// An epoch can restart while all players are spectating. Only this start path accepts
/// zero seats. Each occupied slot in an open Sandbox has one Artificer.
pub fn resolve_open_sandbox(
    start: &MatchStart,
    blobs: &Blobs,
    tables: &Tables,
) -> Result<MatchInit, ResolveError> {
    resolve_start(start, blobs, tables, true)
}

fn resolve_start(
    start: &MatchStart,
    blobs: &Blobs,
    tables: &Tables,
    open: bool,
) -> Result<MatchInit, ResolveError> {
    let Some(blob) = blobs.get(&start.level) else {
        return Err(ResolveError::MissingBlob(start.level));
    };
    if BlobHash::of(blob) != start.level {
        return Err(ResolveError::HashMismatch(start.level));
    }
    let level = LevelData::from_blob(blob).map_err(ResolveError::CorruptLevel)?;
    if open && (start.config.mode != sim::MatchMode::Sandbox || !level.fits_open_session()) {
        return Err(ResolveError::InvalidOpenSession);
    }
    if let Some(m) = level.cells.iter().find(|m| tables.mat(**m).is_none()) {
        return Err(ResolveError::UnknownMaterial(m.0));
    }
    let report = level.validate(tables);
    if !report.ok() {
        return Err(ResolveError::InvalidLevel(report.rules()));
    }

    let artificers: u32 = start.seats.iter().map(|s| u32::from(s.artificers)).sum();
    if (!open && start.seats.is_empty())
        || start.seats.len() > MAX_SEATS
        || start
            .seats
            .iter()
            .any(|s| s.artificers == 0 || (open && s.artificers != 1))
        || artificers > u32::from(Sim::MAX_ARTIFICERS)
        || !sim::spawns_hold(artificers as usize, level.meta.spawns.len())
    {
        return Err(ResolveError::BadSeats);
    }

    if validate_spellbook(tables, &tables.default_spellbook).is_err()
        || !sim::workshop_book(tables, &tables.default_spellbook)
    {
        return Err(ResolveError::BadDefaultSpellbook);
    }
    let seats = start
        .seats
        .iter()
        .map(|s| SeatInit {
            team: s.team,
            artificers: s.artificers,
            spellbook: sim::match_book(tables, &s.spellbook).clone(),
            tombstone: s.tombstone,
        })
        .collect();

    let mut level = level.to_sim();
    // A different compression of the same cells is still a different blob.
    level.piece_set = level.piece_set.filter(|&key| key == start.level);
    Ok(MatchInit {
        seed: start.seed,
        config: start.config.clone(),
        level,
        seats,
    })
}

/// One seat of a local match, harness run or replay setup.
#[derive(Clone, Debug)]
pub struct LocalSeat {
    pub team: TeamId,
    pub spellbook: Spellbook,
    /// `None`: no skin blob and a solid tombstone.
    pub skin: Option<Skin>,
}

/// Why [`local_start`] could not build a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalStartError {
    Level(LevelCodecError),
    Skin(SkinCodecError),
}

/// Builds the `MatchStart` and blobs for a local match, the harness or a replay, the way the
/// sequencer would for a room (tech §4.4): artificers per seat from `config.mode`, tombstone masks
/// from the skins, level and skins as canonical blobs. Feed the result to [`resolve`].
///
/// Nothing is validated here; `resolve` does that, exactly as for an online match.
pub fn local_start(
    seed: u64,
    config: MatchConfig,
    level: &LevelData,
    seats: &[LocalSeat],
) -> Result<(MatchStart, Blobs), LocalStartError> {
    let mut blobs = Blobs::new();
    let level_blob = level.to_blob().map_err(LocalStartError::Level)?;
    let level_hash = BlobHash::of(&level_blob);
    blobs.insert(level_hash, level_blob);
    let n = u8::try_from(seats.len()).unwrap_or(u8::MAX);
    let artificers = config.mode.artificers_per_seat(n);
    let mut starts = Vec::with_capacity(seats.len());
    for s in seats {
        let (tombstone, skin) = match &s.skin {
            None => (TombstoneMask::SOLID, None),
            Some(skin) => {
                let bytes = skin.to_canonical().map_err(LocalStartError::Skin)?;
                let hash = BlobHash::of(&bytes);
                blobs.insert(hash, bytes);
                (skin.tombstone_mask(), Some(hash))
            }
        };
        starts.push(SeatStart {
            team: s.team,
            artificers,
            spellbook: s.spellbook.clone(),
            tombstone,
            skin,
        });
    }
    Ok((
        MatchStart {
            seed,
            config,
            level: level_hash,
            seats: starts,
        },
        blobs,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{builtin, compile, load};
    use sim::MatchMode;
    use std::sync::Arc;

    #[test]
    fn open_epochs_accept_zero_to_six_players_and_keep_normal_start_rules() {
        let tables = Arc::new(compile(&load(&builtin::files()).unwrap()).unwrap());
        let (_, png) = builtin::LEVELS
            .iter()
            .find(|(id, _)| *id == "powder_mill")
            .unwrap();
        let mut level = LevelData::from_png(png).unwrap();
        let cfg = MatchConfig {
            mode: MatchMode::Sandbox,
            ..MatchConfig::duel()
        };
        let (mut start, blobs) = local_start(44, cfg.clone(), &level, &[]).unwrap();
        assert_eq!(
            resolve(&start, &blobs, &tables),
            Err(ResolveError::BadSeats)
        );
        let player = SeatStart {
            team: TeamId(0),
            artificers: 1,
            spellbook: tables.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
            skin: None,
        };
        for n in 0..=MAX_SEATS {
            let init = resolve_open_sandbox(&start, &blobs, &tables).unwrap();
            let sim = Sim::new_open_sandbox(tables.clone(), &init).unwrap();
            assert_eq!(sim.artificers().len(), n);
            if n > 0 {
                assert_eq!(resolve(&start, &blobs, &tables).unwrap(), init);
            }
            start.seats.push(player.clone());
        }
        assert_eq!(
            resolve_open_sandbox(&start, &blobs, &tables),
            Err(ResolveError::BadSeats)
        );
        start.seats.truncate(1);
        start.seats[0].artificers = 2;
        assert_eq!(
            resolve_open_sandbox(&start, &blobs, &tables),
            Err(ResolveError::BadSeats)
        );
        start.seats[0].artificers = 1;
        start.config.mode = MatchMode::Duel;
        assert_eq!(
            resolve_open_sandbox(&start, &blobs, &tables),
            Err(ResolveError::InvalidOpenSession)
        );
        start.config = cfg;
        start.seats[0].spellbook.spells[0].0[0].module = u8::MAX;
        let init = resolve_open_sandbox(&start, &blobs, &tables).unwrap();
        assert_eq!(init.seats[0].spellbook, tables.default_spellbook);
        assert_eq!(
            resolve_open_sandbox(&start, &Blobs::new(), &tables),
            Err(ResolveError::MissingBlob(start.level))
        );
        (level.w, level.h) = crate::MAP_SIZE_LARGE;
        level
            .cells
            .resize(usize::from(level.w) * usize::from(level.h), sim::MatId::AIR);
        let bytes = level.to_blob().unwrap();
        start.level = BlobHash::of(&bytes);
        let blobs = Blobs::from([(start.level, bytes)]);
        assert_eq!(
            resolve_open_sandbox(&start, &blobs, &tables),
            Err(ResolveError::InvalidOpenSession)
        );
    }
}

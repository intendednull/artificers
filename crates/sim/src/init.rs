//! Everything needed to start a match deterministically (tech §2.3, §3.4, §3.6, §4.4).
//!
//! `MatchInit` is self-contained sim data: no PNG, deflate or share-code forms. `content` decodes
//! those (it owns the codecs) and validates the result before anything reaches the sim.

use serde::{Deserialize, Serialize};

use crate::{MatId, MatchConfig, TeamId};

/// The input to [`crate::Sim::new`]: `(seed, config, level, seats)`. Together with `Tables`
/// (identified by `content_hash`) and the input log it determines the whole match (tech §2.1).
///
/// Produced on each peer by `content::resolve` from a logged [`crate::MatchStart`]. It is about
/// 147 KB at 512×288 and **never travels** (tech §4.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchInit {
    /// Drawn by the sequencer when the match starts (tech §4.4).
    pub seed: u64,
    pub config: MatchConfig,
    pub level: Level,
    /// One entry per seat, indexed by `SeatId.0`.
    pub seats: Vec<SeatInit>,
}

/// A decoded level: the material grid plus the metadata the sim needs (tech §3.6).
///
/// Cosmetic metadata (title, author, theme) is not here; it never affects the sim.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Level {
    /// Grid width in cells. Supported: 512 (canonical), 640, at most 1024.
    pub w: u16,
    /// Grid height in cells. Supported: 288 (canonical), 360, at most 576.
    pub h: u16,
    /// Row-major material ids, `w * h` long, row 0 at the top.
    pub cells: Vec<MatId>,
    /// Artificer spawn pedestals `(x, y)` in cells, 2..=6 (CD §4.2).
    pub spawns: Vec<(u16, u16)>,
}

impl Level {
    /// A level of all `Air` with a `Bedrock` floor row (material 1) and two spawns. For tests.
    pub fn flat(w: u16, h: u16) -> Level {
        let mut cells = vec![MatId::AIR; usize::from(w) * usize::from(h)];
        if h > 0 {
            let floor = usize::from(h - 1) * usize::from(w);
            for c in &mut cells[floor..] {
                *c = MatId(1);
            }
        }
        Level {
            w,
            h,
            cells,
            spawns: vec![
                (w / 4, h.saturating_sub(2)),
                (w - w / 4, h.saturating_sub(2)),
            ],
        }
    }
}

/// One seat, decoded. Invalid loadouts were already replaced by the default spellbook by every
/// peer identically (`content::resolve`, tech §4.4) before the sim sees them; [`crate::Sim::new`]
/// still refuses an invalid book.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeatInit {
    pub team: TeamId,
    /// Artificers this seat controls (≥ 1; at most `Sim::MAX_ARTIFICERS` in the match).
    pub artificers: u8,
    pub spellbook: Spellbook,
    /// The skin's tombstone opacity mask: the only part of a skin that enters sim state,
    /// because the tombstone becomes terrain (tech §3.6).
    pub tombstone: TombstoneMask,
}

/// Tombstone opacity mask, 12×14 bits = 168 bits = 21 bytes, row-major, MSB first (tech §3.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TombstoneMask(pub [u8; 21]);

impl TombstoneMask {
    pub const W: u16 = 12;
    pub const H: u16 = 14;
    /// A fully opaque 12×14 slab.
    pub const SOLID: TombstoneMask = TombstoneMask([0xFF; 21]);
}

/// Length of the first wire array (slots `0..=4`).
pub const STANDARD_SLOTS: usize = 5;
/// Length of the second wire array (slots `5..=6`).
pub const ULTIMATE_SLOTS: usize = 2;
/// Total spell slots in a spellbook (`STANDARD_SLOTS + ULTIMATE_SLOTS`, flat `0..=6`).
pub const SLOTS: usize = STANDARD_SLOTS + ULTIMATE_SLOTS;

/// The 5+2 spellbook wire form (`artificer-spec.md` §1):
/// `{name, spells: [SpellRef; 5], ultimates: [SpellRef; 2], swift}`.
///
/// Recipe order matches a flat `[SpellRef; 7]`. Cooldown is derived from `Tables`, never stored.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Spellbook {
    /// Display name, 1–20 chars (UA `input.forge.book_name`). Not used by the sim.
    pub name: String,
    /// First five recipes (flat slots `0..=4`).
    pub spells: [SpellRef; STANDARD_SLOTS],
    /// Last two recipes (flat slots `5..=6`).
    pub ultimates: [SpellRef; ULTIMATE_SLOTS],
    pub swift: UtilityId,
    /// Optional per-slot display labels. Empty means use a starter or composite name.
    /// Presentation metadata travels with the lobby book, outside the physics state.
    #[serde(default)]
    pub spell_names: [String; SLOTS],
}

impl Spellbook {
    /// The spell in flat slot `0..=6` and whether it uses the second wire array. Power is derived from weight.
    pub fn slot(&self, slot: u8) -> Option<(&SpellRef, bool)> {
        let i = usize::from(slot);
        if i < STANDARD_SLOTS {
            Some((&self.spells[i], false))
        } else if i < SLOTS {
            Some((&self.ultimates[i - STANDARD_SLOTS], true))
        } else {
            None
        }
    }

    /// Mutable access to the spell in flat slot `0..=6` and whether it uses the second wire array. Power is derived from weight.
    pub fn slot_mut(&mut self, slot: u8) -> Option<(&mut SpellRef, bool)> {
        let i = usize::from(slot);
        if i < STANDARD_SLOTS {
            Some((&mut self.spells[i], false))
        } else if i < SLOTS {
            Some((&mut self.ultimates[i - STANDARD_SLOTS], true))
        } else {
            None
        }
    }
}

/// One spell: 1..=5 modules in cast-chain order (`Cast := Modifier* Delivery (Trigger Cast)?`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SpellRef(pub Vec<ModuleRef>);

/// A module slot: index into `Tables::modules`, plus the bound material for modules that take one
/// (Flask, Material Brush, Material Trail).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModuleRef {
    pub module: u8,
    pub material: Option<MatId>,
}

/// Index into `Tables::utilities` (the swift `Q` slot).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UtilityId(pub u8);

impl MatchInit {
    /// A two-seat duel on [`Level::flat`] with each seat using `tables.default_spellbook`.
    /// For tests, the harness and stubs; real matches come from `content::resolve`.
    pub fn duel(seed: u64, tables: &crate::Tables) -> MatchInit {
        let seat = |team| SeatInit {
            team: TeamId(team),
            artificers: 1,
            spellbook: tables.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
        };
        MatchInit {
            seed,
            config: MatchConfig::duel(),
            level: Level::flat(512, 288),
            seats: vec![seat(0), seat(1)],
        }
    }
}

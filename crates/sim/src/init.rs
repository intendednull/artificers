//! Everything needed to start a match deterministically (tech §2.3, §3.4, §3.6, §4.4).
//!
//! `MatchInit` is self-contained sim data: no PNG, deflate or share-code forms. `content` decodes
//! those (it owns the codecs) and validates the result before anything reaches the sim.

use serde::{Deserialize, Serialize};

use crate::{MatId, MatchConfig};

/// The input to [`crate::Sim::new`]: `(seed, config, level, seats)`. Together with `Tables`
/// (identified by `content_hash`) and the input log it determines the whole match (tech §2.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchInit {
    /// Drawn by the sequencer when the match starts (tech §4.4).
    pub seed: u64,
    pub config: MatchConfig,
    pub level: Level,
    /// One entry per seat, indexed by `SeatId.0`; same length as `config.teams`.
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
    /// Wizard spawn pedestals `(x, y)` in cells, 2..=6 (CD §4.2).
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

/// Per-seat loadout. Invalid loadouts were already replaced by the default spellbook by every
/// peer identically (tech §4.4) before the sim sees them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeatInit {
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

/// The spellbook wire form (tech §3.4): `{name, wands: [[ModuleRef; 1..=5]; 4], swift}`.
///
/// About 40 bytes in `postcard`. Mana cost and cooldown are derived from `Tables`, never stored.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Spellbook {
    /// Display name, 1–20 chars (UA `input.forge.book_name`). Not used by the sim.
    pub name: String,
    pub wands: [WandRef; 4],
    pub swift: UtilityId,
}

/// One wand: 1..=5 modules in cast-chain order (`Cast := Modifier* Delivery (Trigger Cast)?`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WandRef(pub Vec<ModuleRef>);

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

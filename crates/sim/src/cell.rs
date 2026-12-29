//! The 4-byte cell (tech §2.3) and material phases (tech §2.4).

use serde::{Deserialize, Serialize};

/// A material id: an index into [`crate::Tables::materials`]. CD uses 0–27; tables allow up to 64.
///
/// `MatId(0)` is always `Air`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[repr(transparent)]
pub struct MatId(pub u8);

impl MatId {
    pub const AIR: MatId = MatId(0);
    /// Upper bound on material ids, exclusive (tech §2.3).
    pub const LIMIT: u8 = 64;
}

bitflags::bitflags! {
    /// Byte 2 of a [`Cell`] (tech §2.3).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    #[repr(transparent)]
    pub struct CellFlags: u8 {
        /// Transient, clear between ticks: set on a cell written this tick into a position the
        /// scan has not reached yet, so it is not updated twice; the scan clears it on arrival
        /// (tech §2.4; replaces the tick-parity form, whose stale bits skip woken cells).
        const MOVED   = 1 << 0;
        /// The cell keeps its material and burns (e.g. burning wood). Counts as an igniter.
        const BURNING = 1 << 1;
        /// The cell keeps its material and carries current (e.g. charged metal).
        const CHARGED = 1 << 2;
        /// Tombstone decal pixel: the client draws the skin colour over it (tech §3.6).
        const DECAL   = 1 << 3;
        /// Weather origin follows a drop as it moves. A new material gets its own origin.
        const STORM = 1 << 4;
    }
}

/// One grid cell: 4 bytes, array-of-structs, one flat row-major array (tech §2.3).
///
/// The layout is also the GPU texture format (`Rgba8Uint`): R = `mat`, G = `aux`, B = `flags`,
/// A = `shade`. Do not reorder fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(C)]
pub struct Cell {
    /// Material id.
    pub mat: MatId,
    /// Per-material counter chosen by the material's aux role: remaining lifetime (gas, fire,
    /// ember), corrosion budget (acid), or unused (0).
    pub aux: u8,
    pub flags: CellFlags,
    /// Colour variant assigned at creation; travels with the cell so moving sand does not shimmer.
    pub shade: u8,
}

impl Cell {
    pub const AIR: Cell = Cell {
        mat: MatId::AIR,
        aux: 0,
        flags: CellFlags::empty(),
        shade: 0,
    };

    /// The cell as its four texture bytes `[mat, aux, flags, shade]`.
    pub const fn to_bytes(self) -> [u8; 4] {
        [self.mat.0, self.aux, self.flags.bits(), self.shade]
    }

    /// Inverse of [`Cell::to_bytes`]. Unknown flag bits are dropped.
    pub const fn from_bytes(b: [u8; 4]) -> Cell {
        Cell {
            mat: MatId(b[0]),
            aux: b[1],
            flags: CellFlags::from_bits_truncate(b[2]),
            shade: b[3],
        }
    }
}

/// Movement class of a material (tech §2.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Phase {
    /// Never moves (static terrain).
    Solid,
    /// Falls, then slides diagonally.
    Powder,
    /// Falls, then spreads up to `flow` cells.
    Liquid,
    /// Rises and drifts with wind.
    Gas,
    /// Transient energy cells (`Fire`, `Electricity`).
    Energy,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_is_four_bytes_and_round_trips() {
        assert_eq!(core::mem::size_of::<Cell>(), 4);
        let c = Cell {
            mat: MatId(17),
            aux: 3,
            flags: CellFlags::BURNING | CellFlags::DECAL,
            shade: 2,
        };
        assert_eq!(c.to_bytes(), [17, 3, 0b1010, 2]);
        assert_eq!(Cell::from_bytes(c.to_bytes()), c);
    }
}

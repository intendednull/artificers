//! Suspended structures in shipped levels. The tables hold the immutable
//! shapes. Matches and snapshots need only the map key and movement.
use crate::{BlobHash, MatId};
use serde::{Deserialize, Serialize};

pub const MAX_PIECES: usize = 8;
pub const MAX_MOVING_CELLS: usize = 6144;
pub const MAX_SUPPORT_CELLS: usize = 1024;
pub const MAX_SIDE: u16 = 128;
pub const MAX_AREA: usize = MAX_SIDE as usize * MAX_SIDE as usize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Set {
    pub level: BlobHash,
    pub size: (u16, u16),
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub body: Mask,
    pub supports: Vec<Support>,
    pub fragile: bool,
    /// Each occupied cell index in row order, excluding holes.
    pub occupied: Vec<u16>,
    /// Only the connected outer shell bears weight. Sealed inlays are cargo.
    pub frame: Vec<bool>,
    pub bell: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mask {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    /// Row major. Air is a hole, even when something else occupies it.
    pub cells: Vec<MatId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Support {
    pub strip: Mask,
    pub anchor: Edge,
    /// Pairs of local cell indices, on the strip and the body respectively.
    pub joints: Vec<(u16, u16)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Mask {
    pub fn position(&self, index: usize) -> (u16, u16) {
        (
            self.x + index as u16 % self.w,
            self.y + index as u16 / self.w,
        )
    }

    pub fn at(&self, x: u16, y: u16) -> Option<usize> {
        let dx = x.checked_sub(self.x)?;
        let dy = y.checked_sub(self.y)?;
        (dx < self.w && dy < self.h).then(|| usize::from(dy * self.w + dx))
    }

    pub fn on_edge(&self, index: usize, edge: Edge) -> bool {
        let (x, y) = self.position(index);
        match edge {
            Edge::Top => y == self.y,
            Edge::Bottom => y + 1 == self.y + self.h,
            Edge::Left => x == self.x,
            Edge::Right => x + 1 == self.x + self.w,
        }
    }

    /// Edge neighbours only. A diagonal remnant can't support a load.
    pub fn neighbours(&self, i: usize) -> impl Iterator<Item = (u16, u16)> {
        let (x, y) = self.position(i);
        [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ]
        .into_iter()
    }
}

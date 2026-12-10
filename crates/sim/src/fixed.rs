//! Fixed-point and angle conventions (tech §2.2 rule 1, §2.3).
//!
//! Coordinates everywhere: `x` right, `y` down, row 0 at the top.
//! Angles everywhere: 0 points right, a quarter turn (16 384) points **up**.

use serde::{Deserialize, Serialize};

/// Fixed-point length/velocity: 8 fractional bits, so 1 px = 256 units.
pub type Fx = i32;

/// One pixel in [`Fx`] units.
pub const FX_ONE: Fx = 256;

/// Binary angle: 65 536 per full turn. 0 = right, 16 384 = up, 32 768 = left, 49 152 = down.
pub type Angle = u16;

/// An integer pixel position, used in events and other outputs (not for sub-pixel state).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Px {
    pub x: i32,
    pub y: i32,
}

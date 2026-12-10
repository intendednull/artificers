//! Per-tick input for the active seat (tech §3.5).

use serde::{Deserialize, Serialize};

use crate::fixed::Angle;

/// Bits of [`TickInput::buttons`].
pub mod buttons {
    pub const LEFT: u8 = 1 << 0;
    pub const RIGHT: u8 = 1 << 1;
    pub const HOVER: u8 = 1 << 2;
    pub const DOWN: u8 = 1 << 3;
    /// Held while charging. Charging itself is client UI; the sim acts only on the release
    /// ([`super::Act::Cast`] with its power).
    pub const CHARGE: u8 = 1 << 4;
    /// Bits with no meaning yet. The sim ignores them.
    pub const RESERVED: u8 = !(LEFT | RIGHT | HOVER | DOWN | CHARGE);
}

/// Input for one interactive tick of the active seat.
///
/// Non-interactive phases consume no input. An illegal input (bad wand index, power out of
/// range, cast while on cooldown) is ignored and reported as [`crate::SimEvent::InputRejected`];
/// it never panics (tech §2.2 rule 7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TickInput {
    /// Bitset of [`buttons`].
    pub buttons: u8,
    /// Aim direction, read every tick (this is what makes the Material Brush steerable in
    /// `Retreat`).
    pub aim: Angle,
    /// At most one discrete action per tick.
    pub act: Option<Act>,
}

/// A discrete action. `power` is `1..=100` (percent of full charge).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Act {
    /// Primary cast with wand `0..=3`. Ends `Action` and starts `Retreat`.
    Cast { wand: u8, power: u8, overcast: bool },
    /// The swift utility slot. Does not end the turn.
    Swift { power: u8 },
    /// Pass: ends `Action` without casting.
    EndTurn,
}

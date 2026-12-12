//! Per-tick input for the active seat (tech §3.5).

use serde::{Deserialize, Serialize};

use crate::ArtificerId;
use crate::MatId;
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
/// Non-interactive phases consume no input. An illegal input (bad spell index, power out of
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
    /// Primary cast with spell slot `0..=6` (0..=4 standard, 5..=6 Ultimate). Ends `Action` and starts `Retreat`.
    Cast { slot: u8, power: u8 },
    /// The swift utility slot. Does not end the turn.
    Swift { power: u8 },
    /// Pass: ends `Action` without casting (and `Retreat` early).
    EndTurn,
    /// Alchemy Lab tools. Accepted only in `MatchMode::Sandbox`; rejected with
    /// [`crate::RejectReason::NotSandbox`] otherwise.
    Sandbox(SandboxOp),
}

/// Sandbox-only tools (CD §1.1 Alchemy Lab, tech §3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SandboxOp {
    /// Paints a disc of `mat` (radius `0..=16` cells) centred on `(x, y)`; `Air` erases.
    /// Indestructible cells are left alone. Unknown materials are rejected.
    Paint {
        x: u16,
        y: u16,
        mat: MatId,
        radius: u8,
    },
    /// Spawns a training dummy (no seat, its own team) with its feet at `(x, y)`.
    SpawnDummy { x: u16, y: u16 },
    /// No cooldowns: casts set no cooldown, for every artificer.
    NoCooldowns(bool),
    /// Hands the controls to another living artificer (a dummy included).
    Control {
        #[serde(rename = "wizard")]
        artificer: ArtificerId,
    },
}

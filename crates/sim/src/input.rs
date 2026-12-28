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

/// Maximum waypoints in a [`Stroke`] (`terrain-flux-spec.md` §5.1).
pub const STROKE_MAX_PTS: usize = 16;
/// Maximum brush radius for `DeliveryKind::Paint`, in pixels (`terrain-flux-spec.md` §5.3).
pub const STROKE_MAX_RADIUS: u16 = crate::enhancement::STROKE_RADIUS;
/// Maximum ink budget for `DeliveryKind::Paint`, in pixels (`terrain-flux-spec.md` §5.3).
pub const STROKE_MAX_INK: u16 = 600;
/// Maximum simultaneously live pen strokes in sim state (INV-8, `terrain-flux-spec.md` §5.3, §7).
/// Every player of a full match can fly the most rays that one spell can have.
pub const MAX_LIVE_STROKES: usize = 6 * crate::MAX_RAYS as usize;

/// A player- or agent-drawn polyline for [`Act::CastStroke`] (`terrain-flux-spec.md` §5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Stroke {
    /// Number of waypoints in use (`1..=16`).
    pub n: u8,
    /// Map-pixel waypoints `(x, y)` (the [`SandboxOp::Paint`] convention).
    pub pts: [(u16, u16); STROKE_MAX_PTS],
}

impl Stroke {
    /// Builds a stroke from `1..=16` waypoints; returns `None` if empty or longer than 16.
    pub fn from_slice(slice: &[(u16, u16)]) -> Option<Stroke> {
        if slice.is_empty() || slice.len() > STROKE_MAX_PTS {
            return None;
        }
        let mut pts = [(0u16, 0u16); STROKE_MAX_PTS];
        pts[..slice.len()].copy_from_slice(slice);
        Some(Stroke {
            n: slice.len() as u8, // checked <= STROKE_MAX_PTS (16)
            pts,
        })
    }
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
    /// A painted cast (`terrain-flux-spec.md` §5.1). Accepted only for a slot whose root delivery
    /// is `Paint`. Appended LAST so older replay logs still decode for the version-mismatch view.
    CastStroke { slot: u8, stroke: Stroke },
    /// Pick-anywhere respawn (`lives-spec.md` §1, §3): the feet position, in cells, where this
    /// seat's down Artificer drops in. Accepted only in Live Trial while its pick window is open;
    /// the sim snaps it to the nearest valid point within 16 px or rejects it with
    /// [`crate::RejectReason::BadRespawn`]. Appended last so older logs still decode.
    Respawn { x: u16, y: u16 },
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
    Control { artificer: ArtificerId },
    /// [`SandboxOp::Paint`] along a line through the points of `stroke`: everything a pointer did
    /// since the last tick. Its points must be on the map and its length at most
    /// [`PAINT_MAX_LEN`]. Appended last so older logs still decode.
    PaintStroke {
        stroke: Stroke,
        mat: MatId,
        radius: u8,
    },
    /// All Practice dummies walk until switched off or the arena resets.
    WalkDummies(bool),
}

/// Longest [`SandboxOp::PaintStroke`], in pixels: the longer of its width and height, summed over
/// its segments.
pub const PAINT_MAX_LEN: u32 = 512;

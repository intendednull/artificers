//! Read views of artificers, bodies and the turn machine (tech §2.3, §5.2, §10.1).
//!
//! Plain copies of sim state for render, HUD, audio and the agent. Not state; never hashed.
//! Built on demand by [`crate::Sim::artificers`], [`crate::Sim::bodies`] and [`crate::Sim::turn`].

use serde::{Deserialize, Serialize};

use crate::{ArtificerId, BodyId, Fx, MatId, Outcome, Px, SeatId, TeamId, TurnPhase};

/// Artificer hitbox width in pixels (CD §1.2).
pub const ARTIFICER_W: u16 = 8;
/// Artificer hitbox height in pixels (CD §1.2).
pub const ARTIFICER_H: u16 = 14;
/// Number of stain/status kinds; [`ArtificerView::stains`] is indexed by
/// `crate::tables::StatusKind as usize`.
pub const STATUS_KINDS: usize = 9;

/// Requested anchor and nearest legal standing centre. A missing
/// centre means that the Warp is blocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarpLanding {
    pub target: Px,
    pub centre: Option<Px>,
}

/// Render-only trace of a fast Ball's last swept segment. A body that
/// spawned and hit during one frame still leaves its exact path on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BallTrace {
    pub from: Px,
    pub to: Px,
    pub speed: u16,
    pub age: u8,
    pub launch: bool,
    pub contact: bool,
    pub element: Option<MatId>,
}

impl BallTrace {
    pub const TICKS: u32 = crate::TICKS_PER_SECOND / 2;
}

/// Presentation data for an instantaneous Line. Its body has already
/// vanished by the time the renderer sees the spawn and impact events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineFlash {
    pub body: BodyId,
    pub width: u16,
    pub ink: Option<MatId>,
    pub transmute: Option<MatId>,
    pub deposit: Option<MatId>,
    pub shatter: bool,
    pub lightning: bool,
    pub force_pct: u16,
    pub power_pct: u16,
    pub pulse: bool,
}

/// Where a guide takes its caster to be, and how it moves: the hitbox centre and the velocity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub at: Px,
    pub vx: Fx,
    pub vy: Fx,
}

/// Lightning that ran through a cloud: a bolt or an electric ball struck conducting mist. For drawing only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discharge {
    /// [`crate::Sim::tick_count`] after the tick it happened in, the same tick as its events.
    pub tick: u32,
    /// Where the lightning met the cloud, in pixels.
    pub at: Px,
    /// The cells of the gas field ([`crate::GAS_W`] by [`crate::GAS_H`], by row) that it ran through, nearest first.
    /// The first is the one it entered by, and every other one touches a cell before it.
    pub cells: Vec<u16>,
}

impl Discharge {
    /// How long one is kept: as long as a page that froze shows the past in full.
    pub const TICKS: u32 = crate::TICKS_PER_SECOND / 2;
    /// The most that are kept, the newest ones.
    pub const KEPT: usize = 8;
    /// The most cells of one.
    pub const CELLS: usize = 256;
}

/// Which way a artificer faces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Facing {
    Left,
    #[default]
    Right,
}

/// One artificer as render, HUD and agent see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtificerView {
    pub id: ArtificerId,
    /// `None` for a sandbox training dummy.
    pub seat: Option<SeatId>,
    pub team: TeamId,
    /// Centre of the 8×14 hitbox, in pixels.
    pub pos: Px,
    /// Velocity in [`Fx`] per tick.
    pub vx: Fx,
    pub vy: Fx,
    pub facing: Facing,
    pub hp: u16,
    pub max_hp: u16,
    /// Hover gauge, `0..=100`.
    pub hover: u8,
    /// Stain gauges `0..=100`, indexed by `StatusKind as usize`.
    pub stains: [u8; STATUS_KINDS],
    /// Standing on a solid or powder cell.
    pub grounded: bool,
    /// Hover thrust applied this tick.
    pub hovering: bool,
    /// In the air from a jump, before any thrust.
    pub jumping: bool,
    /// False after a knockout or ring-out. A artificer at 0 HP stays `alive` until `TurnResolve`.
    pub alive: bool,
    /// The material under the artificer's feet, when grounded.
    pub standing_on: Option<MatId>,
    /// Turns of cooldown left per spell slot `0..=6` (0 = ready).
    pub cooldowns: [u8; crate::SLOTS],
    /// Turns of cooldown left on the swift utility.
    pub swift_cooldown: u8,
}

/// What kind of body this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BodyKind {
    /// A spell projectile: `module` is the delivery module (index into `Tables::modules`).
    Projectile { module: u8 },
}

/// One body (projectile, flask, mine, prop) as render and agent see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyView {
    pub id: BodyId,
    pub kind: BodyKind,
    /// The artificer whose cast spawned it.
    pub owner: ArtificerId,
    /// In pixels.
    pub pos: Px,
    pub vx: Fx,
    pub vy: Fx,
    /// True while tunnelling through terrain (`Behaviour::Burrow`, terrain-flux-spec §4.3).
    #[serde(default)]
    pub burrowing: bool,
}

/// Persistent field and remaining life. The clock follows the simulation, so
/// an arena pause or replay seek freezes both the animation and duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phenomenon {
    pub at: Px,
    pub vortex_radius: u16,
    /// Outward impulse when true, inward otherwise.
    pub repulsion: bool,
    pub volcano: bool,
    pub left: u16,
    pub total: u16,
    pub tick: u32,
}

/// The persistent footprint carrying a one-shot trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerSource {
    Cloud,
    Pool,
    Stroke,
    Field,
}

/// A waiting trigger in the world. Zero total means natural cloud decay.
/// Otherwise time is in turns or, in realtime, simulation ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingTrigger {
    pub id: u32,
    pub at: Px,
    pub source: TriggerSource,
    pub on_expire: bool,
    pub radius: u16,
    pub left: u16,
    pub total: u16,
}

/// Moving emitter tips. Instant Lines have only spawn and impact events.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmitterHead {
    #[default]
    Ball,
    Gas,
    Liquid,
    Brush,
}

/// Renderer-only layers derived from each live body, including triggered casts,
/// fork children and restored bodies. These never enter state or the wire.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodyAdornments {
    pub id: u32,
    pub neutral_gas: bool,
    pub burning_gas: bool,
    pub origin: Px,
    pub power_pct: u16,
    pub force_pct: u16,
    pub pulse: bool,
    pub weightless: bool,
    pub repulsion: bool,
    pub emitter: EmitterHead,
    pub range: u16,
    pub range_pct: u16,
    pub duration_pct: u16,
    pub gravity_pct: Option<u16>,
    pub impulse_pct: u16,
    pub phase_step: bool,
    pub width: u16,
    pub returning: bool,
    pub echo: bool,
    pub mine: bool,
    pub planted: bool,
    pub sensor_armed: bool,
    pub sticky: bool,
    pub carry_from: Option<Px>,
    pub warp: bool,
    /// Contact vector from the charge to its support or host.
    pub contact: Option<(i8, i8)>,
    pub shatter: bool,
    pub transmute: Option<MatId>,
    pub at: Px,
    pub heading: (Fx, Fx),
    pub age: u16,
    pub size_pct: u16,
    pub material: Option<MatId>,
    pub gas: Option<crate::GasSpecies>,
    pub drill: bool,
    pub burrowing: bool,
    pub bounces: u8,
    pub trigger: Option<crate::tables::TriggerKind>,
    pub split: u8,
    pub explosive: bool,
    pub lightning: bool,
    pub homing: bool,
    pub vortex: bool,
    pub vortex_radius: u16,
    pub volcano: bool,
    pub build: bool,
    pub cryo: bool,
    pub trail: bool,
}

/// The turn machine as HUD, audio and agent see it (tech §3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnView {
    pub phase: TurnPhase,
    /// Turns started so far, 0-based.
    pub turn: u32,
    /// 1-based; a round ends when every remaining seat has had a turn.
    pub round: u16,
    pub active_seat: Option<SeatId>,
    pub active_artificer: Option<ArtificerId>,
    /// Ticks left in the current phase; `None` for untimed phases (unlimited `Action`,
    /// `Sandbox`). For `Chaos` this is the time to the hard cap.
    pub ticks_left: Option<u32>,
    /// Ticks spent in the current phase.
    pub ticks_in_phase: u32,
    /// Wind in signed percent (`-100..=100`).
    pub wind: i8,
    /// The active artificer cast its primary spell this turn.
    pub cast_this_turn: bool,
    pub swift_used: bool,
    /// The sudden-death director is active.
    pub sudden_death: bool,
    /// Set once the match is over.
    pub outcome: Option<Outcome>,
}

/// The aim preview of one cast ([`crate::Sim::preview_shot`], Fable's ruling): where the lead
/// projectile would go in the world as it is now. Reused across calls (`path` is cleared).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShotPreview {
    /// Centre of the lead projectile after each tick from launch; ends at the first impact (or
    /// where a trigger consumes the carrier: Airburst apex, a spent Timed Fuse).
    pub path: Vec<Px>,
    /// `true` for instant deliveries (Arc, Drill, Brush): `path` is the ray traced at launch,
    /// one entry per pixel step, not one per tick.
    pub instant: bool,
    pub impact: Option<PreviewImpact>,
    /// Other deliveries and the companion ray of even-copy fans with preview_shot,
    /// or all remaining rays of the opening volley with preview_volley.
    /// Triggered groups depend on future impacts and do not appear here,
    /// except that the guide adds the fall of each Volcano to the ground.
    #[serde(default)]
    pub extra_paths: Vec<Vec<Px>>,
}

/// Where and when the previewed projectile first stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewImpact {
    /// Ticks from launch (0 for instant deliveries).
    pub tick: u16,
    pub at: Px,
    pub hit: PreviewHit,
}

/// What the previewed projectile hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreviewHit {
    Terrain(MatId),
    Artificer(ArtificerId),
    OutOfBounds,
}

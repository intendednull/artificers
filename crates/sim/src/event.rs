//! Everything the sim tells the outside world (tech §2.6): what it needs next, discrete events,
//! continuous per-tick stats, and errors. None of this is state; none of it is hashed.

use serde::{Deserialize, Serialize};

use crate::{Angle, BodyId, MatId, Px, SeatId, TeamId, WizardId};

/// What the sim needs before the next [`crate::Sim::tick`] (tech §2.3, §4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Needs {
    /// The next tick is interactive: it consumes the next input frame of this seat.
    Input(SeatId),
    /// The next tick is non-interactive: every peer free-runs it with `TickInput::default()`.
    Nothing,
    /// The match is over. Further ticks are no-ops.
    Finished(Outcome),
}

/// How a match ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Win(TeamId),
    /// Mutual annihilation or the round limit.
    Draw,
}

/// The five turn phases (tech §3.5), plus the always-interactive sandbox phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TurnPhase {
    TurnIntro,
    Action,
    Retreat,
    Chaos,
    TurnResolve,
    /// `MatchMode::Sandbox` only.
    Sandbox,
}

/// Damage classes, for damage-taken modifiers, banners, audio and the LLM event log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DamageKind {
    /// Direct projectile hit.
    Impact,
    Blast,
    Burn,
    Corrode,
    Shock,
    Choke,
    /// Overcast self-damage (CD §3.2).
    Backfire,
}

/// What dealt a [`SimEvent::Damage`]: the mechanism, for damage explanations, banners and the
/// post-match "dealt / self / environment" tally. The responsible seat travels beside it in
/// `SimEvent::Damage::by`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DamageCause {
    /// A projectile, beam or brush stream hit the wizard directly.
    Hit,
    /// An explosion: a spell's detonation (`by` its caster) or a reaction chain (`by: None`).
    Blast,
    /// A lightning arc.
    Arc,
    /// Start-of-turn damage from an active status; `stain` is the `StatusKind` index.
    Status { stain: u8 },
    /// Fire reached an Oiled coat (CD §2.3).
    Inferno,
    /// Touching a damaging material (fire, lava, acid, charged water, ...).
    Contact { mat: MatId },
    /// Touching the Rising Lava Tide (sudden death, CD §1.4).
    Tide,
    /// A long fall.
    Fall,
    /// Hitting a wall at speed.
    Slam,
    /// Overcast self-damage (CD §3.2).
    Backfire,
}

/// Why an input was ignored (tech §2.2 rule 7, §5.3). Every peer rejects identically.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RejectReason {
    NotInteractive,
    BadWand,
    BadPower,
    OnCooldown {
        turns: u8,
    },
    NotEnoughMana {
        short_by: u8,
    },
    SwiftAlreadyUsed,
    /// The acting wizard cannot cast this turn (e.g. polymorphed, or it already cast).
    CannotCast,
    /// A [`crate::Act::Sandbox`] tool outside `MatchMode::Sandbox`.
    NotSandbox,
    /// A sandbox tool with an out-of-range position, material or wizard.
    BadTarget,
}

/// A discrete happening, for particles, audio one-shots, camera, banners, the LLM event log and
/// QA anomaly detectors (tech §2.6). Continuous activity goes to [`TickStats`] instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimEvent {
    PhaseChanged {
        phase: TurnPhase,
        turn: u32,
        round: u16,
    },
    /// Wind for the turn, in signed percent of the preset's maximum (`-100..=100`).
    WindChanged {
        wind: i8,
    },
    TurnBegan {
        seat: SeatId,
        wizard: WizardId,
    },
    InputRejected {
        seat: SeatId,
        reason: RejectReason,
    },
    Cast {
        wizard: WizardId,
        wand: u8,
        aim: Angle,
        power: u8,
        overcast: bool,
    },
    SwiftCast {
        wizard: WizardId,
        utility: u8,
    },
    BodySpawned {
        body: BodyId,
        at: Px,
    },
    /// A body hit terrain or a wizard and was consumed or triggered.
    Impact {
        body: BodyId,
        at: Px,
        mat: MatId,
    },
    Explosion {
        at: Px,
        radius: u16,
    },
    /// `by` is the seat responsible (`None` for the environment: hazards, reaction chains, falls,
    /// status damage-over-time; `Some(own seat)` for self-inflicted damage).
    Damage {
        wizard: WizardId,
        amount: u16,
        kind: DamageKind,
        at: Px,
        cause: DamageCause,
        by: Option<SeatId>,
    },
    StainChanged {
        wizard: WizardId,
        stain: u8,
        gauge: u8,
    },
    StatusApplied {
        wizard: WizardId,
        status: u8,
    },
    Knockout {
        wizard: WizardId,
        at: Px,
    },
    RingOut {
        wizard: WizardId,
        at: Px,
    },
    SuddenDeath {
        round: u16,
    },
    /// A grounded wizard walked another stride (every [`crate::FOOTSTEP_PX`] pixels) on `mat`.
    Footstep {
        wizard: WizardId,
        mat: MatId,
        at: Px,
    },
    /// An airborne wizard touched down on `mat`; `speed` is the vertical speed at contact in
    /// [`crate::Fx`] per tick.
    Landed {
        wizard: WizardId,
        mat: MatId,
        at: Px,
        speed: u16,
    },
    MatchEnded {
        outcome: Outcome,
    },
}

/// A continuous-activity audio class. Indexes [`TickStats::classes`]; the names live in
/// `content` (a reaction row opts in with an `sfx` class, UA §2.1).
pub type SfxClass = u8;

/// One audio class's activity this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SfxStat {
    /// Cells or reactions counted this tick.
    pub count: u32,
    /// Sum of their x coordinates; `x_sum / count` is the centroid for panning.
    pub x_sum: u64,
}

/// Per-tick counters by audio class (tech §2.6). Reset at the start of every tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickStats {
    pub classes: [SfxStat; TickStats::CLASSES],
    /// Number of chunks the automaton stepped this tick (perf and QA telemetry).
    pub awake_chunks: u16,
    /// Wizards applying hover thrust this tick (`count`) and their x sum (hover hiss).
    pub hover: SfxStat,
}

impl TickStats {
    /// Maximum number of audio classes.
    pub const CLASSES: usize = 16;

    /// Records one unit of activity of `class` at column `x`. Out-of-range classes are ignored.
    pub fn record(&mut self, class: SfxClass, x: u16) {
        if let Some(s) = self.classes.get_mut(usize::from(class)) {
            s.count = s.count.saturating_add(1);
            s.x_sum = s.x_sum.saturating_add(u64::from(x));
        }
    }
}

/// Why [`crate::Sim::new`] refused a [`crate::MatchInit`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InitError {
    /// `w`/`h` outside the supported range, or `cells.len() != w * h`.
    BadLevelSize { w: u16, h: u16, cells: u32 },
    /// A cell's material id is not in `Tables`.
    UnknownMaterial { mat: MatId },
    /// The seat count is not 1..=6.
    BadSeats { seats: u8 },
    /// A seat with 0 wizards, or more than `Sim::MAX_WIZARDS` in total.
    BadWizards { total: u16 },
    /// A spawn outside the grid, or fewer spawns than wizards.
    BadSpawns,
    /// The seat's spellbook fails `validate_spellbook`. `content::resolve` substitutes the
    /// default book first, so this means a resolve bug or a hand-built `MatchInit`.
    BadSpellbook { seat: SeatId },
}

/// Why [`crate::Sim::restore`] refused a snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestoreError {
    /// Not a snapshot of this crate's format.
    Malformed,
    /// Made by a different `SIM_VERSION`.
    SimVersion { found: u32 },
    /// Made with different content tables.
    ContentHash { found: u64 },
}

//! Everything the sim tells the outside world (tech §2.6): what it needs next, discrete events,
//! continuous per-tick stats, and errors. None of this is state; none of it is hashed.

use serde::{Deserialize, Serialize};

use crate::tables::ReactionVerbs;
use crate::{Angle, ArtificerId, BodyId, MatId, Px, SeatId, TeamId};

/// What the sim needs before the next [`crate::Sim::tick`] (tech §2.3, §4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Needs {
    /// The next tick is interactive: it consumes the next input frame of this seat.
    Input(SeatId),
    /// The next tick is non-interactive: every peer free-runs it with `TickInput::default()`.
    Nothing,
    /// The match is over. Further ticks are no-ops.
    Finished(Outcome),
    /// Real-time multi-seat tick (`Live Trial` / open `Sandbox`): every active seat supplies an
    /// input to [`crate::Sim::tick_multi`] (`live-and-wego-spec.md` §1).
    All,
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
    /// `MatchMode::Sandbox` and `MatchMode::Live` (untimed, no turn phases).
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
}

/// What dealt a [`SimEvent::Damage`]: the mechanism, for damage explanations, banners and the
/// post-match "dealt / self / environment" tally. The responsible seat travels beside it in
/// `SimEvent::Damage::by`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DamageCause {
    /// A projectile, beam or brush stream hit the artificer directly.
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
    /// Touching the Rising Lava Tide or burning in its full-map heat.
    Tide,
    /// A long fall.
    Fall,
    /// Hitting a wall at speed.
    Slam,
    /// A descending structure caught the player below it.
    Crush,
    /// Direct weather contact, lightning, meteor splash or the final barrage.
    Storm,
}

/// Why an input was ignored (tech §2.2 rule 7, §5.3). Every peer rejects identically.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RejectReason {
    NotInteractive,
    BadSpell,
    BadPower,
    OnCooldown {
        turns: u8,
    },
    SwiftAlreadyUsed,
    /// The acting artificer cannot cast this turn (e.g. polymorphed, or it already cast).
    CannotCast,
    /// A [`crate::Act::Sandbox`] tool outside `MatchMode::Sandbox`.
    NotSandbox,
    /// A sandbox tool with an out-of-range position, material or artificer.
    BadTarget,
    /// The seat already owns its maximum share of live bodies in Live / open Sandbox (`live-and-wego-spec.md` §2.3).
    BodyCap,
    /// No valid respawn spot within snap range (`lives-spec.md` §3).
    BadRespawn,
}

/// What cell rule a [`SimEvent::Stamp`] applied (terrain-flux-spec §2, §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StampKind {
    Fill,
    Erase,
    Shatter,
    Transmute,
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
        artificer: ArtificerId,
    },
    InputRejected {
        seat: SeatId,
        reason: RejectReason,
    },
    Cast {
        artificer: ArtificerId,
        slot: u8,
        aim: Angle,
        power: u8,
    },
    SwiftCast {
        artificer: ArtificerId,
        utility: u8,
    },
    BodySpawned {
        body: BodyId,
        at: Px,
    },
    /// A body hit terrain or a artificer and was consumed or triggered.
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
        artificer: ArtificerId,
        amount: u16,
        kind: DamageKind,
        at: Px,
        cause: DamageCause,
        by: Option<SeatId>,
        /// The world did it, as part of the current [`crate::DAMAGE_TICK`] ([`TickStats::damage_tick`]): a chain
        /// explosion, a cloud, a hazard, a status. Not set: a direct hit, a shot's own blast, a bolt, a fall, the
        /// heat of the full tide.
        ticked: bool,
    },
    StainChanged {
        artificer: ArtificerId,
        stain: u8,
        gauge: u8,
    },
    StatusApplied {
        artificer: ArtificerId,
        status: u8,
    },
    Knockout {
        artificer: ArtificerId,
        at: Px,
    },
    RingOut {
        artificer: ArtificerId,
        at: Px,
    },
    SuddenDeath {
        round: u16,
    },
    /// A grounded artificer walked another stride (every [`crate::FOOTSTEP_PX`] pixels) on `mat`.
    Footstep {
        artificer: ArtificerId,
        mat: MatId,
        at: Px,
    },
    /// An airborne artificer touched down on `mat`; `speed` is the vertical speed at contact in
    /// [`crate::Fx`] per tick.
    Landed {
        artificer: ArtificerId,
        mat: MatId,
        at: Px,
        speed: u16,
    },
    /// A terrain stamp began (terrain-flux-spec §8). `to` is the far end of a corridor or
    /// column, or equals `at` for a disc or ring; `size` is width or radius in px.
    Stamp {
        kind: StampKind,
        at: Px,
        to: Px,
        size: u16,
        mat: MatId,
    },
    MatchEnded {
        outcome: Outcome,
    },
    /// An artificer spawned or respawned (`lives-spec.md` §1, `hub-spec.md` §5.3).
    Respawned {
        artificer: ArtificerId,
        at: Px,
        fallback: bool,
    },
    /// The last support of an authored structure gave way.
    SupportLost {
        bell: bool,
        at: Px,
        mat: MatId,
    },
    /// Live Trial: `artificer` knocked out the leader and has their life now ([`crate::Sim::live_leads`]).
    /// Follows the `Knockout` or `RingOut` of `from`, who fell at `at`.
    LifeTaken {
        artificer: ArtificerId,
        from: ArtificerId,
        at: Px,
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

/// The contacts of one ordered pair of materials in one tick (`TickStats::contacts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactStat {
    /// The audio class of the reaction rule.
    pub class: SfxClass,
    pub verbs: ReactionVerbs,
    /// The material that the rule matched. A burning or charged cell reports its stand-in.
    pub a: MatId,
    pub b: MatId,
    /// Contacts in this tick. `x_sum / count` and `y_sum / count` give the mean position.
    pub count: u32,
    pub x_sum: u64,
    pub y_sum: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StormCue {
    Acid,
    Oil,
    Embers,
    Highest,
    Lightning,
    Meteor,
}

/// Per-tick counters by audio class (tech §2.6). Reset at the start of every tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickStats {
    /// One-shot audio cues, independent of the number of cells moving.
    pub storm_cue: Option<StormCue>,
    pub classes: [SfxStat; TickStats::CLASSES],
    /// Number of chunks the automaton stepped this tick (perf and QA telemetry).
    pub awake_chunks: u16,
    /// Artificers applying hover thrust this tick (`count`) and their x sum (hover hiss).
    pub hover: SfxStat,
    /// This is the first tick of a new [`crate::DAMAGE_TICK`] of the world. Until the next one, the
    /// [`crate::SimEvent::Damage`]s of one player and [`DamageKind`] belong together: a stronger hit reports only
    /// what it adds. Never while the world stands ([`crate::Sim::world_stands`]).
    pub damage_tick: bool,
    /// Contacts by pair of materials, in the order of their first contact.
    /// Only the first `contact_len` entries are valid. See [`TickStats::contacts`].
    contacts: [ContactStat; TickStats::CONTACTS],
    contact_len: u8,
    /// Contacts that had no free entry in this tick.
    pub contacts_dropped: u32,
    /// Liquid cells that landed, by material, in the order of their first landing.
    /// Only the first `liquid_len` entries are valid. See [`TickStats::liquids`].
    liquids: [LiquidStat; TickStats::LIQUIDS],
    liquid_len: u8,
}

/// The cells of one liquid that fell in one tick. `mat` is the liquid at the surface. A surface that
/// only sinks adds no cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiquidStat {
    pub mat: MatId,
    /// The cells that landed in this tick.
    pub landed: u32,
    /// The cells that continue to fall.
    pub falling: u32,
    /// The sums for all the cells of the entry.
    pub x_sum: u64,
    pub y_sum: u64,
}

impl TickStats {
    /// Maximum number of audio classes.
    pub const CLASSES: usize = 16;
    /// Maximum number of contact entries in one tick.
    pub const CONTACTS: usize = 24;
    /// Maximum number of liquids with landings in one tick.
    pub const LIQUIDS: usize = 8;

    /// The landings of this tick, in the order of the first landing of each liquid.
    pub fn liquids(&self) -> &[LiquidStat] {
        &self.liquids[..usize::from(self.liquid_len).min(TickStats::LIQUIDS)]
    }

    /// Records `count` cells of a column whose surface, of the liquid `mat`, fell to `(x, y)`.
    /// `landed`: the cells below it stopped. If the list is full, ignores the cells.
    pub fn record_liquid(&mut self, mat: MatId, landed: bool, count: u32, (x, y): (u16, u16)) {
        let len = usize::from(self.liquid_len).min(TickStats::LIQUIDS);
        let found = self.liquids[..len].iter().position(|l| l.mat == mat);
        let i = found.unwrap_or(len);
        let Some(l) = self.liquids.get_mut(i) else {
            return;
        };
        if found.is_none() {
            l.mat = mat;
            self.liquid_len += 1;
        }
        let cells = if landed {
            &mut l.landed
        } else {
            &mut l.falling
        };
        *cells = cells.saturating_add(count);
        l.x_sum = l.x_sum.saturating_add(u64::from(x) * u64::from(count));
        l.y_sum = l.y_sum.saturating_add(u64::from(y) * u64::from(count));
    }

    /// The contact entries of this tick, in the order of their first contact.
    pub fn contacts(&self) -> &[ContactStat] {
        &self.contacts[..usize::from(self.contact_len).min(TickStats::CONTACTS)]
    }

    /// Records one contact of `a` with `b` at `(x, y)`. If the list is full, counts the contact
    /// in `contacts_dropped`.
    pub fn record_contact(
        &mut self,
        class: SfxClass,
        verbs: ReactionVerbs,
        (a, b): (MatId, MatId),
        (x, y): (u16, u16),
    ) {
        let len = usize::from(self.contact_len).min(TickStats::CONTACTS);
        let found = self.contacts[..len]
            .iter()
            .position(|c| c.a == a && c.b == b && c.class == class && c.verbs == verbs);
        let i = match found {
            Some(i) => i,
            None if len < TickStats::CONTACTS => {
                self.contacts[len] = ContactStat {
                    class,
                    verbs,
                    a,
                    b,
                    ..ContactStat::default()
                };
                self.contact_len += 1;
                len
            }
            None => {
                self.contacts_dropped = self.contacts_dropped.saturating_add(1);
                return;
            }
        };
        let c = &mut self.contacts[i];
        c.count = c.count.saturating_add(1);
        c.x_sum = c.x_sum.saturating_add(u64::from(x));
        c.y_sum = c.y_sum.saturating_add(u64::from(y));
    }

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
    /// A seat with 0 artificers, or more than `Sim::MAX_ARTIFICERS` in total.
    BadArtificers { total: u16 },
    /// A spawn outside the grid, or fewer spawns than artificers.
    BadSpawns,
    /// The selected piece set does not fit this map.
    BadPieces,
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

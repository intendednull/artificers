//! LLM and bot interface over the sim (tech §5): observation builder (§5.2), action schema and
//! controllers that compile macro actions to `sim::TickInput`s (§5.3), aim preview and bots.
//!
//! Embedded by both `harness` (headless seats) and `client` (offline bots, the browser bridge of
//! §5.6), which is why it is not part of `harness`. Bevy-free and wasm-safe: no threads, no
//! clocks, no I/O.
//!
//! # Determinism
//!
//! Everything that feeds the sim (controllers, bots, the aim preview) is integer-only and a pure
//! function of the sim state, the match info, the plan and the seed, so two peers running the same
//! bot produce the same input stream. The exception is a [`think::Mind`], which runs out of
//! patience sooner on a slow computer: only the owner of a bot's seat may use one. Floats appear only at the JSON boundary (degrees and power
//! fractions in, wind and gravity out); they are quantised to integers on entry (0.1°, 1 %).
//!
//! # Map
//!
//! - [`obs`]: the observation JSON at three detail levels; [`events`] feeds its `events`.
//! - [`action`]: the turn plan schema (`steps`) and its validation.
//! - [`control`]: the [`Controller`] that runs a plan tick by tick, including the retreat policy.
//! - [`aim`]: the projectile preview (the HUD's 0.6 s arc) and the shot parameters of a spell.
//! - [`bot`]: the Easy and Tactical heuristic bots; [`think`] runs their planning in pieces.
//! - [`world`]: grid queries shared by all of the above.

pub mod action;
pub mod aim;
mod attention;
pub mod bot;
pub mod control;
pub mod events;
pub mod footwork;
mod league;
pub mod live;
pub mod obs;
mod stride;
pub(crate) mod terrain;
pub mod think;
mod way;
pub mod world;

pub use action::{ActionError, Retreat, Step, TurnPlan};
pub use aim::ShotParams;
pub use bot::{Bot, BotKind};
pub use control::{Controller, Rehearsal, StepReport, rehearse};
pub use events::EventLog;
pub use league::{JobMiss, JobTrial, LeaguePilot, LeagueStrategy, Thought, league_entries};
pub use live::LiveBot;
pub use obs::{Detail, Observation};
pub use think::Mind;

use sim::{Angle, MatchConfig, MatchInit, SeatId, Spellbook, TeamId};

/// Offline testing only. Regular builds keep the Easy and Tactical planners.
pub fn league_bots_enabled() -> bool {
    matches!(option_env!("ARTIFICERS_LEAGUE_BOTS"), Some("1"))
}

/// What the agent needs to know about a match beyond the [`sim::Sim`] itself: the config and
/// each seat's spellbook and team (the sim does not expose them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchInfo {
    pub seed: u64,
    pub config: MatchConfig,
    /// Indexed by seat.
    pub seats: Vec<SeatInfo>,
}

/// One seat of [`MatchInfo`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatInfo {
    pub team: TeamId,
    pub spellbook: Spellbook,
}

impl MatchInfo {
    pub fn from_init(init: &MatchInit) -> MatchInfo {
        MatchInfo {
            seed: init.seed,
            config: init.config.clone(),
            seats: init
                .seats
                .iter()
                .map(|s| SeatInfo {
                    team: s.team,
                    spellbook: s.spellbook.clone(),
                })
                .collect(),
        }
    }

    /// The spellbook of `seat`, if the seat exists.
    pub fn book(&self, seat: SeatId) -> Option<&Spellbook> {
        self.seats.get(usize::from(seat.0)).map(|s| &s.spellbook)
    }
}

/// Tenths of a degree, counter-clockwise from right (90.0° = up), to a binary [`Angle`].
/// Any value is accepted and wrapped.
pub fn angle_from_decideg(dd: i32) -> Angle {
    let dd = i64::from(dd).rem_euclid(3600);
    // Round to nearest; 3600 tenths = 65 536 units.
    ((dd * 65_536 + 1_800) / 3_600 % 65_536) as Angle // < 65 536
}

/// A binary [`Angle`] to tenths of a degree in `0..3600`.
pub fn decideg_from_angle(a: Angle) -> i32 {
    ((i64::from(a) * 3_600 + 32_768) / 65_536 % 3_600) as i32 // < 3600
}

/// Artificer label used in every agent-facing text: `W1` for artificer id 0.
pub fn artificer_label(id: sim::ArtificerId) -> String {
    format!("W{}", u16::from(id.0) + 1)
}

/// Team label: `A` for team 0.
pub fn team_label(team: TeamId) -> String {
    match team.0 {
        t @ 0..=25 => char::from(b'A' + t).to_string(),
        255 => "dummy".into(),
        t => format!("T{t}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_round_trip_at_tenth_degree() {
        assert_eq!(angle_from_decideg(0), 0);
        assert_eq!(angle_from_decideg(900), 16_384);
        assert_eq!(angle_from_decideg(1800), 32_768);
        assert_eq!(angle_from_decideg(-900), 49_152);
        assert_eq!(angle_from_decideg(3600), 0);
        for dd in (0..3600).step_by(7) {
            assert_eq!(decideg_from_angle(angle_from_decideg(dd)), dd, "{dd}");
        }
    }
}

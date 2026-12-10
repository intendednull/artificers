//! Match configuration chosen in the lobby (tech §3.5, UA §3.4).

use serde::{Deserialize, Serialize};

use crate::TeamId;

/// Everything about a match that the lobby chooses, as integers (tech §3.5).
///
/// Lives in the lobby state, travels in `proto::LobbyState`, and ends up in
/// [`crate::MatchInit::config`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchConfig {
    pub mode: MatchMode,
    /// Team of each seat, indexed by `SeatId.0`. Its length is the seat count.
    pub teams: Vec<TeamId>,
    /// Starting (and maximum) HP per wizard. Quick Play default 120 (status.md).
    pub hp: u16,
    pub phase_ticks: PhaseTicks,
    pub sudden_death: SuddenDeath,
    pub gravity: GravityPreset,
    pub wind: WindPreset,
    /// A match ends (as a draw if undecided) after this many full rounds (INV-7).
    pub round_limit: u16,
}

/// Mode of play. `Sandbox` replaces the turn machine with a single always-interactive phase and
/// is local-only in v1 (tech §3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MatchMode {
    /// 1v1 (UA "Quick Duel").
    Duel,
    /// 2v2 (UA "Squad Skirmish").
    Squad,
    /// Every seat on its own team (UA "Arcane Party").
    FreeForAll,
    /// Alchemy Lab (UA §3.8 D).
    Sandbox,
}

/// Turn phase lengths in sim ticks at 60 Hz (tech §3.5 table, D6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PhaseTicks {
    /// `TurnIntro`, default 60.
    pub intro: u32,
    /// `Action`, default 1200 (lobby: 900 / 1200 / 1800). `None` = unlimited.
    pub action: Option<u32>,
    /// `Retreat`, default 180 (lobby: 120–300).
    pub retreat: u32,
    /// `Chaos` minimum before the quiescence test applies, default 90.
    pub chaos_min: u32,
    /// `Chaos` hard cap, default 480.
    pub chaos_cap: u32,
    /// `TurnResolve`, default 60.
    pub resolve: u32,
}

impl Default for PhaseTicks {
    fn default() -> Self {
        PhaseTicks {
            intro: 60,
            action: Some(1200),
            retreat: 180,
            chaos_min: 90,
            chaos_cap: 480,
            resolve: 60,
        }
    }
}

/// Sudden death: which calamity, from which round (UA `select.lobby.sudden_death`, `sd_round`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SuddenDeath {
    /// `None` = off.
    pub calamity: Option<Calamity>,
    /// First round in which the director acts (lobby: 6 / 8 / 10, default 8).
    pub start_round: u16,
}

/// Closed set of sudden-death calamities (tech §3.5, CD §1.4). Parameters live in
/// `content/calamities.ron`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Calamity {
    LavaTide,
    AlchemicalStorm,
    CeilingCollapse,
    ArcaneMeltdown,
}

/// Gravity preset (UA `select.canvas.gravity`): Normal 1.0×, Low 0.65×, Heavy 1.35×.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GravityPreset {
    Normal,
    Low,
    Heavy,
}

impl GravityPreset {
    /// Gravity as a percentage of normal.
    pub const fn pct(self) -> u16 {
        match self {
            GravityPreset::Normal => 100,
            GravityPreset::Low => 65,
            GravityPreset::Heavy => 135,
        }
    }
}

/// Wind preset (UA `select.canvas.wind`). The per-turn wind shift is drawn by the sim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WindPreset {
    Calm,
    Gusty,
    Gale,
}

impl MatchConfig {
    /// A 1v1 duel with the tech §3.5 defaults and the Quick Play HP of 120.
    pub fn duel() -> MatchConfig {
        MatchConfig {
            mode: MatchMode::Duel,
            teams: vec![TeamId(0), TeamId(1)],
            hp: 120,
            phase_ticks: PhaseTicks::default(),
            sudden_death: SuddenDeath {
                calamity: Some(Calamity::LavaTide),
                start_round: 8,
            },
            gravity: GravityPreset::Normal,
            wind: WindPreset::Gusty,
            round_limit: 30,
        }
    }
}

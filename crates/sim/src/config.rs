//! Match configuration chosen in the lobby (tech §3.5, UA §3.4).

use serde::{Deserialize, Serialize};

/// Everything about a match that the lobby chooses, as integers (tech §3.5).
///
/// Lives in the lobby state, travels in `proto::LobbyState` and [`crate::MatchStart`], and ends
/// up in [`crate::MatchInit::config`]. Teams are per seat ([`crate::SeatStart::team`]), not here.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchConfig {
    pub mode: MatchMode,
    /// Starting (and maximum) HP per artificer. Quick Play default 120 (status.md).
    pub hp: u16,
    pub phase_ticks: PhaseTicks,
    pub sudden_death: SuddenDeath,
    pub gravity: GravityPreset,
    pub wind: WindPreset,
    /// A match ends (as a draw if undecided) after this many full rounds (INV-7).
    pub round_limit: u16,
    /// Which rules a Live Trial plays. Every other mode ignores it, so a lobby can keep it while its
    /// play style changes back and forth.
    #[serde(default)]
    pub live_rules: LiveRules,
}

/// The rules of a Live Trial, chosen in the lobby. What a set of rules means (lives, the crown) is asked of
/// it here, never stored beside it. A new one goes at the end: the order is on the wire.
/// Its name for players stands in the `ui` crate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LiveRules {
    /// The last one standing wins. The default.
    #[default]
    Standard,
    /// With three or more seats, whoever knocks out the leader takes one of their lives.
    Leader,
}

impl LiveRules {
    /// In the order of the lobby.
    pub const ALL: [LiveRules; 2] = [LiveRules::Standard, LiveRules::Leader];

    /// Lives of each Artificer at the start, which is also the most it can have.
    pub const fn lives(self) -> u8 {
        match self {
            LiveRules::Standard => 4,
            LiveRules::Leader => 3,
        }
    }

    /// Whether the leader has a life to lose to whoever knocks them out ([`crate::Sim::live_leads`]).
    pub const fn steals(self) -> bool {
        matches!(self, LiveRules::Leader)
    }

    /// For counts, logs and reports: never shown to players and never changed.
    pub const fn key(self) -> &'static str {
        match self {
            LiveRules::Standard => "standard",
            LiveRules::Leader => "leader",
        }
    }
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
    /// Real-time Live Trial (`live-and-wego-spec.md` §2).
    Live,
}

impl MatchMode {
    /// Whether a map with `spawns` spawn points holds `seats` seats in this mode. Every
    /// Artificer needs a spawn of its own: the lobby gate and the match build
    /// (`content::resolve`, [`crate::Sim::new`]) all ask [`spawns_hold`], so they cannot disagree.
    pub const fn fits_map(self, seats: u8, spawns: usize) -> bool {
        spawns_hold(
            self.artificers_per_seat(seats) as usize * seats as usize,
            spawns,
        )
    }

    /// The lobby and the sequencer both use this count. Each player in a
    /// two-seat Squad controls two Artificers. All other seats control one.
    pub const fn artificers_per_seat(self, seats: u8) -> u8 {
        match self {
            MatchMode::Squad if seats <= 2 => 2,
            MatchMode::Duel
            | MatchMode::Squad
            | MatchMode::FreeForAll
            | MatchMode::Sandbox
            | MatchMode::Live => 1,
        }
    }
}

/// Whether `spawns` spawn points hold `artificers` Artificers (one spawn each).
pub const fn spawns_hold(artificers: usize, spawns: usize) -> bool {
    artificers <= spawns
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
    /// An unlimited room can still make progress to the next weather band.
    /// Clients and the room sequencer must enforce the same deadline.
    pub fn action_limit(&self) -> Option<u32> {
        match (self.phase_ticks.action, self.sudden_death.calamity) {
            (None, Some(Calamity::AlchemicalStorm)) => Some(30 * crate::TICKS_PER_SECOND),
            (timer, _) => timer,
        }
    }

    /// A 1v1 duel with the tech §3.5 defaults and the Quick Play HP of 120.
    pub fn duel() -> MatchConfig {
        MatchConfig {
            mode: MatchMode::Duel,
            hp: 120,
            phase_ticks: PhaseTicks::default(),
            sudden_death: SuddenDeath {
                calamity: Some(Calamity::LavaTide),
                start_round: 8,
            },
            gravity: GravityPreset::Normal,
            wind: WindPreset::Gusty,
            round_limit: 30,
            live_rules: LiveRules::Standard,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MatchMode;

    #[test]
    fn artificers_per_seat() {
        assert_eq!(MatchMode::Duel.artificers_per_seat(2), 1);
        assert_eq!(MatchMode::Squad.artificers_per_seat(2), 2);
        assert_eq!(MatchMode::Squad.artificers_per_seat(4), 1);
        assert_eq!(MatchMode::FreeForAll.artificers_per_seat(5), 1);
        assert_eq!(MatchMode::Sandbox.artificers_per_seat(1), 1);
    }
}

//! Create/join modals, the P2P signalling modals and `screen.lobby_room` (UA §3.4).

use proto::{BotKind, LevelAck, LobbyOp, LobbySeat, LobbyState, SeatKind};
use sim::{Calamity, SeatId, TeamId};

use super::live_mode::{LiveMode, WORDS, lives, note};
use super::{Modal, NodeExt, Pending, Screen, UiModel, View, opt};
use crate::ids::{self, QaId};
use crate::{P2pError, P2pEvent, P2pOp, Role, RoomTransport, TransportState, UiEffect, UiNode};

/// Marks an untouched ready-made book in the lobby's picker.
pub const READY_MADE_TAG: &str = " · ready-made";

/// Named actions that work on the first turn of a stock book. Keep the
/// order on screen consistent, even when the shortcuts differ.
#[derive(Debug, Clone, Copy)]
pub struct OpeningMove {
    pub slot: u8,
    pub role: &'static str,
    pub tip: &'static str,
}

/// The first attack of a ready-made book: the shortcut and what to do with it.
///
/// Keyed by the trusted arena in the catalog, never a title received from the room. Every number,
/// "Step in" and "Aim straight at them" is measured from today's starting places: it hits from both sides,
/// also a little beside, and never hurts the caster. `opening_tips` checks that in CI and finds new ones
/// (docs/playtest/opening-guides.md). Where no shot does, the advice promises none.
fn attack(book: &str, arena: Option<&str>) -> (u8, &'static str) {
    const FIRST: u8 = 0;
    const SECOND: u8 = 1;
    const THIRD: u8 = 2;
    const FOURTH: u8 = 3;
    const FIFTH: u8 = 4;
    const SIXTH: u8 = 5;
    const SEVENTH: u8 = 6;
    let general = match book {
        "Volta" => "Bank off a wall",
        "Vial" => "Lob past cover",
        "Geoclast" => "Bury a route",
        "Zephyr" => "Aim above the rival",
        _ => "Aim at a ledge",
    };
    let arena = arena.unwrap_or_default();
    match (arena.strip_prefix("The ").unwrap_or(arena), book) {
        // What the arena itself offers (`a_starter_can_trigger_each_landmark_from_either_side`).
        (
            "Mossfall Vale" | "Crystal Conduit" | "Drowned Apothecary" | "Volcanic Forge",
            "Zephyr",
        ) => (FOURTH, "Charge a pool"),
        ("Mossfall Vale", "Geoclast") => (THIRD, "Drain the pond"),
        ("Helix Laboratory", "Ignis") => (THIRD, "Break a vessel"),
        ("Cinder Rail", "Ignis") => (THIRD, "Ignite a wagon"),
        ("Sunken Orchard", "Ignis") => (THIRD, "Burn a branch"),
        // A shelf or a pillar stops every lob here. The dart flies level between them.
        (
            "Belltower Foundry" | "Crystal Conduit" | "Drowned Apothecary" | "Volcanic Forge",
            "Ignis",
        ) => (FIRST, "Aim straight at them"),
        ("Acid Catacombs", "Ignis") => (FIRST, "Try 44° · 100%"),
        ("Acid Catacombs", "Volta") => (THIRD, "Try 10° · 100%"),
        ("Acid Catacombs", "Vial") => (SECOND, "Try 13° · 100%"),
        ("Acid Catacombs", "Geoclast") => (THIRD, "Try 21° · 100%"),
        ("Alchemist's Cistern", "Ignis") => (THIRD, "Try 32° · 100%"),
        ("Alchemist's Cistern", "Volta") => (THIRD, "Try 17° · 100%"),
        ("Alchemist's Cistern", "Vial") => (THIRD, "Try 17° · 100%"),
        ("Alchemist's Cistern", "Geoclast") => (THIRD, "Try 17° · 100%"),
        ("Belltower Foundry", "Vial") => (SEVENTH, "Step in · 18° full"),
        ("Cinder Rail", "Volta") => (THIRD, "Try 15° · 100%"),
        ("Cinder Rail", "Vial") => (SECOND, "Try 15° · 100%"),
        ("Cinder Rail", "Geoclast") => (THIRD, "Try 15° · 100%"),
        ("Frozen Reliquary", "Ignis") => (THIRD, "Try 26° · 100%"),
        ("Frozen Reliquary", "Volta") => (THIRD, "Try 13° · 100%"),
        ("Frozen Reliquary", "Vial") => (SECOND, "Try 11° · 100%"),
        ("Frozen Reliquary", "Geoclast") => (THIRD, "Try 18° · 100%"),
        ("Gallows Bridges", "Ignis") => (THIRD, "Try 57° · 100%"),
        ("Gallows Bridges", "Volta") => (FIFTH, "Try 41° · 100%"),
        ("Gallows Bridges", "Vial") => (THIRD, "Try 37° · 100%"),
        ("Gallows Bridges", "Geoclast") => (SEVENTH, "Try 70° · 92%"),
        ("Helix Laboratory", "Volta") => (THIRD, "Try 17° · 100%"),
        ("Helix Laboratory", "Vial") => (SECOND, "Try 26° · 100%"),
        ("Helix Laboratory", "Geoclast") => (THIRD, "Try 33° · 100%"),
        ("Mossfall Vale", "Ignis") => (THIRD, "Try 28° · 100%"),
        ("Mossfall Vale", "Volta") => (THIRD, "Try 17° · 100%"),
        ("Mossfall Vale", "Vial") => (SECOND, "Try 11° · 100%"),
        ("Obsidian Spire", "Ignis") => (THIRD, "Try 24° · 100%"),
        ("Obsidian Spire", "Volta") => (THIRD, "Try 17° · 90%"),
        ("Obsidian Spire", "Vial") => (SECOND, "Try 9° · 100%"),
        ("Obsidian Spire", "Geoclast") => (SEVENTH, "Try 13° · 100%"),
        ("Powder Mill", "Ignis") => (THIRD, "Step in · 39° full"),
        ("Powder Mill", "Volta") => (FIFTH, "Try 36° · 100%"),
        ("Powder Mill", "Vial") => (SEVENTH, "Try 30° · 100%"),
        ("Powder Mill", "Geoclast") => (SIXTH, "Try 27° · 92%"),
        ("Skyforge Aqueducts", "Ignis") => (FIFTH, "Try 24° · 100%"),
        ("Skyforge Aqueducts", "Volta") => (THIRD, "Try 23° · 100%"),
        ("Skyforge Aqueducts", "Vial") => (SIXTH, "Try 24° · 100%"),
        ("Skyforge Aqueducts", "Geoclast") => (THIRD, "Try 24° · 100%"),
        ("Sunken Orchard", "Volta") => (FIFTH, "Try 25° · 100%"),
        ("Sunken Orchard", "Vial") => (SECOND, "Try 23° · 100%"),
        ("Sunken Orchard", "Geoclast") => (SEVENTH, "Try 25° · 100%"),
        _ => (if book == "Zephyr" { FOURTH } else { THIRD }, general),
    }
}

fn first_moves(name: &str, arena: Option<&str>, mode: sim::MatchMode) -> Option<[OpeningMove; 3]> {
    let (slot, tip) = attack(name, arena);
    let attack = OpeningMove {
        slot,
        role: "Attack",
        tip,
    };
    let build = |slot, tip| OpeningMove {
        slot,
        role: "Build",
        tip,
    };
    let breach = |tip| OpeningMove {
        slot: 3,
        role: "Breach",
        tip,
    };
    Some(match name {
        "Ignis" => [
            attack,
            build(1, "Raise stone cover"),
            breach("Cut through rock"),
        ],
        "Volta" => [attack, build(0, "Bridge a gap"), breach("Cut a channel")],
        "Vial" => [
            attack,
            build(0, "Bounce off cover"),
            breach("Erode a surface"),
        ],
        "Geoclast" => [attack, build(0, "Draw a wall"), breach("Crack a ledge")],
        "Zephyr" => [
            OpeningMove {
                slot: 0,
                role: "Gas",
                tip: "Shock with charged fog",
            },
            OpeningMove {
                slot: 1,
                role: "Mist",
                tip: "Lift with Arcane Flux",
            },
            OpeningMove {
                slot,
                role: "Bolt",
                tip: if mode == sim::MatchMode::Live {
                    "Fire into Shock Fog"
                } else {
                    tip
                },
            },
        ],
        _ => return None,
    })
}

const NAME_MAX: usize = 16;
const MODES: &[&str] = &[
    "Quick Duel (1v1)",
    "Squad Skirmish (2v2)",
    "Arcane Party (FFA)",
    WORDS[0].name,
    WORDS[1].name,
];
const VISIBILITY: &[&str] = &["Private (Code Only)", "Public Room"];
/// The entry of [`MODES`] that a room with `config` plays.
fn create_mode_of(config: &sim::MatchConfig) -> u8 {
    if let Some(live) = LiveMode::of(config) {
        let at = MODES.iter().position(|m| *m == live.name());
        return at.unwrap_or(0) as u8;
    }
    match config.mode {
        sim::MatchMode::Squad => 1,
        sim::MatchMode::FreeForAll => 2,
        _ => 0,
    }
}
/// `select.lobby.play_style` (`live-and-wego-spec.md` §0). Simultaneous joins when it is built.
const PLAY_STYLES: &[&str] = &["Turn-Based", WORDS[0].name, WORDS[1].name];

/// The turn-based mode a room returns to when it leaves Live Trial: seats sharing a team are a
/// Squad, two seats a Duel, otherwise a free-for-all.
fn turn_based_mode(seats: &[proto::LobbySeat]) -> sim::MatchMode {
    let mut teams: Vec<u8> = seats.iter().map(|s| s.team.0).collect();
    teams.sort_unstable();
    let shared = teams.windows(2).any(|w| w[0] == w[1]);
    if shared {
        sim::MatchMode::Squad
    } else if seats.len() <= 2 {
        sim::MatchMode::Duel
    } else {
        sim::MatchMode::FreeForAll
    }
}
const TURN_TIMERS: &[&str] = &["15s", "20s (Default)", "30s", "Unlimited"];
const TURN_TICKS: [Option<u32>; 4] = [Some(900), Some(1200), Some(1800), None];
const RETREAT_TIMERS: &[&str] = &["2s", "3s (Default)", "4s", "5s"];
/// LLM think allowance presets (seconds, `LobbyOp::SetLlmThink`).
const LLM_THINKS: &[&str] = &["45s", "120s (Default)", "300s", "600s"];
const LLM_THINK_S: &[u16] = &[45, 120, 300, 600];

/// The think-allowance option for `s` seconds; any other value reads `"{s}s"`.
fn llm_think_label(s: u16) -> String {
    LLM_THINK_S
        .iter()
        .position(|x| *x == s)
        .map_or_else(|| format!("{s}s"), |i| LLM_THINKS[i].to_owned())
}
const RETREAT_TICKS: [u32; 4] = [120, 180, 240, 300];
const SUDDEN_DEATH_ENTRIES: [(&str, Option<Calamity>); 5] = [
    ("Rising Lava Tide", Some(Calamity::LavaTide)),
    ("Alchemical Storm", Some(Calamity::AlchemicalStorm)),
    ("Ceiling Collapse", Some(Calamity::CeilingCollapse)),
    ("Runic Meltdown", Some(Calamity::ArcaneMeltdown)),
    ("Off", None),
];

fn sudden_death_entries(
    storm_offered: bool,
) -> impl Iterator<Item = (&'static str, Option<Calamity>)> {
    SUDDEN_DEATH_ENTRIES
        .into_iter()
        .filter(move |&(_, c)| proto::calamity_offered(c, storm_offered))
}

fn sudden_death_options(storm_offered: bool) -> Vec<(String, bool)> {
    sudden_death_entries(storm_offered)
        .map(|(label, _)| (label.to_owned(), true))
        .collect()
}

fn sudden_death_calamity(option: &str, storm_offered: bool) -> Option<Calamity> {
    sudden_death_entries(storm_offered)
        .find(|&(label, _)| label == option)
        .map_or(Some(Calamity::LavaTide), |(_, c)| c)
}

fn sudden_death_label(calamity: Option<Calamity>, storm_offered: bool) -> &'static str {
    sudden_death_entries(storm_offered)
        .find(|&(_, c)| c == calamity)
        .map_or("Rising Lava Tide", |(label, _)| label)
}
const SD_ROUNDS: &[&str] = &["Round 6", "Round 8 (Default)", "Round 10"];
const SD_ROUND_N: [u16; 3] = [6, 8, 10];
const BOTS: [BotKind; 3] = [BotKind::Easy, BotKind::Tactical, BotKind::LlmHarness];

/// What `btn.lobby.add_bot` adds next. A local room (Loopback: no external client can take an
/// LLM harness slot) cycles a hot-seat player (`LobbyOp::AddLocalSeat`) → Easy → Tactical.
/// Live Trial has no hot seat (everyone plays at once on one keyboard) and no LLM seats, so it
/// cycles Easy → Tactical.
fn add_seat_op(local: bool, live: bool, cycle: u8) -> LobbyOp {
    if live {
        return LobbyOp::AddBot(BOTS[usize::from(cycle) % 2]);
    }
    let i = usize::from(cycle) % BOTS.len();
    match (local, BOTS[i]) {
        (true, BotKind::Easy) => LobbyOp::AddLocalSeat,
        (true, BotKind::Tactical) => LobbyOp::AddBot(BotKind::Easy),
        (true, BotKind::LlmHarness) => LobbyOp::AddBot(BotKind::Tactical),
        (false, k) => LobbyOp::AddBot(k),
    }
}

/// Form fields of the four lobby modals.
#[derive(Clone, Debug, Default)]
pub(super) struct LobbyForms {
    pub(super) create_name: String,
    create_mode: u8,
    /// The player picked `create_mode`; until then a party of three or more starts with
    /// Arcane Party.
    mode_chosen: bool,
    /// What `Create Room` shows and sends again after a failed creation that didn't come from it. Whatever opens the
    /// window sets this, so that it never outlives the window.
    pub(super) retry: Option<RoomRules>,
    /// What the pending `CreateRoom` asked for.
    pub(super) creating: Option<Creation>,
    pub(super) join_code: String,
    pub(super) join_name: String,
    /// Host: the last generated invite.
    invite_out: Option<String>,
    /// Host: pasted answer.
    answer_in: String,
    /// Guest: pasted invite.
    invite_in: String,
    /// Guest: the generated answer.
    answer_out: Option<String>,
}

/// The rules of a room that is being made. They belong to that one creation ([`Creation`]).
#[derive(Clone, Debug)]
pub(super) enum RoomRules {
    /// An entry of [`MODES`] with its usual rules.
    Mode(u8),
    /// `New Room` after a relay match: that match's rules and map once more.
    Again(Box<sim::MatchConfig>, Option<sim::BlobHash>),
}

impl RoomRules {
    /// The entry of [`MODES`].
    fn mode(&self) -> u8 {
        match self {
            Self::Mode(mode) => *mode,
            Self::Again(config, _) => create_mode_of(config),
        }
    }

    fn live_mode(&self) -> Option<LiveMode> {
        LiveMode::by_name(MODES.get(usize::from(self.mode()))?)
    }

    fn match_mode(&self) -> sim::MatchMode {
        match self.mode() {
            _ if self.live_mode().is_some() => sim::MatchMode::Live,
            1 => sim::MatchMode::Squad,
            2 => sim::MatchMode::FreeForAll,
            _ => sim::MatchMode::Duel,
        }
    }
}

/// A `CreateRoom` under way. It ends with the room or with the failure, and its rules with it.
#[derive(Clone, Debug)]
pub(super) struct Creation {
    pub(super) transport: RoomTransport,
    pub(super) rules: RoomRules,
}

/// How the local client is in its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomKind {
    Relay,
    P2pHost,
    P2pGuest,
    Local,
}

/// Compact 1-line summary of the collapsible `Match Rules` drawer (U2).
fn rules_summary(c: &sim::MatchConfig, storm_offered: bool) -> String {
    let calamity = proto::fallback_calamity(c.sudden_death.calamity, storm_offered);
    if c.mode == sim::MatchMode::Live {
        let sd = if calamity == Some(Calamity::AlchemicalStorm) {
            if c.live_rules == sim::LiveRules::Leader {
                "Storm after 65–90s"
            } else {
                "Storm after 60–80s"
            }
        } else if calamity.is_some() {
            "Lava Tide after 1½–2½ min"
        } else {
            "Sudden Death Off"
        };
        return match LiveMode::of(c) {
            Some(LiveMode::Crown) => format!("{} lives · take the leader's · {sd}", lives(c)),
            _ => format!("Real time · {} lives · {sd}", lives(c)),
        };
    }
    let turn = match c.action_limit() {
        Some(t) => format!("{}s turn", t / sim::TICKS_PER_SECOND),
        None => "Unlimited turn".to_owned(),
    };
    let retreat = format!("{}s retreat", c.phase_ticks.retreat / sim::TICKS_PER_SECOND);
    let sd = match calamity {
        Some(Calamity::LavaTide) => format!("Lava Tide Rd {}", c.sudden_death.start_round),
        Some(Calamity::AlchemicalStorm) => format!("Storm Rd {}", c.sudden_death.start_round),
        Some(Calamity::CeilingCollapse) => format!("Collapse Rd {}", c.sudden_death.start_round),
        Some(Calamity::ArcaneMeltdown) => format!("Meltdown Rd {}", c.sudden_death.start_round),
        None => "Sudden Death Off".to_owned(),
    };
    format!("{turn} · {retreat} · {sd}")
}

/// The room the local client sits in.
#[derive(Clone, Debug)]
pub struct RoomState {
    pub lobby: LobbyState,
    pub seat: Option<SeatId>,
    pub kind: RoomKind,
    pub net: Option<TransportState>,
    /// Display name of the chosen map.
    pub map_name: String,
    /// Quick Duel: rematch restarts locally.
    pub quick: bool,
    /// Whether the `Match Rules` collapsible drawer is expanded (default collapsed).
    pub rules_open: bool,
    bot_cycle: u8,
    /// How much longer the host's own new room may still wait for its map without a word about it.
    pub(super) map_due_ms: u32,
    /// (Admin) claim tokens of LLM Harness Slot seats, as last announced by the room.
    pub(super) claim_tokens: Vec<(SeatId, String)>,
    /// Stable local identity per row in `lobby.seats`, reconciled across `LobbyChanged` so
    /// per-row controls notice when a different person or bot slides into the same index.
    seat_keys: Vec<u64>,
    next_seat_key: u64,
    /// Where we sit after a return, until the lobby that goes with it is here.
    pub(super) back_in: Option<SeatId>,
}

fn same_seat_identity(a: &LobbySeat, b: &LobbySeat) -> bool {
    if a.kind != b.kind {
        return false;
    }
    match a.kind {
        SeatKind::Human => match (a.owner, b.owner) {
            (Some(oa), Some(ob)) => oa == ob && a.name == b.name,
            _ => a.name == b.name,
        },
        SeatKind::Bot(_) => a.owner == b.owner && a.name == b.name,
    }
}

/// Preserves each surviving seat's local key when earlier rows are removed or new seats join at
/// the end; if a seat's row shifts, the control at the old index sees a new key.
fn reconcile_seat_keys(
    old: &[LobbySeat],
    old_keys: &[u64],
    new: &[LobbySeat],
    next_key: &mut u64,
) -> Vec<u64> {
    if old.len() == new.len()
        && old_keys.len() == old.len()
        && old.iter().zip(new).all(|(a, b)| {
            a.kind == b.kind
                && match (a.owner, b.owner) {
                    (Some(oa), Some(ob)) => oa == ob,
                    _ => a.name == b.name,
                }
        })
    {
        return old_keys.to_vec();
    }
    let mut out = Vec::with_capacity(new.len());
    let mut cursor = 0usize;
    for b in new {
        let found = (cursor..old.len())
            .find(|&i| {
                same_seat_identity(&old[i], b)
                    && old[i].team == b.team
                    && old[i].spellbook == b.spellbook
            })
            .or_else(|| (cursor..old.len()).find(|&i| same_seat_identity(&old[i], b)));
        if let Some(i) = found {
            let k = old_keys.get(i).copied().unwrap_or_else(|| {
                let k = *next_key;
                *next_key += 1;
                k
            });
            out.push(k);
            cursor = i + 1;
        } else {
            let k = *next_key;
            *next_key += 1;
            out.push(k);
        }
    }
    out
}

/// "Mara is away", for the players whose page is gone for the moment.
fn away_names(lobby: &LobbyState) -> Option<String> {
    let away = |s: &&LobbySeat| s.kind == SeatKind::Human && s.owner.is_none();
    let names: Vec<&str> = (lobby.seats.iter().filter(away))
        .map(|s| s.name.as_str())
        .collect();
    Some(match names[..] {
        [] => return None,
        [one] => format!("{one} is away"),
        [one, two] => format!("{one} and {two} are away"),
        _ => format!("{} players are away", names.len()),
    })
}

/// What the host reads instead of a start: whose page is gone for the moment.
fn waiting_for(lobby: &LobbyState) -> Option<String> {
    // A claimed harness slot can lose its player as well.
    let missing = |s: &&LobbySeat| s.owner.is_none() && (s.kind == SeatKind::Human || s.ready);
    let mut away = lobby.seats.iter().filter(missing);
    let first = &away.next()?.name;
    Some(match away.count() {
        0 => format!("Waiting for {first}, who is away"),
        1 => format!("Waiting for {first} and another player, who are away"),
        n => format!("Waiting for {first} and {n} others, who are away"),
    })
}

/// The host's page sends the map right after the room has opened, so it arrives a round trip later.
const MAP_DUE_MS: u32 = 5_000;

impl RoomState {
    pub fn is_admin(&self) -> bool {
        self.seat == Some(self.lobby.admin)
    }

    pub(super) fn seat_key(&self, i: usize) -> u64 {
        self.seat_keys.get(i).copied().unwrap_or(i as u64)
    }

    /// An admin can choose a published opponent or give a local bot a
    /// different book. Remote players and external harnesses choose their own.
    fn may_equip(&self, seat: SeatId) -> bool {
        if self.lobby.started {
            return false;
        }
        let Some(target) = self.lobby.seats.get(usize::from(seat.0)) else {
            return false;
        };
        self.seat == Some(seat)
            || agent::league_bots_enabled()
                && self.is_admin()
                && matches!(
                    target.kind,
                    SeatKind::Bot(BotKind::Easy | BotKind::Tactical)
                )
                && target.owner.is_some()
                && self.my_seat().is_some_and(|me| me.owner == target.owner)
    }

    /// The claim token of seat `seat` while it is an unclaimed LLM Harness Slot.
    fn claim_token(&self, seat: SeatId) -> Option<&str> {
        let s = self.lobby.seats.get(usize::from(seat.0))?;
        if s.kind != SeatKind::Bot(BotKind::LlmHarness) || s.owner.is_some() {
            return None;
        }
        self.claim_tokens
            .iter()
            .find(|(x, _)| *x == seat)
            .map(|(_, t)| t.as_str())
    }

    /// What to say when the host's role has come to this player, or has gone back from them.
    pub(super) fn host_news(&self, was_host: bool, old: &LobbyState) -> Option<String> {
        if self.lobby.started || was_host == self.is_admin() {
            return None;
        }
        let host = |l: &LobbyState| l.seats.get(usize::from(l.admin.0)).cloned();
        if self.is_admin() {
            return Some(match host(old) {
                Some(s) if s.owner.is_none() => {
                    format!("{} is away · You are the host now", s.name)
                }
                _ => "The host left · You are the host now".into(),
            });
        }
        // Somebody who was there all along, such as the other player at this keyboard, isn't back.
        let now = host(&self.lobby).filter(|s| s.owner.is_some())?;
        let here = old
            .seats
            .iter()
            .any(|s| s.owner.is_some() && s.owner == now.owner);
        (!here).then(|| format!("{} is back and hosts again", now.name))
    }

    pub(super) fn my_seat(&self) -> Option<&proto::LobbySeat> {
        self.seat
            .and_then(|s| self.lobby.seats.get(usize::from(s.0)))
    }
}

/// Extracts the `room=` query/fragment parameter from a pasted room link (`?room=ABC234` or
/// `https://host/?room=ABC234&...`); plain typed codes pass through unchanged.
fn extract_room_code_input(text: &str) -> &str {
    for sep in ["?room=", "&room=", "#room="] {
        if let Some((_, rest)) = text.split_once(sep) {
            return rest
                .split(|c: char| c == '&' || c == '#' || c.is_whitespace())
                .next()
                .unwrap_or("");
        }
    }
    text
}

/// Normalises a typed room code: uppercase, whitespace stripped, Crockford aliases folded
/// (`O`→`0`, `I`/`L`→`1`). `None` unless exactly six Crockford base32 characters remain.
pub fn normalise_room_code(s: &str) -> Option<String> {
    let code: String = s
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect();
    let ok = code.len() == 6
        && code
            .bytes()
            .all(|b| b.is_ascii_digit() || (b.is_ascii_uppercase() && b != b'U'));
    ok.then_some(code)
}

impl UiModel {
    pub(super) fn lobby_options(&self, id: &QaId) -> Option<Vec<(String, bool)>> {
        let s = |v: &[&str]| v.iter().map(|o| ((*o).to_owned(), true)).collect();
        Some(match id.as_str() {
            "select.create.visibility" => vec![
                (VISIBILITY[0].to_owned(), true),
                (VISIBILITY[1].to_owned(), false),
            ],
            "select.create.mode" => s(MODES),
            "select.lobby.play_style" => s(PLAY_STYLES),
            "select.lobby.turn_timer"
                if self.room.as_ref().is_some_and(|r| {
                    proto::fallback_calamity(
                        r.lobby.config.sudden_death.calamity,
                        self.storm_offered,
                    ) == Some(Calamity::AlchemicalStorm)
                }) =>
            {
                s(&TURN_TIMERS[..3])
            }
            "select.lobby.turn_timer" => s(TURN_TIMERS),
            "select.lobby.retreat_timer" => s(RETREAT_TIMERS),
            "select.lobby.llm_think" => s(LLM_THINKS),
            "select.lobby.sudden_death" => sudden_death_options(self.storm_offered),
            "select.lobby.sd_round" => s(SD_ROUNDS),
            "select.lobby.map" => self.map_options().into_iter().map(|o| (o, true)).collect(),
            x if x.starts_with("select.lobby.spellbook.") => self
                .book_options()
                .into_iter()
                .map(|(o, _)| (o, true))
                .collect(),
            _ => return None,
        })
    }

    fn map_options(&self) -> Vec<String> {
        let mut v: Vec<String> = self.cat.arenas.iter().map(|(n, _)| n.clone()).collect();
        v.extend(
            self.maps
                .iter()
                .enumerate()
                .map(|(i, m)| format!("Custom {}: {}", i + 1, m.name)),
        );
        v
    }

    /// Label and recipe of every book in the list, in its order. The tag tells a ready-made book from
    /// one of the player's own with the same name, a number tells the player's own apart.
    fn book_options(&self) -> Vec<(String, sim::Spellbook)> {
        let mut out: Vec<(String, sim::Spellbook)> = Vec::new();
        for e in &self.codex.entries {
            let name = if e.handle.is_none() {
                format!("{}{READY_MADE_TAG}", e.book.name)
            } else {
                e.book.name.clone()
            };
            let mut label = name.clone();
            let mut n = 2;
            while out.iter().any(|(o, _)| *o == label) {
                label = format!("{name} ({n})");
                n += 1;
            }
            out.push((label, e.book.clone()));
        }
        out
    }

    pub(super) fn lobby_type(&mut self, id: &QaId, text: String) {
        let f = &mut self.lobby;
        match id.as_str() {
            "input.create.player_name" => {
                f.create_name = text.chars().take(NAME_MAX).collect();
                self.errs.remove(&ids::ERR_CREATE_EMPTY_NAME.id());
            }
            "input.join.room_code" => {
                let raw = extract_room_code_input(text.trim());
                f.join_code = raw.chars().take(12).collect::<String>().to_uppercase();
                self.errs.remove(&ids::ERR_JOIN_INVALID_FORMAT.id());
                self.errs.remove(&ids::ERR_JOIN_NOT_FOUND.id());
                self.errs.remove(&ids::ERR_JOIN_ROOM_FULL.id());
                self.errs.remove(&ids::ERR_JOIN_IN_PROGRESS.id());
            }
            "input.join.player_name" => {
                f.join_name = text.chars().take(NAME_MAX).collect();
                self.errs.remove(&ids::ERR_JOIN_EMPTY_NAME.id());
            }
            "input.p2p.answer_code" => {
                f.answer_in = text;
                self.errs.remove(&ids::ERR_P2P_INVALID_ANSWER.id());
            }
            "input.p2p.invite_code" => {
                f.invite_in = text;
                self.errs.remove(&ids::ERR_P2P_INVALID_INVITE.id());
            }
            _ => {}
        }
    }

    pub(super) fn lobby_select(&mut self, id: &QaId, option: &str) -> Vec<UiEffect> {
        let pos = |opts: &[&str]| opts.iter().position(|o| *o == option).unwrap_or(0);
        if id.as_str() == "select.create.mode" {
            let chosen = pos(MODES) as u8;
            if chosen != self.window_rules().mode() {
                // A new choice, not the last match's rules once more.
                self.lobby.retry = None;
            }
            self.lobby.create_mode = chosen;
            self.lobby.mode_chosen = true;
            return Vec::new();
        }
        if id.as_str() == "select.create.visibility" {
            // Only Private is enabled; nothing to store.
            return Vec::new();
        }
        let Some(room) = &self.room else {
            return Vec::new();
        };
        if id.as_str() == "select.lobby.llm_think" {
            let Some(i) = LLM_THINKS.iter().position(|o| *o == option) else {
                return Vec::new();
            };
            return vec![UiEffect::Lobby(LobbyOp::SetLlmThink(LLM_THINK_S[i]))];
        }
        let mut config = room.lobby.config.clone();
        match id.as_str() {
            "select.lobby.play_style" => {
                if let Some(mode) = LiveMode::by_name(option) {
                    mode.set(&mut config);
                } else if config.mode == sim::MatchMode::Live {
                    config.mode = turn_based_mode(&room.lobby.seats);
                } else {
                    return Vec::new();
                }
            }
            "select.lobby.turn_timer" => config.phase_ticks.action = TURN_TICKS[pos(TURN_TIMERS)],
            "select.lobby.retreat_timer" => {
                config.phase_ticks.retreat = RETREAT_TICKS[pos(RETREAT_TIMERS)]
            }
            "select.lobby.sudden_death" => {
                config.sudden_death.calamity = sudden_death_calamity(option, self.storm_offered);
            }
            "select.lobby.sd_round" => config.sudden_death.start_round = SD_ROUND_N[pos(SD_ROUNDS)],
            "select.lobby.map" => {
                let i = self.map_options().iter().position(|o| o == option);
                let arenas_len = self.cat.arenas.len();
                let doc = i.and_then(|i| {
                    if i < arenas_len {
                        self.cat.arenas.get(i).map(|(_, d)| d.clone())
                    } else {
                        self.maps.get(i - arenas_len).cloned()
                    }
                });
                let Some(doc) = doc else { return Vec::new() };
                self.preferred_map = i.and_then(|idx| idx.checked_sub(arenas_len));
                let hash = sim::BlobHash::of(&doc.to_bytes());
                if let Some(r) = &mut self.room {
                    r.map_name = option.to_owned();
                }
                let mut out = vec![UiEffect::Lobby(LobbyOp::SetLevel(hash))];
                let grav = doc.gravity_preset();
                let wind = doc.wind_preset();
                if config.gravity != grav || config.wind != wind {
                    config.gravity = grav;
                    config.wind = wind;
                    config.sudden_death.calamity =
                        proto::fallback_calamity(config.sudden_death.calamity, self.storm_offered);
                    out.push(UiEffect::Lobby(LobbyOp::SetConfig(config)));
                }
                return out;
            }
            s if s.starts_with("select.lobby.spellbook.") => {
                let Some(seat) = s
                    .strip_prefix("select.lobby.spellbook.")
                    .and_then(|i| i.parse::<u8>().ok())
                    .map(SeatId)
                    .filter(|seat| room.may_equip(*seat))
                else {
                    return Vec::new();
                };
                let Some(index) = self.book_options().iter().position(|(o, _)| o == option) else {
                    return Vec::new();
                };
                let mut out = vec![UiEffect::Lobby(LobbyOp::SetSpellbook {
                    seat,
                    spellbook: self.codex.entries[index].book.clone(),
                })];
                // The player's own seat and the Workshop always show the same book.
                if self.room.as_ref().and_then(|r| r.seat) == Some(seat) && index != self.forge.sel
                {
                    self.forge.sel = index;
                    self.forge.spell = 0;
                    out.push(self.store_codex(&self.codex, index));
                }
                return out;
            }
            _ => return Vec::new(),
        }
        config.sudden_death.calamity =
            proto::fallback_calamity(config.sudden_death.calamity, self.storm_offered);
        if config.sudden_death.calamity == Some(Calamity::AlchemicalStorm)
            && config.phase_ticks.action.is_none()
        {
            config.phase_ticks.action = Some(1800);
        }
        vec![UiEffect::Lobby(LobbyOp::SetConfig(config))]
    }

    pub(super) fn lobby_modal_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        match id.as_str() {
            "btn.create.confirm" | "btn.create.retry" => self.submit_create(RoomTransport::Relay),
            "btn.create.p2p_host" => self.submit_create(RoomTransport::P2pHost),
            "btn.create.cancel" => {
                self.close(Modal::LobbyCreate);
                self.clear_errs("err.create.");
                Vec::new()
            }
            "btn.join.confirm" => {
                // Guard against rapid double-clicks / repeated Enter before the snapshot disables
                // the button or Welcome arrives (RQA-1).
                if self.pending.is_some() {
                    return Vec::new();
                }
                self.clear_errs("err.join.");
                let code = normalise_room_code(&self.lobby.join_code);
                let name = self.lobby.join_name.trim().to_owned();
                if name.is_empty() {
                    self.reject(ids::ERR_JOIN_EMPTY_NAME, "Enter a display name");
                }
                if code.is_none() {
                    self.reject(
                        ids::ERR_JOIN_INVALID_FORMAT,
                        "Room codes are 6 letters or digits",
                    );
                }
                match code {
                    Some(code) if !name.is_empty() => {
                        self.lobby.join_code = code.clone();
                        self.set_pending(Pending::Join);
                        vec![UiEffect::JoinRoom {
                            code: proto::RoomCode(code),
                            name,
                        }]
                    }
                    _ => Vec::new(),
                }
            }
            "btn.join.paste_code" => self.paste_effect(ids::INPUT_JOIN_ROOM_CODE),
            "btn.join.p2p_join" => {
                self.close(Modal::LobbyJoin);
                self.clear_errs("err.join.");
                self.lobby.invite_in.clear();
                self.lobby.answer_out = None;
                self.open(Modal::P2pJoin);
                Vec::new()
            }
            "btn.join.cancel" => {
                self.close(Modal::LobbyJoin);
                self.clear_errs("err.join.");
                Vec::new()
            }
            "btn.p2p.generate_invite" => {
                self.set_pending(Pending::P2pInvite);
                vec![UiEffect::P2p(P2pOp::GenerateInvite)]
            }
            "btn.p2p.copy_invite" => {
                let text = self.lobby.invite_out.clone().unwrap_or_default();
                self.copy_effect(ids::TOAST_P2P_INVITE_COPIED, "Invite copied", text)
            }
            "btn.p2p.paste_answer" => self.paste_effect(ids::INPUT_P2P_ANSWER_CODE),
            "btn.p2p.accept_answer" => {
                let answer = self.lobby.answer_in.trim().to_owned();
                if answer.is_empty() {
                    self.reject(ids::ERR_P2P_INVALID_ANSWER, "Paste the guest's answer code");
                    return Vec::new();
                }
                self.set_pending(Pending::P2pAccept);
                vec![UiEffect::P2p(P2pOp::AcceptAnswer(answer))]
            }
            "btn.p2p.close" => {
                self.close(Modal::P2pHost);
                self.clear_errs("err.p2p.");
                Vec::new()
            }
            "btn.p2p.paste_invite" => self.paste_effect(ids::INPUT_P2P_INVITE_CODE),
            "btn.p2p.generate_answer" => {
                let invite = self.lobby.invite_in.trim().to_owned();
                if invite.is_empty() {
                    self.reject(ids::ERR_P2P_INVALID_INVITE, "Paste the host's invite code");
                    return Vec::new();
                }
                self.set_pending(Pending::P2pAnswer);
                let name = {
                    let typed = self.lobby.join_name.trim();
                    if typed.is_empty() {
                        self.profile_name.clone()
                    } else {
                        typed.to_owned()
                    }
                };
                vec![UiEffect::P2p(P2pOp::GenerateAnswer { invite, name })]
            }
            "btn.p2p.copy_answer" => {
                let text = self.lobby.answer_out.clone().unwrap_or_default();
                self.copy_effect(ids::TOAST_P2P_ANSWER_COPIED, "Answer copied", text)
            }
            "btn.p2p.cancel" => {
                let mut out = vec![UiEffect::P2p(P2pOp::Abort)];
                self.lobby.answer_out = None;
                out.extend(self.go_title());
                out
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn submit_create(&mut self, transport: RoomTransport) -> Vec<UiEffect> {
        let name = self.lobby.create_name.trim().to_owned();
        if name.is_empty() {
            self.reject(ids::ERR_CREATE_EMPTY_NAME, "Enter a display name");
            return Vec::new();
        }
        self.errs.remove(&ids::ERR_CREATE_SERVER_FAILED.id());
        let rules = self.window_rules();
        vec![self.create_room(name, rules.match_mode(), transport, rules)]
    }

    /// Every room made elsewhere than in this page starts here and brings its own rules.
    pub(super) fn create_room(
        &mut self,
        name: String,
        mode: sim::MatchMode,
        transport: RoomTransport,
        rules: RoomRules,
    ) -> UiEffect {
        self.lobby.creating = Some(Creation { transport, rules });
        self.set_pending(Pending::Create);
        UiEffect::CreateRoom {
            name,
            mode,
            transport,
        }
    }

    /// What `Create Room` shows and sends.
    fn window_rules(&self) -> RoomRules {
        let chosen = RoomRules::Mode(self.lobby.create_mode);
        self.lobby.retry.clone().unwrap_or(chosen)
    }

    pub(super) fn create_failed(&mut self) -> Vec<UiEffect> {
        self.pending = None;
        let failed = self.lobby.creating.take();
        if self.lobby.create_name.is_empty() {
            self.lobby.create_name = self.profile_name.clone();
        }
        // `New Room` after a match never went through this window: show what is still to be sent.
        if !self.modals.contains(&Modal::LobbyCreate) {
            self.lobby.retry = failed.map(|c| c.rules);
        }
        self.open(Modal::LobbyCreate);
        self.reject(
            ids::ERR_CREATE_SERVER_FAILED,
            if self.offers_p2p_host {
                "Could not reach the relay. Retry, or host a serverless P2P room"
            } else {
                "Could not reach the relay. Retry"
            },
        );
        Vec::new()
    }

    pub(super) fn join_failed(&mut self, code: proto::ErrorCode) -> Vec<UiEffect> {
        use proto::ErrorCode as E;
        // The watcher already owns the result and recording. A refusal on
        // either connection must not dismiss them, even under an export dialog.
        if self.party.watching.is_some()
            && self.modals.contains(&Modal::PostMatch)
            && !self.hud.continuing
        {
            return Vec::new();
        }
        if code == E::VersionMismatch {
            self.room_refused_for_version();
        }
        if let Some(room) = self.party.watching.clone() {
            let ended = self.party.state.as_ref().and_then(|p| p.game.as_ref()) != Some(&room);
            let msg = match code {
                E::RoomFull => "8 friends are watching already. You join the next match.",
                E::RateLimited => "Couldn't join. Try again.",
                E::VersionMismatch => super::OUTDATED,
                E::InProgress => "That match is over",
                E::RoomNotFound | E::CannotWatch if ended => "That match is over",
                E::CannotWatch if self.almost_over() => "Almost over · you join the next one",
                E::CannotWatch if self.too_late_to_watch() => "You join the next one",
                E::CannotWatch if self.party.conn == crate::PartyConnStatus::Connected => {
                    "You can't watch this match"
                }
                _ => "Connection lost",
            };
            let out = self.go_title();
            // The Lab's own line says it, and stays.
            if code != E::VersionMismatch {
                self.toast(ids::TOAST_PARTY_NOTICE, msg);
            }
            return out;
        }
        let was_joining = matches!(self.pending(), Some(Pending::Join));
        let was_starting = matches!(self.pending(), Some(Pending::Start));
        self.pending = None;
        if was_joining || self.modals.last() == Some(&Modal::LobbyJoin) {
            self.clear_errs("err.join.");
            let (err, msg) = match code {
                E::RoomFull => (ids::ERR_JOIN_ROOM_FULL, "That room is full"),
                E::InProgress => (ids::ERR_JOIN_IN_PROGRESS, "That match already started"),
                E::VersionMismatch => (ids::ERR_JOIN_NOT_FOUND, super::OUTDATED),
                _ => (ids::ERR_JOIN_NOT_FOUND, "No room with that code"),
            };
            self.open(Modal::LobbyJoin);
            self.reject(err, msg);
        } else if self.room.is_some()
            && matches!(
                code,
                E::BadToken
                    | E::RoomNotFound
                    | E::RoomFull
                    | E::InProgress
                    | E::TooLarge
                    | E::RateLimited
                    | E::VersionMismatch
            )
        {
            // The room is lost to us (kicked: our token holds no seat; the P2P host left; the
            // room closed or the relay stayed unreachable): back to the title, saying so.
            let is_p2p_guest = self
                .room
                .as_ref()
                .is_some_and(|r| r.kind == RoomKind::P2pGuest);
            if code == E::InProgress && self.room.as_ref().is_some_and(|r| r.lobby.started) {
                let out = self.go_title();
                self.late_return_notice();
                return out;
            }
            let msg = if code == E::InProgress {
                "The match started while you were away"
            } else if code == E::BadToken {
                "You were removed from the room"
            } else if code == E::RateLimited && is_p2p_guest {
                "Your connection could not keep up with the match"
            } else if code == E::RateLimited {
                "Your connection could not keep up. Reload the page to rejoin the match"
            } else if is_p2p_guest {
                "The P2P host left the room"
            } else {
                "Lost the room: it closed or the relay is unreachable"
            };
            let out = self.go_title();
            // The Lab's own line says that the page is out of date.
            if code != E::VersionMismatch {
                self.toast(ids::TOAST_LOBBY_HOST_LEFT, msg);
            }
            return out;
        } else if self.room.is_some() || was_starting {
            let msg = match code {
                E::NotAdmin => "Only the host can do that",
                E::CannotStart => {
                    "The room could not start the match: check that everyone is Ready, the map has loaded, and it fits every player"
                }
                E::MapTooSmall => {
                    "This map does not have a spawn point for every player: remove seats or choose a bigger map"
                }
                _ => "The room refused that request",
            };
            self.reject(ids::ERR_LOBBY_CANNOT_START, msg);
        }
        Vec::new()
    }

    pub(super) fn p2p_event(&mut self, ev: P2pEvent) -> Vec<UiEffect> {
        self.pending = None;
        let hosts = (self.room.as_ref()).is_some_and(|r| r.kind == RoomKind::P2pHost);
        match ev {
            P2pEvent::Invite(s) => self.lobby.invite_out = Some(s),
            P2pEvent::Answer(s) => self.lobby.answer_out = Some(s),
            P2pEvent::Failed(e) => {
                let (err, msg) = match e {
                    P2pError::InvalidInvite => (
                        ids::ERR_P2P_INVALID_INVITE,
                        "That invite code is malformed or expired",
                    ),
                    P2pError::InvalidAnswer => (
                        ids::ERR_P2P_INVALID_ANSWER,
                        "That answer code is malformed or expired",
                    ),
                    P2pError::IceFailed => (
                        ids::ERR_P2P_ICE_FAILED,
                        "Could not connect (NAT/ICE timeout). Try again",
                    ),
                    P2pError::OtherVersion if hosts => {
                        (ids::ERR_P2P_ICE_FAILED, super::GUEST_OTHER_VERSION)
                    }
                    P2pError::OtherVersion => (ids::ERR_P2P_ICE_FAILED, super::OTHER_VERSION),
                };
                if !matches!(self.modals.last(), Some(Modal::P2pHost | Modal::P2pJoin)) {
                    // Keep the error visible: reopen the helper that owns it.
                    if hosts {
                        self.open(Modal::P2pHost);
                    } else {
                        self.open(Modal::P2pJoin);
                    }
                }
                self.reject(err, msg);
            }
        }
        Vec::new()
    }

    pub(super) fn room_joined(&mut self, lobby: LobbyState, seat: Option<SeatId>) -> Vec<UiEffect> {
        let pending = self.pending();
        self.pending = None;
        let creation = self.lobby.creating.take();
        let made_here = creation.is_some();
        let rules = (creation.as_ref())
            .filter(|_| pending == Some(Pending::Create))
            .map(|c| c.rules.clone());
        let kind = match (pending, creation.map(|c| c.transport)) {
            (Some(Pending::QuickDuel | Pending::CraftDuel), _) => RoomKind::Local,
            (_, Some(RoomTransport::P2pHost)) => RoomKind::P2pHost,
            (_, Some(RoomTransport::Local)) => RoomKind::Local,
            (_, Some(RoomTransport::Relay)) => RoomKind::Relay,
            (Some(Pending::P2pAnswer), _) => RoomKind::P2pGuest,
            _ if self.modals.contains(&Modal::P2pJoin) => RoomKind::P2pGuest,
            _ => RoomKind::Relay,
        };
        if kind == RoomKind::Relay {
            // A server that was still being replaced had refused this page.
            self.outdated = false;
            self.rooms_refused = false;
        }
        let quick = matches!(pending, Some(Pending::QuickDuel | Pending::CraftDuel));
        let mut out = Vec::new();
        let mut booked = Vec::new();
        // Nobody has chosen a book in a room this page has just made. Whatever its seat holds was
        // filled in while the room opened, so the player's own book replaces it.
        if (quick || made_here)
            && !lobby.started
            && let Some(mine) = seat
        {
            out.push(UiEffect::Lobby(LobbyOp::SetSpellbook {
                seat: mine,
                spellbook: self.lab_book().clone(),
            }));
            booked.push(mine);
        }
        // A new room starts with empty seat books, and the client's fill_spellbooks would
        // assign a seat-index preset. Equip our Codex book on every empty Human seat we own
        // instead; never overwrite bot seats, another player's seat, or a book already chosen
        // in the lobby (e.g. on RoomJoined after a reload/rejoin).
        if !lobby.started
            && let Some(primary) = seat
        {
            let owner = lobby
                .seats
                .get(usize::from(primary.0))
                .and_then(|s| s.owner);
            let book = self.lab_book().clone();
            for (i, s) in lobby.seats.iter().enumerate() {
                let id = SeatId(i as u8); // < MAX_SEATS
                if s.kind != SeatKind::Human || s.spellbook.is_some() || booked.contains(&id) {
                    continue;
                }
                let ours = id == primary || (owner.is_some() && s.owner == owner);
                if ours {
                    out.push(UiEffect::Lobby(LobbyOp::SetSpellbook {
                        seat: id,
                        spellbook: book.clone(),
                    }));
                    booked.push(id);
                }
            }
        }
        if quick && lobby.seats.len() < 2 {
            out.push(UiEffect::Lobby(LobbyOp::AddBot(BotKind::Easy)));
        }
        let mut map_name = self.arena_name(lobby.level).unwrap_or_else(|| {
            if lobby.level.is_some() {
                "Custom Map".into()
            } else {
                "—".into()
            }
        });
        // The room after a match plays by the same rules on the same map. A map this player does
        // not have stays behind, with the gravity and wind that belong to it.
        if kind == RoomKind::Relay
            && let Some(RoomRules::Again(cfg, level)) = &rules
            && seat == Some(lobby.admin)
            && !lobby.started
        {
            let mut cfg = (**cfg).clone();
            match level.and_then(|l| Some((l, self.arena_name(Some(l))?))) {
                Some((level, name)) => {
                    map_name = name;
                    out.push(UiEffect::Lobby(LobbyOp::SetLevel(level)));
                }
                None => {
                    cfg.gravity = lobby.config.gravity;
                    cfg.wind = lobby.config.wind;
                }
            }
            cfg.sudden_death.calamity =
                proto::fallback_calamity(cfg.sudden_death.calamity, self.storm_offered);
            out.push(UiEffect::Lobby(LobbyOp::SetConfig(cfg)));
        } else if seat == Some(lobby.admin)
            && !lobby.started
            && matches!(kind, RoomKind::Local | RoomKind::Relay | RoomKind::P2pHost)
        {
            let mut cfg = lobby.config.clone();
            let created = rules.filter(|_| kind != RoomKind::Local);
            if kind == RoomKind::Relay
                && let Some(rules) = &created
            {
                cfg.mode = rules.match_mode();
            }
            let mut changed = false;
            let calamity = proto::fallback_calamity(cfg.sudden_death.calamity, self.storm_offered);
            if cfg.sudden_death.calamity != calamity {
                cfg.sudden_death.calamity = calamity;
                changed = true;
            }
            // `CreateRoom` carries the mode alone. The room needs the rules of this one, too.
            if let Some(mode) = created.and_then(|r| r.live_mode()) {
                let before = cfg.live_rules;
                mode.set(&mut cfg);
                changed |= cfg.live_rules != before;
            }
            if let Some(slot) = self.preferred_map
                && let Some(doc) = self.maps.get(slot).cloned()
            {
                let hash = sim::BlobHash::of(&doc.to_bytes());
                map_name = format!("Custom {}: {}", slot + 1, doc.name);
                out.push(UiEffect::Lobby(LobbyOp::SetLevel(hash)));
                let grav = doc.gravity_preset();
                let wind = doc.wind_preset();
                if cfg.gravity != grav || cfg.wind != wind {
                    cfg.gravity = grav;
                    cfg.wind = wind;
                    changed = true;
                }
            }
            if changed {
                out.push(UiEffect::Lobby(LobbyOp::SetConfig(cfg)));
            }
        }
        let map_due_ms = if seat == Some(lobby.admin) && lobby.level.is_none() {
            MAP_DUE_MS
        } else {
            0
        };
        let seat_keys: Vec<u64> = (0..lobby.seats.len() as u64).collect();
        let next_seat_key = seat_keys.len() as u64;
        self.room = Some(RoomState {
            lobby,
            seat,
            kind,
            net: None,
            map_name,
            quick,
            rules_open: false,
            bot_cycle: 0,
            map_due_ms,
            claim_tokens: Vec::new(),
            seat_keys,
            next_seat_key,
            back_in: None,
        });
        self.modals.clear();
        self.clear_errs("err.");
        self.screen = Screen::LobbyRoom;
        if kind == RoomKind::P2pHost {
            self.lobby.invite_out = None;
            self.lobby.answer_in.clear();
            self.open(Modal::P2pHost);
        }
        out.extend(self.maybe_started());
        out
    }

    pub(super) fn lobby_changed(&mut self, lobby: LobbyState) -> Vec<UiEffect> {
        let Some(room) = &mut self.room else {
            return Vec::new();
        };
        let prev_humans = room
            .lobby
            .seats
            .iter()
            .filter(|s| s.kind == SeatKind::Human)
            .count();
        let new_humans = lobby
            .seats
            .iter()
            .filter(|s| s.kind == SeatKind::Human)
            .count();
        let guest_joined = room.kind == RoomKind::P2pHost && new_humans > prev_humans;
        let joined_name = if guest_joined {
            lobby
                .seats
                .iter()
                .rev()
                .find(|s| s.kind == SeatKind::Human)
                .map(|s| s.name.clone())
        } else {
            None
        };
        // Follow our seat by its owner: a kick or a leave earlier in the list shifts indices
        // (relay rooms). On a new connection we are told where it is.
        let back_in = room.back_in.take();
        let me = back_in
            .and_then(|s| lobby.seats.get(usize::from(s.0)))
            .or(room.my_seat())
            .and_then(|s| s.owner);
        if let Some(i) = me.and_then(|me| {
            lobby
                .seats
                .iter()
                .position(|s| s.owner == Some(me) && s.kind == SeatKind::Human)
        }) {
            room.seat = Some(SeatId(i as u8)); // < MAX_SEATS
        }
        if lobby.level.is_some() {
            room.map_due_ms = 0;
        }
        room.seat_keys = reconcile_seat_keys(
            &room.lobby.seats,
            &room.seat_keys,
            &lobby.seats,
            &mut room.next_seat_key,
        );
        // The level can change under us (a relay room picks it after we joined; the host
        // changes it). Always clear a stale title, even across admin migration.
        if lobby.level != room.lobby.level {
            let level = lobby.level;
            room.lobby = lobby;
            match self.arena_name(level) {
                Some(n) => self.set_map_name(n),
                None if level.is_none() => self.set_map_name("—".into()),
                None => self.set_map_name("Custom Map".into()),
            }
            return self.lobby_changed_tail(guest_joined, joined_name);
        }
        room.lobby = lobby;
        self.lobby_changed_tail(guest_joined, joined_name)
    }

    fn set_map_name(&mut self, name: String) {
        if let Some(r) = &mut self.room {
            r.map_name = name;
        }
    }

    /// The locally known starter arena or saved custom map with this hash.
    fn arena_name(&self, level: Option<sim::BlobHash>) -> Option<String> {
        let level = level?;
        if let Some((n, _)) = self.starter_arena(level) {
            return Some(n.clone());
        }
        if let Some((i, m)) = self
            .maps
            .iter()
            .enumerate()
            .find(|(_, d)| sim::BlobHash::of(&d.to_bytes()) == level)
        {
            return Some(format!("Custom {}: {}", i + 1, m.name));
        }
        None
    }

    /// Remote titles belong only to the current selection. The client
    /// sends a fresh title after validation on each actual map change.
    pub(super) fn level_name_received(&mut self, hash: sim::BlobHash, name: String) {
        if self
            .room
            .as_ref()
            .is_some_and(|r| r.lobby.level == Some(hash))
        {
            self.set_map_name(self.arena_name(Some(hash)).unwrap_or(name));
        }
    }

    fn lobby_changed_tail(
        &mut self,
        guest_joined: bool,
        joined_name: Option<String>,
    ) -> Vec<UiEffect> {
        let accepted_p2p = matches!(self.pending(), Some(Pending::P2pAccept));
        if accepted_p2p || guest_joined {
            if accepted_p2p {
                self.pending = None;
            }
            self.lobby.answer_in.clear();
            self.lobby.invite_out = None;
        }
        if guest_joined {
            if self.modals.contains(&Modal::P2pHost) {
                self.close(Modal::P2pHost);
                self.clear_errs("err.p2p.");
            }
            let msg = match joined_name.as_deref().map(str::trim) {
                Some(name) if !name.is_empty() => format!("{name} connected!"),
                _ => "Guest connected!".to_owned(),
            };
            self.toast(ids::TOAST_P2P_GUEST_CONNECTED, &msg);
        }
        self.maybe_started()
    }

    fn maybe_started(&mut self) -> Vec<UiEffect> {
        let started = self.room.as_ref().is_some_and(|r| r.lobby.started);
        if started && !matches!(self.screen, Screen::Match { .. }) {
            if self.pending() == Some(Pending::Start) {
                self.pending = None;
            }
            self.modals.clear();
            self.errs.clear();
            self.screen = Screen::Match { sandbox: false };
            self.hud.begin(false);
        }
        Vec::new()
    }

    /// Why the room would refuse to start. Ordinary preparation is shown on the seats and the Ready
    /// toggle, outside the error channel; but nobody sees from a seat that its player is away.
    fn start_error(&self, r: &RoomState) -> Option<String> {
        let seats = &r.lobby.seats;
        if let Some(msg) = self.capacity_error(r) {
            return Some(msg);
        }
        if let Some(s) = seats.iter().find(|s| s.level_ack == LevelAck::Bad) {
            return Some(format!("{} cannot load this map", s.name));
        }
        if let Some(s) = seats
            .iter()
            .find(|s| !s.ready && s.kind == SeatKind::Bot(BotKind::LlmHarness) && s.owner.is_none())
        {
            return Some(format!("{} is not ready (unclaimed)", s.name));
        }
        if r.lobby.level.is_none() && r.map_due_ms == 0 {
            return Some("Choose a map".into());
        }
        waiting_for(&r.lobby)
    }

    /// "This map fits up to N players", with a starter map that fits them all, when the lobby
    /// has more seats than the chosen map has spawns ([`sim::MatchMode::fits_map`], the rule the
    /// match build applies).
    fn capacity_error(&self, r: &RoomState) -> Option<String> {
        let doc = self.level_doc_by_hash(r.lobby.level?)?;
        let mode = r.lobby.config.mode;
        let n = u8::try_from(r.lobby.seats.len()).unwrap_or(u8::MAX);
        if mode.fits_map(n, doc.spawns.len()) {
            return None;
        }
        let map = self
            .cat
            .arenas
            .iter()
            .find(|(_, d)| mode.fits_map(n, d.spawns.len()))
            .map_or("a map with more starts", |(name, _)| name.as_str());
        // Capacity is not monotonic in Squad. Two seats need four
        // spawns, even on a three-spawn map. Removing a player won't help.
        let spawns = doc.spawns.len();
        let each = mode.artificers_per_seat(n);
        if each > 1 {
            let needed = usize::from(n) * usize::from(each);
            return Some(format!(
                "Squad needs {needed} spawn points. This map has {spawns}. Try {map}."
            ));
        }
        let extra = usize::from(n) - spawns;
        Some(format!(
            "This map fits up to {spawns} players. Remove {extra} seat{} or try {map}.",
            if extra == 1 { "" } else { "s" }
        ))
    }

    /// The actual local seat's spellbook, including the implicit starter.
    pub fn lobby_book(&self) -> Option<&sim::Spellbook> {
        let seat = self.room.as_ref()?.my_seat()?;
        Some(
            seat.spellbook
                .as_ref()
                .unwrap_or(&self.cat.tables.default_spellbook),
        )
    }

    /// A renamed or decorated starter still plays the same. A custom
    /// book named "Ignis" must never get tips for spells it doesn't have.
    pub fn lobby_openers(&self) -> Option<[OpeningMove; 3]> {
        let book = self.lobby_book()?;
        let room = &self.room.as_ref()?.lobby;
        let arena = room
            .level
            .and_then(|hash| self.starter_arena(hash))
            .filter(|(title, doc)| {
                let simple = room.seats.len() <= 2 && room.config.mode == sim::MatchMode::Duel;
                let quick_default =
                    title == "The Drowned Apothecary" && room.config.wind == sim::WindPreset::Gusty;
                simple
                    && doc.gravity_preset() == room.config.gravity
                    && (doc.wind_preset() == room.config.wind || quick_default)
            })
            .map(|(title, _)| title.as_str());
        self.cat
            .presets
            .iter()
            .find(|p| p.spells[..4] == book.spells[..4])
            .and_then(|p| {
                let moves = first_moves(&p.name, arena, room.config.mode)?;
                // The attack can be one of the later shortcuts, which the player may have changed.
                let same = |m: &OpeningMove| {
                    let spell = |b: &sim::Spellbook| b.slot(m.slot).map(|(s, _)| s.0.clone());
                    spell(p) == spell(book)
                };
                if moves.iter().all(same) {
                    Some(moves)
                } else {
                    first_moves(&p.name, None, room.config.mode)
                }
            })
    }

    pub(super) fn lobby_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let Some(r) = &self.room else {
            return Vec::new();
        };
        let s = id.as_str();
        let seat_of = |prefix: &str| {
            s.strip_prefix(prefix)
                .and_then(|i| i.parse::<u8>().ok())
                .map(SeatId)
        };
        if let Some(seat) = seat_of("btn.lobby.team.") {
            let team = r
                .lobby
                .seats
                .get(usize::from(seat.0))
                .map_or(0, |x| x.team.0);
            return vec![UiEffect::Lobby(LobbyOp::SetTeam {
                seat,
                team: TeamId((team + 1) % proto::MAX_SEATS),
            })];
        }
        if let Some(seat) = seat_of("btn.lobby.kick.") {
            return vec![UiEffect::Lobby(LobbyOp::Kick(seat))];
        }
        if let Some(seat) = seat_of("btn.lobby.copy_llm_token.") {
            let Some(token) = r.claim_token(seat).map(str::to_owned) else {
                return Vec::new();
            };
            return self.copy_effect(ids::TOAST_LOBBY_COPIED, "Claim token copied", token);
        }
        let my_ready = r.my_seat().is_some_and(|s| s.ready);
        match s {
            "btn.lobby.copy_link" => match r.kind {
                RoomKind::P2pHost => {
                    self.lobby.invite_out = None;
                    self.open(Modal::P2pHost);
                    Vec::new()
                }
                _ => {
                    let url = format!("?room={}", r.lobby.room.0);
                    self.copy_effect(ids::TOAST_LOBBY_COPIED, "Room link copied", url)
                }
            },
            "btn.lobby.add_bot" => {
                let local = r.kind == RoomKind::Local;
                let live = r.lobby.config.mode == sim::MatchMode::Live;
                let op = add_seat_op(local, live, r.bot_cycle);
                if let Some(r) = &mut self.room {
                    r.bot_cycle = r.bot_cycle.wrapping_add(1);
                }
                vec![UiEffect::Lobby(op)]
            }
            "btn.lobby.open_craft" | "btn.lobby.open_wardrobe" => {
                let mut out = Vec::new();
                if my_ready {
                    out.push(UiEffect::Lobby(LobbyOp::SetReady(false)));
                }
                out.extend(if s == "btn.lobby.open_craft" {
                    self.open_forge(Screen::LobbyRoom)
                } else {
                    self.open_wardrobe(Screen::LobbyRoom)
                });
                out
            }
            "btn.lobby.toggle_rules" => {
                if let Some(r) = &mut self.room {
                    r.rules_open = !r.rules_open;
                }
                Vec::new()
            }
            "btn.lobby.toggle_ready" => vec![UiEffect::Lobby(LobbyOp::SetReady(!my_ready))],
            "btn.lobby.start_match" => {
                self.set_pending(Pending::Start);
                vec![UiEffect::Lobby(LobbyOp::Start)]
            }
            "btn.lobby.leave" => self.go_title(),
            _ => Vec::new(),
        }
    }

    pub(super) fn view_lobby(&self, v: &mut View) {
        let Some(r) = &self.room else {
            // A lobby screen without a room is a bug; keep a way out.
            v.put(ids::BTN_LOBBY_LEAVE, UiNode::new(Role::Button, "Leave"));
            return;
        };
        let admin = r.is_admin();
        let code = match r.kind {
            RoomKind::P2pHost => "P2P HOST".to_owned(),
            RoomKind::P2pGuest => "P2P GUEST".to_owned(),
            RoomKind::Local => "LOCAL".to_owned(),
            RoomKind::Relay => r.lobby.room.0.clone(),
        };
        v.put(
            ids::BADGE_LOBBY_ROOM_CODE,
            UiNode::new(Role::Readout, "Room")
                .val(code)
                .tip("Share this 6-character code so friends can join your room"),
        );
        if r.kind != RoomKind::P2pGuest {
            v.put(
                ids::BTN_LOBBY_COPY_LINK,
                UiNode::new(
                    Role::Button,
                    if r.kind == RoomKind::P2pHost {
                        "Invite Guest"
                    } else {
                        "Copy Link"
                    },
                )
                .on(matches!(r.kind, RoomKind::Relay | RoomKind::P2pHost)),
            );
        }
        let transport = match (r.net, r.kind) {
            (Some(TransportState::Reconnecting), _) => "Reconnecting...".to_owned(),
            (Some(TransportState::Relay { rtt_ms }), _) if rtt_ms == u16::MAX => {
                "Fly Relay (WebSocket) —".to_owned()
            }
            (Some(TransportState::Relay { rtt_ms }), _) => {
                format!("Fly Relay (WebSocket) {rtt_ms}ms")
            }
            (Some(TransportState::P2p { rtt_ms }), _) if rtt_ms == u16::MAX => {
                "P2P Fallback (WebRTC) —".to_owned()
            }
            (Some(TransportState::P2p { rtt_ms }), _) => {
                format!("P2P Fallback (WebRTC) {rtt_ms}ms")
            }
            (Some(TransportState::Local), _) | (None, RoomKind::Local) => {
                "Local Simulation".to_owned()
            }
            (None, RoomKind::Relay) => "Fly Relay (WebSocket) —".to_owned(),
            (None, _) => "P2P Fallback (WebRTC) —".to_owned(),
        };
        v.put(
            ids::BADGE_LOBBY_TRANSPORT,
            UiNode::new(Role::Badge, "Transport").val(transport),
        );
        let seats = &r.lobby.seats;
        v.put(
            ids::LIST_LOBBY_PLAYERS,
            UiNode::new(Role::List, "Players").val(format!("{}/{}", seats.len(), proto::MAX_SEATS)),
        );
        let books = self.book_options();
        for (i, s) in seats.iter().enumerate() {
            let mine = r.seat.is_some_and(|m| usize::from(m.0) == i);
            let kind = match s.kind {
                SeatKind::Human => "",
                SeatKind::Bot(BotKind::Easy | BotKind::Tactical)
                    if agent::league_bots_enabled() && s.name.starts_with("League #") =>
                {
                    ""
                }
                SeatKind::Bot(BotKind::Easy) => " (Easy Bot)",
                SeatKind::Bot(BotKind::Tactical) => " (Tactical Bot)",
                SeatKind::Bot(BotKind::LlmHarness) => " (LLM Harness Slot)",
            };
            let base = if kind.is_empty() || s.name.contains(kind.trim().trim_matches(['(', ')'])) {
                s.name.clone()
            } else {
                format!("{}{kind}", s.name)
            };
            let label = if mine && s.kind == SeatKind::Human {
                format!("{base} (You)")
            } else {
                base
            };
            let row_target = format!("seat:{}", r.seat_key(i));
            v.fam(
                ids::BTN_LOBBY_TEAM,
                i,
                UiNode::new(Role::Button, label)
                    .on(admin)
                    .val(format!("Team {}", s.team.0 + 1))
                    .target(row_target.as_str()),
            );
            let effective = s
                .spellbook
                .as_ref()
                .unwrap_or(&self.cat.tables.default_spellbook);
            // Of two equal books, the player's own seat names the one that is equipped.
            let equipped = books
                .get(self.forge.equipped())
                .filter(|(_, b)| mine && b == effective);
            let book_label = equipped
                .or_else(|| books.iter().find(|(_, b)| b == effective))
                .map_or_else(|| effective.name.clone(), |(o, _)| o.clone());
            v.fam(
                ids::SELECT_LOBBY_SPELLBOOK,
                i,
                UiNode::new(Role::Select, "Spellbook")
                    .on(r.may_equip(SeatId(i as u8)))
                    .val(book_label)
                    .target(row_target.as_str()),
            );
            let away = s.kind == SeatKind::Human && s.owner.is_none();
            let status = match s.ready {
                _ if away => "Away",
                true => "Ready",
                false => "Preparing",
            };
            v.fam(
                ids::BADGE_LOBBY_READY,
                i,
                UiNode::new(Role::Badge, status)
                    .sel(s.ready && !away)
                    .val(status),
            );
            if admin && !mine {
                v.fam(
                    ids::BTN_LOBBY_KICK,
                    i,
                    UiNode::new(Role::Button, "Kick").target(row_target.as_str()),
                );
            }
            if admin && let Some(token) = r.claim_token(SeatId(i as u8)) {
                // TUNE(neon): copy.
                v.fam(
                    ids::READOUT_LOBBY_LLM_TOKEN,
                    i,
                    UiNode::new(Role::Readout, "Token").val(token),
                );
                v.fam(
                    ids::BTN_LOBBY_COPY_LLM_TOKEN,
                    i,
                    UiNode::new(Role::Button, "Copy Token").target(row_target.as_str()),
                );
            }
        }
        // The host reads it beside Start Match, unless something else stands there.
        let told = admin
            && !self.errs.contains_key(&ids::ERR_LOBBY_CANNOT_START.id())
            && self.start_error(r) == waiting_for(&r.lobby);
        if let Some(who) = away_names(&r.lobby).filter(|_| !told) {
            let host_away = seats
                .get(usize::from(r.lobby.admin.0))
                .is_some_and(|s| s.kind == SeatKind::Human && s.owner.is_none());
            let mut badge = UiNode::new(Role::Badge, who);
            if host_away && !admin {
                badge = badge.tip(
                    "Only the host can start. If they stay away for two minutes, somebody else becomes host until they return.",
                );
            }
            v.put(ids::BADGE_LOBBY_PEER_DROPPED, badge);
        }
        if admin {
            let label = match add_seat_op(
                r.kind == RoomKind::Local,
                r.lobby.config.mode == sim::MatchMode::Live,
                r.bot_cycle,
            ) {
                LobbyOp::AddBot(BotKind::LlmHarness) if agent::league_bots_enabled() => {
                    "Add Harness"
                }
                LobbyOp::AddBot(BotKind::Easy | BotKind::Tactical)
                    if agent::league_bots_enabled() =>
                {
                    "Add League Bot"
                }
                _ if r.kind != RoomKind::Local => "Add Bot",
                LobbyOp::AddBot(BotKind::Easy) => "Add Easy Bot",
                LobbyOp::AddBot(BotKind::Tactical) => "Add Tactical Bot",
                _ => "Add Local Player",
            };
            v.put(
                ids::BTN_LOBBY_ADD_BOT,
                UiNode::new(Role::Button, label).on(seats.len() < usize::from(proto::MAX_SEATS)),
            );
        }
        let compact = self.layout == crate::LayoutMode::CompactTouch;
        let harness = seats
            .iter()
            .any(|s| s.kind == SeatKind::Bot(BotKind::LlmHarness));
        if !harness
            && seats.len() <= if compact { 2 } else { 4 }
            && let Some(book) = self.lobby_book()
        {
            let label = if let Some(actions) = self.lobby_openers() {
                actions
                    .iter()
                    .map(|a| format!("{} {} · {}", a.slot + 1, a.role, a.tip))
                    .collect::<Vec<_>>()
                    .join(" / ")
            } else {
                "Your shortcuts".to_owned()
            };
            v.put(
                ids::READOUT_LOBBY_OPENING,
                UiNode::new(Role::Readout, label).val(book.name.clone()),
            );
        }
        if !r.rules_open && !harness && r.lobby.level.is_some() {
            v.put(
                ids::PANEL_LOBBY_ARENA,
                UiNode::new(Role::Panel, "Terrain and spawn points").val(r.map_name.clone()),
            );
        }
        let c = &r.lobby.config;
        let pos_t = TURN_TICKS
            .iter()
            .position(|t| *t == c.action_limit())
            .unwrap_or(1);
        let pos_r = RETREAT_TICKS
            .iter()
            .position(|t| *t == c.phase_ticks.retreat)
            .unwrap_or(1);
        let calamity = proto::fallback_calamity(c.sudden_death.calamity, self.storm_offered);
        let pos_sr = SD_ROUND_N
            .iter()
            .position(|t| *t == c.sudden_death.start_round)
            .unwrap_or(1);
        v.put(
            ids::SELECT_LOBBY_MAP,
            UiNode::new(Role::Select, "Map")
                .on(admin)
                .val(r.map_name.clone()),
        );
        // A pending guest upload has no trusted document id yet.
        if (r.lobby.level.is_some() || !admin)
            && seats
                .iter()
                .any(|s| s.owner.is_some() && s.level_ack == LevelAck::Pending)
        {
            v.put(
                ids::BADGE_LOBBY_MAP_SYNCING,
                UiNode::new(
                    Role::Badge,
                    if compact {
                        "Map sync…"
                    } else {
                        "Map syncing to peers…"
                    },
                )
                .tip("Waiting for everyone to load this map."),
            );
        }
        if harness {
            v.put(
                ids::SELECT_LOBBY_LLM_THINK,
                UiNode::new(Role::Select, "LLM Think Time")
                    .on(admin)
                    .val(llm_think_label(r.lobby.llm_think_s)),
            );
        }
        let live = c.mode == sim::MatchMode::Live;
        let style = LiveMode::of(c).map_or(PLAY_STYLES[0], LiveMode::name);
        v.put(
            ids::SELECT_LOBBY_PLAY_STYLE,
            UiNode::new(Role::Select, "Play Style")
                .on(admin)
                .val(style)
                .tip(note("select.lobby.play_style", style).unwrap_or_default()),
        );
        v.put(
            ids::BTN_LOBBY_TOGGLE_RULES,
            UiNode::new(Role::Toggle, "Match Rules")
                .sel(r.rules_open)
                .val(rules_summary(c, self.storm_offered)),
        );
        if r.rules_open {
            // Turn and retreat timers and the Sudden Death round mean nothing in real time.
            if !live {
                v.put(
                    ids::SELECT_LOBBY_TURN_TIMER,
                    UiNode::new(Role::Select, "Turn Timer")
                        .on(admin)
                        .val(opt(TURN_TIMERS, pos_t as u8)),
                );
                v.put(
                    ids::SELECT_LOBBY_RETREAT_TIMER,
                    UiNode::new(Role::Select, "Retreat Timer")
                        .on(admin)
                        .val(opt(RETREAT_TIMERS, pos_r as u8)),
                );
            }
            let sd_val = sudden_death_label(calamity, self.storm_offered);
            let (sd_summary, sd_chip) = match calamity {
                Some(Calamity::LavaTide) => (
                    if live {
                        "Lava rises after 90 / 120 / 150 seconds on Small / Medium / Large maps. At the ceiling everyone burns twice a second, even through a shield. Last team alive wins."
                    } else {
                        "Rising Lava Tide floods the arena from below after the chosen round. At the ceiling everyone burns twice a second. Collapse and Meltdown are Coming Soon."
                    },
                    "Rising Lava Tide · Active".to_owned(),
                ),
                Some(Calamity::AlchemicalStorm) => (
                    if live {
                        "Dodge acid rain, oil with lightning and ember meteors. After two passes the sky picks the highest, even under cover."
                    } else {
                        "A round each of acid, oil with lightning and ember meteors. After two passes the sky picks the highest, even under cover. Unlimited turns become 30s."
                    },
                    "Alchemical Storm · Active".to_owned(),
                ),
                None => ("Sudden Death is disabled for this match.", "Off".to_owned()),
                Some(_) => (
                    if self.storm_offered {
                        "Coming Soon — not yet active in matches. Choose Rising Lava Tide or Alchemical Storm."
                    } else {
                        "Coming Soon — not yet active in matches. Choose Rising Lava Tide."
                    },
                    format!("{sd_val} (Coming Soon)"),
                ),
            };
            v.put(
                ids::SELECT_LOBBY_SUDDEN_DEATH,
                UiNode::new(Role::Select, "Sudden Death")
                    .on(admin)
                    .val(sd_val)
                    .tip_full(
                        "Sudden Death",
                        sd_summary,
                        [sd_chip],
                        if calamity == Some(Calamity::AlchemicalStorm) {
                            ["Acid"]
                        } else {
                            ["Lava Tide"]
                        },
                    ),
            );
            if !live {
                v.put(
                    ids::SELECT_LOBBY_SD_ROUND,
                    UiNode::new(Role::Select, "Sudden Death Round")
                        .on(admin && calamity.is_some())
                        .val(opt(SD_ROUNDS, pos_sr as u8)),
                );
            }
        }
        v.put(
            ids::BTN_LOBBY_OPEN_CRAFT,
            UiNode::new(Role::Button, "Edit Spellbook"),
        );
        v.put(
            ids::BTN_LOBBY_OPEN_WARDROBE,
            UiNode::new(Role::Button, "Edit Artificer"),
        );
        let book_ok = self.lobby_book().is_none_or(|book| {
            sim::workshop_book(&self.cat.tables, book)
                && sim::validate_spellbook(&self.cat.tables, book).is_ok()
        });
        let ready = r.my_seat().is_some_and(|s| s.ready);
        let mut ready_node = UiNode::new(Role::Toggle, "Ready")
            .on(book_ok && r.seat.is_some())
            .sel(ready)
            .val(if ready { "Ready" } else { "Mark Ready" })
            .tip("Choose your spellbook, then mark Ready. Select again to make changes.");
        if let Some(seat) = r.seat {
            ready_node = ready_node.target(format!("seat:{}", r.seat_key(usize::from(seat.0))));
        }
        v.put(ids::BTN_LOBBY_TOGGLE_READY, ready_node);
        if !book_ok {
            v.error(
                ids::ERR_LOBBY_INVALID_SPELLBOOK,
                "Your spellbook has validation errors: fix it in Spellcraft",
            );
        }
        if admin {
            let reason = self.start_error(r);
            // A map on its way gives no reason, and a rejoined room can be all ready without it.
            let prepared = r.lobby.level.is_some()
                && seats.len() >= 2
                && seats
                    .iter()
                    .all(|s| s.ready && s.owner.is_some() && s.level_ack == LevelAck::Ok);
            v.put(
                ids::BTN_LOBBY_START_MATCH,
                UiNode::new(Role::Button, "Start Match")
                    .on(prepared && reason.is_none() && self.pending.is_none())
                    .tip("Start with at least two artificers once everyone is Ready and the map has loaded."),
            );
            if let Some(reason) = reason
                && !self.errs.contains_key(&ids::ERR_LOBBY_CANNOT_START.id())
            {
                v.error(ids::ERR_LOBBY_CANNOT_START, &reason);
            }
        }
        v.put(ids::BTN_LOBBY_LEAVE, UiNode::new(Role::Button, "Leave"));
    }

    /// The mode `Create Room` offers first.
    pub(super) fn suggest_create_mode(&mut self) {
        if !self.lobby.mode_chosen {
            let online = self
                .party()
                .map_or(0, |p| p.members.iter().filter(|m| m.online).count());
            self.lobby.create_mode = if online >= 3 { 2 } else { 0 };
        }
    }

    pub(super) fn view_lobby_modal(&self, v: &mut View, m: Modal) {
        let f = &self.lobby;
        match m {
            Modal::LobbyCreate => {
                let shown = self.window_rules().mode();
                v.put(
                    ids::INPUT_CREATE_PLAYER_NAME,
                    UiNode::new(Role::TextInput, "Display Name").val(f.create_name.clone()),
                );
                v.put(
                    ids::SELECT_CREATE_VISIBILITY,
                    UiNode::new(Role::Select, "Visibility")
                        .val(VISIBILITY[0])
                        .tip("Friends join with the room's link or code"),
                );
                v.put(
                    ids::SELECT_CREATE_MODE,
                    UiNode::new(Role::Select, "Mode").val(opt(MODES, shown)),
                );
                let mode = MODES[usize::from(shown).min(MODES.len() - 1)];
                v.put(
                    ids::READOUT_CREATE_MODE,
                    UiNode::new(Role::Readout, "About this mode")
                        .val(note("select.create.mode", mode).unwrap_or_default()),
                );
                let busy = self.pending.is_some();
                v.put(
                    ids::BTN_CREATE_CONFIRM,
                    UiNode::new(Role::Button, "Create Room").on(!busy && !self.must_reload()),
                );
                if self.must_reload() {
                    v.put(
                        ids::ERR_CREATE_SERVER_FAILED,
                        super::err_node(super::OUTDATED),
                    );
                } else if self.errs.contains_key(&ids::ERR_CREATE_SERVER_FAILED.id()) {
                    v.put(
                        ids::BTN_CREATE_RETRY,
                        UiNode::new(Role::Button, "Retry").on(!busy),
                    );
                }
                if self.offers_p2p_host {
                    v.put(
                        ids::BTN_CREATE_P2P_HOST,
                        UiNode::new(Role::Button, "Host Serverless P2P").on(!busy),
                    );
                }
                v.put(ids::BTN_CREATE_CANCEL, UiNode::new(Role::Button, "Cancel"));
            }
            Modal::LobbyJoin => {
                v.put(
                    ids::INPUT_JOIN_ROOM_CODE,
                    UiNode::new(Role::TextInput, "Room Code").val(f.join_code.clone()),
                );
                v.put(ids::BTN_JOIN_PASTE_CODE, UiNode::new(Role::Button, "Paste"));
                v.put(
                    ids::INPUT_JOIN_PLAYER_NAME,
                    UiNode::new(Role::TextInput, "Display Name").val(f.join_name.clone()),
                );
                v.put(
                    ids::BTN_JOIN_CONFIRM,
                    UiNode::new(Role::Button, "Join")
                        .on(self.pending.is_none() && !self.must_reload()),
                );
                if self.must_reload() {
                    v.put(ids::ERR_JOIN_NOT_FOUND, super::err_node(super::OUTDATED));
                }
                v.put(
                    ids::BTN_JOIN_P2P_JOIN,
                    UiNode::new(Role::Button, "Join a P2P Host"),
                );
                v.put(ids::BTN_JOIN_CANCEL, UiNode::new(Role::Button, "Cancel"));
            }
            Modal::P2pHost => {
                let full = self
                    .room
                    .as_ref()
                    .is_some_and(|r| r.lobby.seats.len() >= usize::from(proto::MAX_SEATS));
                v.put(
                    ids::BTN_P2P_GENERATE_INVITE,
                    UiNode::new(Role::Button, "Generate Invite")
                        .on(!full && self.pending.is_none()),
                );
                if let Some(inv) = &f.invite_out {
                    v.put(
                        ids::READOUT_P2P_INVITE_LINK,
                        UiNode::new(Role::Readout, "Invite").val(inv.clone()),
                    );
                    v.put(
                        ids::BTN_P2P_COPY_INVITE,
                        UiNode::new(Role::Button, "Copy Invite"),
                    );
                }
                v.put(
                    ids::INPUT_P2P_ANSWER_CODE,
                    UiNode::new(Role::TextInput, "Guest's Answer Code").val(f.answer_in.clone()),
                );
                v.put(
                    ids::BTN_P2P_PASTE_ANSWER,
                    UiNode::new(Role::Button, "Paste"),
                );
                v.put(
                    ids::BTN_P2P_ACCEPT_ANSWER,
                    UiNode::new(Role::Button, "Accept Answer").on(self.pending.is_none()),
                );
                v.put(ids::BTN_P2P_CLOSE, UiNode::new(Role::Button, "Close"));
            }
            Modal::P2pJoin => {
                v.put(
                    ids::INPUT_P2P_INVITE_CODE,
                    UiNode::new(Role::TextInput, "Host's Invite Code").val(f.invite_in.clone()),
                );
                v.put(
                    ids::BTN_P2P_PASTE_INVITE,
                    UiNode::new(Role::Button, "Paste"),
                );
                v.put(
                    ids::BTN_P2P_GENERATE_ANSWER,
                    UiNode::new(Role::Button, "Generate Answer").on(self.pending.is_none()),
                );
                if let Some(ans) = &f.answer_out {
                    v.put(
                        ids::READOUT_P2P_ANSWER_CODE,
                        UiNode::new(Role::Readout, "Answer").val(ans.clone()),
                    );
                    v.put(
                        ids::BTN_P2P_COPY_ANSWER,
                        UiNode::new(Role::Button, "Copy Answer"),
                    );
                }
                let state = if f.answer_out.is_some() {
                    "Waiting for Host..."
                } else {
                    "Paste the host's invite"
                };
                v.put(
                    ids::BADGE_P2P_HANDSHAKE_STATE,
                    UiNode::new(Role::Badge, "Handshake").val(state),
                );
                v.put(ids::BTN_P2P_CANCEL, UiNode::new(Role::Button, "Cancel"));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LiveMode, MAP_DUE_MS, WORDS, extract_room_code_input, normalise_room_code, note,
        sudden_death_calamity, sudden_death_label,
    };
    use crate::model::hud::tests::two_player_lobby;
    use crate::shell::HeadlessShell;
    use crate::{Catalog, TransportState, UiAction, UiEffect, UiModel, ids};
    use proto::{
        BotKind, ConnId, LevelAck, LobbyOp, LobbySeat, LobbyState, RoomCode, SeatId, SeatKind,
    };
    use sim::{Calamity, MatchConfig};
    use std::sync::Arc;

    #[test]
    fn room_codes_normalise() {
        assert_eq!(normalise_room_code(" ab c 234").as_deref(), Some("ABC234"));
        assert_eq!(normalise_room_code("oil234").as_deref(), Some("011234"));
        for bad in ["", "ABC23", "ABC2345", "ABCU23", "AB-234"] {
            assert_eq!(normalise_room_code(bad), None, "{bad}");
        }
        assert_eq!(extract_room_code_input("?room=ABC234"), "ABC234");
        assert_eq!(
            extract_room_code_input("https://example.invalid/?room=xyz789&foo=1"),
            "xyz789"
        );
        assert_eq!(extract_room_code_input("zz zz zz"), "zz zz zz");
    }

    #[test]
    fn clipboard_failure_gives_honest_feedback_for_copy_and_paste() {
        let mut sh = HeadlessShell::stub();
        // Copy failure updates the copy toast honestly.
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_CREATE_ROOM.id()));
        sh.act(UiAction::Click(ids::BTN_CREATE_P2P_HOST.id()));
        sh.act(UiAction::Click(ids::BTN_P2P_GENERATE_INVITE.id()));
        sh.act(UiAction::Click(ids::BTN_P2P_COPY_INVITE.id()));
        let ok_toast = sh.snapshot().nodes[&ids::TOAST_P2P_INVITE_COPIED.id()]
            .label
            .clone();
        assert_eq!(ok_toast, "Invite copied");
        sh.act(UiAction::ClipboardFailed);
        let fail_toast = sh.snapshot().nodes[&ids::TOAST_P2P_INVITE_COPIED.id()]
            .label
            .clone();
        assert!(fail_toast.contains("Copy failed"), "{fail_toast}");

        // Paste failure surfaces the modal's error node honestly.
        sh.clipboard = None;
        sh.act(UiAction::Click(ids::BTN_P2P_PASTE_ANSWER.id()));
        let err = sh
            .snapshot()
            .nodes
            .get(&ids::ERR_P2P_INVALID_ANSWER.id())
            .and_then(|n| n.error_text.clone())
            .expect("paste failure error");
        assert!(err.contains("Paste failed"), "{err}");

        // Paste succeeds when clipboard has text.
        sh.clipboard = Some("arp1-answer-7".into());
        sh.act(UiAction::Click(ids::BTN_P2P_PASTE_ANSWER.id()));
        assert_eq!(
            sh.snapshot().nodes[&ids::INPUT_P2P_ANSWER_CODE.id()]
                .value
                .as_deref(),
            Some("arp1-answer-7")
        );
    }

    #[test]
    fn edit_spellbook_opens_the_equipped_build_and_back_never_replaces_it() {
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            let mut sh = HeadlessShell::stub();
            sh.set_layout(layout);
            sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
            sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
            let seat = ids::SELECT_LOBBY_SPELLBOOK.at(0).unwrap();
            for (label, expected) in [
                ("Volta · ready-made", "Volta"),
                ("Geoclast · ready-made", "Geoclast"),
            ] {
                sh.act(UiAction::Select {
                    id: seat.clone(),
                    option: label.into(),
                });
                assert_eq!(sh.snapshot().nodes[&seat].value.as_deref(), Some(label));
                sh.act(UiAction::Click(ids::BTN_LOBBY_OPEN_CRAFT.id()));
                assert_eq!(sh.model.forge_preview().0.name, expected);
                sh.act(UiAction::Click(ids::TAB_CRAFT_BOOK.at(0).unwrap()));
                sh.act(UiAction::Click(ids::BTN_CRAFT_CANCEL.id()));
                assert_eq!(sh.snapshot().nodes[&seat].value.as_deref(), Some(label));
            }
            sh.act(UiAction::Click(ids::BTN_LOBBY_OPEN_CRAFT.id()));
            sh.act(UiAction::Click(ids::TAB_CRAFT_BOOK.at(1).unwrap()));
            sh.act(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
            assert_eq!(
                sh.snapshot().nodes[&seat].value.as_deref(),
                Some("Volta · ready-made")
            );
        }
    }

    #[test]
    fn hints_follow_recipes_and_leave_room_for_people_and_rules() {
        let mut sh = HeadlessShell::stub();
        sh.set_layout(crate::LayoutMode::CompactTouch);
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        let mut lobby = sh.model.room().unwrap().lobby.clone();
        let mut book = sh.model.catalog().presets[1].clone();
        book.name = "Ignis".into();
        lobby.seats[0].spellbook = Some(book.clone());
        sh.act(UiAction::LobbyChanged(Box::new(lobby.clone())));
        assert_eq!(sh.model.lobby_openers().unwrap()[0].tip, "Bank off a wall");
        book.spells.swap(0, 1);
        lobby.seats[0].spellbook = Some(book);
        sh.act(UiAction::LobbyChanged(Box::new(lobby.clone())));
        assert!(sh.model.lobby_openers().is_none());
        assert!(
            sh.snapshot()
                .nodes
                .contains_key(&ids::PANEL_LOBBY_ARENA.id())
        );
        sh.act(UiAction::Click(ids::BTN_LOBBY_TOGGLE_RULES.id()));
        assert!(
            !sh.snapshot()
                .nodes
                .contains_key(&ids::PANEL_LOBBY_ARENA.id())
        );
        lobby.seats.push(lobby.seats[1].clone());
        sh.act(UiAction::LobbyChanged(Box::new(lobby)));
        assert!(
            !sh.snapshot()
                .nodes
                .contains_key(&ids::READOUT_LOBBY_OPENING.id())
        );
    }

    #[test]
    fn two_squad_seats_need_four_spawns_even_if_the_map_has_three() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        let mut room = sh.model.room.clone().unwrap();
        assert_eq!(room.lobby.seats.len(), 2);
        room.lobby.config.mode = sim::MatchMode::Squad;
        for count in 2..=4 {
            let mut custom = sh.model.catalog().arenas[0].1.clone();
            custom.name = format!("Map {count}");
            custom.spawns.truncate(count);
            room.lobby.level = Some(sim::BlobHash::of(&custom.to_bytes()));
            sh.model.maps.push(custom);
            let reason = sh.model.capacity_error(&room);
            if count < 4 {
                let message = reason.unwrap();
                assert!(message.contains(&format!("needs 4 spawn points. This map has {count}.")));
                assert!(!message.contains("Remove"));
                room.lobby.config.mode = sim::MatchMode::Duel;
                assert!(sh.model.capacity_error(&room).is_none());
                room.lobby.config.mode = sim::MatchMode::Squad;
            } else {
                assert!(reason.is_none());
            }
        }
    }

    #[test]
    fn a_new_room_asks_for_a_map_only_if_none_arrives() {
        let error = ids::ERR_LOBBY_CANNOT_START.id();
        let asks = |m: &UiModel| {
            // The cached view, as the page draws it.
            let view = m.view_arc();
            assert!(!view.nodes[&ids::BTN_LOBBY_START_MATCH.id()].enabled);
            view.nodes.get(&error).and_then(|n| n.error_text.clone())
        };
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        let with_map = sh.model.room.as_ref().unwrap().lobby.clone();
        assert!(with_map.level.is_some());
        let mut without = with_map.clone();
        without.level = None;
        let joined = |seat| {
            let mut m = UiModel::new(std::sync::Arc::new(Catalog::stub()), 1);
            let _ = m.update(UiAction::RoomJoined {
                lobby: Box::new(without.clone()),
                seat: Some(seat),
            });
            m
        };

        // The map arrives in time, and no word about it appears later either.
        let mut m = joined(without.admin);
        assert_eq!(asks(&m), None);
        let _ = m.update(UiAction::Tick { dt_ms: 100 });
        assert_eq!(asks(&m), None);
        let _ = m.update(UiAction::LobbyChanged(Box::new(with_map)));
        let _ = m.update(UiAction::Tick { dt_ms: 100 });
        assert_eq!(asks(&m), None);
        // Nothing is on its way any more, so a map that goes away is missed at once.
        let _ = m.update(UiAction::LobbyChanged(Box::new(without.clone())));
        assert_eq!(asks(&m).as_deref(), Some("Choose a map"));

        // It never arrives. The page must notice without anything else happening.
        let mut m = joined(without.admin);
        let _ = m.update(UiAction::Tick {
            dt_ms: MAP_DUE_MS - 1,
        });
        assert_eq!(asks(&m), None);
        let _ = m.update(UiAction::Tick { dt_ms: 1 });
        assert_eq!(asks(&m).as_deref(), Some("Choose a map"));
    }

    /// The host reloads the page in a room where everybody is ready, and loads its own map again.
    #[test]
    fn a_ready_room_starts_only_once_its_map_is_there() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        let mut lobby = sh.model.room.as_ref().unwrap().lobby.clone();
        assert!(lobby.seats.len() >= 2);
        for s in &mut lobby.seats {
            s.ready = true;
            s.level_ack = LevelAck::Ok;
        }
        let with_map = lobby.clone();
        assert!(with_map.level.is_some());
        lobby.level = None;
        let mut m = UiModel::new(std::sync::Arc::new(Catalog::stub()), 1);
        let _ = m.update(UiAction::RoomJoined {
            seat: Some(lobby.admin),
            lobby: Box::new(lobby),
        });
        let can_start = |m: &UiModel| m.view_arc().nodes[&ids::BTN_LOBBY_START_MATCH.id()].enabled;
        assert!(!can_start(&m));
        let _ = m.update(UiAction::Tick { dt_ms: MAP_DUE_MS });
        assert!(!can_start(&m));
        let _ = m.update(UiAction::LobbyChanged(Box::new(with_map)));
        assert!(can_start(&m));
    }

    #[test]
    fn quick_duel_prompts_ready_but_keeps_map_and_room_errors() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        let s = sh.snapshot();
        let error = ids::ERR_LOBBY_CANNOT_START.id();
        assert!(!s.nodes.contains_key(&error));
        assert_eq!(
            s.nodes[&ids::BTN_LOBBY_TOGGLE_READY.id()].value.as_deref(),
            Some("Mark Ready")
        );
        assert!(!s.nodes[&ids::BTN_LOBBY_START_MATCH.id()].enabled);

        let mut lobby = sh.model.room.as_ref().unwrap().lobby.clone();
        lobby.seats[0].level_ack = LevelAck::Bad;
        sh.act(UiAction::LobbyChanged(Box::new(lobby)));
        assert!(
            sh.snapshot().nodes[&error]
                .error_text
                .as_deref()
                .unwrap()
                .contains("cannot load")
        );
        sh.act(UiAction::JoinFailed(proto::ErrorCode::CannotStart));
        assert!(
            sh.snapshot().nodes[&error]
                .error_text
                .as_deref()
                .unwrap()
                .contains("fits every player")
        );
    }

    #[test]
    fn unclaimed_llm_slot_and_unmeasured_rtt() {
        let mut cat = Catalog::stub();
        let mut tables = (*cat.tables).clone();
        tables.default_spellbook = cat.presets[0].clone();
        cat.tables = std::sync::Arc::new(tables);
        let mut m = UiModel::new(std::sync::Arc::new(cat), 1);
        let level = sim::BlobHash(1);
        let lobby = LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(0),
            config: MatchConfig::duel(),
            level: Some(level),
            llm_think_s: 120,
            seats: vec![
                LobbySeat {
                    name: "Morgana".into(),
                    kind: SeatKind::Human,
                    team: sim::TeamId(0),
                    ready: true,
                    spellbook: None,
                    skin: None,
                    tombstone: sim::TombstoneMask::SOLID,
                    owner: Some(ConnId(1)),
                    level_ack: LevelAck::Ok,
                },
                LobbySeat {
                    name: "LLM Harness Slot".into(),
                    kind: SeatKind::Bot(BotKind::LlmHarness),
                    team: sim::TeamId(1),
                    ready: false,
                    spellbook: None,
                    skin: None,
                    tombstone: sim::TombstoneMask::SOLID,
                    owner: None,
                    level_ack: LevelAck::Pending,
                },
            ],
            started: false,
        };
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        });
        let _ = m.update(UiAction::Transport(TransportState::Relay {
            rtt_ms: u16::MAX,
        }));
        let s = m.view();
        assert!(
            !s.nodes
                .contains_key(&crate::ids::BADGE_LOBBY_MAP_SYNCING.id())
        );
        let err = s
            .nodes
            .get(&crate::ids::ERR_LOBBY_CANNOT_START.id())
            .and_then(|n| n.error_text.as_deref());
        assert_eq!(err, Some("LLM Harness Slot is not ready (unclaimed)"));
        let book = s
            .nodes
            .get(&crate::ids::SELECT_LOBBY_SPELLBOOK.at(1).unwrap())
            .and_then(|n| n.value.as_deref());
        assert_eq!(book, Some("Ignis · ready-made"));
        let tr = s
            .nodes
            .get(&crate::ids::BADGE_LOBBY_TRANSPORT.id())
            .and_then(|n| n.value.as_deref());
        assert_eq!(tr, Some("Fly Relay (WebSocket) —"));

        let _ = m.update(UiAction::Transport(TransportState::P2p {
            rtt_ms: u16::MAX,
        }));
        let s = m.view();
        let tr = s
            .nodes
            .get(&crate::ids::BADGE_LOBBY_TRANSPORT.id())
            .and_then(|n| n.value.as_deref());
        assert_eq!(tr, Some("P2P Fallback (WebRTC) —"));
    }

    #[test]
    fn lobby_tags_local_human_seat_with_you_and_skips_spectators() {
        let cat = std::sync::Arc::new(Catalog::stub());
        let lobby = LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(0),
            config: MatchConfig::duel(),
            level: None,
            llm_think_s: 120,
            seats: vec![
                LobbySeat {
                    name: "Morgana".into(),
                    kind: SeatKind::Human,
                    team: sim::TeamId(0),
                    ready: false,
                    spellbook: None,
                    skin: None,
                    tombstone: sim::TombstoneMask::SOLID,
                    owner: Some(ConnId(1)),
                    level_ack: LevelAck::Ok,
                },
                LobbySeat {
                    name: "Hecate".into(),
                    kind: SeatKind::Human,
                    team: sim::TeamId(1),
                    ready: false,
                    spellbook: None,
                    skin: None,
                    tombstone: sim::TombstoneMask::SOLID,
                    owner: Some(ConnId(2)),
                    level_ack: LevelAck::Ok,
                },
            ],
            started: false,
        };
        let mut guest = UiModel::new(cat.clone(), 1);
        let _ = guest.update(UiAction::RoomJoined {
            lobby: Box::new(lobby.clone()),
            seat: Some(SeatId(1)),
        });
        let s = guest.view();
        assert_eq!(
            s.nodes[&crate::ids::BTN_LOBBY_TEAM.at(0).unwrap()].label,
            "Morgana"
        );
        assert_eq!(
            s.nodes[&crate::ids::BTN_LOBBY_TEAM.at(1).unwrap()].label,
            "Hecate (You)"
        );

        let mut spectator = UiModel::new(cat, 2);
        let _ = spectator.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: None,
        });
        let s = spectator.view();
        assert_eq!(
            s.nodes[&crate::ids::BTN_LOBBY_TEAM.at(0).unwrap()].label,
            "Morgana"
        );
        assert_eq!(
            s.nodes[&crate::ids::BTN_LOBBY_TEAM.at(1).unwrap()].label,
            "Hecate"
        );
    }

    #[test]
    fn match_rules_drawer_starts_collapsed_and_toggles() {
        let cat = std::sync::Arc::new(Catalog::stub());
        let lobby = LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(0),
            config: MatchConfig::duel(),
            level: None,
            llm_think_s: 120,
            seats: vec![LobbySeat {
                name: "Morgana".into(),
                kind: SeatKind::Human,
                team: sim::TeamId(0),
                ready: false,
                spellbook: None,
                skin: None,
                tombstone: sim::TombstoneMask::SOLID,
                owner: Some(ConnId(1)),
                level_ack: LevelAck::Ok,
            }],
            started: false,
        };
        let mut m = UiModel::new(cat, 1);
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        });
        let s = m.view();
        let toggle = &s.nodes[&crate::ids::BTN_LOBBY_TOGGLE_RULES.id()];
        assert!(!toggle.selected);
        assert_eq!(
            toggle.value.as_deref(),
            Some("20s turn · 3s retreat · Lava Tide Rd 8")
        );
        assert!(
            !s.nodes
                .contains_key(&crate::ids::SELECT_LOBBY_TURN_TIMER.id())
        );

        let _ = m.update(UiAction::Click(crate::ids::BTN_LOBBY_TOGGLE_RULES.id()));
        let s = m.view();
        assert!(s.nodes[&crate::ids::BTN_LOBBY_TOGGLE_RULES.id()].selected);
        assert!(
            s.nodes
                .contains_key(&crate::ids::SELECT_LOBBY_TURN_TIMER.id())
        );
        assert!(
            s.nodes
                .contains_key(&crate::ids::SELECT_LOBBY_RETREAT_TIMER.id())
        );
        assert!(
            s.nodes
                .contains_key(&crate::ids::SELECT_LOBBY_SUDDEN_DEATH.id())
        );
        assert!(
            s.nodes
                .contains_key(&crate::ids::SELECT_LOBBY_SD_ROUND.id())
        );
    }

    #[test]
    fn join_modal_clears_stale_not_found_on_edit_and_invalid_submit() {
        let cat = std::sync::Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        m.update(UiAction::Click(crate::ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(crate::ids::BTN_TITLE_JOIN_ROOM.id()));
        m.update(UiAction::Type {
            id: crate::ids::INPUT_JOIN_PLAYER_NAME.id(),
            text: "Morgana".into(),
        });
        m.update(UiAction::Type {
            id: crate::ids::INPUT_JOIN_ROOM_CODE.id(),
            text: "ZZZZZZ".into(),
        });
        m.update(UiAction::Click(crate::ids::BTN_JOIN_CONFIRM.id()));
        m.update(UiAction::JoinFailed(proto::ErrorCode::RoomNotFound));
        assert!(
            m.view()
                .nodes
                .contains_key(&crate::ids::ERR_JOIN_NOT_FOUND.id())
        );

        // Editing the room code clears stale err.join.not_found immediately.
        m.update(UiAction::Type {
            id: crate::ids::INPUT_JOIN_ROOM_CODE.id(),
            text: "<script>alert(1)</script>".into(),
        });
        assert!(
            !m.view()
                .nodes
                .contains_key(&crate::ids::ERR_JOIN_NOT_FOUND.id()),
            "editing room code must clear stale err.join.not_found"
        );

        // Submitting invalid format shows ONLY err.join.invalid_format (never stacked with not_found).
        m.update(UiAction::Click(crate::ids::BTN_JOIN_CONFIRM.id()));
        let errs: Vec<String> = m
            .view()
            .nodes
            .keys()
            .filter(|id| id.as_str().starts_with("err.join."))
            .map(|id| id.as_str().to_owned())
            .collect();
        assert_eq!(errs, vec!["err.join.invalid_format"]);

        // Even if JoinFailed arrived without a subsequent edit, re-submitting invalid code still clears it.
        m.update(UiAction::JoinFailed(proto::ErrorCode::RoomNotFound));
        assert!(
            m.view()
                .nodes
                .contains_key(&crate::ids::ERR_JOIN_NOT_FOUND.id())
        );
        m.update(UiAction::Click(crate::ids::BTN_JOIN_CONFIRM.id()));
        let errs: Vec<String> = m
            .view()
            .nodes
            .keys()
            .filter(|id| id.as_str().starts_with("err.join."))
            .map(|id| id.as_str().to_owned())
            .collect();
        assert_eq!(errs, vec!["err.join.invalid_format"]);
    }

    #[test]
    fn join_confirm_ignores_duplicate_submit_while_pending() {
        let cat = std::sync::Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        m.update(UiAction::Click(crate::ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(crate::ids::BTN_TITLE_JOIN_ROOM.id()));
        m.update(UiAction::Type {
            id: crate::ids::INPUT_JOIN_PLAYER_NAME.id(),
            text: "Morgana".into(),
        });
        m.update(UiAction::Type {
            id: crate::ids::INPUT_JOIN_ROOM_CODE.id(),
            text: "ABCDEF".into(),
        });
        let first = m.update(UiAction::Click(crate::ids::BTN_JOIN_CONFIRM.id()));
        assert_eq!(
            first
                .iter()
                .filter(|e| matches!(e, crate::UiEffect::JoinRoom { .. }))
                .count(),
            1
        );
        let second = m.update(UiAction::Click(crate::ids::BTN_JOIN_CONFIRM.id()));
        assert!(
            !second
                .iter()
                .any(|e| matches!(e, crate::UiEffect::JoinRoom { .. })),
            "duplicate join confirm while pending must not emit a second JoinRoom: {second:?}"
        );
        // After a refusal clears pending, retrying works normally.
        m.update(UiAction::JoinFailed(proto::ErrorCode::RoomNotFound));
        let retry = m.update(UiAction::Click(crate::ids::BTN_JOIN_CONFIRM.id()));
        assert_eq!(
            retry
                .iter()
                .filter(|e| matches!(e, crate::UiEffect::JoinRoom { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn p2p_guest_preserves_join_name_and_hides_copy_link() {
        // 1. Custom display name typed in modal.lobby_join is forwarded to P2pOp::GenerateAnswer
        //    and reaches the P2P Guest lobby, where Copy Link is omitted.
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_JOIN_ROOM.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_JOIN_PLAYER_NAME.id(),
            text: "Hecate".into(),
        });
        sh.act(UiAction::Click(ids::BTN_JOIN_P2P_JOIN.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_P2P_INVITE_CODE.id(),
            text: "arp1-invite-9".into(),
        });
        sh.effects.clear();
        sh.act(UiAction::Click(ids::BTN_P2P_GENERATE_ANSWER.id()));
        assert!(
            sh.effects.iter().any(|e| matches!(
                e,
                crate::UiEffect::P2p(crate::P2pOp::GenerateAnswer { invite, name })
                    if invite == "arp1-invite-9" && name == "Hecate"
            )),
            "expected GenerateAnswer with name=\"Hecate\", got {:?}",
            sh.effects
        );
        // Wait for stub handshake ticks to land in P2P Guest lobby.
        for _ in 0..5 {
            sh.tick(16);
        }
        let s = sh.snapshot();
        assert_eq!(s.active_screen, ids::SCREEN_LOBBY_ROOM.id());
        assert_eq!(
            s.nodes[&ids::BADGE_LOBBY_ROOM_CODE.id()].value.as_deref(),
            Some("P2P GUEST")
        );
        assert_eq!(
            s.nodes[&ids::BTN_LOBBY_TEAM.at(1).unwrap()].label,
            "Hecate (You)"
        );
        assert!(
            !s.nodes.contains_key(&ids::BTN_LOBBY_COPY_LINK.id()),
            "P2P Guest lobby must omit permanently disabled Copy Link button"
        );

        // 2. Empty / whitespace join_name falls back cleanly to profile_name (Artificer-XXXX).
        let mut fallback = UiModel::new(std::sync::Arc::new(Catalog::stub()), 4321);
        fallback.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        fallback.update(UiAction::Click(ids::BTN_TITLE_JOIN_ROOM.id()));
        fallback.update(UiAction::Type {
            id: ids::INPUT_JOIN_PLAYER_NAME.id(),
            text: "   ".into(),
        });
        fallback.update(UiAction::Click(ids::BTN_JOIN_P2P_JOIN.id()));
        fallback.update(UiAction::Type {
            id: ids::INPUT_P2P_INVITE_CODE.id(),
            text: "arp1-invite-1".into(),
        });
        let eff = fallback.update(UiAction::Click(ids::BTN_P2P_GENERATE_ANSWER.id()));
        assert_eq!(
            eff,
            vec![crate::UiEffect::P2p(crate::P2pOp::GenerateAnswer {
                invite: "arp1-invite-1".into(),
                name: "Artificer-4321".into(),
            })]
        );
    }

    #[test]
    fn p2p_host_modal_auto_closes_with_toast_when_guest_joins() {
        let mut sh = HeadlessShell::stub();
        sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        sh.act(UiAction::Click(ids::BTN_TITLE_CREATE_ROOM.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_CREATE_PLAYER_NAME.id(),
            text: "Morgana".into(),
        });
        sh.act(UiAction::Click(ids::BTN_CREATE_P2P_HOST.id()));
        assert_eq!(sh.snapshot().open_modals, vec![ids::MODAL_P2P_HOST.id()]);

        sh.act(UiAction::Click(ids::BTN_P2P_GENERATE_INVITE.id()));
        sh.act(UiAction::Type {
            id: ids::INPUT_P2P_ANSWER_CODE.id(),
            text: "arp1-answer-7".into(),
        });
        sh.act(UiAction::Click(ids::BTN_P2P_ACCEPT_ANSWER.id()));

        let s = sh.snapshot();
        assert!(
            s.open_modals.is_empty(),
            "modal.p2p_host must auto-close once guest connects: {:?}",
            s.open_modals
        );
        let toast = s
            .nodes
            .get(&ids::TOAST_P2P_GUEST_CONNECTED.id())
            .expect("toast.p2p.guest_connected must appear on guest join");
        assert!(
            toast.label.contains("connected!"),
            "unexpected guest-connected toast: {}",
            toast.label
        );
        assert_eq!(
            s.nodes[&ids::LIST_LOBBY_PLAYERS.id()].value.as_deref(),
            Some("2/6")
        );
        // Host can still reopen modal.p2p_host via Invite Guest (`btn.lobby.copy_link`).
        assert!(s.nodes[&ids::BTN_LOBBY_COPY_LINK.id()].enabled);
        assert_eq!(
            s.nodes[&ids::BTN_LOBBY_COPY_LINK.id()].label,
            "Invite Guest"
        );
    }

    #[test]
    fn sudden_death_tooltip_marks_coming_soon_honestly() {
        let cat = std::sync::Arc::new(Catalog::stub());
        let mut lobby = LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(0),
            config: MatchConfig::duel(),
            level: None,
            llm_think_s: 120,
            seats: vec![LobbySeat {
                name: "Morgana".into(),
                kind: SeatKind::Human,
                team: sim::TeamId(0),
                ready: false,
                spellbook: None,
                skin: None,
                tombstone: sim::TombstoneMask::SOLID,
                owner: Some(ConnId(1)),
                level_ack: LevelAck::Ok,
            }],
            started: false,
        };
        let mut m = UiModel::new(cat, 1);
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby.clone()),
            seat: Some(SeatId(0)),
        });
        let _ = m.update(UiAction::Click(crate::ids::BTN_LOBBY_TOGGLE_RULES.id()));
        let tip = m.view().nodes[&crate::ids::SELECT_LOBBY_SUDDEN_DEATH.id()]
            .tooltip
            .clone()
            .expect("sudden death tooltip");
        assert!(tip.summary.contains("Coming Soon"));

        lobby.config.sudden_death.calamity = Some(sim::Calamity::ArcaneMeltdown);
        let _ = m.update(UiAction::LobbyChanged(Box::new(lobby)));
        let tip = m.view().nodes[&crate::ids::SELECT_LOBBY_SUDDEN_DEATH.id()]
            .tooltip
            .clone()
            .expect("coming soon tooltip");
        assert!(tip.summary.contains("Coming Soon"));
        assert!(tip.chips.iter().any(|c| c.contains("Coming Soon")));
    }

    /// Creates a relay room in `mode` and returns the model with what the room is asked for.
    fn created(mode: &str) -> (UiModel, Vec<UiEffect>) {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_CREATE_ROOM.id()));
        m.update(UiAction::Type {
            id: ids::INPUT_CREATE_PLAYER_NAME.id(),
            text: "Ada".into(),
        });
        m.update(UiAction::Select {
            id: ids::SELECT_CREATE_MODE.id(),
            option: mode.into(),
        });
        let line = m.view().nodes[&ids::READOUT_CREATE_MODE.id()].value.clone();
        assert_eq!(line.as_deref(), note("select.create.mode", mode));
        let mut out = m.update(UiAction::Click(ids::BTN_CREATE_CONFIRM.id()));
        let mut lobby = two_player_lobby();
        lobby.started = false;
        out.extend(m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        }));
        (m, out)
    }

    fn asked_config(out: &[UiEffect]) -> Option<&sim::MatchConfig> {
        out.iter().rev().find_map(|e| match e {
            UiEffect::Lobby(LobbyOp::SetConfig(c)) => Some(c),
            _ => None,
        })
    }

    #[test]
    fn a_new_room_gets_the_live_mode_chosen_for_it() {
        for w in &WORDS {
            let (_, out) = created(w.name);
            assert!(out.iter().any(|e| matches!(
                e,
                UiEffect::CreateRoom {
                    mode: sim::MatchMode::Live,
                    ..
                }
            )));
            // Today's Live Trial is what a room plays unless it is told otherwise.
            let rules = asked_config(&out).map(LiveMode::of);
            assert_eq!(
                rules.unwrap_or(Some(LiveMode::Standing)),
                Some(w.mode),
                "{}",
                w.name
            );
        }
        assert!(asked_config(&created("Quick Duel (1v1)").1).is_none());
    }

    #[test]
    fn everyone_in_the_lobby_reads_the_live_mode_and_only_the_host_changes_it() {
        for w in &WORDS {
            for seat in [Some(SeatId(0)), Some(SeatId(1)), None] {
                let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
                let mut lobby = two_player_lobby();
                lobby.started = false;
                w.mode.set(&mut lobby.config);
                m.update(UiAction::RoomJoined {
                    lobby: Box::new(lobby),
                    seat,
                });
                let v = m.view();
                let style = &v.nodes[&ids::SELECT_LOBBY_PLAY_STYLE.id()];
                assert_eq!(style.value.as_deref(), Some(w.name));
                assert_eq!(style.enabled, seat == Some(SeatId(0)));
                let rules = v.nodes[&ids::BTN_LOBBY_TOGGLE_RULES.id()].value.clone();
                assert!(rules.unwrap().contains(match w.mode {
                    LiveMode::Standing => "4 lives",
                    LiveMode::Crown => "3 lives · take the leader's",
                }));
            }
        }
    }

    /// A match in `mode` ends, and the player asks for a new room.
    fn after_a_match_in(mode: LiveMode) -> (UiModel, Vec<UiEffect>) {
        let (mut m, _) = created("Quick Duel (1v1)");
        let mut lobby = two_player_lobby();
        mode.set(&mut lobby.config);
        lobby.config.hp = 77;
        m.update(UiAction::LobbyChanged(Box::new(lobby)));
        m.update(UiAction::MatchOver(Box::new(crate::PostMatchFacts {
            outcome: Some(sim::Outcome::Draw),
            rows: vec![],
            highlight: None,
            cast_log: vec![],
            has_replay: false,
            knockout_without_line: false,
            gave_up: false,
            why: None,
        })));
        m.update(UiAction::Tick { dt_ms: 600 });
        let out = m.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
        (m, out)
    }

    /// The new room opens. What is it asked to play?
    fn opened(m: &mut UiModel) -> Option<sim::MatchConfig> {
        let mut fresh = two_player_lobby();
        fresh.started = false;
        let out = m.update(UiAction::RoomJoined {
            lobby: Box::new(fresh),
            seat: Some(SeatId(0)),
        });
        asked_config(&out).cloned()
    }

    /// Only joining by code said so. Making a room blamed the connection, coming back to one said nothing, and
    /// a match under way stood still.
    #[test]
    fn an_outdated_page_says_so_on_every_way_into_a_room() {
        use crate::model::OUTDATED;
        use crate::{P2pError, P2pEvent, RoomTransport};
        let toast = ids::TOAST_LOBBY_OUTDATED.id();
        let fresh = || UiModel::new(Arc::new(Catalog::stub()), 1);
        let said = |m: &UiModel, id: &crate::QaId| {
            let node = m.view().nodes.get(id).cloned();
            node.and_then(|n| n.error_text.or(n.value).or(Some(n.label)))
        };

        // Making a room: in its own window.
        let mut m = fresh();
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_CREATE_ROOM.id()));
        m.update(UiAction::Click(ids::BTN_CREATE_CONFIRM.id()));
        m.update(UiAction::Outdated);
        assert_eq!(
            m.view().open_modals.last(),
            Some(&ids::MODAL_LOBBY_CREATE.id())
        );
        let error = ids::ERR_CREATE_SERVER_FAILED.id();
        assert_eq!(said(&m, &error).as_deref(), Some(OUTDATED));
        assert!(!m.view().nodes.contains_key(&toast));

        // Coming back to a stored seat: no window is open.
        let mut m = fresh();
        m.update(UiAction::Outdated);
        assert_eq!(said(&m, &toast).as_deref(), Some(OUTDATED));
        assert!(m.view().open_modals.is_empty());

        // Joining a player directly: theirs can be the older page.
        let mut m = fresh();
        m.open(crate::model::Modal::P2pJoin);
        m.update(UiAction::P2p(P2pEvent::Failed(P2pError::OtherVersion)));
        let error = ids::ERR_P2P_ICE_FAILED.id();
        let told = said(&m, &error);
        assert_eq!(told.as_deref(), Some(crate::model::OTHER_VERSION));
        // And their host.
        let mut m = fresh();
        m.lobby.creating = Some(super::Creation {
            transport: RoomTransport::P2pHost,
            rules: super::RoomRules::Mode(0),
        });
        let mut lobby = two_player_lobby();
        lobby.started = false;
        m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        });
        m.update(UiAction::P2p(P2pEvent::Failed(P2pError::OtherVersion)));
        let told = said(&m, &error);
        assert_eq!(told.as_deref(), Some(crate::model::GUEST_OTHER_VERSION));
        assert_eq!(m.view().open_modals.last(), Some(&ids::MODAL_P2P_HOST.id()));

        // Joining by code.
        let mut m = fresh();
        m.open(crate::model::Modal::LobbyJoin);
        m.update(UiAction::JoinFailed(proto::ErrorCode::VersionMismatch));
        let error = ids::ERR_JOIN_NOT_FOUND.id();
        assert_eq!(said(&m, &error).as_deref(), Some(OUTDATED));

        // A party, with its window open and without.
        let refused = || {
            let code = proto::PartyErrorCode::VersionMismatch;
            UiAction::Party(crate::PartyUiEvent::Error(code))
        };
        let mut m = fresh();
        m.update(refused());
        assert_eq!(said(&m, &toast).as_deref(), Some(OUTDATED));
        let mut m = fresh();
        m.open(crate::model::Modal::Party);
        m.update(refused());
        let error = ids::ERR_PARTY_FAILED.id();
        assert_eq!(said(&m, &error).as_deref(), Some(OUTDATED));

        // Watching a party's match.
        let mut m = fresh();
        m.party.watching = Some(RoomCode("ABC234".into()));
        m.update(UiAction::JoinFailed(proto::ErrorCode::VersionMismatch));
        assert_eq!(said(&m, &toast).as_deref(), Some(OUTDATED));

        // The server changes while the player is in a lobby or a match.
        for started in [false, true] {
            let mut m = fresh();
            let mut lobby = two_player_lobby();
            lobby.started = started;
            m.update(UiAction::RoomJoined {
                lobby: Box::new(lobby),
                seat: Some(SeatId(0)),
            });
            m.update(UiAction::JoinFailed(proto::ErrorCode::VersionMismatch));
            assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id(), "{started}");
            assert_eq!(said(&m, &toast).as_deref(), Some(OUTDATED), "{started}");
        }
    }

    #[test]
    fn a_message_recommends_hosting_only_where_the_button_is_offered() {
        for offered in [true, false] {
            let mut sh = HeadlessShell::stub();
            sh.model.offers_p2p_host = offered;
            sh.model.update(UiAction::CreateFailed);
            let nodes = sh.snapshot().nodes;
            assert!(nodes.contains_key(&ids::BTN_CREATE_RETRY.id()));
            let button = nodes.contains_key(&ids::BTN_CREATE_P2P_HOST.id());
            assert_eq!(button, offered);
            let error = &nodes[&ids::ERR_CREATE_SERVER_FAILED.id()].label;
            assert!(error.starts_with("Could not reach the relay. Retry"));
            assert_eq!(error.contains("P2P"), offered, "{error}");
        }
    }

    #[test]
    fn the_game_hides_hosting_without_a_server_and_still_joins_such_a_room() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_CREATE_ROOM.id()));
        for failed in [false, true] {
            if failed {
                m.update(UiAction::CreateFailed);
            }
            let view = m.view();
            assert_eq!(view.open_modals, [ids::MODAL_LOBBY_CREATE.id()]);
            assert!(!view.nodes.contains_key(&ids::BTN_CREATE_P2P_HOST.id()));
            assert!(
                m.update(UiAction::Click(ids::BTN_CREATE_P2P_HOST.id()))
                    .is_empty()
            );
            for (id, node) in &m.view().nodes {
                let tip = node.tooltip.as_ref().map(|t| t.summary.as_str());
                let texts = [Some(node.label.as_str()), node.value.as_deref(), tip];
                assert!(!texts.iter().flatten().any(|t| t.contains("P2P")), "{id:?}");
            }
        }
        m.update(UiAction::Click(ids::BTN_CREATE_CANCEL.id()));
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_JOIN_ROOM.id()));
        m.update(UiAction::Click(ids::BTN_JOIN_P2P_JOIN.id()));
        assert_eq!(m.view().open_modals, [ids::MODAL_P2P_JOIN.id()]);
    }

    #[test]
    fn a_choice_after_a_failed_new_room_replaces_the_last_match() {
        for (last, now) in [
            (LiveMode::Crown, LiveMode::Standing),
            (LiveMode::Standing, LiveMode::Crown),
        ] {
            let (mut m, _) = after_a_match_in(last);
            m.update(UiAction::CreateFailed);
            let select = ids::SELECT_CREATE_MODE.id();
            // The window shows what is still waiting to be sent.
            assert_eq!(m.view().nodes[&select].value.as_deref(), Some(last.name()));
            m.update(UiAction::Select {
                id: select.clone(),
                option: now.name().into(),
            });
            assert_eq!(m.view().nodes[&select].value.as_deref(), Some(now.name()));
            let out = m.update(UiAction::Click(ids::BTN_CREATE_RETRY.id()));
            let live = |e: &UiEffect| {
                matches!(
                    e,
                    UiEffect::CreateRoom {
                        mode: sim::MatchMode::Live,
                        ..
                    }
                )
            };
            assert!(out.iter().any(live), "{out:?}");
            // `CreateRoom` alone makes today's Live Trial.
            let asked = opened(&mut m);
            let got = asked
                .as_ref()
                .map_or(Some(LiveMode::Standing), LiveMode::of);
            assert_eq!(got, Some(now));
            assert!(asked.is_none_or(|c| c.hp != 77), "the old rules came along");
        }
    }

    #[test]
    fn a_choice_of_turns_after_a_failed_new_room_counts_too() {
        let (mut m, _) = after_a_match_in(LiveMode::Crown);
        m.update(UiAction::CreateFailed);
        m.update(UiAction::Select {
            id: ids::SELECT_CREATE_MODE.id(),
            option: "Arcane Party (FFA)".into(),
        });
        let out = m.update(UiAction::Click(ids::BTN_CREATE_RETRY.id()));
        assert!(out.iter().any(|e| matches!(
            e,
            UiEffect::CreateRoom {
                mode: sim::MatchMode::FreeForAll,
                ..
            }
        )));
        assert!(opened(&mut m).is_none_or(|c| LiveMode::of(&c).is_none()));
    }

    #[test]
    fn a_plain_retry_still_plays_by_the_last_match() {
        for w in &WORDS {
            for same_again in [false, true] {
                let (mut m, _) = after_a_match_in(w.mode);
                m.update(UiAction::CreateFailed);
                if same_again {
                    m.update(UiAction::Select {
                        id: ids::SELECT_CREATE_MODE.id(),
                        option: w.name.into(),
                    });
                }
                m.update(UiAction::Click(ids::BTN_CREATE_RETRY.id()));
                let config = opened(&mut m).expect("the rules go along");
                assert_eq!((LiveMode::of(&config), config.hp), (Some(w.mode), 77));
            }
        }
    }

    #[test]
    fn a_new_room_after_a_match_keeps_the_live_mode() {
        for w in &WORDS {
            let (mut m, out) = after_a_match_in(w.mode);
            assert!(
                out.iter().any(|e| matches!(e, UiEffect::CreateRoom { .. })),
                "{out:?}"
            );
            let config = opened(&mut m).expect("the rules go along");
            assert_eq!(LiveMode::of(&config), Some(w.mode), "{}", w.name);
        }
    }

    #[test]
    fn new_room_equips_the_players_codex_and_leaves_bots_and_peers_alone() {
        let cat = std::sync::Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        m.forge_rename("Nightbird".into());
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        let wanted = m.lab_book().clone();
        assert_eq!(wanted.name, "Nightbird");
        let seat = |name: &str, kind: SeatKind, owner: Option<ConnId>, i: u8| LobbySeat {
            name: name.into(),
            kind,
            team: sim::TeamId(i % 2),
            ready: false,
            spellbook: None,
            skin: None,
            tombstone: sim::TombstoneMask::SOLID,
            owner,
            level_ack: LevelAck::Ok,
        };
        let lobby = LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(0),
            config: MatchConfig::duel(),
            level: None,
            llm_think_s: 120,
            seats: vec![
                seat("Morgana", SeatKind::Human, Some(ConnId(1)), 0),
                seat("Easy Bot", SeatKind::Bot(BotKind::Easy), Some(ConnId(1)), 1),
                seat("Hecate", SeatKind::Human, Some(ConnId(2)), 2),
                seat("Morgana 2", SeatKind::Human, Some(ConnId(1)), 3),
            ],
            started: false,
        };
        let effects = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby.clone()),
            seat: Some(SeatId(0)),
        });
        let books: Vec<(SeatId, sim::Spellbook)> = effects
            .iter()
            .filter_map(|e| match e {
                crate::UiEffect::Lobby(proto::LobbyOp::SetSpellbook { seat, spellbook }) => {
                    Some((*seat, spellbook.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            books.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
            vec![SeatId(0), SeatId(3)],
            "owned Human seats get the Codex; bots and other players do not"
        );
        assert!(books.iter().all(|(_, b)| *b == wanted));
        assert_ne!(
            books[0].1,
            m.catalog().presets[0],
            "must not fall back to the seat-index preset"
        );

        // The host can switch a built-in bot's strategy without modifying a
        // remote human's book or their own. The target follows the row ID.
        let option = format!("{}{}", m.catalog().presets[0].name, super::READY_MADE_TAG);
        let select = |i| ids::SELECT_LOBBY_SPELLBOOK.at(i).unwrap();
        assert_eq!(
            matches!(
                m.lobby_select(&select(1), &option).as_slice(),
                [crate::UiEffect::Lobby(proto::LobbyOp::SetSpellbook {
                    seat: SeatId(1),
                    ..
                })]
            ),
            agent::league_bots_enabled()
        );
        assert!(m.lobby_select(&select(2), &option).is_empty());
        assert!(m.lobby_select(&select(3), &option).is_empty());

        // A RoomJoined rejoin carries the lobby's chosen books. Never overwrite them with the
        // Hub Codex; only empty seats are filled.
        let mut rejoined = lobby;
        let lobby_pick = sim::Spellbook {
            name: "Lobby Pick".into(),
            ..wanted.clone()
        };
        rejoined.seats[0].spellbook = Some(lobby_pick.clone());
        rejoined.seats[3].spellbook = Some(lobby_pick.clone());
        let effects = m.update(UiAction::RoomJoined {
            lobby: Box::new(rejoined),
            seat: Some(SeatId(0)),
        });
        assert!(
            !effects.iter().any(|e| matches!(
                e,
                crate::UiEffect::Lobby(proto::LobbyOp::SetSpellbook { .. })
            )),
            "rejoin must keep the lobby-selected spellbooks"
        );
    }

    /// The seat of a room can hold a ready-made book before this page hears of the room: hosting
    /// without a server fills the seats while it opens. Only a room that somebody joins or comes
    /// back to can hold a choice.
    #[test]
    fn a_room_made_here_starts_with_the_own_book_whatever_its_seat_holds() {
        for transport in [
            crate::RoomTransport::Relay,
            crate::RoomTransport::P2pHost,
            crate::RoomTransport::Local,
        ] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.forge.sel = 1;
            let wanted = m.lab_book().clone();
            let filled = m.catalog().presets[0].clone();
            assert_ne!(wanted, filled);
            if transport == crate::RoomTransport::Local {
                m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
                m.update(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
            } else {
                let rules = super::RoomRules::Mode(0);
                m.create_room("Ada".into(), sim::MatchMode::Duel, transport, rules);
            }
            let mut lobby = two_player_lobby();
            lobby.started = false;
            lobby.seats[0].spellbook = Some(filled);
            let out = m.update(UiAction::RoomJoined {
                lobby: Box::new(lobby),
                seat: Some(SeatId(0)),
            });
            let sent: Vec<_> = (out.iter())
                .filter_map(|e| match e {
                    UiEffect::Lobby(LobbyOp::SetSpellbook { seat, spellbook }) => {
                        Some((*seat, spellbook.clone()))
                    }
                    _ => None,
                })
                .filter(|(seat, _)| *seat == SeatId(0))
                .collect();
            assert_eq!(sent, [(SeatId(0), wanted)], "{transport:?}");
        }
    }

    #[test]
    fn switched_off_the_storm_leaves_the_menu() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.storm_offered = false;
        let mut lobby = two_player_lobby();
        lobby.started = false;
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        });
        let _ = m.update(UiAction::Click(ids::BTN_LOBBY_TOGGLE_RULES.id()));

        let opts = m.options(&ids::SELECT_LOBBY_SUDDEN_DEATH.id());
        let labels: Vec<&str> = opts.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            vec![
                "Rising Lava Tide",
                "Ceiling Collapse",
                "Runic Meltdown",
                "Off",
            ]
        );

        // Labels and values stay in step for every offered option.
        for (label, expected) in [
            ("Ceiling Collapse", Some(Calamity::CeilingCollapse)),
            ("Runic Meltdown", Some(Calamity::ArcaneMeltdown)),
            ("Off", None),
            ("Rising Lava Tide", Some(Calamity::LavaTide)),
        ] {
            let eff = m.update(UiAction::Select {
                id: ids::SELECT_LOBBY_SUDDEN_DEATH.id(),
                option: label.into(),
            });
            assert_eq!(
                asked_config(&eff).map(|c| c.sudden_death.calamity),
                Some(expected),
                "option {label}"
            );
        }

        // Selecting the unoffered storm via UI action is ignored, and the inner lookup falls back.
        let eff = m.update(UiAction::Select {
            id: ids::SELECT_LOBBY_SUDDEN_DEATH.id(),
            option: "Alchemical Storm".into(),
        });
        assert!(eff.is_empty());
        assert_eq!(
            sudden_death_calamity("Alchemical Storm", false),
            Some(Calamity::LavaTide)
        );

        // Coming-soon tooltip does not mention Alchemical Storm while it is off.
        let mut meltdown = two_player_lobby();
        meltdown.started = false;
        meltdown.config.sudden_death.calamity = Some(Calamity::ArcaneMeltdown);
        let _ = m.update(UiAction::LobbyChanged(Box::new(meltdown)));
        let tip = m.view().nodes[&ids::SELECT_LOBBY_SUDDEN_DEATH.id()]
            .tooltip
            .clone()
            .expect("sudden death tooltip");
        assert!(!tip.summary.contains("Alchemical Storm"));
    }

    #[test]
    fn hosts_can_choose_the_storm_and_every_new_room_starts_with_the_tide() {
        // Nobody asked for a finale: no way to make a room asks for anything but the tide.
        let tide = Some(Calamity::LavaTide);
        assert_eq!(MatchConfig::duel().sudden_death.calamity, tide);
        for mode in super::MODES {
            let (m, out) = created(mode);
            let asked = asked_config(&out).map_or(tide, |c| c.sudden_death.calamity);
            assert_eq!(asked, tide, "{mode}");
            let lobby = &m.room().unwrap().lobby;
            assert_eq!(lobby.config.sudden_death.calamity, tide, "{mode}");
        }

        for live in [None, Some(LiveMode::Standing), Some(LiveMode::Crown)] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            let mut lobby = two_player_lobby();
            lobby.started = false;
            if let Some(mode) = live {
                mode.set(&mut lobby.config);
            }
            m.update(UiAction::RoomJoined {
                lobby: Box::new(lobby.clone()),
                seat: Some(SeatId(0)),
            });
            m.update(UiAction::Click(ids::BTN_LOBBY_TOGGLE_RULES.id()));
            let select = ids::SELECT_LOBBY_SUDDEN_DEATH.id();
            let value = |m: &UiModel| m.view().nodes[&select].value.clone();
            assert_eq!(value(&m).as_deref(), Some("Rising Lava Tide"));
            let labels: Vec<String> = m.options(&select).into_iter().map(|(l, _)| l).collect();
            assert_eq!(
                labels,
                [
                    "Rising Lava Tide",
                    "Alchemical Storm",
                    "Ceiling Collapse",
                    "Runic Meltdown",
                    "Off",
                ]
            );
            let out = m.update(UiAction::Select {
                id: select.clone(),
                option: "Alchemical Storm".into(),
            });
            let asked = asked_config(&out).expect("the room is asked").clone();
            assert_eq!(asked.sudden_death.calamity, Some(Calamity::AlchemicalStorm));
            lobby.config = asked;
            m.update(UiAction::LobbyChanged(Box::new(lobby)));
            assert_eq!(value(&m).as_deref(), Some("Alchemical Storm"));
            let rules = m.view().nodes[&ids::BTN_LOBBY_TOGGLE_RULES.id()]
                .value
                .clone();
            assert!(rules.is_some_and(|r| r.contains("Storm")), "{live:?}");
        }
        assert_eq!(
            sudden_death_label(Some(Calamity::AlchemicalStorm), true),
            "Alchemical Storm"
        );
    }

    /// Version 0.47.0 on the desktop has the storm switched off and meets hosts who can choose it. It may show the
    /// wrong finale, but it must not change the room's rules behind the host's back.
    #[test]
    fn a_guest_without_the_storm_shows_the_tide_and_leaves_the_rules_alone() {
        let mut lobby = two_player_lobby();
        lobby.started = false;
        lobby.config.sudden_death.calamity = Some(Calamity::AlchemicalStorm);
        let sets_rules = |out: &[UiEffect]| asked_config(out).is_some();

        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.storm_offered = false;
        let mut out = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby.clone()),
            seat: Some(SeatId(1)),
        });
        out.extend(m.update(UiAction::Click(ids::BTN_LOBBY_TOGGLE_RULES.id())));
        let shown = m.view().nodes[&ids::SELECT_LOBBY_SUDDEN_DEATH.id()]
            .value
            .clone();
        assert_eq!(shown.as_deref(), Some("Rising Lava Tide"));
        out.extend(m.update(UiAction::Click(ids::BTN_LOBBY_TOGGLE_READY.id())));
        // The host leaves the lobby and this player runs it now.
        lobby.admin = SeatId(1);
        out.extend(m.update(UiAction::LobbyChanged(Box::new(lobby.clone()))));
        assert!(!sets_rules(&out), "{out:?}");

        // Back after a lost connection, with the match under way.
        lobby.started = true;
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.storm_offered = false;
        let out = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby.clone()),
            seat: Some(SeatId(1)),
        });
        assert!(!sets_rules(&out), "{out:?}");

        // Only whoever runs a lobby and comes back to it before the start asks for the tide. That goes through the
        // room, so everybody gets it.
        lobby.started = false;
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.storm_offered = false;
        let out = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(1)),
        });
        assert_eq!(
            asked_config(&out).map(|c| c.sudden_death.calamity),
            Some(Some(Calamity::LavaTide))
        );
    }

    #[test]
    fn switched_off_a_saved_or_carried_storm_falls_back_to_the_tide() {
        // Restored lobby state carrying an older storm choice renders as Rising Lava Tide
        // and emits a fallback SetConfig without surfacing any error.
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.storm_offered = false;
        let mut lobby = two_player_lobby();
        lobby.started = false;
        lobby.config.sudden_death.calamity = Some(Calamity::AlchemicalStorm);
        let eff = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        });
        assert_eq!(
            asked_config(&eff).map(|c| c.sudden_death.calamity),
            Some(Some(Calamity::LavaTide))
        );
        let _ = m.update(UiAction::Click(ids::BTN_LOBBY_TOGGLE_RULES.id()));
        let v = m.view();
        assert_eq!(
            v.nodes[&ids::SELECT_LOBBY_SUDDEN_DEATH.id()]
                .value
                .as_deref(),
            Some("Rising Lava Tide")
        );
        let summary = v.nodes[&ids::BTN_LOBBY_TOGGLE_RULES.id()]
            .value
            .as_deref()
            .unwrap_or_default();
        assert!(summary.contains("Lava Tide"), "got: {summary}");
        assert!(!summary.contains("Storm"), "got: {summary}");
        assert!(v.nodes.keys().all(|k| !k.as_str().starts_with("err.")));

        // "New Room" after a match with the storm keeps the rules, and the finale only while it is offered.
        for (offered, finale) in [
            (false, Calamity::LavaTide),
            (true, Calamity::AlchemicalStorm),
        ] {
            let (mut m, _) = created("Quick Duel (1v1)");
            m.storm_offered = offered;
            let mut ended = two_player_lobby();
            ended.config.sudden_death.calamity = Some(Calamity::AlchemicalStorm);
            ended.config.hp = 77;
            let _ = m.update(UiAction::LobbyChanged(Box::new(ended)));
            let _ = m.update(UiAction::MatchOver(Box::new(crate::PostMatchFacts {
                outcome: Some(sim::Outcome::Draw),
                rows: vec![],
                highlight: None,
                cast_log: vec![],
                has_replay: false,
                knockout_without_line: false,
                gave_up: false,
                why: None,
            })));
            let _ = m.update(UiAction::Tick { dt_ms: 600 });
            let _ = m.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
            let asked = opened(&mut m).map(|c| (c.hp, c.sudden_death.calamity));
            assert_eq!(asked, Some((77, Some(finale))), "{offered}");
        }
    }

    /// A lobby on a loaded map, everybody ready, in the seats of connections 1 and up. `away` are gone.
    fn lobby_with(names: &[&str], admin: u8, away: &[usize]) -> Box<LobbyState> {
        let seat = |(i, name): (usize, &&str)| LobbySeat {
            name: (*name).into(),
            kind: SeatKind::Human,
            team: sim::TeamId(i as u8),
            ready: true,
            spellbook: None,
            skin: None,
            tombstone: sim::TombstoneMask::SOLID,
            owner: (!away.contains(&i)).then_some(ConnId(i as u16 + 1)),
            level_ack: LevelAck::Ok,
        };
        Box::new(LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(admin),
            config: MatchConfig::duel(),
            level: Some(sim::BlobHash(1)),
            llm_think_s: 120,
            seats: names.iter().enumerate().map(seat).collect(),
            started: false,
        })
    }

    #[test]
    fn the_lobby_names_who_is_away_and_start_waits_for_them() {
        let all = ["Mara", "Ben", "Cy", "Dee"];
        let see = |admin: u8, away: &[usize]| {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.update(UiAction::RoomJoined {
                lobby: lobby_with(&all, admin, away),
                seat: Some(SeatId(1)),
            });
            m.view()
        };
        let badge = ids::BADGE_LOBBY_PEER_DROPPED.id();
        let start = ids::BTN_LOBBY_START_MATCH.id();
        let why = |v: &crate::UiSnapshot| {
            let error = v.nodes.get(&ids::ERR_LOBBY_CANNOT_START.id())?;
            error.error_text.clone()
        };
        // The host is away, and a guest looks.
        let v = see(0, &[0]);
        assert_eq!(v.nodes[&badge].label, "Mara is away");
        let tip = v.nodes[&badge].tooltip.as_ref().unwrap();
        assert!(tip.summary.contains("Only the host can start"));
        let row = |i| &v.nodes[&ids::BADGE_LOBBY_READY.at(i).unwrap()];
        assert_eq!((row(0).label.as_str(), row(0).selected), ("Away", false));
        assert_eq!((row(1).label.as_str(), row(1).selected), ("Ready", true));
        assert!(!v.nodes.contains_key(&start));
        // Guests are away, and another guest looks.
        for (away, label) in [
            (&[2][..], "Cy is away"),
            (&[2, 3], "Cy and Dee are away"),
            (&[0, 2, 3], "3 players are away"),
        ] {
            assert_eq!(see(0, away).nodes[&badge].label, label);
        }
        assert!(see(0, &[2]).nodes[&badge].tooltip.is_none());
        // The host looks, and everybody is ready.
        let v = see(1, &[]);
        assert!(v.nodes[&start].enabled && !v.nodes.contains_key(&badge));
        for (away, reason) in [
            (&[2][..], "Waiting for Cy, who is away"),
            (&[2, 3], "Waiting for Cy and another player, who are away"),
            (&[0, 2, 3], "Waiting for Mara and 2 others, who are away"),
        ] {
            let v = see(1, away);
            assert!(!v.nodes[&start].enabled, "{reason}");
            assert_eq!(why(&v).as_deref(), Some(reason));
            // Said once is enough.
            assert!(!v.nodes.contains_key(&badge), "{reason}");
        }
        // Something else keeps the match from starting: then the notice is the only word about it.
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        let mut lobby = lobby_with(&all, 1, &[2]);
        lobby.seats[3].level_ack = LevelAck::Bad;
        m.update(UiAction::RoomJoined {
            lobby,
            seat: Some(SeatId(1)),
        });
        let v = m.view();
        assert_eq!(why(&v).as_deref(), Some("Dee cannot load this map"));
        assert_eq!(v.nodes[&badge].label, "Cy is away");
    }

    #[test]
    fn a_player_is_told_when_the_hosts_role_comes_and_goes() {
        let toast = ids::TOAST_LOBBY_HOST_LEFT.id();
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.update(UiAction::RoomJoined {
            lobby: lobby_with(&["Mara", "Ben"], 0, &[]),
            seat: Some(SeatId(1)),
        });
        let mut next = |lobby: Box<LobbyState>| {
            m.update(UiAction::LobbyChanged(lobby));
            let said = m.view().nodes.get(&toast).map(|n| n.label.clone());
            (m.room.as_ref().unwrap().is_admin(), said)
        };
        assert_eq!(next(lobby_with(&["Mara", "Ben"], 0, &[0])), (false, None));
        let (host, said) = next(lobby_with(&["Mara", "Ben"], 1, &[0]));
        assert!(host);
        assert_eq!(said.unwrap(), "Mara is away · You are the host now");
        // Back on another connection.
        let mut back = lobby_with(&["Mara", "Ben"], 0, &[]);
        back.seats[0].owner = Some(ConnId(9));
        let (host, said) = next(back);
        assert!(!host);
        assert_eq!(said.unwrap(), "Mara is back and hosts again");
        // And gone for good.
        let mut left = lobby_with(&["Ben"], 0, &[]);
        left.seats[0].owner = Some(ConnId(2));
        let (host, said) = next(left);
        assert!(host);
        assert_eq!(said.unwrap(), "The host left · You are the host now");
    }

    /// The row is somebody else's by now, and the connection a new one.
    #[test]
    fn a_page_that_returns_knows_its_seat_in_another_row() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.update(UiAction::RoomJoined {
            lobby: lobby_with(&["Mara", "Ben"], 0, &[]),
            seat: Some(SeatId(0)),
        });
        let mut back = lobby_with(&["Ben", "Mara"], 1, &[]);
        (back.seats[0].owner, back.seats[1].owner) = (Some(ConnId(2)), Some(ConnId(9)));
        m.update(UiAction::BackInSeat(SeatId(1)));
        m.update(UiAction::LobbyChanged(back.clone()));
        let room = m.room.as_ref().unwrap();
        assert!(room.seat == Some(SeatId(1)) && room.is_admin());
        // From now on by the owner, as ever.
        back.seats.remove(0);
        back.admin = SeatId(0);
        m.update(UiAction::LobbyChanged(back));
        assert_eq!(m.room.as_ref().unwrap().seat, Some(SeatId(0)));
    }

    #[test]
    fn lobby_row_shift_pauses_per_row_controls_and_party_same_name_shift() {
        use proto::{MemberId, PartyCode, PartyMember, PartyState, Presence};
        use sim::{TeamId, TombstoneMask};

        let seat = |name: &str, kind: SeatKind, team: u8, owner: Option<u16>| LobbySeat {
            name: name.into(),
            kind,
            team: TeamId(team),
            ready: false,
            spellbook: None,
            skin: None,
            tombstone: TombstoneMask::SOLID,
            owner: owner.map(ConnId),
            level_ack: LevelAck::Ok,
        };
        let lobby = |seats: Vec<LobbySeat>| LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(0),
            config: MatchConfig::duel(),
            level: None,
            llm_think_s: 120,
            seats,
            started: false,
        };

        // 1) Lobby row shift from another player leaving: [Host, Alice, Bob, Carol] -> [Host, Bob, Carol].
        // Row 2 Team pauses for 600 ms while row 0 Team stays enabled; Kick itself takes no rest
        // (its target still changes so press-time binding cancels a held press, and the server's
        // `Moved.by` rejects stale clicks from someone else's leave).
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 10);
            let initial = lobby(vec![
                seat("Host", SeatKind::Human, 0, Some(1)),
                seat("Alice", SeatKind::Human, 1, Some(2)),
                seat("Bob", SeatKind::Human, 2, Some(3)),
                seat("Carol", SeatKind::Human, 3, Some(4)),
            ]);
            m.update(UiAction::RoomJoined {
                lobby: Box::new(initial),
                seat: Some(SeatId(0)),
            });
            let kick2 = ids::BTN_LOBBY_KICK.at(2).unwrap();
            let team2 = ids::BTN_LOBBY_TEAM.at(2).unwrap();
            let team0 = ids::BTN_LOBBY_TEAM.at(0).unwrap();
            let before_target = m.view().nodes[&kick2].target.clone();
            assert!(before_target.is_some());
            assert!(m.view().nodes[&kick2].enabled);
            assert_eq!(m.view().nodes[&kick2].label, "Kick");
            assert_eq!(m.view().nodes[&team2].label, "Bob");

            let after_leave = lobby(vec![
                seat("Host", SeatKind::Human, 0, Some(1)),
                seat("Bob", SeatKind::Human, 2, Some(3)),
                seat("Carol", SeatKind::Human, 3, Some(4)),
            ]);
            m.update(UiAction::LobbyChanged(Box::new(after_leave)));
            let v = m.view();
            assert_eq!(v.nodes[&team2].label, "Carol");
            assert_ne!(
                v.nodes[&kick2].target, before_target,
                "row 2 Kick target must change when Carol shifts into Bob's row"
            );
            assert!(
                v.nodes[&kick2].enabled,
                "btn.lobby.kick.* takes no rest so rapid bot removal stays responsive"
            );
            assert!(
                !v.nodes[&team2].enabled,
                "row 2 Team must pause when Carol shifts into Bob's row"
            );
            assert!(
                v.nodes[&team0].enabled,
                "row 0 Team did not move and must stay enabled"
            );

            m.update(UiAction::Tick { dt_ms: 300 });
            assert!(!m.view().nodes[&team2].enabled);
            m.update(UiAction::Tick { dt_ms: 300 });
            assert!(m.view().nodes[&team2].enabled);
        }

        // 2) Two identically named bots shifting up when Alice leaves still change row 2's target
        // (guarding a held Kick press) and pause row 2 Team.
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 11);
            let initial = lobby(vec![
                seat("Host", SeatKind::Human, 0, Some(1)),
                seat("Alice", SeatKind::Human, 1, Some(2)),
                seat("Easy Bot", SeatKind::Bot(BotKind::Easy), 2, Some(1)),
                seat("Easy Bot", SeatKind::Bot(BotKind::Easy), 3, Some(1)),
            ]);
            m.update(UiAction::RoomJoined {
                lobby: Box::new(initial),
                seat: Some(SeatId(0)),
            });
            let kick2 = ids::BTN_LOBBY_KICK.at(2).unwrap();
            let team2 = ids::BTN_LOBBY_TEAM.at(2).unwrap();
            let before_target = m.view().nodes[&kick2].target.clone();
            assert!(m.view().nodes[&kick2].enabled);

            let after_leave = lobby(vec![
                seat("Host", SeatKind::Human, 0, Some(1)),
                seat("Easy Bot", SeatKind::Bot(BotKind::Easy), 2, Some(1)),
                seat("Easy Bot", SeatKind::Bot(BotKind::Easy), 3, Some(1)),
            ]);
            m.update(UiAction::LobbyChanged(Box::new(after_leave)));
            assert_ne!(
                m.view().nodes[&kick2].target,
                before_target,
                "row 2 Kick target must change even when two bots share the same name"
            );
            assert!(
                !m.view().nodes[&team2].enabled,
                "row 2 Team must pause even when two bots share the same name"
            );
        }

        // 3) Per-row spellbook select whose occupant changes while remaining enabled pauses and
        // rejects UiAction::Select during the pause.
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 12);
            let initial = lobby(vec![
                seat("Host", SeatKind::Human, 0, Some(1)),
                seat("Alice", SeatKind::Human, 1, None),
                seat("Bob", SeatKind::Human, 2, Some(3)),
            ]);
            m.update(UiAction::RoomJoined {
                lobby: Box::new(initial),
                seat: Some(SeatId(1)),
            });
            let sel1 = ids::SELECT_LOBBY_SPELLBOOK.at(1).unwrap();
            assert!(m.view().nodes[&sel1].enabled);
            let opt = m.options(&sel1)[1].0.clone();

            let after_leave = lobby(vec![
                seat("Host", SeatKind::Human, 0, Some(1)),
                seat("Bob", SeatKind::Human, 2, Some(3)),
            ]);
            m.update(UiAction::LobbyChanged(Box::new(after_leave)));
            assert!(
                !m.view().nodes[&sel1].enabled,
                "select.lobby.spellbook.1 must pause when Bob shifts into row 1"
            );
            let out = m.update(UiAction::Select {
                id: sel1.clone(),
                option: opt,
            });
            assert!(
                !out.iter()
                    .any(|e| matches!(e, UiEffect::Lobby(LobbyOp::SetSpellbook { .. }))),
                "select during pause must not choose for Bob: {out:?}"
            );
        }

        // 4) Party list with two friends sharing the exact same display name ("Guest"):
        // when member 2 leaves and member 3 slides into row 1, Promote/Kick still pause.
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 13);
            let party_of = |members: &[(u16, &str)]| PartyState {
                code: PartyCode("23456789ABCDE".into()),
                leader: MemberId(1),
                members: members
                    .iter()
                    .map(|&(id, name)| PartyMember {
                        id: MemberId(id),
                        name: name.into(),
                        online: true,
                        presence: Presence::InLab,
                    })
                    .collect(),
                open: true,
                members_can_launch: true,
                lab: None,
                practice: None,
                game: None,
                watchable: false,
                live_watch: None,
            };
            m.update(UiAction::Party(crate::PartyUiEvent::Welcome {
                member_id: MemberId(1),
                state: Box::new(party_of(&[(1, "Ada"), (2, "Guest"), (3, "Guest")])),
            }));
            m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
            m.update(UiAction::Click(ids::BTN_PARTY_OPEN.id()));
            let promote1 = ids::BTN_PARTY_PROMOTE.at(1).unwrap();
            let kick1 = ids::BTN_PARTY_KICK.at(1).unwrap();
            assert!(m.view().nodes[&promote1].enabled && m.view().nodes[&kick1].enabled);

            m.update(UiAction::Party(crate::PartyUiEvent::State(Box::new(
                party_of(&[(1, "Ada"), (3, "Guest")]),
            ))));
            assert!(
                !m.view().nodes[&promote1].enabled && !m.view().nodes[&kick1].enabled,
                "same-name party member shift must still pause Promote/Kick via target"
            );
            m.update(UiAction::Tick { dt_ms: 600 });
            assert!(m.view().nodes[&promote1].enabled && m.view().nodes[&kick1].enabled);
            let out = m.update(UiAction::Click(kick1));
            assert!(
                out.iter()
                    .any(|e| matches!(e, UiEffect::Party(crate::PartyOp::Kick(MemberId(3))))),
                "party kick after pause must target member 3: {out:?}"
            );
        }

        // 5) Host kicks three bots on row 1 at 0, 250, and 500 ms: all three go, and row 1 Team
        // does not pause after the host's own kick.
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 14);
            let mut seats = vec![
                seat("Host", SeatKind::Human, 0, Some(1)),
                seat("Easy Bot", SeatKind::Bot(BotKind::Easy), 1, Some(1)),
                seat("Tactical Bot", SeatKind::Bot(BotKind::Tactical), 2, Some(1)),
                seat("Easy Bot", SeatKind::Bot(BotKind::Easy), 3, Some(1)),
            ];
            m.update(UiAction::RoomJoined {
                lobby: Box::new(lobby(seats.clone())),
                seat: Some(SeatId(0)),
            });
            let kick1 = ids::BTN_LOBBY_KICK.at(1).unwrap();
            let team1 = ids::BTN_LOBBY_TEAM.at(1).unwrap();
            for step in 0..3 {
                if step > 0 {
                    m.update(UiAction::Tick { dt_ms: 250 });
                }
                let out = m.update(UiAction::Click(kick1.clone()));
                assert!(
                    out.iter()
                        .any(|e| matches!(e, UiEffect::Lobby(LobbyOp::Kick(SeatId(1))))),
                    "bot kick {step} at {} ms must fire: {out:?}",
                    step * 250
                );
                seats.remove(1);
                m.update(UiAction::LobbyChanged(Box::new(lobby(seats.clone()))));
                if seats.len() > 1 {
                    assert!(
                        m.view().nodes[&team1].enabled,
                        "host's own kick must not pause shifted row 1 Team"
                    );
                }
            }
            assert_eq!(seats.len(), 1);
        }

        // 6) Party leader kicks three members on row 1 at 0, 250, and 500 ms: all three go
        // (while unsolicited departures in case 4 still pause for 600 ms).
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 15);
            let mut members = vec![(1u16, "Ada"), (2, "Bob"), (3, "Carol"), (4, "Dan")];
            let party_of = |members: &[(u16, &str)]| PartyState {
                code: PartyCode("23456789ABCDE".into()),
                leader: MemberId(1),
                members: members
                    .iter()
                    .map(|&(id, name)| PartyMember {
                        id: MemberId(id),
                        name: name.into(),
                        online: true,
                        presence: Presence::InLab,
                    })
                    .collect(),
                open: true,
                members_can_launch: true,
                lab: None,
                practice: None,
                game: None,
                watchable: false,
                live_watch: None,
            };
            m.update(UiAction::Party(crate::PartyUiEvent::Welcome {
                member_id: MemberId(1),
                state: Box::new(party_of(&members)),
            }));
            m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
            m.update(UiAction::Click(ids::BTN_PARTY_OPEN.id()));
            let kick1 = ids::BTN_PARTY_KICK.at(1).unwrap();
            for (step, expected) in [2u16, 3, 4].into_iter().enumerate() {
                if step > 0 {
                    m.update(UiAction::Tick { dt_ms: 250 });
                }
                let out = m.update(UiAction::Click(kick1.clone()));
                assert!(
                    out.iter()
                        .any(|e| matches!(e, UiEffect::Party(crate::PartyOp::Kick(MemberId(id))) if *id == expected)),
                    "party kick {step} at {} ms must target member {expected}: {out:?}",
                    step * 250
                );
                members.remove(1);
                m.update(UiAction::Party(crate::PartyUiEvent::State(Box::new(
                    party_of(&members),
                ))));
            }
            assert_eq!(members.len(), 1);
        }
    }
}

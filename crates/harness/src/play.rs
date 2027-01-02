//! Headless matches with agent seats (tech §5.4 `artificers-cli run`): `content::local_start` →
//! `content::resolve` → `Sim::new` → `proto::Lockstep`, every seat driven by an
//! [`agent::Controller`]. The sequencer is a local echo (each input batch the client sends
//! becomes the next log entry, as `RoomCore` would log it for the owning seat), so the match runs
//! through the same lockstep reader, hashing and hash trail as an online one.
//!
//! After the match the log is replayed into a fresh observer `Lockstep` and its trail compared
//! (INV-1, same build).

use std::sync::Arc;

use agent::{Bot, BotKind, Controller, EventLog, MatchInfo};
use proto::{ClientMsg, Lockstep, LogEntry, TurnHash};
use sim::{MatchConfig, MatchInit, Needs, Outcome, SeatId, Sim, SimEvent, Spellbook, TeamId};

/// What drives a seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatKind {
    Bot(BotKind),
    /// Passes every turn (a baseline and a softlock probe).
    Pass,
}

impl SeatKind {
    /// `bot:easy`, `bot:tactical`, `pass`.
    pub fn parse(s: &str) -> Result<SeatKind, String> {
        match s {
            "pass" | "bot:pass" => Ok(SeatKind::Pass),
            _ => s
                .strip_prefix("bot:")
                .and_then(BotKind::parse)
                .map(SeatKind::Bot)
                .ok_or_else(|| format!("unknown seat kind {s:?} (bot:easy, bot:tactical, pass)")),
        }
    }
}

/// One match to run.
#[derive(Clone, Debug)]
pub struct MatchSpec {
    pub map: String,
    pub seed: u64,
    pub seats: Vec<SeatKind>,
    /// Spellbook per seat by name (`Geoclast`, `Ignis`, `Vial`, `Volta`); `None` = the default book.
    pub books: Vec<Option<String>>,
    /// Seats take turns in joining this many teams; `None` = everyone for themselves.
    pub teams: Option<u8>,
    pub config: MatchConfig,
    /// Hard stop, in ticks: reaching it is a softlock.
    pub max_ticks: u32,
}

impl MatchSpec {
    pub fn duel(map: &str, seed: u64, p1: SeatKind, p2: SeatKind) -> MatchSpec {
        MatchSpec {
            map: map.into(),
            seed,
            seats: vec![p1, p2],
            books: vec![None, None],
            teams: None,
            config: MatchConfig::duel(),
            max_ticks: 400_000,
        }
    }
}

/// What happened.
#[derive(Clone, Debug)]
pub struct MatchReport {
    pub outcome: Option<Outcome>,
    pub ticks: u32,
    pub turns: u32,
    pub rounds: u16,
    pub trail: Vec<TurnHash>,
    /// What a room would have logged, without its `Start`.
    pub log: Vec<LogEntry>,
    /// Final artificer states.
    pub artificers: Vec<sim::ArtificerView>,
    /// Per seat: casts, passes, steps that failed, inputs the sim rejected.
    pub seats: Vec<SeatStats>,
    /// The log replayed into a fresh observer gave the same trail.
    pub replay_matches: bool,
    pub events: EventLog,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeatStats {
    pub casts: u32,
    pub passes: u32,
    pub failed_steps: u32,
    pub rejected_inputs: u32,
}

/// The shipped content compiled, and its spellbooks.
pub fn content() -> Result<(Arc<sim::Tables>, Vec<Spellbook>), String> {
    type Compiled = (Arc<sim::Tables>, Vec<Spellbook>);
    static CACHE: std::sync::OnceLock<Result<Compiled, String>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            let set =
                content::load(&content::builtin::files()).map_err(|e| format!("content: {e:?}"))?;
            let tables = content::compile(&set).map_err(|e| format!("content: {e:?}"))?;
            let books = content::starter::books(&tables)?
                .into_iter()
                .map(|(b, _)| b)
                .collect();
            Ok((Arc::new(tables), books))
        })
        .clone()
}

/// Builds the match the way a local game does.
pub fn start(spec: &MatchSpec) -> Result<(Arc<sim::Tables>, MatchInit, Sim), String> {
    let (tables, books) = content()?;
    let levels = content::builtin::levels().map_err(|e| format!("levels: {e:?}"))?;
    let Some((_, level)) = levels.iter().find(|(id, _)| *id == spec.map) else {
        let ids: Vec<&str> = levels.iter().map(|(id, _)| *id).collect();
        return Err(format!(
            "unknown map {:?}; maps: {}",
            spec.map,
            ids.join(", ")
        ));
    };
    let mut seats = Vec::new();
    for (i, _) in spec.seats.iter().enumerate() {
        let book = match spec.books.get(i).cloned().flatten() {
            None => tables.default_spellbook.clone(),
            Some(name) => books
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(&name))
                .cloned()
                .ok_or_else(|| format!("unknown spellbook {name:?}"))?,
        };
        seats.push(content::LocalSeat {
            team: TeamId(match spec.teams {
                Some(n) => (i % usize::from(n.max(1))) as u8,
                None => u8::try_from(i).map_err(|_| "too many seats")?,
            }),
            spellbook: book,
            skin: None,
        });
    }
    let (start, blobs) = content::local_start(spec.seed, spec.config.clone(), level, &seats)
        .map_err(|e| format!("local_start: {e:?}"))?;
    let init = content::resolve(&start, &blobs, &tables).map_err(|e| format!("resolve: {e:?}"))?;
    let sim = Sim::new(tables.clone(), &init).map_err(|e| format!("Sim::new: {e:?}"))?;
    Ok((tables, init, sim))
}

/// Runs a match to its end (or `max_ticks`). `on_tick` sees the sim after every tick that ran
/// with the events of that tick (for `artificers-cli observe` and tests).
pub fn run(
    spec: &MatchSpec,
    mut on_tick: impl FnMut(&Sim, &[SimEvent], &EventLog) -> bool,
) -> Result<MatchReport, String> {
    let (tables, init, sim) = start(spec)?;
    let info = MatchInfo::from_init(&init);
    let n = spec.seats.len();
    let all: Vec<SeatId> = (0..n).map(|i| SeatId(i as u8)).collect(); // ≤ 6
    let mut ls = Lockstep::new(sim.clone(), 0, all.clone());
    let mut ctls: Vec<Controller> = all.iter().map(|&s| Controller::new(s)).collect();
    let bots: Vec<Option<Bot>> = spec
        .seats
        .iter()
        .zip(&all)
        .map(|(k, &s)| match k {
            SeatKind::Bot(kind) => Some(Bot::new(*kind, s)),
            SeatKind::Pass => None,
        })
        .collect();
    let mut stats = vec![SeatStats::default(); n];
    let mut log = EventLog::for_match(&tables, &init);
    let mut events = Vec::new();
    let mut outbox = Vec::new();
    let mut seq: u32 = 1;
    let mut stopped = false;
    loop {
        events.clear();
        let turn_before = ls.sim().turn().turn;
        let ran = ls.advance(1, &mut events);
        if ran > 0 {
            log.push(&tables, turn_before, &events);
            if !on_tick(ls.sim(), &events, &log) {
                stopped = true;
                break;
            }
        }
        let mut acted = false;
        if let Some(seat) = ls.local_turn() {
            let i = usize::from(seat.0);
            let s = ls.sim().clone();
            if ctls[i].wants_plan(&s) {
                let plan = match bots[i] {
                    Some(b) => b.plan(&s, &info),
                    None => agent::TurnPlan {
                        steps: vec![agent::Step::EndTurn],
                    },
                };
                ctls[i].set_plan(&s, &plan);
            }
            let input = ctls[i].input(&s, &info);
            if let Some(a) = input.act {
                match a {
                    sim::Act::Cast { .. } | sim::Act::CastStroke { .. } => stats[i].casts += 1,
                    sim::Act::EndTurn if s.turn().phase == sim::TurnPhase::Action => {
                        stats[i].passes += 1;
                    }
                    _ => {}
                }
            }
            let turn_before = s.turn().turn;
            // A bot may mean to stop short of where it heads: it rehearsed that.
            let failures = |c: &Controller| {
                let failed = c.reports().iter().filter(|r| !r.ok && !r.partial);
                failed.count()
            };
            let reports_before = failures(&ctls[i]);
            events.clear();
            if ls.push_local(input, &mut events) {
                acted = true;
                ctls[i].observe(&events);
                stats[i].rejected_inputs += events
                    .iter()
                    .filter(|e| matches!(e, SimEvent::InputRejected { .. }))
                    .count() as u32; // small
                let failed = failures(&ctls[i]);
                stats[i].failed_steps += failed.saturating_sub(reports_before) as u32; // small
                log.push(&tables, turn_before, &events);
                if !on_tick(ls.sim(), &events, &log) {
                    stopped = true;
                    break;
                }
            }
        }
        // The local echo sequencer.
        ls.drain_outgoing(&mut outbox);
        for m in outbox.drain(..) {
            if let ClientMsg::Input { seat, turn, frames } = m {
                ls.on_log(seq, LogEntry::Input { seat, turn, frames })
                    .map_err(|e| format!("lockstep refused its own input: {e:?}"))?;
                seq += 1;
            }
        }
        if ls.outcome().is_some() && ls.caught_up() {
            break;
        }
        if ls.sim().tick_count() >= spec.max_ticks {
            break;
        }
        if ran == 0 && !acted && ls.local_turn().is_none() {
            // Nothing can move: no input wanted, no free-run tick possible.
            if matches!(ls.sim().needs(), Needs::Finished(_)) {
                break;
            }
            return Err(format!(
                "stalled at tick {} needs {:?}",
                ls.sim().tick_count(),
                ls.sim().needs()
            ));
        }
    }
    // Settle the last hash.
    let mut tail = Vec::new();
    ls.advance(0, &mut tail);
    let trail = ls.hash_trail().to_vec();
    let replay_matches = stopped || {
        let mut obs = Lockstep::new(sim, 0, Vec::new());
        for (k, e) in ls.log().iter().enumerate() {
            obs.on_log(k as u32 + 1, e.clone()) // < 2^32 entries
                .map_err(|e| format!("replay: {e:?}"))?;
        }
        obs.advance(u32::MAX, &mut Vec::new());
        obs.verify_trail(&trail).is_ok() && obs.hash_trail().len() == trail.len()
    };
    let t = ls.sim().turn();
    Ok(MatchReport {
        outcome: ls.outcome(),
        ticks: ls.sim().tick_count(),
        turns: t.turn + 1,
        rounds: t.round,
        trail,
        log: ls.log().to_vec(),
        artificers: ls.sim().artificers(),
        seats: stats,
        replay_matches,
        events: log,
    })
}

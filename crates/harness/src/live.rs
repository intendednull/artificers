//! Headless Live Trial (`live-and-wego-spec.md` §2, Live-4): every seat is driven by the
//! reactive [`agent::LiveBot`] through `Sim::tick_multi`, the same per-tick inputs a client
//! would send. Reports the outcome, per-seat activity, lives and a state-hash trail every
//! [`HASH_EVERY`] ticks (the cadence of the room's `LiveHash` quorum), and checks the invariants
//! every tick.

use agent::{LiveBot, MatchInfo};
use sim::{ArtificerId, MatchMode, Needs, Outcome, SeatId, Sim, SimEvent, TickInput};

use crate::play::{MatchSpec, SeatKind, start};

/// Hash cadence, matching `proto::LIVE_HASH_INTERVAL_TICKS`.
pub const HASH_EVERY: u32 = 120;

/// What one headless Live Trial did.
#[derive(Clone, Debug, Default)]
pub struct LiveReport {
    pub outcome: Option<Outcome>,
    pub ticks: u32,
    /// `(tick, state_hash)` every [`HASH_EVERY`] ticks and at the end.
    pub trail: Vec<(u32, u64)>,
    pub seats: Vec<LiveSeat>,
    pub knockouts: u32,
    pub respawns: u32,
    /// Respawns placed by a seat's `Act::Respawn` pick rather than the fallback.
    pub picked_respawns: u32,
    pub explosions: u32,
    /// Ticks spent with Sudden Death active.
    pub sudden_death_ticks: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveSeat {
    pub casts: u32,
    pub rejected: u32,
    pub damage_dealt: u32,
    pub knockouts_taken: u32,
    pub lives_left: u8,
}

/// Runs `spec` as a Live Trial to its end or `spec.max_ticks`. `on_tick` may stop it early.
pub fn run_live(
    spec: &MatchSpec,
    mut on_tick: impl FnMut(&Sim, &[SimEvent]) -> bool,
) -> Result<LiveReport, String> {
    let mut spec = spec.clone();
    spec.config.mode = MatchMode::Live;
    let (_, init, mut sim) = start(&spec)?;
    let info = MatchInfo::from_init(&init);
    let n = spec.seats.len();
    let mut bots: Vec<Option<LiveBot>> = spec
        .seats
        .iter()
        .enumerate()
        .map(|(i, k)| match k {
            SeatKind::Bot(kind) => Some(LiveBot::new(*kind, SeatId(i as u8))), // ≤ 6
            SeatKind::Pass => None,
        })
        .collect();
    let owner: Vec<Option<usize>> = (0..16u8)
        .map(|id| {
            sim.artificers()
                .iter()
                .find(|w| w.id == ArtificerId(id))
                .and_then(|w| w.seat)
                .map(|s| usize::from(s.0))
        })
        .collect();
    let mut report = LiveReport {
        seats: vec![LiveSeat::default(); n],
        ..LiveReport::default()
    };
    let mut events = Vec::new();
    let mut inputs = vec![TickInput::default(); n];
    while sim.tick_count() < spec.max_ticks {
        if let Needs::Finished(o) = sim.needs() {
            report.outcome = Some(o);
            break;
        }
        for (i, input) in inputs.iter_mut().enumerate() {
            *input = bots[i]
                .as_mut()
                .map_or_else(TickInput::default, |b| b.input(&sim, &info));
        }
        events.clear();
        sim.tick_multi(&inputs, &mut events);
        sim.check_actors()
            .map_err(|e| format!("tick {}: actor invariant: {e}", sim.tick_count()))?;
        for e in &events {
            match *e {
                SimEvent::Cast { artificer, .. } => {
                    if let Some(s) = owner.get(usize::from(artificer.0)).copied().flatten() {
                        report.seats[s].casts += 1;
                    }
                }
                SimEvent::InputRejected { seat, .. } => {
                    if let Some(s) = report.seats.get_mut(usize::from(seat.0)) {
                        s.rejected += 1;
                    }
                }
                SimEvent::Damage { amount, by, .. } => {
                    if let Some(s) = by.and_then(|b| report.seats.get_mut(usize::from(b.0))) {
                        s.damage_dealt += u32::from(amount);
                    }
                }
                SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. } => {
                    report.knockouts += 1;
                    if let Some(s) = owner.get(usize::from(artificer.0)).copied().flatten() {
                        report.seats[s].knockouts_taken += 1;
                    }
                }
                SimEvent::Respawned { fallback, .. } => {
                    report.respawns += 1;
                    report.picked_respawns += u32::from(!fallback);
                }
                SimEvent::Explosion { .. } => report.explosions += 1,
                _ => {}
            }
        }
        if sim.turn().sudden_death {
            report.sudden_death_ticks += 1;
        }
        if sim.tick_count() % HASH_EVERY == 0 {
            report.trail.push((sim.tick_count(), sim.state_hash()));
        }
        if !on_tick(&sim, &events) {
            break;
        }
    }
    if report.outcome.is_none()
        && let Needs::Finished(o) = sim.needs()
    {
        report.outcome = Some(o);
    }
    report.ticks = sim.tick_count();
    report.trail.push((sim.tick_count(), sim.state_hash()));
    for w in sim.artificers() {
        if let (Some(seat), Some(life)) = (w.seat, sim.live_life(w.id))
            && let Some(s) = report.seats.get_mut(usize::from(seat.0))
        {
            s.lives_left = life.lives;
        }
    }
    Ok(report)
}

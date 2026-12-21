//! Live Trial on the client (`live-and-wego-spec.md` §2.1, Live-3): every seat moves, aims and
//! casts at once. The room's sequencer owns the clock. This client samples its human and bot
//! seats at 60 Hz, sends them as `LiveInput`, and simulates only logged bundles through a small
//! adaptive jitter buffer. There is no speculation and no rollback, so the turn-based driver's
//! `push_local` path is never used here.

use bevy::platform::time::Instant;

use agent::LiveBot;
use proto::{LobbyState, SeatKind};
use sim::{Act, ArtificerId, MatchInit, MatchMode, SeatId, Sim, TickInput};
use ui::HudLive;

use super::{CATCHUP_SLICE_MS, HumanFrame, MAX_CATCHUP_TICKS, Net, agent_bot_kind};

/// Samples a frame may produce (a slow frame does not burst-send inputs).
const MAX_SAMPLES: u32 = 4;
/// Target jitter buffer in ticks (§2.1: adaptive 2–6).
const TARGET_BUFFER: u32 = 3;
/// Beyond this backlog the client catches up in time slices instead of pacing.
const CATCHUP_BACKLOG: u32 = 12;
/// More than 10 s behind the sequencer shows "catching up" and holds local input (§2.1).
pub(crate) const CATCHING_UP_TICKS: u32 = 10 * sim::TICKS_PER_SECOND;

/// Reactive bots for the bot seats `local` drives, in a Live Trial only.
pub(super) fn bots_for(init: &MatchInit, l: &LobbyState, local: &[SeatId]) -> Vec<Option<LiveBot>> {
    l.seats
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let seat = SeatId(i as u8); // ≤ MAX_SEATS
            match s.kind {
                SeatKind::Bot(k)
                    if init.config.mode == MatchMode::Live && local.contains(&seat) =>
                {
                    agent_bot_kind(k).map(|kind| LiveBot::new(kind, seat))
                }
                _ => None,
            }
        })
        .collect()
}

/// Catch-up time per frame: three quarters of the frame, between the turn-based slice
/// (12 ms) and 120 ms.
fn catchup_slice_ms(dt_ms: u32) -> u64 {
    (u64::from(dt_ms) * 3 / 4).clamp(CATCHUP_SLICE_MS, 120)
}

/// Whole seconds left on a tick timer, rounded up, for the dock (`0` = ready).
pub(super) fn whole_seconds(ticks: u16) -> u8 {
    ticks.div_ceil(sim::TICKS_PER_SECOND as u16).min(255) as u8 // ≤ 255
}

/// Live Trial timers for the dock seat. `None` outside a Live Trial.
pub(super) fn hud_live(
    sim: &Sim,
    seat: Option<SeatId>,
    dock: Option<ArtificerId>,
) -> Option<HudLive> {
    if !is_live_trial(sim) {
        return None;
    }
    let me = dock.or_else(|| {
        let seat = seat?;
        sim.artificers()
            .iter()
            .find(|w| w.seat == Some(seat))
            .map(|w| w.id)
    });
    let (slot_ticks, swift_ticks, recovery_ticks) =
        me.and_then(|id| sim.live_cooldowns(id)).unwrap_or_default();
    let life = me.and_then(|id| sim.live_life(id));
    Some(HudLive {
        slot_ticks,
        swift_ticks,
        recovery_ticks,
        sudden_death_in: sim.live_sudden_death_in(),
        sudden_death: sim.turn().sudden_death,
        down_ticks: life.and_then(|l| (l.down > 0).then_some(l.down)),
        shield_ticks: life.map_or(0, |l| l.shield),
        lives: life.map_or(0, |l| l.lives),
    })
}

/// Lives on the post-match card: a respawned Artificer has its full HP to lose again, and only
/// an Artificer with no life left is out.
pub(super) fn settle_lives(score: &mut super::Scorecard, sim: &Sim, events: &[sim::SimEvent]) {
    for e in events {
        if let sim::SimEvent::Respawned { artificer, .. } = *e
            && let Some(hp) = score.artificer_hp.get_mut(usize::from(artificer.0))
        {
            *hp = sim
                .artificers()
                .iter()
                .find(|w| w.id == artificer)
                .map_or(0, |w| w.hp);
        }
    }
    for w in sim.artificers() {
        if let (Some(seat), Some(life)) = (w.seat, sim.live_life(w.id))
            && life.lives > 0
            && let Some(row) = score.stats.get_mut(usize::from(seat.0))
        {
            row.out_at = None;
        }
    }
}

/// Whether `sim` is a Live Trial (not the open Lab sandbox, which has its own driver).
pub(crate) fn is_live_trial(sim: &Sim) -> bool {
    sim.is_live() && !sim.is_open_sandbox()
}

impl Net {
    /// A Live Trial is running in this tab's room session.
    pub(crate) fn is_live_match(&self) -> bool {
        self.sandbox.is_none()
            && self
                .session
                .lockstep()
                .is_some_and(|ls| is_live_trial(&ls.sim().world))
    }

    pub(super) fn step_live(&mut self, dt_ms: u32, human: &mut HumanFrame) {
        // A room in this tab can hold still: its sequencer reads this clock.
        if self.paused && !self.is_remote() {
            self.now = self.now.saturating_sub(u64::from(dt_ms));
            self.pump();
            return;
        }
        let elapsed = {
            let Some(m) = self.m.as_mut() else {
                return;
            };
            let units = m.live_units + dt_ms.min(250) * sim::TICKS_PER_SECOND;
            m.live_units = units % 1000;
            units / 1000
        };
        let samples = elapsed.min(MAX_SAMPLES);
        self.pump();
        self.advance_live(elapsed, dt_ms);
        if !self.catching_up() {
            self.sample_live(samples, human);
        }
        if let Some(ls) = self.session.lockstep_mut() {
            ls.flush_live_inputs();
        }
        self.pump();
    }

    /// Runs logged bundles: at least the ticks this frame's time produced while the buffer
    /// sits near its target, faster when it grows, and time-sliced catch-up after a stall or a
    /// reconnect. A slow frame earns a longer slice, so a slow device converges instead of
    /// drifting ever further behind the sequencer.
    fn advance_live(&mut self, elapsed: u32, dt_ms: u32) {
        let Some(ls) = self.session.lockstep() else {
            return;
        };
        let buffered = ls.live_buffered_ticks();
        if buffered == 0 {
            return;
        }
        let catchup = buffered > CATCHUP_BACKLOG;
        let budget = if catchup {
            buffered.min(MAX_CATCHUP_TICKS)
        } else {
            ls.recommended_live_step(TARGET_BUFFER)
                .max(elapsed)
                .min(buffered)
        };
        let start = Instant::now();
        let mut ran = 0;
        while ran < budget {
            let Some(ls) = self.session.lockstep_mut() else {
                break;
            };
            let turn_before = ls.sim().turn().turn;
            let mut ev = Vec::new();
            let tick_t0 = Instant::now();
            if ls.advance(1, &mut ev) == 0 {
                break;
            }
            self.max_tick_ns = self.max_tick_ns.max(tick_t0.elapsed().as_nanos() as u64);
            ran += 1;
            // Present only the freshest ticks of a backlog; never burst-play it all.
            let behind = catchup && budget - ran >= 8;
            self.record(turn_before, ev, behind);
            if catchup && start.elapsed().as_millis() >= u128::from(catchup_slice_ms(dt_ms)) {
                break;
            }
        }
    }

    /// One input per 60 Hz sample for each seat this client drives. A cast, stroke or Swift
    /// rides the first sample only, so a frame never repeats an action.
    fn sample_live(&mut self, samples: u32, human: &mut HumanFrame) {
        if samples == 0 {
            return;
        }
        let Some(local) = self.m.as_ref().map(|m| m.local.clone()) else {
            return;
        };
        // One keyboard drives one Artificer. Any other local human seat stands idle.
        let me = self.local_human_seat();
        for seat in local {
            if self.human_seat(seat) {
                if Some(seat) != me {
                    continue;
                }
                let act = self.human_act(human);
                for k in 0..samples {
                    let frame = TickInput {
                        buttons: human.buttons,
                        aim: human.aim,
                        act: if k == 0 { act } else { None },
                    };
                    if let Some(ls) = self.session.lockstep_mut() {
                        ls.push_live_input(seat, frame);
                    }
                }
                continue;
            }
            let i = usize::from(seat.0);
            let (Some(ls), Some(m)) = (self.session.lockstep_mut(), self.m.as_mut()) else {
                continue;
            };
            let Some(bot) = m.live_bots.get_mut(i).and_then(Option::as_mut) else {
                continue;
            };
            let input = bot.input(&ls.sim().world, &m.info);
            for k in 0..samples {
                let frame = TickInput {
                    act: if k == 0 { input.act } else { None },
                    ..input
                };
                ls.push_live_input(seat, frame);
            }
        }
    }

    /// The local player's down Artificer while its Live Trial respawn pick window is open.
    pub(crate) fn local_pick(&self) -> Option<sim::ArtificerId> {
        if !self.is_live_match() || self.catching_up() {
            return None;
        }
        let seat = self.local_human_seat()?;
        let sim = self.sim()?;
        sim.artificers()
            .iter()
            .find(|w| w.seat == Some(seat) && sim.live_pick_open(w.id))
            .map(|w| w.id)
    }

    /// The game bridge's view of the local respawn pick (two-tab and walk checks): whether the
    /// window is open, the local Artificer's centre, the map size, and the camera.
    pub(super) fn bridge_respawn(&self) -> serde_json::Value {
        let Some(sim) = self.sim().filter(|_| self.is_live_match()) else {
            return serde_json::Value::Null;
        };
        let seat = self.local_human_seat();
        let me = sim
            .artificers()
            .into_iter()
            .find(|w| w.seat.is_some() && w.seat == seat);
        let view = crate::respawn_pick::pick_view();
        let (sent, sent_at, sent_cell) = crate::respawn_pick::picks_sent();
        // The sim's own candidates (`Sim::respawn_spots`) while the window is open, so a walk
        // can pick a spot it knows is valid.
        let mut spots = Vec::new();
        if let Some(id) = self.local_pick() {
            sim.respawn_spots(id, &mut spots);
        }
        let placement = me.and_then(|w| {
            self.session
                .lockstep()?
                .sim()
                .last_placement
                .get(usize::from(w.id.0))
                .copied()
                .flatten()
        });
        serde_json::json!({
            "down": me.and_then(|w|sim.live_life(w.id)).map(|life|life.down),
            "placement": placement.map(|(tick,fallback)| serde_json::json!({"tick":tick, "fallback":fallback})),
            "open": self.local_pick().is_some(),
            "alive": me.is_some_and(|w| w.alive),
            "me": me.map(|w| [w.pos.x, w.pos.y]),
            "map": [sim.size().0, sim.size().1],
            "spots": spots.iter().map(|s| [s.x, s.y]).collect::<Vec<_>>(),
            "sent": {"count": sent, "screen": sent_at.map(|p| [p.x, p.y]), "cell": sent_cell.map(|c| [c.0, c.1])},
            "view": view.map(|(c, ppc, v)| serde_json::json!({
                "center": [c.x, c.y], "ppc": ppc, "size": [v.x, v.y],
            })),
        })
    }

    /// Sends the local player's respawn pick (feet, in cells) with the next live input.
    pub(crate) fn queue_respawn(&mut self, x: u16, y: u16) {
        if self.local_pick().is_some()
            && let Some(m) = self.m.as_mut()
        {
            m.pending = Some(Act::Respawn { x, y });
        }
    }

    /// The local player's one-shot action this frame: a released cast (with its charged power),
    /// a painted stroke, or a Swift. Ending a turn means nothing in real time.
    fn human_act(&mut self, human: &mut HumanFrame) -> Option<Act> {
        human.end_turn = false;
        let m = self.m.as_mut()?;
        let mut act = m.pending.take();
        if act.is_none()
            && let Some((slot, stroke)) = human.stroke.take()
        {
            act = Some(Act::CastStroke { slot, stroke });
        }
        if let (Some(Act::Cast { power, .. }), Some(p)) = (&mut act, human.power.take()) {
            *power = p;
        }
        act.filter(|a| !matches!(a, Act::EndTurn))
    }
}

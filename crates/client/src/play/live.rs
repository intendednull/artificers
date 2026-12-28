//! Live Trial on the client (`live-and-wego-spec.md` §2.1, Live-3): every seat moves, aims and
//! casts at once. The room's sequencer owns the clock. The client sends changes, actions and
//! periodic held controls as `LiveInput` and simulates only logged bundles through a small
//! adaptive jitter buffer. There is no speculation and no rollback, so the turn-based driver's
//! `push_local` path is never used here.

use bevy::platform::time::Instant;

use agent::LiveBot;
use proto::{LobbyState, LogEntry, SeatKind};
use sim::{Act, ArtificerId, MatchInit, MatchMode, SeatId, Sim, TickInput};
use ui::HudLive;

use super::{CATCHUP_SLICE_MS, HumanFrame, MAX_CATCHUP_TICKS, Net, agent_bot_kind};

/// How often the player's own controls go out unchanged. TCP notices a lost message only when
/// a later one is acknowledged, so on this sparse stream the refresh interval is most of the
/// stall: at 166 ms, one lost refresh outlasted the room's hold and stopped a held walk for
/// 100-170 ms, and a lost release ran on as long. At 50 ms the stall (50 ms plus a round trip)
/// ends inside the hold, and a release is recovered sooner too
/// (`docs/handoff/live-trial.md` "Held controls under packet loss").
const PLAYER_REFRESH_MS: u64 = 50;
/// The same for a bot seat, and how often a waiting bot retries its respawn pick. The sequencer
/// holds buttons and aim (never the action) for 15 ticks; ten leaves five for jitter. Bots share
/// the player's connection, so its refreshes also recover their lost messages.
const HOLD_REFRESH_MS: u64 =
    proto::REPEAT_HOLD_TICKS as u64 * 2 * 1000 / (3 * sim::TICKS_PER_SECOND as u64);
/// A bot's turning aim goes out more often than a hold. Every action always carries the exact
/// aim sampled with it.
const AIM_REFRESH_MS: u64 = 100;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SentControls {
    last: Option<(u64, u8, u16)>,
    bot_pick: bool,
}

impl SentControls {
    /// Called once per seat and frame. A tick the room is already repeating
    /// is discarded here and never reappears as a queued sample.
    pub(super) fn update(&mut self, now: u64, input: &TickInput, bot: bool) -> bool {
        let auto_pick = bot && matches!(input.act, Some(Act::Respawn { .. }));
        if let Some((at, buttons, aim)) = self.last {
            let age = now.saturating_sub(at);
            let refresh = if bot {
                HOLD_REFRESH_MS
            } else {
                PLAYER_REFRESH_MS
            };
            if age < refresh {
                // A waiting bot proposes the same action every frame until
                // placement. Retry periodically in case the ground moved.
                if auto_pick && self.bot_pick {
                    return false;
                }
                if input.act.is_none()
                    && input.buttons == buttons
                    && (input.aim == aim || age < AIM_REFRESH_MS)
                {
                    return false;
                }
            }
        }
        self.last = Some((now, input.buttons, input.aim));
        self.bot_pick = auto_pick;
        true
    }
}

/// The local player's input as the early path (`early_input.rs`) sends it between frames.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EarlyInput {
    pub buttons: u8,
    pub aim: u16,
    /// Power for a click cast waiting in `m.pending` (the UI model queues it at 100).
    pub power: Option<u8>,
}

/// How long "Not safe there" stays up. Picking again takes it away at once.
const REFUSED_MS: u32 = 1_500;

/// A human choice belongs to one seat and one knockout. The deadline
/// (sim tick plus ticks remaining) stays fixed while that choice is open.
#[derive(Clone, Debug)]
struct Choice {
    seat: SeatId,
    cell: (u16, u16),
    deadline: u32,
    first_sent: Option<u32>,
    attempts: u16,
    retry_at: u64,
    bundled: Option<u32>,
    refused_at: Option<u32>,
    // Standing bodies at a refusal, after this tick's placements.
    bodies: Vec<(u8, i32, i32)>,
}

impl Choice {
    /// A canonical bundle is a receipt even when this page has not played
    /// it yet. Check the actual cell: a previous click may still be in flight.
    fn read(&mut self, log: &[LogEntry]) {
        let Some(sent) = self.first_sent else { return };
        if self.bundled.is_some() {
            return;
        }
        for entry in log {
            let LogEntry::Bundle {
                first_tick, inputs, ..
            } = entry
            else {
                continue;
            };
            let Some(frames) = inputs.get(usize::from(self.seat.0)) else {
                continue;
            };
            for (i, input) in frames.decode().enumerate() {
                let tick = first_tick.saturating_add(i as u32 + 1);
                if tick > sent
                    && tick <= self.deadline
                    && matches!(input.act, Some(Act::Respawn { x, y }) if (x, y) == self.cell)
                {
                    self.bundled = Some(tick);
                    return;
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PickAnswers {
    choice: Option<Choice>,
    refused: Option<(u16, u16)>,
    left_ms: u32,
}

impl PickAnswers {
    fn refuse(&mut self, cell: (u16, u16)) {
        self.refused = Some(cell);
        self.left_ms = REFUSED_MS;
    }

    fn frame(&mut self, dt_ms: u32, open: bool) {
        self.left_ms = self.left_ms.saturating_sub(dt_ms);
        if self.left_ms == 0 || !open {
            self.refused = None;
        }
    }
}

/// Whoever does nothing at all for this long after a knockout is dropped in by their page, at the
/// place the room would choose for a late player. The room itself waits
/// [`sim::DOWN_TOTAL_TICKS`], twice as long, in which nobody can reach them: standing still won
/// Live Trials that way.
const IDLE_DROP_TICKS: u16 = 5 * sim::TICKS_PER_SECOND as u16;
/// Ticks before the page tries again. Somebody may just have walked there.
const IDLE_RETRY_TICKS: u16 = 30;
/// A page that was not drawn for this many ticks of a knockout was hidden or away. Coming back is
/// doing something: nobody is dropped in the moment they look again.
const IDLE_AWAY_TICKS: u16 = 60;
/// Ticks after which the marker looks again where that would be. Rivals move, and with them the
/// safest place.
const PLACE_TICKS: u16 = 15;

/// Whether the local player has done anything since they were knocked out. It counts in the
/// match's own ticks, and only while the page is drawn: a hidden page leaves it to the room.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct IdleDrop {
    acted: bool,
    /// Ticks the knockout had left on the last drawn frame.
    seen: Option<u16>,
    /// Ticks the knockout had left when the page last picked.
    tried: Option<u16>,
    /// Where the page will put the player, and the ticks the knockout had left when it looked.
    place: Option<(u16, (u16, u16))>,
}

impl IdleDrop {
    /// The connection came back, and a pick that was on its way may never arrive: try again at once.
    pub(crate) fn pick_lost(&mut self) {
        self.tried = None;
    }

    fn due(&self, down: u16) -> bool {
        !self.acted
            && down <= sim::DOWN_TOTAL_TICKS - IDLE_DROP_TICKS
            && self.tried.is_none_or(|at| down + IDLE_RETRY_TICKS <= at)
    }
}

/// Target jitter buffer in ticks (§2.1: adaptive 2–6).
const TARGET_BUFFER: u32 = 3;
/// Beyond this backlog the client catches up in time slices instead of pacing.
const CATCHUP_BACKLOG: u32 = 12;
/// More than 10 s behind the sequencer shows "catching up" and holds local input (§2.1).
pub(crate) const CATCHING_UP_TICKS: u32 = 10 * sim::TICKS_PER_SECOND;

/// How long the jitter buffer's low-water mark is watched before its standing excess drains.
const BUFFER_WINDOW_MS: u32 = 500;

/// Drains the client jitter buffer back to what jitter needs (`docs/handoff/live-netcode-options.md`
/// §1, P2a). The buffer plays one tick per tick once it is near its target, so whatever depth a
/// burst left behind used to stay as delay for the rest of the match. Now, if the buffer never
/// fell below some depth during a whole [`BUFFER_WINDOW_MS`] window, that depth absorbed no
/// jitter: it is played off one extra tick per frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LiveBuffer {
    low: Option<u32>,
    window_ms: u32,
    excess: u32,
}

impl LiveBuffer {
    /// Records this frame's buffered depth; returns the extra ticks to play this frame.
    pub(crate) fn frame(&mut self, buffered: u32, dt_ms: u32) -> u32 {
        self.low = Some(self.low.map_or(buffered, |l| l.min(buffered)));
        self.window_ms = self.window_ms.saturating_add(dt_ms.min(250));
        if self.window_ms >= BUFFER_WINDOW_MS {
            self.excess = self.low.take().unwrap_or(0);
            self.window_ms = 0;
        }
        let extra = self.excess.min(1);
        self.excess -= extra;
        extra
    }
}

/// A reconnected client is replaying the log it missed while its sequencer runs ahead: until a
/// [`SYNC_CALM_MS`] stretch passes with no more than a catch-up backlog's worth buffered, its
/// countdowns are stale and the HUD hides them (Astra's rejoin walk saw `8s` shown while the
/// room was at `1s`).
const SYNC_CALM_MS: u32 = 500;

/// Reconnect catch-up state for the HUD's "Syncing…" cue.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LiveSync {
    /// First tick of this replay. A reconnect may already be minutes into play.
    replay_from: Option<u32>,
    reconnects_seen: u32,
    syncing: bool,
    calm_ms: u32,
}

impl LiveSync {
    fn percent(&self, played: u32, left: u32) -> Option<u8> {
        if left == 0 {
            return None;
        }
        let done = u64::from(played.saturating_sub(self.replay_from.unwrap_or(played)));
        Some((done * 100 / (done + u64::from(left))) as u8)
    }

    pub(crate) fn syncing(&self) -> bool {
        self.syncing
    }

    /// Advances one frame; returns whether the client is still syncing.
    pub(crate) fn frame(&mut self, reconnects: u32, buffered: u32, dt_ms: u32) -> bool {
        if reconnects > self.reconnects_seen {
            self.reconnects_seen = reconnects;
            self.syncing = true;
            self.calm_ms = 0;
        }
        if self.syncing {
            if buffered > CATCHUP_BACKLOG {
                self.calm_ms = 0;
            } else {
                self.calm_ms = self.calm_ms.saturating_add(dt_ms.min(250));
                self.syncing = self.calm_ms < SYNC_CALM_MS;
            }
        }
        self.syncing
    }
}

/// Echo delay of the local player's actions: the time from sending an action to seeing it in a
/// logged bundle. Actions are never dropped or reordered by the sequencer, so the n-th action
/// echoed is the n-th sent.
#[derive(Clone, Debug, Default)]
pub(crate) struct InputEcho {
    /// Send times (ms) of actions not yet echoed.
    pending: std::collections::VecDeque<u64>,
    /// Next log sequence number to scan.
    next_seq: u32,
    /// Smoothed delay, ms.
    smoothed: Option<u32>,
    /// When the last logged bundle arrived, ms.
    last_bundle_at: Option<u64>,
    /// Times (ms) of bundle gaps over [`STUTTER_GAP_MS`] in the last 10 s.
    stutters: std::collections::VecDeque<u64>,
}

/// A gap between logged bundles longer than three bundle intervals is a stall the player feels
/// (a redundancy-recovered bundle is only one interval late; `live-netcode-options.md` §10).
pub(crate) const STUTTER_GAP_MS: u64 = 100;

impl InputEcho {
    /// Records an action sent at `now`.
    pub(crate) fn sent(&mut self, now: u64) {
        if self.pending.len() >= 16 {
            self.pending.pop_front();
        }
        self.pending.push_back(now);
    }

    /// Scans log entries not seen yet for actions of `seat`; `base` is the sequence number of
    /// `log[0]`.
    pub(crate) fn scan(&mut self, log: &[LogEntry], base: u32, seat: SeatId, now: u64) {
        let end = base.saturating_add(u32::try_from(log.len()).unwrap_or(u32::MAX));
        if self.next_seq > end {
            // A new match's log starts over.
            *self = InputEcho::default();
        }
        let from = self.next_seq.max(base);
        let fresh = log.iter().skip((from - base) as usize);
        if fresh.clone().any(|e| matches!(e, LogEntry::Bundle { .. })) {
            if self
                .last_bundle_at
                .is_some_and(|at| now.saturating_sub(at) > STUTTER_GAP_MS)
            {
                self.stutters.push_back(now);
            }
            self.last_bundle_at = Some(now);
        }
        while self
            .stutters
            .front()
            .is_some_and(|&at| now.saturating_sub(at) > 10_000)
        {
            self.stutters.pop_front();
        }
        for entry in fresh {
            if let LogEntry::Bundle { inputs, .. } = entry
                && let Some(frames) = inputs.get(usize::from(seat.0))
            {
                let echoed = frames.decode().filter(|t| t.act.is_some()).count();
                for _ in 0..echoed {
                    let Some(at) = self.pending.pop_front() else {
                        break;
                    };
                    let ms = u32::try_from(now.saturating_sub(at))
                        .unwrap_or(u32::MAX)
                        .min(5_000);
                    self.smoothed = Some(self.smoothed.map_or(ms, |s| (s * 3 + ms) / 4));
                }
            }
        }
        self.next_seq = end;
        // An action the room never logged (a seat taken away) must not skew later ones.
        while self
            .pending
            .front()
            .is_some_and(|&at| now.saturating_sub(at) > 5_000)
        {
            self.pending.pop_front();
        }
    }

    /// Stalls over [`STUTTER_GAP_MS`] in the last 10 s.
    pub(crate) fn stutters_10s(&self) -> u8 {
        u8::try_from(self.stutters.len()).unwrap_or(u8::MAX)
    }

    pub(crate) fn delay_ms(&self) -> Option<u16> {
        self.smoothed
            .map(|ms| u16::try_from(ms).unwrap_or(u16::MAX))
    }
}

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
        catch_up_percent: None,
        slot_ticks,
        swift_ticks,
        recovery_ticks,
        sudden_death_in: sim.live_sudden_death_in(),
        sudden_death: sim.turn().sudden_death,
        down_ticks: life.and_then(|l| (l.down > 0).then_some(l.down)),
        dropping_in: None,
        shield_ticks: life.map_or(0, |l| l.shield),
        lives: life.map_or(0, |l| l.lives),
        syncing: false,
        input_delay_ms: None,
        stutters_10s: 0,
        left: false,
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
            && !row.left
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
    /// The sim stops ticking a departed seat’s lives and respawn timer in place.
    /// Show Out from the moment we apply the departure, even during a knockout.
    pub(super) fn displayed_life(
        &self,
        sim: &Sim,
        w: &sim::ArtificerView,
    ) -> Option<sim::LiveLife> {
        let mut life = sim.live_life(w.id)?;
        if let (Some(seat), Some(ls)) = (w.seat, self.session.lockstep())
            && ls.seat_removed(seat)
        {
            life.lives = 0;
            life.down = 0;
            life.shield = 0;
        }
        Some(life)
    }

    /// A Live Trial is running in this tab's room session.
    pub(crate) fn is_live_match(&self) -> bool {
        self.sandbox.is_none()
            && self
                .session
                .lockstep()
                .is_some_and(|ls| is_live_trial(&ls.sim().world))
    }

    pub(super) fn step_live(&mut self, dt_ms: u32, human: &mut HumanFrame) {
        // A zero step (the UI model acting mid-frame) is not a frame: the early clock stays.
        if dt_ms > 0 {
            self.live_stepped_at = Some(Instant::now());
        }
        // A room in this tab can hold still: its sequencer reads this clock.
        if self.paused && self.pauses_here() {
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
        self.pump();
        // Before the sim runs: it may drop the bundles it has played from the log at once.
        self.read_log();
        let picked = self.send_waiting_pick(human);
        self.advance_live(elapsed, dt_ms);
        if elapsed > 0 && !self.session.watching() && !self.catching_up() {
            self.sample_live(human, picked);
        }
        if let Some(ls) = self.session.lockstep_mut() {
            ls.flush_live_inputs();
        }
        self.pump();
        self.watch_live(dt_ms);
        let open = self.local_pick().is_some();
        self.pick_answers.frame(dt_ms, open);
        self.place_own(dt_ms, !human.own_confirmed);
    }

    /// Decides where the local player's Artificer is drawn this frame (`predict.rs`).
    fn place_own(&mut self, dt_ms: u32, ahead: bool) {
        let playing = *self.session.state() == net::SessionState::Playing
            && !self.catching_up()
            && !self.finished();
        let seat = self.local_human_seat();
        // The room's clock. The frames' own (`self.now`) loses whatever a frame takes over 100 ms.
        let now = self.clock();
        let Some(ls) = self.session.lockstep() else {
            return;
        };
        let sim = &ls.sim().world;
        // Kept up to date with the setting off too, so that turning it on works at once.
        let plan = self.own_input.plan(now, sim.tick_count());
        let me = sim.artificers().into_iter().find(|w| {
            w.seat.is_some()
                && w.seat == seat
                && w.alive
                && sim.live_life(w.id).is_none_or(|l| l.down == 0)
        });
        self.own_body.frame(
            sim,
            me.map(|w| (w.id, w.pos)),
            plan.filter(|_| ahead && playing),
            dt_ms,
        );
    }

    /// The pose to draw the local player's Artificer in, when it is not the sim's.
    pub(crate) fn own_walk(&self) -> Option<(sim::ArtificerId, sim::PredictedWalk)> {
        self.own_body.drawn.filter(|_| self.is_live_match())
    }

    /// Where `id`'s own controls have taken it, when it is drawn ahead of the room: the aim
    /// guide starts here. Without the slide and the limit, which only change the picture.
    pub(crate) fn own_pose(&self, id: sim::ArtificerId) -> Option<sim::Px> {
        let (own, at) = self.own_body.predicted()?;
        (own == id && self.is_live_match()).then_some(at)
    }

    /// [`Net::own_pose`] and the predicted speed: a Ball takes the caster's speed with it.
    pub(crate) fn own_launch(&self, id: sim::ArtificerId) -> Option<sim::Pose> {
        let at = self.own_pose(id)?;
        let (_, walk) = self.own_body.drawn?;
        Some(sim::Pose {
            at,
            vx: walk.vx,
            vy: walk.vy,
        })
    }

    /// Moves the local player's Artificer in `artificers`, the views about to be drawn, to
    /// where its own controls have already taken it.
    pub(crate) fn draw_own(&self, artificers: &mut [sim::ArtificerView]) {
        let Some((id, walk)) = self.own_walk() else {
            return;
        };
        if let Some(w) = artificers.iter_mut().find(|w| w.id == id) {
            w.pos = walk.pos;
            w.vx = walk.vx;
            w.vy = walk.vy;
            w.facing = walk.facing;
            w.grounded = walk.grounded;
            w.hovering = walk.hovering;
            w.jumping = walk.jumping;
            w.hover = walk.hover;
        }
    }

    /// The game bridge's view of own-movement prediction (walk checks and measurements).
    pub(super) fn bridge_predict(&self) -> serde_json::Value {
        let t = self.own_body.tally;
        let c = self.own_input.counts;
        let corrections = |c: super::predict::Corrections| serde_json::json!({"count": c.count, "over_4px": c.over_4px, "max_px": c.max_px});
        let xy = |p: sim::Px| [p.x, p.y];
        let room = self.local_human_seat().and_then(|seat| {
            let all = self.session.lockstep()?.sim().world.artificers();
            Some(xy(all.iter().find(|w| w.seat == Some(seat))?.pos))
        });
        serde_json::json!({
            "drawn": self.own_body.drawn.map(|(_, w)| xy(w.pos)),
            // The room's body, and where the player's own shots and the aim guide start.
            "room": room,
            "launch": self.own_body.predicted().map(|(_, at)| xy(at)),
            "ahead": t.ahead,
            "corrections": {"own_timing": corrections(t.own_timing), "outside": corrections(t.outside)},
            "changes": {"sent": c.sent, "landed": c.landed, "lost": c.lost},
        })
    }

    /// The room's pick deadline keeps running while this tab processes a backlog.
    /// Send a valid click before the catch-up slice, even on a zero-tick frame.
    /// Recheck after the pump in case the player lost the seat or disconnected.
    fn send_waiting_pick(&mut self, human: &HumanFrame) -> Option<SeatId> {
        let pending = self.m.as_ref()?.pending;
        let auto = matches!(pending, Some(Act::Respawn { .. }));
        if !auto && self.pick_answers.choice.is_none() {
            return None;
        }
        if auto {
            self.m.as_mut()?.pending = None;
        }
        if *self.session.state() != net::SessionState::Playing {
            return None;
        }
        let seat = self.local_human_seat()?;
        let now = self.clock();
        let act = if auto {
            pending?
        } else {
            let choice = self.pick_answers.choice.as_ref()?;
            if choice.bundled.is_some() || now < choice.retry_at {
                return None;
            }
            let deadline = self
                .sim()?
                .tick_count()
                .saturating_add(u32::from(self.local_down()));
            if choice.seat != seat || choice.deadline != deadline {
                self.pick_answers.choice = None;
                return None;
            }
            let (x, y) = choice.cell;
            Act::Respawn { x, y }
        };
        self.local_pick()?;
        let tick = self.sim()?.tick_count();
        let ls = self.session.lockstep_mut()?;
        let input = TickInput {
            buttons: human.buttons,
            aim: human.aim,
            act: Some(act),
        };
        if !ls.push_live_input(seat, input) {
            return None;
        }
        ls.flush_live_inputs();
        self.m.as_mut()?.live_controls[usize::from(seat.0)].update(self.now, &input, false);
        self.own_input.sent(now, &input);
        self.input_echo.sent(self.now);
        if !auto && let Some(choice) = &mut self.pick_answers.choice {
            // Allow for a slow round trip and a frame at either end. A retry
            // never changes the original deadline or supersedes a newer click.
            let rtt = self.session.rtt().unwrap_or(250);
            let wait = rtt.saturating_mul(2).saturating_add(200).clamp(600, 1500);
            choice.first_sent.get_or_insert(tick);
            choice.attempts = choice.attempts.saturating_add(1);
            choice.retry_at = now.saturating_add(wait);
        }
        self.session.flush();
        Some(seat)
    }

    /// Live logs start with Start at sequence zero and have two ticks per
    /// bundle thereafter. Welcome includes portions still in flight. Both
    /// cursors on a viewer's page stop at the relay's delayed boundary.
    pub(super) fn live_progress(&self, catching_up: bool) -> Option<u8> {
        if !catching_up && self.session.watch_backlog().is_none() {
            return None;
        }
        let ls = self.session.lockstep()?;
        let played = ls.sim().tick_count();
        let end = self.session.welcome_log_end().max(ls.next_seq());
        let left = end
            .saturating_sub(1)
            .saturating_mul(proto::BUNDLE_TICKS)
            .saturating_sub(played);
        // Don't count the viewer's final seconds played at normal speed.
        let left = self.session.closing_trial(left, 0).map_or(left, |(n, _)| n);
        self.live_sync.percent(played, left)
    }

    /// Updates the reconnect "Syncing…" state and reads what has arrived.
    fn watch_live(&mut self, dt_ms: u32) {
        let Some(ls) = self.session.lockstep() else {
            return;
        };
        if !self.replaying_history && self.session.watch_backlog().is_none() {
            self.live_sync.replay_from = None;
        }
        self.live_sync
            .frame(self.reconnects, ls.live_buffered_ticks(), dt_ms);
        self.read_log();
    }

    /// Reads new log entries for the local input echo delay and own-movement prediction.
    fn read_log(&mut self) {
        let (seat, now, rtt) = (self.local_human_seat(), self.now, self.session.rtt());
        let room_now = self.clock();
        let (Some(ls), Some(seat)) = (self.session.lockstep(), seat) else {
            return;
        };
        let log = ls.log();
        let base = ls
            .next_seq()
            .saturating_sub(u32::try_from(log.len()).unwrap_or(0));
        if let Some(choice) = &mut self.pick_answers.choice {
            let offset = self.input_echo.next_seq.saturating_sub(base) as usize;
            choice.read(log.get(offset..).unwrap_or_default());
        }
        self.input_echo.scan(log, base, seat, now);
        self.own_input.read(log, base, seat, room_now, rtt);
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
        let drain = self
            .m
            .as_mut()
            .map_or(0, |m| m.live_buffer.frame(buffered, dt_ms));
        let Some(ls) = self.session.lockstep() else {
            return;
        };
        let more = ls.next_seq() < self.session.welcome_log_end();
        if self.replaying_history || buffered > CATCHUP_BACKLOG {
            let played = ls.sim().tick_count();
            self.live_sync.replay_from.get_or_insert(played);
        }
        if buffered == 0 {
            self.replaying_history &= more;
            return;
        }
        let finishing = self.session.closing_trial(buffered, elapsed);
        // A viewer plays the final seconds at normal speed, even if the
        // match ended during entry. Those seconds have their own effects.
        self.replaying_history |= buffered > CATCHING_UP_TICKS;
        if let Some((_, fast)) = finishing {
            self.replaying_history &= fast;
        }
        let catchup = finishing.map_or(
            self.replaying_history || buffered > CATCHUP_BACKLOG,
            |(_, fast)| fast,
        );
        let budget = if let Some((ticks, _)) = finishing {
            ticks.min(MAX_CATCHUP_TICKS)
        } else if catchup {
            buffered.min(MAX_CATCHUP_TICKS)
        } else {
            (ls.recommended_live_step(TARGET_BUFFER).max(elapsed) + drain).min(buffered)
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
            // The ticks before the freshest are held and shown with them (`catch_up.rs`).
            let behind = catchup && budget - ran >= 8;
            self.record(turn_before, ev, behind);
            if catchup
                && !super::emulated_clock()
                && start.elapsed().as_millis() >= u128::from(catchup_slice_ms(dt_ms))
            {
                break;
            }
        }
        self.replaying_history &= more || ran < buffered;
    }

    /// One fresh sample per seat, even on a frame spanning several ticks.
    /// A host can drive five bots. Sending the identical control state every
    /// frame used the room's entire message budget and lost real actions.
    fn sample_live(&mut self, human: &mut HumanFrame, picked: Option<SeatId>) {
        let Some(local) = self.m.as_ref().map(|m| m.local.clone()) else {
            return;
        };
        let me = self.local_human_seat();
        for seat in local {
            let bot = !self.human_seat(seat);
            let i = usize::from(seat.0);
            let input = if bot {
                let (Some(ls), Some(m)) = (self.session.lockstep(), self.m.as_mut()) else {
                    continue;
                };
                let Some(bot) = m.live_bots.get_mut(i).and_then(Option::as_mut) else {
                    continue;
                };
                bot.input(&ls.sim().world, &m.info)
            } else {
                // One keyboard drives one Artificer. An early pick has
                // already consumed its action, independently of bot seats.
                // The room ignores a seat that gave up, and counts its input against the connection.
                if Some(seat) != me || Some(seat) == picked || self.left_trial(seat) {
                    continue;
                }
                TickInput {
                    buttons: human.buttons,
                    aim: human.aim,
                    act: self.human_act(human),
                }
            };
            let Some(previous) = self.m.as_mut().and_then(|m| m.live_controls.get_mut(i)) else {
                continue;
            };
            if !previous.update(self.now, &input, bot) {
                continue;
            }
            let room_now = self.clock();
            if let Some(ls) = self.session.lockstep_mut() {
                let sent = ls.push_live_input(seat, input);
                if sent && !bot {
                    self.own_input.sent(room_now, &input);
                    if input.act.is_some() {
                        self.input_echo.sent(self.now);
                    }
                }
            }
        }
    }

    /// Sends the local player's controls between rendered frames (`early_input.rs`), through
    /// the seat's own [`SentControls`] like a frame's sample: a button press or release and an
    /// act waiting in `m.pending` leave at once, and held controls are refreshed on time even
    /// when frames come slower than the room's hold. `offset_ms` is the time since the last
    /// frame (`None`: measured). Only for a room elsewhere (the relay or a P2P host), while the
    /// local Artificer stands in a running Live Trial. Returns whether it sent.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn early_live(&mut self, offset_ms: Option<u32>, input: EarlyInput) -> bool {
        // A click the UI model just queued carries its distance power, whether it leaves now
        // or with the next frame.
        if let (Some(Act::Cast { power, .. }), Some(p)) = (
            self.m.as_mut().and_then(|m| m.pending.as_mut()),
            input.power,
        ) {
            *power = p;
        }
        let offset_ms = offset_ms.unwrap_or_else(|| {
            self.live_stepped_at.map_or(0, |t| {
                u32::try_from(t.elapsed().as_millis()).unwrap_or(u32::MAX)
            })
        });
        if !self.early_link() || !self.is_live_match() || self.catching_up() || !self.human_turn() {
            return false;
        }
        let Some(seat) = self.local_human_seat() else {
            return false;
        };
        let now = self.now + u64::from(offset_ms);
        let Some(m) = self.m.as_mut() else {
            return false;
        };
        if m.over_sent || !m.local.contains(&seat) {
            return false;
        }
        let act = m.pending.filter(|a| !matches!(a, Act::EndTurn));
        let tick = TickInput {
            buttons: input.buttons,
            aim: input.aim,
            act,
        };
        let Some(sent) = m.live_controls.get_mut(usize::from(seat.0)) else {
            return false;
        };
        if !sent.update(now, &tick, false) {
            return false;
        }
        if act.is_some() {
            m.pending = None;
        }
        let Some(ls) = self.session.lockstep_mut() else {
            return false;
        };
        if !ls.push_live_input(seat, tick) {
            return false;
        }
        ls.flush_live_inputs();
        self.own_input.sent(self.clock(), &tick);
        if act.is_some() {
            self.input_echo.sent(now);
        }
        self.pump();
        true
    }

    /// Called on every drawn frame with whether the player did anything: a key down or held, the
    /// pointer moved, a touch. Knocked out and still doing nothing, they are dropped in.
    pub(crate) fn watch_idle(&mut self, acted: bool) {
        let down = self.local_down();
        if down == 0 {
            self.idle_drop = IdleDrop::default();
            return;
        }
        let last = self.idle_drop.seen.replace(down);
        let away = last.unwrap_or(sim::DOWN_TOTAL_TICKS).saturating_sub(down) > IDLE_AWAY_TICKS;
        self.idle_drop.acted |= acted || away;
        let Some(me) = self.local_pick().filter(|_| self.idle_drop.due(down)) else {
            return;
        };
        let Some((x, y)) = self.sim().map(|s| s.respawn_fallback(me)) else {
            return;
        };
        if let Some(m) = self.m.as_mut()
            && m.pending.is_none()
        {
            m.pending = Some(Act::Respawn { x, y });
            self.idle_drop.tried = Some(down);
            self.idle_drop.place = Some((down, (x, y)));
        }
    }

    /// Ticks until the room places the local player of a Live Trial, 0 while they stand.
    fn local_down(&self) -> u16 {
        self.local_human_seat()
            .filter(|_| self.is_live_match())
            .and_then(|seat| {
                let sim = self.sim()?;
                let me = sim
                    .artificers()
                    .into_iter()
                    .find(|w| w.seat == Some(seat))?;
                sim.live_life(me.id)
            })
            .map_or(0, |l| l.down)
    }

    /// The page will drop the local player in unless they do something: ticks until then, 0 while
    /// that is on its way.
    pub(crate) fn dropping_in(&self) -> Option<u16> {
        (!self.idle_drop.acted && self.local_pick().is_some()).then(|| {
            self.local_down()
                .saturating_sub(sim::DOWN_TOTAL_TICKS - IDLE_DROP_TICKS)
        })
    }

    /// Where the page will put the local player if they go on doing nothing, for the marker. Once
    /// it has sent its pick, that place.
    pub(crate) fn drop_place(&mut self) -> Option<(u16, u16)> {
        self.dropping_in()?;
        let down = self.local_down();
        let old = self.idle_drop.place.filter(|(at, _)| {
            let keep = match self.idle_drop.tried {
                Some(_) => IDLE_RETRY_TICKS,
                None => PLACE_TICKS,
            };
            at.saturating_sub(down) < keep
        });
        if old.is_none() {
            let me = self.local_pick()?;
            let place = self.sim()?.respawn_fallback(me);
            self.idle_drop.place = Some((down, place));
        }
        self.idle_drop.place.map(|(_, place)| place)
    }

    /// This seat gave up its Live Trial, or its player was away too long. A reloaded page learns it from
    /// the log.
    pub(crate) fn left_trial(&self, seat: SeatId) -> bool {
        self.is_live_match()
            && (self.session.has_conceded(seat)
                || (self.session.lockstep()).is_some_and(|ls| ls.seat_removed(seat)))
    }

    /// The local player's down Artificer while its Live Trial respawn pick window is open.
    pub(crate) fn local_pick(&self) -> Option<sim::ArtificerId> {
        if !self.is_live_match() || self.catching_up() {
            return None;
        }
        let seat = self.local_human_seat()?;
        // Whoever gave up while they were down doesn't come back.
        if self.left_trial(seat) {
            return None;
        }
        let sim = self.sim()?;
        sim.artificers()
            .iter()
            .find(|w| w.seat == Some(seat) && sim.live_pick_open(w.id))
            .map(|w| w.id)
    }

    /// A refusal is about the pick in this tick's bundle. A delayed answer
    /// to an older click must not cancel the player's new choice.
    pub(super) fn read_pick_answer(&mut self, ev: &[sim::SimEvent]) {
        let Some(choice) = &self.pick_answers.choice else {
            return;
        };
        if !ev.iter().any(|e| {
            matches!(e, sim::SimEvent::InputRejected {
                seat, reason: sim::RejectReason::BadRespawn
            } if *seat == choice.seat)
        }) {
            return;
        }
        let Some(sim) = self.sim() else { return };
        let tick = sim.tick_count();
        if choice.bundled != Some(tick)
            || tick >= choice.deadline
            || self.local_human_seat() != Some(choice.seat)
            || self.local_down() == 0
        {
            return;
        }
        let cell = choice.cell;
        let bodies = sim
            .artificers()
            .into_iter()
            .filter(|w| w.alive)
            .filter_map(|w| Some((w.seat?.0, w.pos.x, w.pos.y)))
            .collect();
        if let Some(choice) = &mut self.pick_answers.choice {
            choice.refused_at = Some(tick);
            choice.bodies = bodies;
        }
        self.pick_answers.refuse(cell);
    }

    /// The cell of a pick the room just refused, while the player can still pick another.
    pub(crate) fn refused_pick(&self) -> Option<(u16, u16)> {
        self.pick_answers.refused
    }

    /// As if the room had just refused a pick at `cell`.
    #[cfg(test)]
    pub(crate) fn refuse_pick_at(&mut self, cell: (u16, u16)) {
        self.pick_answers.refuse(cell);
    }

    #[cfg(test)]
    pub(crate) fn forget_pick_answers(&mut self) {
        self.pick_answers = PickAnswers::default();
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
            "pick": self.pick_answers.choice.as_ref().map(|p| serde_json::json!({
                "cell": p.cell, "deadline": p.deadline, "sent_tick": p.first_sent,
                "attempts": p.attempts, "bundle_tick": p.bundled, "refused_tick": p.refused_at,
                "bodies_at_refusal": p.bodies,
            })),
            "rtt_ms": self.session.rtt(),
            "refused": self.refused_pick().map(|c| [c.0, c.1]),
            "refused_box": crate::respawn_pick::refused_box()
                .map(|r| [r.min.x, r.min.y, r.width(), r.height()]),
            "syncing": self.live_sync.syncing(),
            "input_delay_ms": self.input_echo.delay_ms(),
            "stutters_10s": self.input_echo.stutters_10s(),
            "view": view.map(|(c, ppc, v)| serde_json::json!({
                "center": [c.x, c.y], "ppc": ppc, "size": [v.x, v.y],
            })),
        })
    }

    /// Sends the local player's respawn pick (feet, in cells) with the next live input.
    pub(crate) fn queue_respawn(&mut self, x: u16, y: u16) {
        let (Some(me), Some(seat), Some(sim)) =
            (self.local_pick(), self.local_human_seat(), self.sim())
        else {
            return;
        };
        let Some(life) = sim.live_life(me) else {
            return;
        };
        let deadline = sim.tick_count().saturating_add(u32::from(life.down));
        self.pick_answers.choice = Some(Choice {
            seat,
            cell: (x, y),
            deadline,
            first_sent: None,
            attempts: 0,
            retry_at: 0,
            bundled: None,
            refused_at: None,
            bodies: Vec::new(),
        });
        self.pick_answers.refused = None;
        self.idle_drop.acted = true;
        if let Some(m) = &mut self.m {
            m.pending = None;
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

#[cfg(test)]
mod buffer_tests {
    use super::{InputEcho, LiveBuffer, LiveSync};
    use proto::{Frames, LogEntry, SeatId};
    use sim::{Act, TickInput};

    #[test]
    fn live_trial_six_seats_share_one_connection_without_starving_actions() {
        // One full minute. The human moves the pointer every tick. Each bot
        // alternates movement at its real decision period.
        let cfg = proto::RoomConfig::new(proto::RoomCode("HOLDS1".into()), proto::RoomKind::Relay);
        let mut seats = [super::SentControls::default(); 6];
        let mut refreshed = [0u32; 6];
        let mut count = [0u32; 6];
        let mut previous = [TickInput::default(); 6];
        // Each seat spends its own allowance, as in the room.
        let budget = u64::from(cfg.live_rate.burst) * 1000;
        let mut credit = [budget; 6];
        let mut last = 0;
        for tick in 0u32..3600 {
            let now = u64::from(tick) * 1000 / 60;
            for c in &mut credit {
                *c = budget.min(*c + (now - last) * u64::from(cfg.live_rate.per_sec));
            }
            last = now;
            for (i, period) in [40, 21, 12, 20, 11, 22].into_iter().enumerate() {
                let cast = tick.is_multiple_of(if i == 0 { 61 } else { period * 4 });
                let input = TickInput {
                    buttons: if (tick / period).is_multiple_of(2) {
                        sim::buttons::LEFT
                    } else {
                        sim::buttons::RIGHT
                    },
                    aim: if i == 0 || cast {
                        tick as u16
                    } else {
                        previous[i].aim
                    },
                    act: cast.then_some(Act::Cast { slot: 1, power: 91 }),
                };
                let send = seats[i].update(now, &input, i != 0);
                if send {
                    credit[i] = credit[i].checked_sub(1000).expect("rate limit reached");
                    count[i] += 1;
                    refreshed[i] = tick;
                    previous[i] = input;
                } else {
                    assert!(input.act.is_none(), "a cast must be sent immediately");
                    assert_eq!(input.buttons, previous[i].buttons, "missing button edge");
                }
                assert!(tick - refreshed[i] < proto::REPEAT_HOLD_TICKS);
            }
        }
        eprintln!("One-minute control messages per seat: {count:?}");
        assert!(count.iter().sum::<u32>() < 4200);
    }

    #[test]
    fn live_trial_repeat_controls_only_skip_redundant_holds_and_bot_pick_retries() {
        let mut sent = super::SentControls::default();
        let mut input = TickInput::default();
        assert!(sent.update(0, &input, false));
        assert!(!sent.update(1, &input, false));
        input.buttons = sim::buttons::HOVER;
        assert!(sent.update(2, &input, false));
        input.buttons = 0;
        assert!(sent.update(3, &input, false));
        input.aim = 777;
        assert!(!sent.update(4, &input, false));
        assert!(!sent.update(2 + super::PLAYER_REFRESH_MS, &input, false));
        assert!(sent.update(3 + super::PLAYER_REFRESH_MS, &input, false));
        input.act = Some(Act::Swift { power: 90 });
        assert!(sent.update(104, &input, false));
        assert!(sent.update(105, &input, false));
        input.act = Some(Act::Respawn { x: 101, y: 31 });
        assert!(sent.update(106, &input, true));
        assert!(!sent.update(107, &input, true));
        assert!(sent.update(106 + super::HOLD_REFRESH_MS, &input, true));
        assert!(sent.update(107 + super::HOLD_REFRESH_MS, &input, false));
        // A bot's hold waits longer than a player's; its aim goes out in between.
        let mut bot = super::SentControls::default();
        let mut hold = TickInput::default();
        assert!(bot.update(0, &hold, true));
        assert!(!bot.update(super::HOLD_REFRESH_MS - 1, &hold, true));
        hold.aim = 5;
        assert!(!bot.update(super::AIM_REFRESH_MS - 1, &hold, true));
        assert!(bot.update(super::AIM_REFRESH_MS, &hold, true));
    }

    #[test]
    fn progress_counts_only_ticks_replayed_since_this_return() {
        let sync = LiveSync {
            replay_from: Some(6000),
            ..Default::default()
        };
        assert_eq!(sync.percent(6000, 3000), Some(0));
        assert_eq!(sync.percent(7200, 1800), Some(40));
        assert_eq!(sync.percent(7800, 1800), Some(50));
        assert_eq!(sync.percent(9599, 1), Some(99));
        assert_eq!(sync.percent(9600, 0), None);
    }

    #[test]
    fn a_reconnect_syncs_until_the_backlog_has_stayed_small_for_half_a_second() {
        let mut s = LiveSync::default();
        assert!(!s.frame(0, 40, 16), "no reconnect, no cue");
        assert!(
            s.frame(1, 0, 16),
            "a reconnect starts the cue before pages arrive"
        );
        for _ in 0..20 {
            assert!(s.frame(1, 90, 16), "paging in: still syncing");
        }
        let calm: Vec<bool> = (0..40).map(|_| s.frame(1, 3, 16)).collect();
        assert!(
            calm[..30].iter().all(|&x| x) && !calm[39],
            "clears after 500 ms calm"
        );
        assert!(s.frame(2, 0, 16), "a second reconnect starts it again");
    }

    #[test]
    fn the_echo_delay_follows_each_action_to_its_bundle() {
        let bundle = |act: bool| LogEntry::Bundle {
            first_tick: 0,
            ctl: Vec::new(),
            inputs: vec![
                Frames::encode(&[TickInput::default(); 2]),
                Frames::encode(&[
                    TickInput {
                        act: act.then_some(Act::Cast { slot: 0, power: 50 }),
                        ..TickInput::default()
                    },
                    TickInput::default(),
                ]),
            ],
        };
        let mut e = InputEcho::default();
        let mut log = vec![bundle(false)];
        e.scan(&log, 10, SeatId(1), 1_000);
        assert_eq!(e.delay_ms(), None);
        e.sent(1_000);
        log.push(bundle(false));
        e.scan(&log, 10, SeatId(1), 1_040);
        assert_eq!(e.delay_ms(), None, "movement is not an echo");
        log.push(bundle(true));
        e.scan(&log, 10, SeatId(1), 1_080);
        assert_eq!(e.delay_ms(), Some(80));
        // Seat 0's actions are someone else's.
        e.sent(2_000);
        e.scan(&log, 10, SeatId(1), 2_100);
        assert_eq!(e.delay_ms(), Some(80));
        // Bundles 40 ms apart are no stutter (1 040 → 1 080); a gap over 100 ms is, for 10 s.
        assert_eq!(e.stutters_10s(), 0, "no bundle arrived at 2 100 ms");
        log.push(bundle(false));
        e.scan(&log, 10, SeatId(1), 2_140);
        assert_eq!(e.stutters_10s(), 1, "1 060 ms after the last bundle");
        log.push(bundle(false));
        e.scan(&log, 10, SeatId(1), 2_180);
        assert_eq!(e.stutters_10s(), 1);
        log.push(bundle(false));
        e.scan(&log, 10, SeatId(1), 2_330);
        assert_eq!(e.stutters_10s(), 2);
        log.push(bundle(false));
        e.scan(&log, 10, SeatId(1), 12_400);
        assert_eq!(e.stutters_10s(), 1, "older stutters age out after 10 s");
    }

    #[test]
    fn a_standing_depth_drains_one_tick_a_frame_and_jitter_is_left_alone() {
        let mut b = LiveBuffer::default();
        // 0.5 s never below 4 ticks: four ticks of standing excess, one extra tick a frame.
        let extra: u32 = (0..31).map(|_| b.frame(4, 16)).sum();
        assert!(extra <= 1);
        let drained: Vec<u32> = (0..6).map(|_| b.frame(4, 16)).collect();
        assert_eq!(drained.iter().sum::<u32>(), 4 - extra);
        // Jitter that reaches empty in each window leaves nothing to drain.
        let mut j = LiveBuffer::default();
        let extra: u32 = (0..300).map(|i| j.frame([0, 2, 4][i % 3], 16)).sum();
        assert_eq!(extra, 0);
    }
}

//! The local player's own controls between the press and the room's log
//! (`docs/handoff/tick-stamped-inputs.md` §2). [`OwnInput`] knows which button changes the log has
//! not shown yet and which tick each should land on, and gives [`sim::Sim::predict_walk`] the
//! buttons to replay on the confirmed sim. Nothing here is sent, hashed or fed back to the sim.

use std::collections::VecDeque;

use proto::LogEntry;
use sim::{Act, ArtificerId, PredictedWalk, Px, SeatId, Sim, TickInput};

const TICKS_PER_MS: f64 = sim::TICKS_PER_SECOND as f64 / 1000.0;
/// Most ticks predicted past the confirmed sim (half a second). Behind by more, the body waits.
const MAX_AHEAD: u32 = 30;
/// A change the log has not shown after this long never reached the room.
const LOST_MS: u64 = 1_000;
/// Landings the clock is measured from. Their median ignores the few that a lost message delays.
const LANDINGS: usize = 9;
/// Fewer landings than this are not a measurement yet.
const MEASURED: usize = 3;
/// The clock follows its measurement by at most this share of real time...
const SLEW: f64 = 0.05;
/// ...unless it is this many ticks out, as after a change of network: then it jumps.
const JUMP_TICKS: f64 = 4.0;

/// A button change or an action on its way to the log.
#[derive(Clone, Copy, Debug)]
struct Pending {
    at: u64,
    buttons: u8,
    act: Option<Act>,
    /// No plan has included it yet.
    fresh: bool,
}

/// The buttons to replay on the confirmed sim, one per tick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Plan {
    /// The confirmed sim's tick, where the plan starts.
    pub start: u32,
    pub buttons: Vec<u8>,
    /// A tick the previous plan covered now has other buttons: a change landed early or late,
    /// or the room's hold ran out.
    pub revised: bool,
}

impl Plan {
    pub(super) fn end(&self) -> u32 {
        self.start + self.buttons.len() as u32 // ≤ MAX_AHEAD
    }

    fn at(&self, tick: u32) -> Option<u8> {
        let i = tick.checked_sub(self.start)?;
        self.buttons.get(i as usize).copied()
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct OwnInput {
    pending: VecDeque<Pending>,
    /// Buttons of the last change sent.
    sent: Option<u8>,
    /// Next log sequence number to read.
    next_seq: u32,
    /// The seat's logged buttons for the ticks before `logged_end` that the sim may still need.
    logged: VecDeque<u8>,
    logged_end: u32,
    /// Buttons on the last logged tick.
    held: u8,
    /// A change sent at `t` ms lands on tick `t * TICKS_PER_MS + clock`.
    clock: Option<f64>,
    clock_at: u64,
    /// The shortest round trip seen while the clock is still a guess.
    trip: Option<u64>,
    /// While it is a guess: the furthest the log has been ahead of `now * TICKS_PER_MS`.
    newest: Option<f64>,
    landings: VecDeque<f64>,
    last_plan: Plan,
    /// Changes and actions sent, seen in the log, and given up on.
    pub(super) counts: Counts,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub sent: u32,
    pub landed: u32,
    pub lost: u32,
}

impl OwnInput {
    /// Records controls that just left for the room. Repeats of a held control are not changes.
    pub(super) fn sent(&mut self, now: u64, input: &TickInput) {
        if input.act.is_none() && self.sent == Some(input.buttons) {
            return;
        }
        self.sent = Some(input.buttons);
        self.counts.sent += 1;
        self.pending.push_back(Pending {
            at: now,
            buttons: input.buttons,
            act: input.act,
            fresh: true,
        });
    }

    /// Reads log entries not seen yet; `base` is the sequence number of `log[0]`.
    pub(super) fn read(
        &mut self,
        log: &[LogEntry],
        base: u32,
        seat: SeatId,
        now: u64,
        rtt_ms: Option<u64>,
    ) {
        let end = base.saturating_add(u32::try_from(log.len()).unwrap_or(u32::MAX));
        if self.next_seq > end {
            // A new match's log starts over.
            *self = OwnInput::default();
        }
        let from = self.next_seq.max(base);
        self.next_seq = end;
        let mut fresh = false;
        for entry in log.iter().skip((from - base) as usize) {
            let LogEntry::Bundle {
                first_tick, inputs, ..
            } = entry
            else {
                continue;
            };
            fresh = true;
            if *first_tick != self.logged_end {
                self.logged.clear();
                self.logged_end = *first_tick;
            }
            let mut ticks = [TickInput::default(); proto::BUNDLE_TICKS as usize];
            if let Some(frames) = inputs.get(usize::from(seat.0)) {
                for (slot, input) in ticks.iter_mut().zip(frames.decode()) {
                    *slot = input;
                }
            }
            for input in &ticks {
                self.landed(self.logged_end, input);
                self.logged.push_back(input.buttons);
                self.logged_end += 1;
            }
        }
        while self
            .pending
            .front()
            .is_some_and(|p| now.saturating_sub(p.at) > LOST_MS)
        {
            self.pending.pop_front();
            self.counts.lost += 1;
        }
        // Until enough changes have landed, guess from the round trip: a change sent now meets a
        // room that is one round trip past the newest bundle here. The first bundles after a
        // reconnect are old, so the guess follows the log as it catches up.
        if fresh && self.landings.len() < MEASURED {
            self.trip = match (self.trip, rtt_ms) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            // Kept apart from the trip, so that a shorter one still brings the clock back.
            let newest = f64::from(self.logged_end) - 1.0 - now as f64 * TICKS_PER_MS;
            let newest = self.newest.map_or(newest, |n| n.max(newest));
            self.newest = Some(newest);
            if self.clock.is_none() {
                self.clock_at = now;
            }
            self.clock = Some(newest + self.trip.unwrap_or(0) as f64 * TICKS_PER_MS);
        }
    }

    /// One logged tick of the seat. The room keeps changes and actions in order, so the next
    /// change to show is the oldest one pending.
    fn landed(&mut self, tick: u32, input: &TickInput) {
        if input.act.is_some() {
            if let Some(i) = self.pending.iter().position(|p| p.act == input.act) {
                self.land(tick, i);
            }
        } else if input.buttons != self.held
            && self
                .pending
                .front()
                .is_some_and(|p| p.act.is_none() && p.buttons == input.buttons)
        {
            self.land(tick, 0);
        }
        self.held = input.buttons;
        // A change to what the log already shows, as when the hold ran out before a release.
        while self
            .pending
            .front()
            .is_some_and(|p| p.act.is_none() && p.buttons == self.held)
        {
            self.pending.pop_front();
            self.counts.landed += 1;
        }
    }

    /// `pending[i]` landed on `tick`, and so did everything sent before it.
    fn land(&mut self, tick: u32, i: usize) {
        if let Some(p) = self.pending.get(i) {
            if self.landings.len() >= LANDINGS {
                self.landings.pop_front();
            }
            self.landings
                .push_back(f64::from(tick) - p.at as f64 * TICKS_PER_MS);
        }
        self.pending.drain(..=i);
        self.counts.landed += i as u32 + 1;
    }

    /// Moves the clock towards where changes have been landing.
    fn tune(&mut self, now: u64) {
        let gone = now.saturating_sub(self.clock_at);
        self.clock_at = now;
        let Some(clock) = self.clock.as_mut() else {
            return;
        };
        if self.landings.len() < MEASURED {
            return;
        }
        let mut sorted: Vec<f64> = self.landings.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let off = sorted[sorted.len() / 2] - *clock;
        if off.abs() > JUMP_TICKS {
            *clock += off;
        } else {
            let most = gone as f64 * TICKS_PER_MS * SLEW;
            *clock += off.clamp(-most, most);
        }
    }

    /// The buttons from the confirmed `sim_tick` up to and including the tick a change made now
    /// would land on: the log where it reaches, then pending changes on their expected ticks.
    /// `None` until a bundle has arrived, and while the sim is far behind the log.
    pub(super) fn plan(&mut self, now: u64, sim_tick: u32) -> Option<&Plan> {
        self.tune(now);
        let clock = self.clock?;
        let first = self.logged_end - self.logged.len() as u32; // `logged` ends at `logged_end`
        if sim_tick < first || sim_tick > self.logged_end || self.logged_end - sim_tick > MAX_AHEAD
        {
            self.last_plan = Plan::default();
            return None;
        }
        // Negative only before the match began; the cast saturates.
        let expected = |at: u64| (at as f64 * TICKS_PER_MS + clock).round() as u32;
        // Room for every waiting change, however far behind the clock is: a press always shows.
        let waiting = self.logged_end + self.pending.len() as u32; // a second of changes at most
        let end = (expected(now).saturating_add(1))
            .max(waiting)
            .clamp(self.logged_end, sim_tick + MAX_AHEAD);

        let mut ahead = Vec::with_capacity((end - self.logged_end) as usize);
        let mut buttons = self.held;
        let mut changes = self.pending.iter();
        let mut next = changes.next();
        // A press may change the plan from its own tick on: that is an answer, not a revision.
        let mut settled = end;
        for tick in self.logged_end..end {
            // One change a tick, as the room plays them; a late one goes on the next open tick.
            if let Some(p) = next.filter(|p| expected(p.at) <= tick) {
                buttons = p.buttons;
                if p.fresh {
                    settled = settled.min(tick);
                }
                next = changes.next();
            }
            ahead.push(buttons);
        }
        let known = |tick: u32| {
            if tick < self.logged_end {
                self.logged.get((tick - first) as usize)
            } else {
                ahead.get((tick - self.logged_end) as usize)
            }
        };
        let revised = (self.last_plan.start.max(first)..self.last_plan.end().min(settled))
            .any(|tick| known(tick).copied() != self.last_plan.at(tick));

        for p in &mut self.pending {
            p.fresh = false;
        }
        self.logged.drain(..(sim_tick - first) as usize);
        self.last_plan = Plan {
            start: sim_tick,
            buttons: self.logged.iter().copied().chain(ahead).collect(),
            revised,
        };
        Some(&self.last_plan)
    }

    /// The buttons on the last tick of the last plan.
    #[cfg(test)]
    pub(super) fn planned(&self) -> Option<u8> {
        self.last_plan.buttons.last().copied()
    }

    /// Nothing sent is still on its way.
    #[cfg(test)]
    pub(super) fn settled(&self) -> bool {
        self.pending.is_empty()
    }

    /// The connection or the seat changed: start again from the log. Whatever was on its way
    /// counts as lost; if it did arrive, the log shows it.
    pub(super) fn restart(&mut self) {
        self.counts.lost += self.pending.len() as u32; // a second of changes at most
        *self = OwnInput {
            next_seq: self.next_seq,
            counts: self.counts,
            ..OwnInput::default()
        };
    }
}

/// The slide after a correction falls to a third in this time: 95 % is gone in 100 ms.
const SLIDE_MS: f32 = 35.0;
/// A correction longer than this (a Warp, a respawn) is a jump, not a slide.
const JUMP_PX: f32 = 64.0;

/// The drawn body is at most this far from the room's on each axis. Shots are judged against the
/// room's body, so without a limit a fast fall at 100 ms was drawn 30 to 60 px from what a shot
/// hits. With it, no hit in the near-miss matrix was more than 8 px clear of the body on screen
/// (`docs/handoff/tick-stamped-inputs.md` §2).
pub(super) const LEAD_PX: i32 = 6;

/// A jump whose room is further behind than this many ticks starts softly. Nearer than that the
/// body only waits a frame or two at the limit.
const CRISP_TICKS: u32 = 5;

/// A jump on screen that the room has not played yet. At its own speed the drawn body would use
/// up the whole lead in two frames and then hang until the room's body followed: about 100 ms at
/// a 100 ms round trip. Its lead grows over the wait instead, still within [`LEAD_PX`].
#[derive(Clone, Copy, Debug)]
struct Rising {
    /// The tick the jump was planned for.
    from: u32,
    /// The lead so far. It never shrinks, so a wrong guess of the wait is a short hang and never
    /// a step back.
    lead: i32,
}

/// Where the local player's Artificer is drawn: the predicted walk, with every correction
/// spread over about 100 ms. The sim never sees it.
#[derive(Clone, Debug, Default)]
pub(super) struct OwnBody {
    /// The pose to draw instead of the sim's. `None`: draw the sim's.
    pub(super) drawn: Option<(ArtificerId, PredictedWalk)>,
    /// Last frame's prediction: the tick it reached and where the body was then.
    last: Option<(u32, Px)>,
    /// Where the body was drawn last frame.
    shown: Option<Px>,
    /// Still to slide, pixels: the drawn position minus the true one, before the limit.
    slide: (f32, f32),
    rising: Option<Rising>,
    /// Lives left when it was last drawn: another number is another life.
    lives: Option<u8>,
    /// Where the body would be drawn without the limit, for the near-miss matrix.
    #[cfg(test)]
    pub(super) whole: Option<Px>,
    pub(super) tally: Tally,
}

/// What prediction got wrong, for the bridge and the measurements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tally {
    /// Ticks the last frame was drawn ahead of the sim.
    pub ahead: u32,
    /// One of the player's changes landed on another tick than planned.
    pub own_timing: Corrections,
    /// Anything else: knockback, spells, terrain that changed.
    pub outside: Corrections,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Corrections {
    pub count: u32,
    pub over_4px: u32,
    pub max_px: u32,
}

impl OwnBody {
    /// One rendered frame. `me` is the sim's Artificer: its id and position, or `None` while it
    /// is down or gone. `plan` is `None` when the confirmed body should be drawn.
    pub(super) fn frame(
        &mut self,
        sim: &Sim,
        me: Option<(ArtificerId, Px)>,
        plan: Option<&Plan>,
        dt_ms: u32,
    ) {
        self.tally.ahead = 0;
        let Some((id, real)) = me else {
            // Nothing carries over to the next life.
            *self = OwnBody {
                tally: self.tally,
                ..OwnBody::default()
            };
            return;
        };
        // A page far behind can run a knockout and the respawn in one frame and never see the
        // body down, so the lives left tell the lives apart.
        let lives = sim.live_life(id).map_or(0, |l| l.lives);
        if self.lives != Some(lives) {
            *self = OwnBody {
                tally: self.tally,
                lives: Some(lives),
                ..OwnBody::default()
            };
        }
        let walked = plan.and_then(|p| Some((p, sim.predict_walk(id, &p.buttons)?)));
        let truth = walked.map_or(real, |(_, w)| w.pos);
        let same_tick = walked.and_then(|(plan, w)| {
            let (end, was) = self.last?;
            // The new prediction for the tick the last one reached.
            let n = end.checked_sub(plan.start)? as usize;
            let now = if n == plan.buttons.len() {
                w.pos
            } else {
                sim.predict_walk(id, plan.buttons.get(..n)?)?.pos
            };
            Some((was, now, plan.revised))
        });
        if let Some((was, now, own_timing)) = same_tick {
            let off = (was.x - now.x, was.y - now.y);
            if off != (0, 0) {
                self.count(off, own_timing);
                self.slide.0 += off.0 as f32;
                self.slide.1 += off.1 as f32;
            }
        } else if (walked.is_some() || self.last.is_some())
            && let Some(shown) = self.shown
        {
            // Prediction started, stopped or lost its place: slide from what was on screen.
            self.slide = ((shown.x - truth.x) as f32, (shown.y - truth.y) as f32);
        }
        if self.slide.0.hypot(self.slide.1) > JUMP_PX {
            self.slide = (0.0, 0.0);
        }
        let keep = (-(dt_ms as f32) / SLIDE_MS).exp();
        self.slide.0 *= keep;
        self.slide.1 *= keep;
        let pos = Px {
            x: truth.x + self.slide.0.round() as i32,
            y: truth.y + self.slide.1.round() as i32,
        };
        #[cfg(test)]
        {
            self.whole = Some(pos);
        }
        let up = self.jump_lead(sim, id, walked);
        let pos = Px {
            x: real.x + (pos.x - real.x).clamp(-LEAD_PX, LEAD_PX),
            y: real.y + (pos.y - real.y).clamp(-up, LEAD_PX),
        };
        self.last = walked.map(|(plan, w)| (plan.end(), w.pos));
        self.shown = Some(pos);
        self.drawn = match walked {
            Some((plan, w)) => {
                self.tally.ahead = plan.buttons.len() as u32; // ≤ MAX_AHEAD
                Some((id, PredictedWalk { pos, ..w }))
            }
            // Sliding back to the sim's body: everything but the position is the sim's.
            None if pos != real => sim
                .predict_walk(id, &[])
                .map(|w| (id, PredictedWalk { pos, ..w })),
            None => None,
        };
    }

    /// How far above the room's body this frame may draw it: [`LEAD_PX`], or less at the start of
    /// a jump the room is some way from playing.
    fn jump_lead(
        &mut self,
        sim: &Sim,
        id: ArtificerId,
        walked: Option<(&Plan, PredictedWalk)>,
    ) -> i32 {
        let jump = walked.filter(|(_, w)| w.jumping).filter(|_| {
            // The room's own body is not in that jump yet.
            sim.predict_walk(id, &[]).is_some_and(|w| !w.jumping)
        });
        let Some((plan, _)) = jump else {
            self.rising = None;
            return LEAD_PX;
        };
        let end = plan.end();
        let was = self.rising.unwrap_or(Rising {
            from: end.saturating_sub(1),
            lead: 0,
        });
        let wait = (end - plan.start).max(1);
        let flown = end.saturating_sub(was.from).clamp(1, wait);
        let lead = if wait <= CRISP_TICKS {
            LEAD_PX
        } else {
            (LEAD_PX as u32 * flown).div_ceil(wait) as i32 // at most LEAD_PX
        };
        let lead = lead.max(was.lead);
        self.rising = Some(Rising { lead, ..was });
        lead
    }

    /// Where the prediction itself is, without the slide or the limit.
    pub(super) fn predicted(&self) -> Option<(ArtificerId, Px)> {
        let ((id, _), (_, at)) = self.drawn.zip(self.last)?;
        Some((id, at))
    }

    fn count(&mut self, off: (i32, i32), own_timing: bool) {
        let px = off.0.abs().max(off.1.abs()).unsigned_abs();
        let c = if own_timing {
            &mut self.tally.own_timing
        } else {
            &mut self.tally.outside
        };
        c.count += 1;
        c.over_4px += u32::from(px > 4);
        c.max_px = c.max_px.max(px);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::Frames;
    use sim::buttons::{HOVER, LEFT, RIGHT};

    const ME: SeatId = SeatId(0);

    fn held(buttons: u8) -> TickInput {
        TickInput {
            buttons,
            ..TickInput::default()
        }
    }

    fn cast(buttons: u8, power: u8) -> TickInput {
        TickInput {
            act: Some(Act::Cast { slot: 0, power }),
            ..held(buttons)
        }
    }

    /// A log that grows by one bundle at a time, on the room's 60 Hz clock from 0 ms.
    #[derive(Default)]
    struct Log(Vec<LogEntry>);

    impl Log {
        fn bundle(&mut self, own: &mut OwnInput, a: TickInput, b: TickInput, now: u64) {
            self.0.push(LogEntry::Bundle {
                first_tick: self.0.len() as u32 * 2,
                ctl: Vec::new(),
                inputs: vec![Frames::encode(&[a, b])],
            });
            own.read(&self.0, 0, ME, now, Some(100));
        }

        fn ticks(&self) -> u32 {
            self.0.len() as u32 * 2
        }
    }

    /// Idle until tick 20 has been logged; 100 ms round trip, so a change lands ~5 ticks on.
    fn idle() -> (OwnInput, Log) {
        let (mut own, mut log) = (OwnInput::default(), Log::default());
        for i in 0..10u64 {
            log.bundle(&mut own, held(0), held(0), 50 + i * 1000 / 30);
        }
        (own, log)
    }

    #[test]
    fn a_press_shows_in_the_plan_at_once_and_lands_once() {
        let (mut own, mut log) = idle();
        let now = 360;
        assert!(own.plan(now, 18).unwrap().buttons.iter().all(|&b| b == 0));
        own.sent(now, &held(RIGHT));
        let plan = own.plan(now, 18).unwrap().clone();
        assert_eq!(plan.start, 18);
        assert_eq!(plan.buttons.last(), Some(&RIGHT), "the press answers now");
        assert!(!plan.revised, "nothing planned before has changed");
        // Repeats of the same hold are not changes.
        own.sent(now + 50, &held(RIGHT));
        assert_eq!(own.pending.len(), 1);
        while own.counts.landed == 0 {
            let b = if log.ticks() >= 24 { RIGHT } else { 0 };
            log.bundle(&mut own, held(b), held(b), now + 100);
            assert!(log.ticks() < 40);
        }
        assert!(own.pending.is_empty());
        assert_eq!(
            own.counts,
            Counts {
                sent: 1,
                landed: 1,
                lost: 0
            }
        );
    }

    /// A busy page measures its first round trip after a reconnect far too long. Shots start from
    /// the whole prediction, so the next normal one must bring the guess back down.
    #[test]
    fn a_slow_first_round_trip_does_not_stay_in_the_guess() {
        let mut own = OwnInput::default();
        let mut entries = Vec::new();
        // The end of the plan past the log, with a bundle every 33 ms.
        let mut ends = Vec::new();
        for (i, rtt) in [400, 400, 100, 130, 100].into_iter().enumerate() {
            let first_tick = 2 * i as u32;
            entries.push(LogEntry::Bundle {
                first_tick,
                ctl: Vec::new(),
                inputs: vec![Frames::encode(&[held(0); 2])],
            });
            let now = 50 + i as u64 * 1000 / 30;
            own.read(&entries, 0, ME, now, Some(rtt));
            ends.push(own.plan(now, first_tick + 2).unwrap().end() - (first_tick + 2));
        }
        assert!(ends[0] >= 24, "all it can know at first: {ends:?}");
        assert!(ends[2..].iter().all(|n| (5..=8).contains(n)), "{ends:?}");
    }

    #[test]
    fn a_press_shows_at_once_even_while_the_clock_is_far_behind() {
        let (mut own, log) = idle();
        own.clock = own.clock.map(|c| c - 10.0);
        assert_eq!(own.plan(360, 18).unwrap().end(), log.ticks());
        own.sent(360, &held(RIGHT));
        assert_eq!(own.plan(360, 18).unwrap().buttons.last(), Some(&RIGHT));
        own.sent(377, &held(LEFT));
        assert_eq!(own.plan(377, 18).unwrap().buttons.last(), Some(&LEFT));
    }

    #[test]
    fn changes_and_actions_land_in_order_even_when_the_hold_lapses_between() {
        let (mut own, mut log) = idle();
        own.sent(400, &held(RIGHT));
        own.sent(420, &cast(RIGHT, 7));
        own.sent(440, &held(RIGHT | HOVER));
        own.sent(460, &held(0));
        own.sent(480, &held(LEFT));
        log.bundle(&mut own, held(RIGHT), cast(RIGHT, 7), 500);
        assert_eq!(own.pending.len(), 3);
        log.bundle(&mut own, held(RIGHT | HOVER), held(RIGHT | HOVER), 510);
        assert_eq!(own.pending.len(), 2);
        // The hold runs out, which is also what the release asked for.
        log.bundle(&mut own, held(0), held(0), 520);
        assert_eq!(own.pending.len(), 1);
        log.bundle(&mut own, held(LEFT), held(LEFT), 530);
        assert_eq!(
            own.counts,
            Counts {
                sent: 5,
                landed: 5,
                lost: 0
            }
        );
    }

    #[test]
    fn a_lapsed_hold_is_followed_and_its_return_is_not_mistaken_for_a_change() {
        let (mut own, mut log) = idle();
        own.sent(400, &held(RIGHT));
        log.bundle(&mut own, held(RIGHT), held(RIGHT), 480);
        own.sent(490, &held(LEFT));
        own.sent(500, &held(RIGHT));
        // A stall: the room lets go, then a refresh sent before the change brings RIGHT back.
        log.bundle(&mut own, held(0), held(0), 510);
        assert_eq!(own.held, 0);
        log.bundle(&mut own, held(RIGHT), held(RIGHT), 520);
        assert_eq!(own.pending.len(), 2, "LEFT has still not landed");
        log.bundle(&mut own, held(LEFT), held(RIGHT), 530);
        assert!(own.pending.is_empty());
        assert_eq!(own.counts.landed, 3);
    }

    #[test]
    fn a_late_change_stays_in_the_plan_and_says_the_plan_was_revised() {
        let (mut own, mut log) = idle();
        own.sent(360, &held(RIGHT));
        let planned = own.plan(360, 20).unwrap().clone();
        assert_eq!(planned.buttons.last(), Some(&RIGHT));
        // The room logs past the expected tick without it.
        let mut now = 370;
        while log.ticks() <= planned.end() {
            now += 33;
            log.bundle(&mut own, held(0), held(0), now);
        }
        let late = own.plan(now, 20).unwrap();
        assert!(late.revised);
        assert_eq!(late.buttons.last(), Some(&RIGHT), "still walking on screen");
        assert_eq!(
            late.buttons.iter().filter(|&&b| b == 0).count() as u32,
            log.ticks() - 20
        );
        assert!(!own.plan(now, 20).unwrap().revised, "reported once");
    }

    #[test]
    fn the_clock_follows_landings_slowly_and_ignores_a_stall() {
        let (mut own, _) = idle();
        own.clock = Some(0.0);
        own.clock_at = 1_000;
        own.landings = [2.0, 2.0, 9.0, 2.0, 11.0].into();
        own.tune(1_100);
        // 5 % of the six ticks that 100 ms hold.
        assert!((own.clock.unwrap() - 0.3).abs() < 1e-9);
        for i in 1..=20 {
            own.tune(1_100 + i * 100);
        }
        assert!(
            (own.clock.unwrap() - 2.0).abs() < 1e-9,
            "settles on the median"
        );
        own.landings = [9.0; 5].into();
        own.tune(3_200);
        assert!(
            (own.clock.unwrap() - 9.0).abs() < 1e-9,
            "a new route is a jump"
        );
    }

    #[test]
    fn the_plan_never_runs_past_its_cap_and_stops_while_far_behind() {
        let (mut own, log) = idle();
        own.sent(400, &held(RIGHT));
        // No bundle for two seconds.
        let plan = own.plan(2_400, 20).unwrap();
        assert_eq!(plan.buttons.len() as u32, MAX_AHEAD);
        let mut far = own.clone();
        far.logged = vec![0; 60].into();
        far.logged_end = log.ticks() + 60;
        assert_eq!(far.plan(2_400, 25), None);
        assert_eq!(own.plan(2_400, 500), None, "a sim ahead of the log");
    }

    #[test]
    fn a_change_that_never_arrives_is_dropped_and_a_restart_clears_the_rest() {
        let (mut own, mut log) = idle();
        own.sent(400, &held(RIGHT));
        log.bundle(&mut own, held(0), held(0), 400 + LOST_MS);
        assert_eq!(own.pending.len(), 1);
        log.bundle(&mut own, held(0), held(0), 401 + LOST_MS);
        assert_eq!(own.counts.lost, 1);
        own.sent(1_500, &held(LEFT));
        own.restart();
        assert!(own.pending.is_empty() && own.clock.is_none());
        // The same hold after a reconnect is a change again.
        own.sent(1_600, &held(LEFT));
        assert_eq!(own.pending.len(), 1);
    }

    /// A Live Trial on the first built-in map, after the Artificers have landed.
    fn live() -> (Sim, ArtificerId) {
        let data = crate::scene::GameData::load().unwrap();
        let mut init = sim::MatchInit::duel(42, &data.tables);
        init.config.mode = sim::MatchMode::Live;
        let mut sim = Sim::new(data.tables.clone(), &init).unwrap();
        for _ in 0..180 {
            sim.tick_multi(&[TickInput::default(); 2], &mut Vec::new());
        }
        let id = sim.artificers()[0].id;
        (sim, id)
    }

    fn me(sim: &Sim, id: ArtificerId) -> Option<(ArtificerId, Px)> {
        let w = sim.artificers().into_iter().find(|w| w.id == id)?;
        Some((id, w.pos))
    }

    fn walk(sim: &Sim, buttons: &[u8]) -> Plan {
        Plan {
            start: sim.tick_count(),
            buttons: buttons.to_vec(),
            revised: false,
        }
    }

    /// The way with more room, and the way back.
    fn ways(sim: &Sim, id: ArtificerId) -> (u8, u8) {
        let reach = |b: u8| {
            let from = me(sim, id).unwrap().1.x;
            (sim.predict_walk(id, &[b; 12]).unwrap().pos.x - from).abs()
        };
        let ways = if reach(RIGHT) >= reach(LEFT) {
            (RIGHT, LEFT)
        } else {
            (LEFT, RIGHT)
        };
        assert!(reach(ways.0) >= 8, "the test needs open ground");
        ways
    }

    #[test]
    fn a_right_prediction_is_drawn_without_corrections() {
        let (mut sim, id) = live();
        let (on, _) = ways(&sim, id);
        let mut own = OwnBody::default();
        let mut buttons = vec![0u8; 6];
        for tick in 0..24 {
            own.frame(&sim, me(&sim, id), Some(&walk(&sim, &buttons)), 17);
            let ahead = sim.predict_walk(id, &buttons).unwrap();
            assert_eq!(own.predicted(), Some((id, ahead.pos)), "tick {tick}");
            let real = me(&sim, id).unwrap().1;
            let pos = Px {
                x: real.x + (ahead.pos.x - real.x).clamp(-LEAD_PX, LEAD_PX),
                y: real.y + (ahead.pos.y - real.y).clamp(-LEAD_PX, LEAD_PX),
            };
            let drawn = PredictedWalk { pos, ..ahead };
            assert_eq!(own.drawn, Some((id, drawn)), "tick {tick}");
            let input = TickInput {
                buttons: buttons.remove(0),
                ..TickInput::default()
            };
            sim.tick_multi(&[input, TickInput::default()], &mut Vec::new());
            buttons.push(if tick < 12 { on } else { 0 });
        }
        assert_eq!(own.tally.own_timing, Corrections::default());
        assert_eq!(own.tally.outside, Corrections::default());
    }

    #[test]
    fn a_correction_slides_away_within_100_ms_and_is_counted_by_cause() {
        let (sim, id) = live();
        let (on, back) = ways(&sim, id);
        let mut own = OwnBody::default();
        own.frame(&sim, me(&sim, id), Some(&walk(&sim, &[on; 10])), 17);
        let was = own.whole.unwrap();
        let truth = sim.predict_walk(id, &[back; 10]).unwrap().pos;
        let off = (was.x - truth.x).unsigned_abs();
        assert!(off > 4);
        let turned = Plan {
            revised: true,
            ..walk(&sim, &[back; 10])
        };
        own.frame(&sim, me(&sim, id), Some(&turned), 17);
        let first = own.whole.unwrap();
        assert!(first.x != truth.x, "no jump to the new place");
        assert!((first.x - truth.x).unsigned_abs() < off, "but on the way");
        for _ in 0..6 {
            own.frame(&sim, me(&sim, id), Some(&walk(&sim, &[back; 10])), 17);
        }
        assert!((own.whole.unwrap().x - truth.x).abs() <= 1);
        assert_eq!(own.tally.own_timing.count, 1);
        assert_eq!(own.tally.own_timing.over_4px, 1);
        assert_eq!(own.tally.outside.count, 0);
    }

    /// Walks, hovers, falls, blinks and is thrown by its own blast, for 40 seconds a way.
    #[test]
    fn the_drawn_body_is_never_more_than_the_limit_from_the_rooms() {
        let data = crate::scene::GameData::load().unwrap();
        let mut init = sim::MatchInit::duel(42, &data.tables);
        init.config.mode = sim::MatchMode::Live;
        init.config.hp = 5_000;
        for (slot, recipe) in ["ball warp", "ball explosive"].into_iter().enumerate() {
            init.seats[0].spellbook.spells[slot] =
                content::starter::recipe(&data.tables, slot, recipe).unwrap();
        }
        for first in [RIGHT, LEFT] {
            let mut sim = Sim::new(data.tables.clone(), &init).unwrap();
            let id = sim.artificers()[0].id;
            let mut own = OwnBody::default();
            let mut plan = vec![0u8; 12];
            // Pixels ahead without the limit, each way, and the room's longest step in a tick.
            let (mut ahead, mut step) = ([0; 4], 0);
            for tick in 0..2_400u32 {
                let real = me(&sim, id).unwrap().1;
                own.frame(&sim, Some((id, real)), Some(&walk(&sim, &plan)), 17);
                let (drawn, whole) = (own.drawn.unwrap().1.pos, own.whole.unwrap());
                let off = (drawn.x - real.x).abs().max((drawn.y - real.y).abs());
                assert!(off <= LEAD_PX, "tick {tick}: {off} px");
                for (most, px) in ahead.iter_mut().zip([
                    whole.x - real.x,
                    real.x - whole.x,
                    whole.y - real.y,
                    real.y - whole.y,
                ]) {
                    *most = px.max(*most);
                }
                let input = TickInput {
                    buttons: plan.remove(0),
                    // A blink up and to a side, then a blast at the feet.
                    aim: [8_192, 24_576, 49_152, 49_152][tick as usize / 150 % 4],
                    act: (tick % 150 == 149).then_some(Act::Cast {
                        slot: u8::from(tick / 150 % 4 > 1),
                        power: 40,
                    }),
                };
                sim.tick_multi(&[input, TickInput::default()], &mut Vec::new());
                let now = me(&sim, id).unwrap().1;
                step = step.max((now.x - real.x).abs().max((now.y - real.y).abs()));
                let way = if tick / 200 % 2 == 0 {
                    first
                } else {
                    LEFT + RIGHT - first
                };
                plan.push(match tick % 200 {
                    0..60 => way,
                    60..120 => way | HOVER,
                    120..170 => way,
                    _ => 0,
                });
            }
            assert!(ahead.iter().all(|&px| px > LEAD_PX), "{ahead:?} without it");
            assert!(ahead[2] >= 20, "a fast fall: {ahead:?}");
            assert!(step > 30, "a blink: {step}");
            assert!(own.tally.outside.over_4px > 0, "a blast: {:?}", own.tally);
        }
    }

    /// A page that falls behind runs many ticks in one frame, up to 128. Whatever happened to
    /// the body inside such a batch, the next frame draws it by the room's body.
    #[test]
    fn a_blink_a_blast_or_a_new_life_inside_one_frames_ticks_leaves_the_body_in_place() {
        let data = crate::scene::GameData::load().unwrap();
        let standing = |sim: &Sim, id| {
            me(sim, id).filter(|_| {
                sim.artificers()[0].alive && sim.live_life(id).is_none_or(|l| l.down == 0)
            })
        };
        for (what, recipe, aim, power, hp) in [
            ("blink", "ball warp", 8_192, 40, 5_000),
            ("blast", "ball explosive", 49_152, 40, 5_000),
            ("new life", "ball explosive", 49_152, 40, 1),
        ] {
            for batch in [13usize, 30, 60, 128] {
                let mut init = sim::MatchInit::duel(42, &data.tables);
                init.config.mode = sim::MatchMode::Live;
                init.config.hp = hp;
                init.seats[0].spellbook.spells[0] =
                    content::starter::recipe(&data.tables, 0, recipe).unwrap();
                let mut sim = Sim::new(data.tables.clone(), &init).unwrap();
                let id = sim.artificers()[0].id;
                let run = |sim: &mut Sim, buttons, act| {
                    let input = TickInput { buttons, aim, act };
                    sim.tick_multi(&[input, TickInput::default()], &mut Vec::new());
                };
                for _ in 0..180 {
                    run(&mut sim, 0, None);
                }
                let (on, _) = ways(&sim, id);
                let mut own = OwnBody::default();
                own.frame(&sim, standing(&sim, id), Some(&walk(&sim, &[on; 10])), 17);
                let before = me(&sim, id).unwrap().1;

                // The batch: a cast on its first tick, and the pick as soon as it is allowed.
                let (mut fell, mut far) = (false, 0);
                for tick in 0..batch {
                    let was = me(&sim, id).unwrap().1;
                    let life = sim.live_life(id).unwrap();
                    let act = if tick == 0 {
                        Some(Act::Cast { slot: 0, power })
                    } else if (1..=sim::RESPAWN_PICK_TICKS).contains(&life.down) {
                        // Near enough that the old life could slide into the new one, and
                        // above the lowest rows, where nobody may stand up.
                        let spot = (16..60).find_map(|dx| {
                            sim.respawn_snap(id, (before.x + dx) as u16, before.y as u16 - 20)
                        });
                        spot.map(|(x, y)| Act::Respawn { x, y })
                    } else {
                        None
                    };
                    run(&mut sim, on, act);
                    fell |= standing(&sim, id).is_none();
                    let now = me(&sim, id).unwrap().1;
                    far = far.max((now.x - was.x).abs().max((now.y - was.y).abs()));
                }
                let after = standing(&sim, id);
                if batch == 128 {
                    let happened = match what {
                        "blink" => far > 30,
                        "blast" => own_blast(&sim, id, hp),
                        _ => fell && after.is_some(),
                    };
                    assert!(happened, "{what}: fell {fell}, far {far}, {after:?}");
                }

                let label = format!("{what}, {batch} ticks");
                for frame in 0..14 {
                    let real = standing(&sim, id);
                    own.frame(&sim, real, Some(&walk(&sim, &[on; 10])), 17);
                    let Some((_, real)) = real else {
                        assert_eq!(own.drawn, None, "{label}: down");
                        run(&mut sim, on, None);
                        continue;
                    };
                    let truth = own.predicted().unwrap().1;
                    let limit = |real: i32, at: i32| real + (at - real).clamp(-LEAD_PX, LEAD_PX);
                    let drawn = own.drawn.unwrap().1.pos;
                    let off = (drawn.x - limit(real.x, truth.x))
                        .abs()
                        .max((drawn.y - limit(real.y, truth.y)).abs());
                    assert_eq!(
                        drawn,
                        Px {
                            x: limit(real.x, drawn.x),
                            y: limit(real.y, drawn.y)
                        }
                    );
                    if fell {
                        assert_eq!(off, 0, "{label}: frame {frame} slides from the old life");
                    }
                    assert!(frame < 13 || off <= 1, "{label}: {off} px after 220 ms");
                    run(&mut sim, on, None);
                }
            }
        }
    }

    fn own_blast(sim: &Sim, id: ArtificerId, hp: u16) -> bool {
        sim.artificers().iter().any(|w| w.id == id && w.hp < hp)
    }

    #[test]
    fn turning_prediction_off_slides_back_and_then_draws_exactly_the_sims_body() {
        let (sim, id) = live();
        let (on, _) = ways(&sim, id);
        let mut own = OwnBody::default();
        // Never on: nothing is ever drawn differently.
        own.frame(&sim, me(&sim, id), None, 17);
        assert_eq!(own.drawn, None);
        own.frame(&sim, me(&sim, id), Some(&walk(&sim, &[on; 10])), 17);
        let real = me(&sim, id).unwrap().1;
        for _ in 0..8 {
            own.frame(&sim, me(&sim, id), Some(&walk(&sim, &[on; 10])), 17);
        }
        assert!(own.drawn.unwrap().1.pos != real);
        own.frame(&sim, me(&sim, id), None, 17);
        assert!(own.drawn.unwrap().1.pos != real, "a slide, not a jump");
        for _ in 0..12 {
            own.frame(&sim, me(&sim, id), None, 17);
        }
        assert_eq!(own.drawn, None);
    }

    #[test]
    fn a_knocked_out_body_is_the_sims_and_the_next_life_starts_clean() {
        let (sim, id) = live();
        let (on, _) = ways(&sim, id);
        let mut own = OwnBody::default();
        own.frame(&sim, me(&sim, id), Some(&walk(&sim, &[on; 10])), 17);
        own.frame(&sim, None, Some(&walk(&sim, &[on; 10])), 17);
        assert_eq!(own.drawn, None);
        own.frame(&sim, me(&sim, id), Some(&walk(&sim, &[0; 10])), 17);
        let rest = sim.predict_walk(id, &[0; 10]).unwrap();
        assert_eq!(own.drawn, Some((id, rest)), "no slide from the old life");
    }
}

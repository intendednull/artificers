//! The local player's own controls between the press and the room's log
//! (`docs/handoff/tick-stamped-inputs.md` §2). [`OwnInput`] knows which button changes the log has
//! not shown yet and which tick each should land on, and gives [`sim::Sim::predict_walk`] the
//! buttons to replay on the confirmed sim. Nothing here is sent, hashed or fed back to the sim.

use std::collections::VecDeque;

use proto::LogEntry;
use sim::{Act, SeatId, TickInput};

const TICKS_PER_MS: f64 = sim::TICKS_PER_SECOND as f64 / 1000.0;
/// Most ticks predicted past the confirmed sim (half a second). Behind by more, the body waits.
const MAX_AHEAD: u32 = 30;
/// A change the log has not shown after this long never reached the room.
const LOST_MS: u64 = 1_000;
/// Landings the clock is measured from. Their median ignores the few that a lost message delays.
const LANDINGS: usize = 9;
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
        // Until changes have landed, guess from the round trip: a change sent now meets a room
        // that is one round trip past the newest bundle here.
        if fresh && self.clock.is_none() {
            let trip = rtt_ms.unwrap_or(0) as f64 * TICKS_PER_MS;
            self.clock = Some(f64::from(self.logged_end) - 1.0 + trip - now as f64 * TICKS_PER_MS);
            self.clock_at = now;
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
        if self.landings.len() < 3 {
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
        let end = (expected(now).saturating_add(1)).clamp(self.logged_end, sim_tick + MAX_AHEAD);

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

    /// Nothing sent is still on its way.
    #[cfg(test)]
    pub(super) fn settled(&self) -> bool {
        self.pending.is_empty()
    }

    /// The connection or the seat changed: start again from the log.
    pub(super) fn restart(&mut self) {
        *self = OwnInput {
            next_seq: self.next_seq,
            counts: self.counts,
            ..OwnInput::default()
        };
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
}

//! What a relay may count about a Live Trial: how it went by which rules, and nothing about who played it.
//! No code, name, token, address or time of day. The numbers come from the room itself but for the tally, which
//! the players' own games add to their last vote.

use serde::{Deserialize, Serialize};
use sim::{LiveRules, Outcome, TeamId};

use super::{Phase, RoomCore};
use crate::{Act, Frames, LiveTally, SeatKind};

/// Whoever pressed nothing in this first part of a trial counts as idle. Hardly anybody is out by then.
const IDLE_TICKS: u32 = 30 * 60;

/// Who won, as far as anybody needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrialWinner {
    Player,
    /// A player who pressed nothing in the first half minute.
    Idle,
    Bot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrialEnd {
    Won(TrialWinner),
    Draw,
    /// The players' games came to different results.
    Split,
    /// Everybody left before the end.
    Abandoned,
}

/// One Live Trial, counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrialReport {
    pub rules: LiveRules,
    pub seats: u8,
    /// Seats of people, whoever left included.
    pub players: u8,
    /// Until the end, or until the last player was gone.
    pub seconds: u32,
    pub end: TrialEnd,
    /// Players who pressed nothing in the first half minute.
    pub idle: u8,
    /// Players who left, or were away too long, before the end.
    pub quits: u8,
    pub tally: Option<LiveTally>,
}

impl std::fmt::Display for TrialReport {
    /// `rules=leader seats=4 players=2 seconds=97 end=player idle=0 quits=1 knockouts=12 taken=4`
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let end = match self.end {
            TrialEnd::Won(TrialWinner::Player) => "player",
            TrialEnd::Won(TrialWinner::Idle) => "idle_player",
            TrialEnd::Won(TrialWinner::Bot) => "bot",
            TrialEnd::Draw => "draw",
            TrialEnd::Split => "split",
            TrialEnd::Abandoned => "abandoned",
        };
        write!(
            f,
            "rules={} seats={} players={} seconds={} end={end} idle={} quits={}",
            self.rules.key(),
            self.seats,
            self.players,
            self.seconds,
            self.idle,
            self.quits
        )?;
        if let Some(t) = self.tally {
            write!(f, " knockouts={} taken={}", t.knockouts, t.taken)?;
        }
        Ok(())
    }
}

/// What the room notes while a trial runs. Travels with a handoff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Presence {
    /// Seats that pressed something in the first [`IDLE_TICKS`], one bit each.
    acted: u8,
    /// The last tick with a player connected.
    last: u32,
}

impl Presence {
    pub(crate) fn input(&mut self, seat: usize, tick: u32, frames: &Frames) {
        // The page itself drops in whoever does nothing.
        let pressed = |i: &sim::TickInput| {
            i.buttons != 0 || i.act.is_some_and(|a| !matches!(a, Act::Respawn { .. }))
        };
        if tick < IDLE_TICKS && frames.0.iter().any(|(i, _)| pressed(i)) {
            self.acted |= 1u8.checked_shl(seat as u32).unwrap_or(0);
        }
    }

    pub(crate) fn seen(&mut self, tick: u32) {
        self.last = tick;
    }
}

impl RoomCore {
    fn trial(
        &self,
        at: u32,
        end: impl Fn(&dyn Fn(TeamId) -> TrialWinner) -> TrialEnd,
    ) -> Option<TrialReport> {
        let Phase::Live(l) = &self.phase else {
            return None;
        };
        if l.open_session {
            return None;
        }
        let human = |k: &SeatKind| matches!(k, SeatKind::Human);
        let idle = |i: usize| l.presence.acted & 1u8.checked_shl(i as u32).unwrap_or(0) == 0;
        let people = || {
            self.seats
                .iter()
                .enumerate()
                .filter(|(_, s)| human(&s.s.kind))
        };
        let count = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
        let winner = |team: TeamId| {
            let of = || people().filter(|(_, s)| s.s.team == team);
            if of().count() == 0 {
                TrialWinner::Bot
            } else if of().all(|(i, _)| idle(i)) {
                TrialWinner::Idle
            } else {
                TrialWinner::Player
            }
        };
        let end = end(&winner);
        let ticks = match end {
            TrialEnd::Abandoned => l.presence.last,
            // The votes on a result arrive after the tick it is about.
            _ => at,
        };
        Some(TrialReport {
            rules: self.config.live_rules,
            seats: count(self.seats.len()),
            players: count(people().count()),
            seconds: ticks / sim::TICKS_PER_SECOND,
            end,
            idle: count(people().filter(|(i, _)| idle(*i)).count()),
            quits: count(people().filter(|(_, s)| s.out).count()),
            tally: None,
        })
    }

    /// Call while the trial still runs, just before it ends with what was voted on for `tick`. `None`: no agreement.
    pub(crate) fn count_trial(
        &mut self,
        tick: u32,
        outcome: Option<Outcome>,
        tally: Option<LiveTally>,
    ) {
        let report = self.trial(tick, |winner| match outcome {
            Some(Outcome::Win(team)) => TrialEnd::Won(winner(team)),
            Some(Outcome::Draw) => TrialEnd::Draw,
            None => TrialEnd::Split,
        });
        self.finished_trial = report.map(|r| TrialReport { tally, ..r });
    }

    /// The Live Trial that has ended since the last call.
    pub fn take_finished_trial(&mut self) -> Option<TrialReport> {
        self.finished_trial.take()
    }

    /// The Live Trial that this room takes with it if it goes now.
    pub fn abandoned_trial(&self) -> Option<TrialReport> {
        self.trial(0, |_| TrialEnd::Abandoned)
    }
}

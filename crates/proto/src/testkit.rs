//! A tiny deterministic turn-based sim for netcode tests (F1). It implements [`LockstepSim`]
//! with the turn machine of tech §3.5 in miniature, so tests do not depend on `sim::Sim`'s
//! internals (which track A is replacing).
//!
//! Turn `n`: `TurnIntro` (non-interactive), `Action` (interactive; `Cast` goes to `Retreat`,
//! `EndTurn` or the timer to `TurnResolve`), `Retreat` (interactive), `Chaos`
//! (non-interactive), `TurnResolve` (non-interactive). Like the real sim (tech §4.3), a removed
//! active seat stops needing input and its `Action` (→ `TurnResolve`) or `Retreat` (→ `Chaos`)
//! ends on the next tick; with at most one team left in play, `Action` ends that way whoever's
//! turn it is. Exiting `TurnResolve` applies seat
//! removals, checks for a winner and the turn limit, and passes the turn to the next seat still
//! in play. Turn 0 belongs to `sim::first_seat(seed, seats)`. Every input, removal and tick folds into a digest.

use sim::{Act, ArtificerId, Needs, Outcome, SeatId, SimEvent, TeamId, TickInput, TurnPhase};

use crate::{LockstepSim, MatchStart};

/// Phase lengths (ticks) and the turn limit of a [`FakeSim`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FakeRules {
    pub intro: u32,
    pub action: u32,
    pub retreat: u32,
    pub chaos: u32,
    pub resolve: u32,
    /// The match is a draw after this many turns.
    pub turn_limit: u32,
}

impl Default for FakeRules {
    fn default() -> FakeRules {
        FakeRules {
            intro: 3,
            action: 24,
            retreat: 6,
            chaos: 5,
            resolve: 3,
            turn_limit: 10,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeSim {
    rules: FakeRules,
    seed: u64,
    teams: Vec<TeamId>,
    /// Bit `i`: seat `i` in play.
    alive: u8,
    /// Removals applied at the next `TurnResolve` exit.
    leaving: u8,
    tick: u32,
    turn: u32,
    phase: TurnPhase,
    /// Ticks spent in the current phase.
    in_phase: u32,
    active: SeatId,
    digest: u64,
    finished: Option<Outcome>,
    /// Test hook: perturbs the hash of this peer from this turn on (a simulated desync).
    poison_from_turn: Option<u32>,
}

impl FakeSim {
    /// Seats and teams come from the logged start; phase lengths from `rules`.
    pub fn from_start(start: &MatchStart, rules: FakeRules) -> FakeSim {
        let teams: Vec<TeamId> = start.seats.iter().map(|s| s.team).collect();
        let n = teams.len().min(8);
        FakeSim {
            rules,
            seed: start.seed,
            teams,
            alive: if n == 8 { u8::MAX } else { (1u8 << n) - 1 },
            leaving: 0,
            tick: 0,
            turn: 0,
            phase: TurnPhase::TurnIntro,
            in_phase: 0,
            active: sim::first_seat(start.seed, n as u8),
            digest: mix(start.seed ^ 0xF00D),
            finished: None,
            poison_from_turn: None,
        }
    }

    /// Makes this peer's hashes wrong from `turn` on.
    pub fn poison(&mut self, turn: u32) {
        self.poison_from_turn = Some(turn);
    }

    pub fn turn(&self) -> u32 {
        self.turn
    }

    pub fn phase(&self) -> TurnPhase {
        self.phase
    }

    /// The sim ends the current interactive phase on its next tick (tech §4.3): the active seat
    /// was removed, or (in `Action`) at most one team is left in play.
    fn phase_ending(&self) -> bool {
        let in_play = self.alive & !self.leaving;
        match self.phase {
            TurnPhase::Retreat => in_play & (1 << self.active.0) == 0,
            TurnPhase::Action => {
                let mut teams: Vec<TeamId> = (0..self.teams.len())
                    .filter(|&i| in_play & (1 << i) != 0)
                    .map(|i| self.teams[i])
                    .collect();
                teams.sort();
                teams.dedup();
                in_play & (1 << self.active.0) == 0 || teams.len() <= 1
            }
            _ => false,
        }
    }

    fn fold(&mut self, x: u64) {
        self.digest = mix(self.digest ^ x);
    }

    fn enter(&mut self, phase: TurnPhase, out: &mut Vec<SimEvent>) {
        self.phase = phase;
        self.in_phase = 0;
        out.push(SimEvent::PhaseChanged {
            phase,
            turn: self.turn,
            round: 0,
        });
    }

    fn end_turn(&mut self, out: &mut Vec<SimEvent>) {
        self.alive &= !self.leaving;
        self.leaving = 0;
        let alive_teams = {
            let mut t: Vec<TeamId> = (0..self.teams.len())
                .filter(|&i| self.alive & (1 << i) != 0)
                .map(|i| self.teams[i])
                .collect();
            t.sort();
            t.dedup();
            t
        };
        let outcome = match alive_teams.as_slice() {
            [] => Some(Outcome::Draw),
            [t] => Some(Outcome::Win(*t)),
            _ if self.turn + 1 >= self.rules.turn_limit => Some(Outcome::Draw),
            _ => None,
        };
        if let Some(outcome) = outcome {
            self.finished = Some(outcome);
            out.push(SimEvent::MatchEnded { outcome });
            return;
        }
        let n = self.teams.len() as u8;
        let mut next = self.active.0;
        for _ in 0..n {
            next = (next + 1) % n;
            if self.alive & (1 << next) != 0 {
                break;
            }
        }
        self.active = SeatId(next);
        self.turn += 1;
        self.enter(TurnPhase::TurnIntro, out);
        out.push(SimEvent::TurnBegan {
            seat: self.active,
            artificer: ArtificerId(next),
        });
    }
}

impl LockstepSim for FakeSim {
    fn needs(&self) -> Needs {
        if let Some(o) = self.finished {
            return Needs::Finished(o);
        }
        match self.phase {
            TurnPhase::Action | TurnPhase::Retreat if self.phase_ending() => Needs::Nothing,
            TurnPhase::Action | TurnPhase::Retreat | TurnPhase::Sandbox => {
                Needs::Input(self.active)
            }
            _ => Needs::Nothing,
        }
    }

    fn tick(&mut self, input: TickInput, out: &mut Vec<SimEvent>) {
        if self.finished.is_some() {
            return;
        }
        let ending = self.phase_ending();
        let interactive = matches!(self.phase, TurnPhase::Action | TurnPhase::Retreat);
        if interactive && !ending {
            let act = match input.act {
                None => 0,
                Some(Act::Cast { slot, power, .. }) => {
                    1 | u64::from(slot) << 8 | u64::from(power) << 16
                }
                Some(Act::Swift { power }) => 2 | u64::from(power) << 16,
                Some(Act::EndTurn) => 3,
                // The fake sim has no sandbox; fold a fixed tag so the input still hashes.
                Some(Act::Sandbox(_)) => 4,
                Some(Act::CastStroke { slot, stroke }) => {
                    5 | u64::from(slot) << 8 | u64::from(stroke.n) << 16
                }
            };
            self.fold(u64::from(input.buttons) | u64::from(input.aim) << 8 | act << 24);
        }
        self.in_phase += 1;
        self.tick += 1;
        self.fold(u64::from(self.tick));
        let r = self.rules;
        match self.phase {
            TurnPhase::Action if ending => self.enter(TurnPhase::TurnResolve, out),
            TurnPhase::Retreat if ending => self.enter(TurnPhase::Chaos, out),
            TurnPhase::TurnIntro if self.in_phase >= r.intro => self.enter(TurnPhase::Action, out),
            TurnPhase::Action => match input.act {
                Some(Act::Cast { .. } | Act::CastStroke { .. }) => {
                    self.enter(TurnPhase::Retreat, out)
                }
                Some(Act::EndTurn) => self.enter(TurnPhase::TurnResolve, out),
                _ if self.in_phase >= r.action => self.enter(TurnPhase::TurnResolve, out),
                _ => {}
            },
            TurnPhase::Retreat if self.in_phase >= r.retreat => self.enter(TurnPhase::Chaos, out),
            TurnPhase::Chaos if self.in_phase >= r.chaos => self.enter(TurnPhase::TurnResolve, out),
            TurnPhase::TurnResolve if self.in_phase >= r.resolve => self.end_turn(out),
            _ => {}
        }
    }

    fn state_hash(&mut self) -> u64 {
        let mut h = mix(self.digest ^ u64::from(self.alive) << 40 ^ u64::from(self.leaving) << 48);
        h = mix(h ^ u64::from(self.turn) ^ u64::from(self.active.0) << 32);
        if self.poison_from_turn.is_some_and(|t| self.turn >= t) {
            h ^= 1;
        }
        h
    }

    fn tick_count(&self) -> u32 {
        self.tick
    }

    fn remove_seat(&mut self, seat: SeatId) {
        if usize::from(seat.0) < self.teams.len() {
            self.leaving |= 1 << seat.0;
            self.fold(0xDEAD_0000 | u64::from(seat.0));
        }
    }
}

/// SplitMix64 finaliser.
pub fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A seeded generator for property tests (no `proptest` dependency).
#[derive(Clone, Debug)]
pub struct Gen(pub u64);

impl Gen {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        mix(self.0)
    }
    /// Uniform-ish in `0..n` (`n > 0`).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
    pub fn chance(&mut self, per_mille: u64) -> bool {
        self.below(1000) < per_mille
    }
    /// A plausible random input; occasionally casts or ends the turn.
    pub fn input(&mut self) -> TickInput {
        let act = match self.below(40) {
            0 => Some(Act::EndTurn),
            1 => Some(Act::Cast {
                slot: self.below(sim::SLOTS as u64) as u8,
                power: 1 + self.below(100) as u8,
            }),
            _ => None,
        };
        TickInput {
            buttons: self.below(32) as u8,
            aim: self.below(65536) as u16,
            act,
        }
    }
}

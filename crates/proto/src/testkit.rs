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

use serde::{Deserialize, Serialize};
use sim::{
    Act, ArtificerId, MatchMode, Needs, Outcome, SandboxOp, SeatId, SeatStart, SimEvent, TeamId,
    TickInput, TurnPhase,
};

use crate::{LockstepSim, MAX_SEATS, MatchStart};

/// Returns a valid minimal spellbook for netcode / relay tests without linking `sim` directly.
pub fn default_spellbook(name: &str) -> sim::Spellbook {
    let mut b = sim::Tables::minimal().default_spellbook.clone();
    b.name = name.into();
    b
}

/// Phase lengths (ticks) and the turn limit of a [`FakeSim`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FakeRules {
    pub intro: u32,
    pub action: u32,
    pub retreat: u32,
    pub chaos: u32,
    pub resolve: u32,
    /// The match is a draw after this many turns (in Live Trial, after `turn_limit * 60` ticks).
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Test hook: perturbs the hash of this peer from this turn (or live tick) on.
    poison_from_turn: Option<u32>,
    /// Live Trial (`MatchMode::Live`) or Open Sandbox (`enable_open_sandbox`).
    live: bool,
    open_sandbox: bool,
    /// Book name hashes per seat (tracks spellbook swaps in Open Sandbox).
    book_hashes: [u64; MAX_SEATS as usize],
    /// Terrain paint mutations & spawned dummies (for Open Sandbox E2E tests).
    paint_ops: u32,
    dummies: Vec<(u16, u16)>,
}

impl FakeSim {
    /// Seats and teams come from the logged start; phase lengths from `rules`.
    pub fn from_start(start: &MatchStart, rules: FakeRules) -> FakeSim {
        let teams: Vec<TeamId> = start.seats.iter().map(|s| s.team).collect();
        let n = teams.len().min(8);
        let live = start.config.mode == MatchMode::Live;
        let mut book_hashes = [0u64; MAX_SEATS as usize];
        for (i, s) in start.seats.iter().take(MAX_SEATS as usize).enumerate() {
            book_hashes[i] = xxhash_rust::xxh3::xxh3_64(s.spellbook.name.as_bytes());
        }
        FakeSim {
            rules,
            seed: start.seed,
            teams,
            alive: if n == 8 { u8::MAX } else { (1u8 << n) - 1 },
            leaving: 0,
            tick: 0,
            turn: 0,
            phase: if live {
                TurnPhase::Sandbox
            } else {
                TurnPhase::TurnIntro
            },
            in_phase: 0,
            active: sim::first_seat(start.seed, n.max(1) as u8),
            digest: mix(start.seed ^ 0xF00D),
            finished: None,
            poison_from_turn: None,
            live,
            open_sandbox: false,
            book_hashes,
            paint_ops: 0,
            dummies: Vec::new(),
        }
    }

    /// Makes this peer's hashes wrong from `turn` (or live tick) on.
    pub fn poison(&mut self, turn: u32) {
        self.poison_from_turn = Some(turn);
    }

    pub fn turn(&self) -> u32 {
        self.turn
    }

    pub fn phase(&self) -> TurnPhase {
        self.phase
    }

    pub fn paint_ops(&self) -> u32 {
        self.paint_ops
    }

    pub fn dummies(&self) -> &[(u16, u16)] {
        &self.dummies
    }

    pub fn seat_alive(&self, seat: SeatId) -> bool {
        usize::from(seat.0) < usize::from(MAX_SEATS) && (self.alive & (1u8 << seat.0)) != 0
    }

    pub fn seat_book_hash(&self, seat: SeatId) -> u64 {
        self.book_hashes
            .get(usize::from(seat.0))
            .copied()
            .unwrap_or(0)
    }

    /// Serialises this `FakeSim` for snapshot-join tests.
    pub fn snapshot(&self) -> Vec<u8> {
        crate::encode(self)
    }

    /// Restores a `FakeSim` from untrusted bytes with basic structural bounds.
    pub fn restore(bytes: &[u8]) -> Result<FakeSim, String> {
        if bytes.len() > crate::MAX_SNAPSHOT_RAW_BYTES {
            return Err("snapshot too large".into());
        }
        let s: FakeSim =
            crate::decode(bytes).map_err(|_| "malformed FakeSim snapshot".to_string())?;
        if s.teams.len() > usize::from(MAX_SEATS) || s.dummies.len() > 10 {
            return Err("FakeSim snapshot out of bounds".into());
        }
        Ok(s)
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
        if self.live {
            return Needs::All;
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
                Some(Act::Respawn { x, y }) => 9 | u64::from(x) << 8 | u64::from(y) << 24,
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

    fn tick_multi(&mut self, inputs: &[TickInput], out: &mut Vec<SimEvent>) {
        if self.finished.is_some() {
            return;
        }
        if !self.live {
            let input = inputs.first().copied().unwrap_or_default();
            self.tick(input, out);
            return;
        }
        let n_slots = if self.open_sandbox {
            usize::from(MAX_SEATS)
        } else {
            self.teams.len().clamp(1, usize::from(MAX_SEATS))
        };
        let rot = ((self.tick / 60) as usize) % n_slots;
        for k in 0..n_slots {
            let s = (rot + k) % n_slots;
            if (self.alive & (1u8 << s)) == 0 {
                continue;
            }
            let input = inputs.get(s).copied().unwrap_or_default();
            let act_tag = match input.act {
                None => 0u64,
                Some(Act::Cast { slot, power }) => {
                    1 | u64::from(slot) << 8 | u64::from(power) << 16
                }
                Some(Act::Swift { power }) => 2 | u64::from(power) << 16,
                Some(Act::EndTurn) => 3,
                Some(Act::CastStroke { slot, stroke }) => {
                    5 | u64::from(slot) << 8 | u64::from(stroke.n) << 16
                }
                Some(Act::Sandbox(SandboxOp::Paint { x, y, radius, mat })) => {
                    self.paint_ops = self.paint_ops.wrapping_add(1);
                    6 | u64::from(x) << 8
                        | u64::from(y) << 24
                        | u64::from(radius) << 40
                        | u64::from(mat.0) << 48
                }
                Some(Act::Sandbox(SandboxOp::SpawnDummy { x, y })) => {
                    if self.dummies.len() < 10 {
                        self.dummies.push((x, y));
                    }
                    7 | u64::from(x) << 8 | u64::from(y) << 24
                }
                Some(Act::Sandbox(_)) => 8,
                Some(Act::Respawn { x, y }) => 9 | u64::from(x) << 8 | u64::from(y) << 24,
            };
            self.fold(
                (s as u64)
                    ^ (u64::from(input.buttons) << 8)
                    ^ (u64::from(input.aim) << 16)
                    ^ (act_tag << 32)
                    ^ self.book_hashes[s],
            );
        }
        self.tick += 1;
        self.fold(u64::from(self.tick) ^ (u64::from(self.paint_ops) << 32));
        if !self.open_sandbox {
            let mut alive_teams: Vec<TeamId> = (0..self.teams.len())
                .filter(|&i| (self.alive & (1u8 << i)) != 0)
                .map(|i| self.teams[i])
                .collect();
            alive_teams.sort();
            alive_teams.dedup();
            let outcome = match alive_teams.as_slice() {
                [] => Some(Outcome::Draw),
                [t] => Some(Outcome::Win(*t)),
                _ if self.tick >= self.rules.turn_limit.saturating_mul(60) => Some(Outcome::Draw),
                _ => None,
            };
            if let Some(outcome) = outcome {
                self.finished = Some(outcome);
                out.push(SimEvent::MatchEnded { outcome });
            }
        }
    }

    fn state_hash(&mut self) -> u64 {
        let mut h = mix(self.digest ^ u64::from(self.alive) << 40 ^ u64::from(self.leaving) << 48);
        h = mix(h ^ u64::from(self.turn) ^ u64::from(self.active.0) << 32);
        if self.live {
            h = mix(h ^ u64::from(self.paint_ops) ^ ((self.dummies.len() as u64) << 32));
            for &bh in &self.book_hashes {
                h = mix(h ^ bh);
            }
            if self.poison_from_turn.is_some_and(|t| self.tick >= t) {
                h ^= 1;
            }
        } else if self.poison_from_turn.is_some_and(|t| self.turn >= t) {
            h ^= 1;
        }
        h
    }

    fn tick_count(&self) -> u32 {
        self.tick
    }

    fn remove_seat(&mut self, seat: SeatId) {
        if self.open_sandbox {
            let i = usize::from(seat.0);
            if i < usize::from(MAX_SEATS) {
                self.alive &= !(1u8 << i);
                self.leaving &= !(1u8 << i);
                self.book_hashes[i] = 0;
                self.fold(0xDEAD_1000 | u64::from(seat.0));
            }
            return;
        }
        if usize::from(seat.0) < self.teams.len() {
            if self.live {
                self.alive &= !(1u8 << seat.0);
            } else {
                self.leaving |= 1 << seat.0;
            }
            self.fold(0xDEAD_0000 | u64::from(seat.0));
        }
    }

    fn is_live(&self) -> bool {
        self.live
    }

    fn is_open_sandbox(&self) -> bool {
        self.open_sandbox
    }

    fn enable_open_sandbox(&mut self) {
        self.live = true;
        self.open_sandbox = true;
        self.phase = TurnPhase::Sandbox;
    }

    fn add_seat(
        &mut self,
        seat: SeatId,
        start: SeatStart,
        at: Option<(u16, u16)>,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        let i = usize::from(seat.0);
        if !self.open_sandbox || i >= usize::from(MAX_SEATS) || (self.alive & (1u8 << i)) != 0 {
            return false;
        }
        while self.teams.len() <= i {
            self.teams.push(TeamId(self.teams.len() as u8));
        }
        self.teams[i] = start.team;
        self.alive |= 1u8 << i;
        self.leaving &= !(1u8 << i);
        let bh = xxhash_rust::xxh3::xxh3_64(start.spellbook.name.as_bytes());
        self.book_hashes[i] = bh;
        let (ax, ay) = at.unwrap_or((128 + u16::from(seat.0) * 32, 128));
        self.fold(
            0x1014_0000 | u64::from(seat.0) | (u64::from(ax) << 16) | (u64::from(ay) << 32) ^ bh,
        );
        out.push(SimEvent::Respawned {
            artificer: ArtificerId(seat.0),
            at: sim::Px {
                x: i32::from(ax),
                y: i32::from(ay),
            },
            fallback: at.is_none(),
        });
        true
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

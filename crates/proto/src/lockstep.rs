//! [`Lockstep`]: drives a sim from the canonical log (tech §4.2).
//!
//! # The reading rule
//!
//! Every peer must apply every log entry at the same sim state. Non-interactive ticks are
//! free-run, so *when* an entry arrives is not a safe reference point. Instead, `Lockstep` reads
//! the next log entry only when the sim needs input and no frames are buffered. The sim state at
//! that moment is a pure function of the entries already read, so it is the same on every peer.
//! `Ctl` entries take effect exactly then:
//!
//! - `Forfeit(s)` read while the sim needs input from `s` forfeits that turn: `Act::EndTurn` is
//!   fed on every remaining interactive tick of it, and later frames for it are discarded.
//! - `SeatLeft(s)` and `Concede(s)` call [`LockstepSim::remove_seat`] (once per seat) and nothing
//!   else (tech §4.3). The sim does the rest: if `s` was active in an interactive phase it stops
//!   needing input and ends that phase itself on the next tick; if at most one team is left, an
//!   `Action` phase ends that way whoever's turn it is; the artificers go at the next `TurnResolve`.
//!
//! Read when the sim does *not* need input from `s`, `Forfeit(s)` is a no-op: that turn's last
//! frames preceded it in log order. A `Ctl` logged while the sim free-runs a non-interactive
//! phase applies at the first interactive tick that follows, since nothing reads the log before
//! then (both are tested in `tests/lockstep_rules.rs`).
//!
//! Frames from the wrong seat or another turn are discarded identically everywhere.
//!
//! # The turn leader
//!
//! A client that owns the active seat simulates its own input at once ([`Lockstep::push_local`])
//! and sends it in batches of [`BATCH_TICKS`]. Before the first unconfirmed tick it clones the
//! driver (the turn-start snapshot, tech §2.7). Echoes of its own batches confirm the speculative
//! ticks; any other entry (a `Forfeit` on a missed deadline, a `Concede`) restores the snapshot,
//! replays the canonical log, and re-applies whatever unconfirmed input is still valid.
//! `TurnHash`es computed during speculation are only released once every tick before them is
//! confirmed, so a leader never reports a hash that the canonical log would not produce.

use std::collections::VecDeque;

use sim::{Act, Needs, Outcome, SeatId, SimEvent, TickInput, TurnPhase};

use crate::{ClientMsg, Ctl, Frames, LogEntry, Seq, Turn, TurnHash};

/// What [`Lockstep`] needs from a simulation. Implemented by [`sim::Sim`] and by test sims.
///
/// `Clone` is the snapshot (tech §2.3: a clone is a snapshot).
pub trait LockstepSim: Clone {
    fn needs(&self) -> Needs;
    fn tick(&mut self, input: TickInput, out: &mut Vec<SimEvent>);
    fn state_hash(&mut self) -> u64;
    fn tick_count(&self) -> u32;
    fn remove_seat(&mut self, seat: SeatId);
}

impl LockstepSim for sim::Sim {
    fn needs(&self) -> Needs {
        sim::Sim::needs(self)
    }
    fn tick(&mut self, input: TickInput, out: &mut Vec<SimEvent>) {
        sim::Sim::tick(self, input, out);
    }
    fn state_hash(&mut self) -> u64 {
        sim::Sim::state_hash(self)
    }
    fn tick_count(&self) -> u32 {
        sim::Sim::tick_count(self)
    }
    fn remove_seat(&mut self, seat: SeatId) {
        sim::Sim::remove_seat(self, seat);
    }
}

/// Input ticks per `ClientMsg::Input` batch (tech §4.2: 15 messages per second at 60 Hz).
pub const BATCH_TICKS: usize = 4;

/// Upper bound on ticks one rollback replay may run, so a broken sim cannot hang a client.
const REPLAY_TICK_CAP: u32 = 1 << 22;

/// A log protocol violation. The client should drop the connection and reload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockstepError {
    /// `seq` is not the next expected sequence number (a gap; duplicates are ignored).
    Gap { expected: Seq, got: Seq },
    /// A second `Start` entry.
    DuplicateStart,
}

/// Position inside the `Frames` of the `Input` entry being consumed.
#[derive(Clone, Debug)]
struct FrameCursor {
    seat: SeatId,
    turn: Turn,
    runs: Frames,
    run: usize,
    used: u16,
}

impl FrameCursor {
    fn next(&mut self) -> Option<TickInput> {
        loop {
            let &(input, n) = self.runs.0.get(self.run)?;
            if self.used < n {
                self.used += 1;
                return Some(input);
            }
            self.run += 1;
            self.used = 0;
        }
    }
}

/// The canonical driver state. Cloning it is the turn-start snapshot.
#[derive(Clone, Debug)]
struct Driver<S> {
    sim: S,
    /// Index into `Lockstep::log` of the next entry to read.
    cursor: usize,
    frames: Option<FrameCursor>,
    /// The turn being forfeited: `EndTurn` is fed while the sim needs this seat's input in it.
    forfeit: Option<(SeatId, Turn)>,
    removed: Vec<SeatId>,
    /// From the last `PhaseChanged`.
    turn: Turn,
    /// Computed at `TurnResolve` entry, waiting for the next active seat.
    pending_hash: Option<(Turn, u32, u64)>,
    /// Every `TurnHash` this driver produced, in order.
    hashes: Vec<TurnHash>,
}

impl<S> Driver<S> {
    /// Canonical frames buffered and not yet consumed.
    fn frames_pending(&self) -> bool {
        self.frames.as_ref().is_some_and(|f| {
            f.runs
                .0
                .get(f.run)
                .is_some_and(|&(_, n)| f.used < n || f.run + 1 < f.runs.0.len())
        })
    }
}

enum Step {
    Ticked,
    Read,
    Blocked,
}

impl<S: LockstepSim> Driver<S> {
    fn tick(&mut self, input: TickInput, scratch: &mut Vec<SimEvent>, out: &mut Vec<SimEvent>) {
        scratch.clear();
        self.sim.tick(input, scratch);
        let mut resolve = false;
        for ev in scratch.iter() {
            if let SimEvent::PhaseChanged { phase, turn, .. } = *ev {
                self.turn = turn;
                if phase == TurnPhase::TurnResolve {
                    resolve = true;
                }
            }
        }
        if resolve {
            let tick = self.sim.tick_count();
            let hash = self.sim.state_hash();
            self.pending_hash = Some((self.turn, tick, hash));
        }
        out.extend_from_slice(scratch);
    }

    /// Completes a pending `TurnHash` once the next active seat (or the end) is known.
    fn settle_hash(&mut self, needs: Needs) {
        let next_seat = match needs {
            Needs::Input(seat) => Some(seat),
            Needs::Finished(_) => None,
            Needs::Nothing | Needs::All => return,
        };
        if let Some((turn, tick, hash)) = self.pending_hash.take() {
            self.hashes.push(TurnHash {
                turn,
                tick,
                hash,
                next_seat,
            });
        }
    }

    /// One unit of canonical progress. `free_run_only` stops at the first tick that needs input
    /// (the leader does that while speculating).
    fn step(
        &mut self,
        log: &[LogEntry],
        free_run_only: bool,
        scratch: &mut Vec<SimEvent>,
        out: &mut Vec<SimEvent>,
    ) -> Step {
        let needs = self.sim.needs();
        self.settle_hash(needs);
        match needs {
            // Entries logged after the end (frames sent before the sender saw it) change
            // nothing; consume them so the driver reports caught up.
            Needs::Finished(_) if self.cursor < log.len() => {
                self.cursor += 1;
                Step::Read
            }
            Needs::Finished(_) => Step::Blocked,
            Needs::All => Step::Blocked,
            Needs::Nothing => {
                self.frames = None;
                self.tick(TickInput::default(), scratch, out);
                Step::Ticked
            }
            Needs::Input(_) if free_run_only => Step::Blocked,
            Needs::Input(seat) => {
                if self.forfeit == Some((seat, self.turn)) {
                    let end = TickInput {
                        act: Some(Act::EndTurn),
                        ..TickInput::default()
                    };
                    self.tick(end, scratch, out);
                    return Step::Ticked;
                }
                if let Some(f) = &mut self.frames
                    && f.seat == seat
                    && f.turn == self.turn
                    && let Some(input) = f.next()
                {
                    self.tick(input, scratch, out);
                    return Step::Ticked;
                }
                self.frames = None;
                match log.get(self.cursor) {
                    Some(entry) => {
                        self.cursor += 1;
                        self.read(entry, seat);
                        Step::Read
                    }
                    None => Step::Blocked,
                }
            }
        }
    }

    fn read(&mut self, entry: &LogEntry, active: SeatId) {
        match entry {
            LogEntry::Start(_) => {}
            LogEntry::Input { seat, turn, frames } => {
                if *seat == active
                    && *turn == self.turn
                    && self.forfeit != Some((active, self.turn))
                {
                    self.frames = Some(FrameCursor {
                        seat: *seat,
                        turn: *turn,
                        runs: frames.clone(),
                        run: 0,
                        used: 0,
                    });
                }
            }
            LogEntry::Ctl(ctl) => {
                match *ctl {
                    Ctl::Forfeit(seat) => {
                        if seat == active {
                            self.forfeit = Some((seat, self.turn));
                        }
                    }
                    // tech §4.3: remove_seat and nothing else; the sim ends the phase itself.
                    Ctl::SeatLeft(seat) | Ctl::Concede(seat) => {
                        if !self.removed.contains(&seat) {
                            self.removed.push(seat);
                            self.sim.remove_seat(seat);
                        }
                    }
                }
            }
        }
    }

    /// Runs canonical steps until blocked or `max_ticks` ticks.
    fn run(
        &mut self,
        log: &[LogEntry],
        max_ticks: u32,
        scratch: &mut Vec<SimEvent>,
        out: &mut Vec<SimEvent>,
    ) -> u32 {
        let mut ticks = 0;
        while ticks < max_ticks {
            match self.step(log, false, scratch, out) {
                Step::Ticked => ticks += 1,
                Step::Read => {}
                Step::Blocked => break,
            }
        }
        ticks
    }
}

/// Speculative state of the turn leader.
#[derive(Debug)]
struct Spec<S> {
    /// The driver before the first unconfirmed tick.
    base: Driver<S>,
    /// Index into the log of the next entry expected to echo our input.
    cursor: usize,
    seat: SeatId,
    turn: Turn,
    /// Ticks simulated locally and not yet echoed by the log.
    unconfirmed: VecDeque<TickInput>,
}

/// Drives a [`LockstepSim`] from the canonical log, simulating the local active seat's input
/// immediately (tech §4.2). Pure: no clock, no I/O.
///
/// Typical client loop, once per frame: feed `ServerMsg::Log` to [`Lockstep::on_log`], call
/// [`Lockstep::advance`], and if [`Lockstep::local_turn`] names a seat, gather that seat's input
/// and call [`Lockstep::push_local`]; send everything from [`Lockstep::drain_outgoing`].
#[derive(Debug)]
pub struct Lockstep<S> {
    d: Driver<S>,
    /// Sequence number of the `Start` entry the sim was built from.
    start_seq: Seq,
    /// Entries after `Start`; `log[i]` has sequence number `start_seq + 1 + i`.
    log: Vec<LogEntry>,
    local: Vec<SeatId>,
    spec: Option<Spec<S>>,
    /// Local frames not yet sent, for `(seat, turn)`.
    batch: Vec<TickInput>,
    batch_key: Option<(SeatId, Turn)>,
    outbox: Vec<ClientMsg>,
    /// How many of `d.hashes` were released to the outbox (and form the hash trail).
    released: usize,
    desync: Option<Turn>,
    scratch: Vec<SimEvent>,
    rollbacks: u32,
}

impl<S: LockstepSim> Lockstep<S> {
    /// `sim` was built (by `content::resolve` and `Sim::new`, or a test sim) from the `Start`
    /// entry at `start_seq`. `local` are the seats this client owns and drives.
    pub fn new(sim: S, start_seq: Seq, local: Vec<SeatId>) -> Lockstep<S> {
        Lockstep {
            d: Driver {
                sim,
                cursor: 0,
                frames: None,
                forfeit: None,
                removed: Vec::new(),
                turn: 0,
                pending_hash: None,
                hashes: Vec::new(),
            },
            start_seq,
            log: Vec::new(),
            local,
            spec: None,
            batch: Vec::new(),
            batch_key: None,
            outbox: Vec::new(),
            released: 0,
            desync: None,
            scratch: Vec::new(),
            rollbacks: 0,
        }
    }

    /// Changes the locally driven seats (seat ownership moved, e.g. bots after admin migration).
    /// Drops any unsent local input and rolls back active speculation for seats this client no
    /// longer drives so canonical entries from the new owner apply immediately.
    pub fn set_local_seats(&mut self, local: Vec<SeatId>) {
        self.local = local;
        if let Some((seat, _)) = self.batch_key
            && !self.local.contains(&seat)
        {
            self.batch.clear();
            self.batch_key = None;
        }
        self.outbox
            .retain(|m| !matches!(m, ClientMsg::Input { seat, .. } if !self.local.contains(seat)));
        if let Some(spec) = &self.spec
            && !self.local.contains(&spec.seat)
            && let Some(spec) = self.spec.take()
        {
            self.d = spec.base;
            let mut discard = Vec::new();
            self.d
                .run(&self.log, REPLAY_TICK_CAP, &mut self.scratch, &mut discard);
        }
    }

    /// The seats currently driven locally by this lockstep driver.
    pub fn local_seats(&self) -> &[SeatId] {
        &self.local
    }

    /// The next sequence number this client expects. `resume_seq` on reconnect is this minus 1.
    pub fn next_seq(&self) -> Seq {
        self.start_seq
            .saturating_add(1)
            .saturating_add(u32::try_from(self.log.len()).unwrap_or(u32::MAX))
    }

    /// The canonical log after `Start`.
    pub fn log(&self) -> &[LogEntry] {
        &self.log
    }

    /// Accepts one canonical entry. Duplicates (already-received `seq`) are ignored.
    pub fn on_log(&mut self, seq: Seq, entry: LogEntry) -> Result<(), LockstepError> {
        let expected = self.next_seq();
        if seq < expected {
            return Ok(());
        }
        if seq > expected {
            return Err(LockstepError::Gap { expected, got: seq });
        }
        if matches!(entry, LogEntry::Start(_)) {
            return Err(LockstepError::DuplicateStart);
        }
        self.log.push(entry);
        if self.spec.is_some() {
            self.reconcile();
        }
        Ok(())
    }

    /// Matches newly logged entries against the leader's unconfirmed ticks.
    fn reconcile(&mut self) {
        let Some(spec) = &mut self.spec else { return };
        while let Some(entry) = self.log.get(spec.cursor) {
            let echo = match entry {
                LogEntry::Input { seat, turn, frames }
                    if *seat == spec.seat
                        && *turn == spec.turn
                        && frames.ticks() as usize <= spec.unconfirmed.len()
                        && frames
                            .decode()
                            .zip(spec.unconfirmed.iter())
                            .all(|(a, b)| a == *b) =>
                {
                    Some(frames.ticks() as usize)
                }
                _ => None,
            };
            match echo {
                Some(n) => {
                    spec.unconfirmed.drain(..n);
                    spec.cursor += 1;
                    if spec.unconfirmed.is_empty() {
                        self.d.cursor = spec.cursor;
                        self.spec = None;
                        return;
                    }
                }
                None => {
                    self.rollback();
                    return;
                }
            }
        }
    }

    /// Restores the turn-start snapshot, replays the canonical log, and re-applies unconfirmed
    /// local input if it is still valid.
    fn rollback(&mut self) {
        let Some(spec) = self.spec.take() else { return };
        self.rollbacks = self.rollbacks.saturating_add(1);
        self.d = spec.base;
        let mut discard = Vec::new();
        self.d
            .run(&self.log, REPLAY_TICK_CAP, &mut self.scratch, &mut discard);
        // Unconfirmed input that the canonical log may still echo (it was sent, or is in
        // `batch`): simulate it again on top of the canonical state, if that seat's turn goes on.
        for input in spec.unconfirmed {
            if self.local_turn() != Some(spec.seat) || self.d.turn != spec.turn {
                // The turn ended canonically (forfeit): the rest, and unsent frames, are void.
                self.batch.clear();
                self.batch_key = None;
                break;
            }
            self.speculate(spec.seat, input, &mut discard);
        }
    }

    /// Ticks the local seat once without queueing it for sending.
    fn speculate(&mut self, seat: SeatId, input: TickInput, out: &mut Vec<SimEvent>) {
        if self.spec.is_none() {
            self.spec = Some(Spec {
                base: self.d.clone(),
                cursor: self.d.cursor,
                seat,
                turn: self.d.turn,
                unconfirmed: VecDeque::new(),
            });
        }
        self.d.tick(input, &mut self.scratch, out);
        if let Some(spec) = &mut self.spec {
            spec.unconfirmed.push_back(input);
        }
    }

    /// The local seat whose input the sim needs now, if any. Call [`Lockstep::push_local`] with
    /// that seat's input for one tick.
    pub fn local_turn(&self) -> Option<SeatId> {
        if self.desync.is_some() {
            return None;
        }
        let Needs::Input(seat) = self.d.sim.needs() else {
            return None;
        };
        if !self.local.contains(&seat) || self.d.forfeit == Some((seat, self.d.turn)) {
            return None;
        }
        match &self.spec {
            Some(spec) => (spec.seat == seat && spec.turn == self.d.turn).then_some(seat),
            // Not speculating: only once caught up with the canonical log.
            None => (self.d.cursor == self.log.len() && !self.d.frames_pending()).then_some(seat),
        }
    }

    /// Simulates one tick of local input for the active local seat and queues it for sending.
    /// Returns `false` (and does nothing) unless [`Lockstep::local_turn`] is `Some`.
    pub fn push_local(&mut self, input: TickInput, events: &mut Vec<SimEvent>) -> bool {
        let Some(seat) = self.local_turn() else {
            return false;
        };
        let turn = self.d.turn;
        if self.batch_key != Some((seat, turn)) {
            self.flush();
            self.batch_key = Some((seat, turn));
        }
        self.speculate(seat, input, events);
        self.batch.push(input);
        let still = self.d.sim.needs() == Needs::Input(seat) && self.d.turn == turn;
        if self.batch.len() >= BATCH_TICKS || !still {
            self.flush();
        }
        true
    }

    fn flush(&mut self) {
        if let Some((seat, turn)) = self.batch_key
            && !self.batch.is_empty()
        {
            self.outbox.push(ClientMsg::Input {
                seat,
                turn,
                frames: Frames::encode(&self.batch),
            });
        }
        self.batch.clear();
    }

    /// Advances the sim through canonical entries and free-run ticks, at most `max_ticks` ticks.
    /// Events of the ticks run are appended to `events`. Returns the ticks run.
    pub fn advance(&mut self, max_ticks: u32, events: &mut Vec<SimEvent>) -> u32 {
        if self.desync.is_some() {
            return 0;
        }
        let ticks = if self.spec.is_some() {
            let mut n = 0;
            while n < max_ticks {
                match self.d.step(&self.log, true, &mut self.scratch, events) {
                    Step::Ticked => n += 1,
                    Step::Read | Step::Blocked => break,
                }
            }
            n
        } else {
            self.d.run(&self.log, max_ticks, &mut self.scratch, events)
        };
        if self.spec.is_none() {
            // Settle a hash that became complete without a further step.
            let needs = self.d.sim.needs();
            self.d.settle_hash(needs);
            while self.released < self.d.hashes.len() {
                self.outbox
                    .push(ClientMsg::TurnHash(self.d.hashes[self.released]));
                self.released += 1;
            }
        }
        ticks
    }

    /// Messages for the sequencer: input batches and turn hashes, in order.
    pub fn drain_outgoing(&mut self, out: &mut Vec<ClientMsg>) {
        out.append(&mut self.outbox);
    }

    /// Call after reconnecting with `resume_seq`: input sent on the old connection may have been
    /// lost, so every unconfirmed local tick and unsent input is dropped and the sim returns to
    /// the canonical state. Queued `TurnHash`es are kept (they are canonical) and the last two
    /// are queued again.
    pub fn resync(&mut self) {
        self.batch.clear();
        self.batch_key = None;
        self.outbox
            .retain(|m| !matches!(m, ClientMsg::Input { .. }));
        if let Some(spec) = self.spec.take() {
            self.d = spec.base;
            let mut discard = Vec::new();
            self.d
                .run(&self.log, REPLAY_TICK_CAP, &mut self.scratch, &mut discard);
        }
        // The last hashes may have been lost with the old connection; the sequencer ignores
        // repeats.
        let trail = self.hash_trail();
        let resend: Vec<TurnHash> = trail[trail.len().saturating_sub(2)..].to_vec();
        self.outbox
            .retain(|m| !matches!(m, ClientMsg::TurnHash(h) if resend.contains(h)));
        self.outbox
            .extend(resend.into_iter().map(ClientMsg::TurnHash));
    }

    /// The sequencer reported `ServerMsg::Desync`: the match is over (no contest).
    pub fn on_desync(&mut self, turn: Turn) {
        self.desync.get_or_insert(turn);
    }

    pub fn desync(&self) -> Option<Turn> {
        self.desync
    }

    /// The confirmed turn hashes, in order (the hash trail of a desync bundle).
    pub fn hash_trail(&self) -> &[TurnHash] {
        &self.d.hashes[..self.released.min(self.d.hashes.len())]
    }

    /// Compares this client's trail with an expected one (a replay's, or a peer's): the first
    /// turn that differs, if any. A shorter trail is not a mismatch.
    pub fn verify_trail(&self, expected: &[TurnHash]) -> Result<(), Turn> {
        match self.hash_trail().iter().zip(expected).find(|(a, b)| a != b) {
            Some((a, _)) => Err(a.turn),
            None => Ok(()),
        }
    }

    /// The outcome once the sim has finished.
    pub fn outcome(&self) -> Option<Outcome> {
        match self.d.sim.needs() {
            Needs::Finished(o) => Some(o),
            _ => None,
        }
    }

    /// The sim as displayed (including the leader's unconfirmed ticks).
    pub fn sim(&self) -> &S {
        &self.d.sim
    }

    /// The current turn (from the last `PhaseChanged`).
    pub fn turn(&self) -> Turn {
        self.d.turn
    }

    /// Snapshot restores so far (telemetry; tests).
    pub fn rollbacks(&self) -> u32 {
        self.rollbacks
    }

    /// `true` while local input is simulated ahead of the canonical log.
    pub fn is_speculating(&self) -> bool {
        self.spec.is_some()
    }

    /// `true` when every received entry is applied and nothing is speculative.
    pub fn caught_up(&self) -> bool {
        self.spec.is_none() && self.d.cursor == self.log.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{FakeRules, FakeSim};
    use sim::{BlobHash, MatchConfig, MatchStart, SeatStart, TeamId, TombstoneMask};

    fn three_seat_start() -> MatchStart {
        let spellbook = sim::Tables::minimal().default_spellbook.clone();
        MatchStart {
            seed: 2, // first_seat(2, 3) -> deterministic active seat
            config: MatchConfig::duel(),
            level: BlobHash(1),
            seats: (0..3)
                .map(|i| SeatStart {
                    team: TeamId(i),
                    artificers: 1,
                    spellbook: spellbook.clone(),
                    tombstone: TombstoneMask::SOLID,
                    skin: None,
                })
                .collect(),
        }
    }

    #[test]
    fn set_local_seats_hands_over_active_bot_mid_turn_cleanly() {
        let start = three_seat_start();
        let active = sim::first_seat(start.seed, 3);
        let other = SeatId((active.0 + 1) % 3);

        let mut host = Lockstep::new(
            FakeSim::from_start(&start, FakeRules::default()),
            0,
            vec![other, active],
        );
        let mut guest = Lockstep::new(
            FakeSim::from_start(&start, FakeRules::default()),
            0,
            vec![SeatId((active.0 + 2) % 3)],
        );

        // Advance both past TurnIntro into Action for `active`.
        let mut ev = Vec::new();
        host.advance(64, &mut ev);
        guest.advance(64, &mut ev);
        assert_eq!(host.local_turn(), Some(active));
        assert_eq!(guest.local_turn(), None);

        // Host pushes 2 speculative ticks (not yet flushed: < BATCH_TICKS).
        assert!(host.push_local(TickInput::default(), &mut ev));
        assert!(host.push_local(TickInput::default(), &mut ev));
        assert!(host.is_speculating());

        // Mid-turn migration: Host loses `active`, Guest gains `active`.
        host.set_local_seats(vec![other]);
        assert!(!host.is_speculating());
        let mut host_out = Vec::new();
        host.drain_outgoing(&mut host_out);
        assert!(host_out.is_empty(), "unsent bot input must be dropped");

        guest.set_local_seats(vec![SeatId((active.0 + 2) % 3), active]);
        assert_eq!(guest.local_turn(), Some(active));

        // Guest immediately casts for `active` on the same turn (pushing a full batch through
        // Retreat so Lockstep flushes it); both peers stay in sync.
        let cast = TickInput {
            buttons: 0,
            aim: 2048,
            act: Some(Act::Cast { slot: 0, power: 75 }),
        };
        assert!(guest.push_local(cast, &mut ev));
        for _ in 1..BATCH_TICKS {
            assert!(guest.push_local(TickInput::default(), &mut ev));
        }
        let mut guest_out = Vec::new();
        guest.drain_outgoing(&mut guest_out);
        let ClientMsg::Input { seat, turn, frames } = guest_out.remove(0) else {
            panic!("expected Cast input batch");
        };
        assert_eq!(seat, active);
        let entry = LogEntry::Input { seat, turn, frames };
        host.on_log(1, entry.clone()).unwrap();
        guest.on_log(1, entry).unwrap();
        host.advance(64, &mut ev);
        guest.advance(64, &mut ev);
        assert_eq!(host.sim().turn(), guest.sim().turn());
        assert_eq!(host.sim().phase(), guest.sim().phase());
    }
}

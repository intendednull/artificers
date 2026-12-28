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

use sim::{Act, Needs, Outcome, SeatId, SeatStart, SimEvent, TickInput, TurnPhase};

use crate::{
    BUNDLE_TICKS, ClientMsg, Ctl, Frames, LIVE_HASH_INTERVAL_TICKS, LiveHash, LiveTally, LogEntry,
    MAX_SEATS, Seq, Turn, TurnHash,
};

/// What [`Lockstep`] needs from a simulation. Implemented by [`sim::Sim`] and by test sims.
///
/// `Clone` is the snapshot (tech §2.3: a clone is a snapshot).
pub trait LockstepSim: Clone {
    fn needs(&self) -> Needs;
    fn tick(&mut self, input: TickInput, out: &mut Vec<SimEvent>);
    fn state_hash(&mut self) -> u64;
    fn tick_count(&self) -> u32;
    fn remove_seat(&mut self, seat: SeatId);

    /// Multi-seat real-time tick (`Live-1`, `live-and-wego-spec.md` §1).
    fn tick_multi(&mut self, inputs: &[TickInput], out: &mut Vec<SimEvent>) {
        let first = inputs.first().copied().unwrap_or_default();
        self.tick(first, out);
    }

    /// Whether this sim runs the multi-seat real-time engine (Live Trial or Open Sandbox).
    fn is_live(&self) -> bool {
        false
    }

    /// Whether this sim is an Open Sandbox session (`Lab-1`).
    fn is_open_sandbox(&self) -> bool {
        false
    }

    /// Promotes a `MatchMode::Sandbox` sim to Open Sandbox (`Lab-1`).
    fn enable_open_sandbox(&mut self) {}

    /// Dynamically adds a seat to an Open Sandbox sim (`Lab-1`). Returns `true` if added.
    fn add_seat(
        &mut self,
        _seat: SeatId,
        _start: SeatStart,
        _at: Option<(u16, u16)>,
        _out: &mut Vec<SimEvent>,
    ) -> bool {
        false
    }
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
    fn tick_multi(&mut self, inputs: &[TickInput], out: &mut Vec<SimEvent>) {
        sim::Sim::tick_multi(self, inputs, out);
    }
    fn is_live(&self) -> bool {
        sim::Sim::is_live(self)
    }
    fn is_open_sandbox(&self) -> bool {
        sim::Sim::is_open_sandbox(self)
    }
    fn enable_open_sandbox(&mut self) {
        let _ = sim::Sim::enable_open_sandbox(self);
    }
    fn add_seat(
        &mut self,
        seat: SeatId,
        start: SeatStart,
        at: Option<(u16, u16)>,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        let mut start = start;
        start.spellbook = sim::match_book(self.tables(), &start.spellbook).clone();
        sim::Sim::add_seat(self, seat, start, at, out).is_ok()
    }
}

/// Input ticks per `ClientMsg::Input` batch (tech §4.2: 15 messages per second at 60 Hz).
pub const BATCH_TICKS: usize = 4;

/// Local ticks that may wait for their echo, 6.7 s of play. Then the turn waits for the room, too:
/// a stalled connection delivers everything at once when it moves again, and the room refuses
/// more than 120 messages at once (`RoomConfig::rate`). These are 100, which leaves 20 for pings.
pub const MAX_UNCONFIRMED_TICKS: usize = 400;

/// Upper bound on ticks one rollback replay may run, so a broken sim cannot hang a client.
const REPLAY_TICK_CAP: u32 = 1 << 22;

/// Open sessions have no match end. Keep the full replay ring's checkpoints, plus
/// the two resubmitted on reconnect. Ordinary Live Trial retains its complete trail.
pub const OPEN_HASH_HISTORY: usize =
    crate::LIVE_LOG_RING_TICKS.div_ceil(LIVE_HASH_INTERVAL_TICKS) as usize + 2;

/// A log protocol violation. The client should drop the connection and reload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockstepError {
    /// `seq` is not the next expected sequence number (a gap; duplicates are ignored).
    Gap { expected: Seq, got: Seq },
    /// Correct sequence number but the bundle would replay or skip simulation ticks.
    BundleTick { expected: u32, got: u32 },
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

/// Expanded ticks of the `LogEntry::Bundle` currently being stepped one tick at a time.
#[derive(Clone, Debug)]
struct LiveBundleCursor {
    ticks: Vec<[TickInput; MAX_SEATS as usize]>,
    slots: usize,
    offset: usize,
}

/// The canonical driver state. Cloning it is the turn-start snapshot.
#[derive(Clone, Debug)]
struct Driver<S> {
    sim: S,
    /// Index into `Lockstep::log` of the next entry to read.
    cursor: usize,
    frames: Option<FrameCursor>,
    /// Expanded current Live / Open-Session bundle (stepped 1 tick at a time).
    live_bundle: Option<LiveBundleCursor>,
    /// The turn being forfeited: `EndTurn` is fed while the sim needs this seat's input in it.
    forfeit: Option<(SeatId, Turn)>,
    removed: Vec<SeatId>,
    /// From the last `PhaseChanged`.
    turn: Turn,
    /// Computed at `TurnResolve` entry, waiting for the next active seat.
    pending_hash: Option<(Turn, u32, u64)>,
    /// Every `TurnHash` this driver produced, in order.
    hashes: Vec<TurnHash>,
    /// Every `LiveHash` this driver produced at 120-tick boundaries, in order.
    live_hashes: Vec<LiveHash>,
    /// Of the Live Trial so far.
    tally: LiveTally,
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

    fn live_bundle_remaining(&self) -> u32 {
        self.live_bundle
            .as_ref()
            .map_or(0, |b| b.ticks.len().saturating_sub(b.offset) as u32)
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

    fn tick_multi(
        &mut self,
        inputs: &[TickInput],
        scratch: &mut Vec<SimEvent>,
        out: &mut Vec<SimEvent>,
    ) {
        scratch.clear();
        self.sim.tick_multi(inputs, scratch);
        for e in scratch.iter() {
            let n = match e {
                SimEvent::Knockout { .. } | SimEvent::RingOut { .. } => &mut self.tally.knockouts,
                SimEvent::LifeTaken { .. } => &mut self.tally.taken,
                _ => continue,
            };
            *n = n.saturating_add(1);
        }
        out.extend_from_slice(scratch);
        let tick = self.sim.tick_count();
        let outcome = match self.sim.needs() {
            Needs::Finished(result) => Some(result),
            _ => None,
        };
        // Vote on the exact final tick, even between checkpoints.
        if outcome.is_some() || tick > 0 && tick.is_multiple_of(LIVE_HASH_INTERVAL_TICKS) {
            self.live_hashes.push(LiveHash {
                tick,
                hash: self.sim.state_hash(),
                ended: outcome.is_some(),
                outcome,
                tally: outcome.map(|_| self.tally),
            });
        }
    }

    fn apply_live_ctl(&mut self, ctl: &Ctl, out: &mut Vec<SimEvent>) {
        match ctl {
            Ctl::Forfeit(_) => {}
            Ctl::SeatLeft(seat) | Ctl::Concede(seat) => {
                if self.sim.is_open_sandbox() {
                    self.removed.retain(|s| s != seat);
                    self.sim.remove_seat(*seat);
                } else if !self.removed.contains(seat) {
                    self.removed.push(*seat);
                    self.sim.remove_seat(*seat);
                }
            }
            Ctl::SeatJoined { seat, start, at } => {
                self.removed.retain(|s| s != seat);
                let _ = self.sim.add_seat(*seat, (**start).clone(), *at, out);
            }
        }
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
                self.live_bundle = None;
                Step::Read
            }
            Needs::Finished(_) => Step::Blocked,
            Needs::All => {
                if let Some(mut b) = self.live_bundle.take()
                    && b.offset < b.ticks.len()
                {
                    let row = b.ticks[b.offset];
                    let slots = b.slots;
                    b.offset += 1;
                    if b.offset < b.ticks.len() {
                        self.live_bundle = Some(b);
                    }
                    self.tick_multi(&row[..slots], scratch, out);
                    return Step::Ticked;
                }
                match log.get(self.cursor) {
                    Some(entry) => {
                        self.cursor += 1;
                        match entry {
                            LogEntry::Bundle {
                                first_tick: _,
                                ctl,
                                inputs,
                            } => {
                                for c in ctl {
                                    self.apply_live_ctl(c, out);
                                }
                                let slots = inputs.len().clamp(1, usize::from(MAX_SEATS));
                                let n_ticks = BUNDLE_TICKS as usize;
                                let mut ticks =
                                    vec![[TickInput::default(); MAX_SEATS as usize]; n_ticks];
                                for (s, frames) in
                                    inputs.iter().take(usize::from(MAX_SEATS)).enumerate()
                                {
                                    for (t, inp) in frames.decode().take(n_ticks).enumerate() {
                                        ticks[t][s] = inp;
                                    }
                                }
                                self.live_bundle = Some(LiveBundleCursor {
                                    ticks,
                                    slots,
                                    offset: 0,
                                });
                            }
                            LogEntry::Ctl(ctl) => self.apply_live_ctl(ctl, out),
                            LogEntry::Start(_)
                            | LogEntry::OpenStart { .. }
                            | LogEntry::Input { .. } => {}
                        }
                        Step::Read
                    }
                    None => Step::Blocked,
                }
            }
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
            LogEntry::Start(_) | LogEntry::OpenStart { .. } | LogEntry::Bundle { .. } => {}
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
            LogEntry::Ctl(ctl) => match ctl {
                Ctl::Forfeit(seat) => {
                    if *seat == active {
                        self.forfeit = Some((*seat, self.turn));
                    }
                }
                // tech §4.3: remove_seat and nothing else; the sim ends the phase itself.
                Ctl::SeatLeft(seat) | Ctl::Concede(seat) => {
                    if !self.removed.contains(seat) {
                        self.removed.push(*seat);
                        self.sim.remove_seat(*seat);
                    }
                }
                Ctl::SeatJoined { .. } => {}
            },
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
/// immediately in Turn-Based mode (tech §4.2) and applying logged bundles deterministically
/// without speculation in Live / Open-Session mode (`live-and-wego-spec.md` §2.1). Pure: no clock,
/// no I/O.
#[derive(Debug)]
pub struct Lockstep<S> {
    d: Driver<S>,
    /// Sequence number of `log[0]` (`start_seq + 1`, or `tail_from_seq` after snapshot restore).
    base_seq: Seq,
    log_end: Seq,
    /// Entries from `base_seq` onward; `log[i]` has sequence number `base_seq + i`.
    log: Vec<LogEntry>,
    /// Canonical entries evicted from `log` by the live compaction, kept in order so a complete
    /// Live Trial replay can still be saved (`recording_log`). Stored postcard-encoded in chunks
    /// (one per compaction) to keep the page's footprint small — the decoded `Vec<LogEntry>` is
    /// several times larger because every entry carries the inline `Start` variant's size. Each
    /// chunk is `(entry_count, encoded_bytes)`, oldest first. Empty in Turn-Based mode (never
    /// compacts) and in Open Sessions (never saved as a replay).
    record: Vec<(usize, Vec<u8>)>,
    /// Total entries across `record`, for the cap.
    record_len: usize,
    /// Whether the retained log still covers the match from its `Start`: `false` once an entry
    /// is dropped (snapshot restore, the cap, or an Open-Session compaction), so the client never
    /// offers a partial recording as a whole replay.
    complete_recording: bool,
    local: Vec<SeatId>,
    spec: Option<Spec<S>>,
    /// Local frames not yet sent, for `(seat, turn)` (Turn-Based).
    batch: Vec<TickInput>,
    batch_key: Option<(SeatId, Turn)>,
    /// Per-seat unsent local frames for Live / Open-Session (`BUNDLE_TICKS = 2` cadence).
    live_batches: [Vec<TickInput>; MAX_SEATS as usize],
    outbox: Vec<ClientMsg>,
    /// No local play for now ([`Lockstep::hold`]).
    held: bool,
    /// How many of `d.hashes` were released to the outbox (and form the hash trail).
    released: usize,
    /// How many of `d.live_hashes` were released to the outbox.
    released_live: usize,
    /// Expected start tick of the next queued open-session bundle. Independent of
    /// the playback cursor, including while processing a partial bundle or log page.
    next_open_tick: Option<u32>,
    /// Pending donor snapshot capture `(transfer_id, target_tick)`.
    pending_donation: Option<(u32, u32)>,
    /// Captured sim clone ready for the donor's `Session` to compress and stream.
    ready_donation: Option<(u32, u32, S)>,
    desync: Option<Turn>,
    scratch: Vec<SimEvent>,
    rollbacks: u32,
}

impl<S: LockstepSim> Lockstep<S> {
    /// `sim` was built (by `content::resolve` and `Sim::new`, or a test sim) from the `Start`
    /// entry at `start_seq`. `local` are the seats this client owns and drives.
    pub fn new(sim: S, start_seq: Seq, local: Vec<SeatId>) -> Lockstep<S> {
        // Built from the match `Start`: this client holds the whole log from the beginning.
        Self::with_base_seq(sim, start_seq.saturating_add(1), local, true)
    }

    /// Creates a live / open-session driver restored from a donor snapshot at `sim.tick_count()`,
    /// expecting the first tail log entry at `tail_from_seq`.
    pub fn from_snapshot(sim: S, tail_from_seq: Seq, local: Vec<SeatId>) -> Lockstep<S> {
        // Restored mid-match: the prefix before the snapshot was never seen, so no complete
        // recording is possible from this driver (regardless of `tail_from_seq`).
        Self::with_base_seq(sim, tail_from_seq, local, false)
    }

    fn with_base_seq(sim: S, base_seq: Seq, local: Vec<SeatId>, complete: bool) -> Lockstep<S> {
        let next_open_tick = sim.is_open_sandbox().then(|| sim.tick_count());
        Lockstep {
            d: Driver {
                sim,
                cursor: 0,
                frames: None,
                live_bundle: None,
                forfeit: None,
                removed: Vec::new(),
                turn: 0,
                pending_hash: None,
                hashes: Vec::new(),
                live_hashes: Vec::new(),
                tally: LiveTally::default(),
            },
            base_seq,
            log_end: 0,
            log: Vec::new(),
            record: Vec::new(),
            record_len: 0,
            complete_recording: complete,
            local,
            spec: None,
            batch: Vec::new(),
            batch_key: None,
            live_batches: core::array::from_fn(|_| Vec::new()),
            outbox: Vec::new(),
            held: false,
            released: 0,
            released_live: 0,
            next_open_tick,
            pending_donation: None,
            ready_donation: None,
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
        for (i, b) in self.live_batches.iter_mut().enumerate() {
            if !self.local.contains(&SeatId(i as u8)) {
                b.clear();
            }
        }
        self.outbox.retain(|m| {
            !matches!(
                m,
                ClientMsg::Input { seat, .. } | ClientMsg::LiveInput { seat, .. }
                    if !self.local.contains(seat)
            )
        });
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

    /// `true` when driving a Live Trial or Open-Session sim (`Needs::All`).
    pub fn is_live(&self) -> bool {
        self.d.sim.is_live()
    }

    /// True once this peer has applied SeatLeft or Concede, even during delayed replay.
    pub fn seat_removed(&self, seat: SeatId) -> bool {
        self.d.removed.contains(&seat)
    }

    /// Refresh on each Welcome. Live streams have their own catch-up rules.
    pub fn set_log_end(&mut self, end: Seq) {
        self.log_end = if self.is_live() || self.d.sim.is_open_sandbox() {
            0
        } else {
            end
        };
    }

    /// The next sequence number this client expects. `resume_seq` on reconnect is this minus 1.
    pub fn next_seq(&self) -> Seq {
        self.base_seq
            .saturating_add(u32::try_from(self.log.len()).unwrap_or(u32::MAX))
    }

    /// The canonical log after `Start` (compacted periodically in Live / Open-Session mode).
    pub fn log(&self) -> &[LogEntry] {
        &self.log
    }

    /// The full canonical log for recording a replay: entries evicted from [`Self::log`] by the
    /// live compaction (decoded back from [`Self::record`]), followed by the entries still
    /// resident. In Turn-Based mode this equals [`Self::log`]. Only meaningful when
    /// [`Self::recording_complete`] is true.
    pub fn recording_log(&self) -> Vec<LogEntry> {
        let mut full = Vec::with_capacity(self.record_len + self.log.len());
        for (_, bytes) in &self.record {
            // Encoded by `advance` from a `Vec<LogEntry>`; decoding back cannot fail.
            full.extend(crate::decode::<Vec<LogEntry>>(bytes).unwrap_or_default());
        }
        full.extend_from_slice(&self.log);
        full
    }

    /// Whether [`Self::recording_log`] still covers the match from its `Start` and would fit the
    /// replay file. A snapshot-restored driver (a reloaded Open Session, a mid-match watcher), an
    /// Open Session, or a run past the file's entry cap is incomplete — the client must not offer
    /// such a recording as a whole replay. The cap counts the resident tail as well as the evicted
    /// prefix, and uses the smallest limit the replay codec enforces.
    pub fn recording_complete(&self) -> bool {
        self.complete_recording
            && self.record_len + self.log.len() <= crate::replay_file::MAX_LOG_ENTRIES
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
        if matches!(entry, LogEntry::Start(_) | LogEntry::OpenStart { .. }) {
            return Err(LockstepError::DuplicateStart);
        }
        if let (Some(expected), LogEntry::Bundle { first_tick, .. }) = (self.next_open_tick, &entry)
        {
            if *first_tick != expected {
                return Err(LockstepError::BundleTick {
                    expected,
                    got: *first_tick,
                });
            }
            self.next_open_tick = Some(expected.saturating_add(BUNDLE_TICKS));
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
            if self.wanted() != Some(spec.seat) || self.d.turn != spec.turn {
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
    /// that seat's input for one tick. None while [`MAX_UNCONFIRMED_TICKS`] wait for the room.
    pub fn local_turn(&self) -> Option<SeatId> {
        let full = |spec: &Spec<S>| spec.unconfirmed.len() >= MAX_UNCONFIRMED_TICKS;
        if self.next_seq() < self.log_end || self.held || self.spec.as_ref().is_some_and(full) {
            return None;
        }
        self.wanted()
    }

    /// Stops local play, or lets it go on: the session is finding out what the room took.
    pub fn hold(&mut self, held: bool) {
        self.held = held;
    }

    /// The local seat whose input the sim needs now, whether or not it may play.
    fn wanted(&self) -> Option<SeatId> {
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

    /// Queues one tick of local input for `seat` in Live / Open-Session mode (no speculation).
    /// Sends a `ClientMsg::LiveInput` batch every [`BUNDLE_TICKS`] ticks. Returns `false` if this
    /// driver is not in live mode, desynced, or does not own `seat`.
    pub fn push_live_input(&mut self, seat: SeatId, input: TickInput) -> bool {
        if self.desync.is_some() || !self.d.sim.is_live() || !self.local.contains(&seat) {
            return false;
        }
        let idx = usize::from(seat.0);
        if idx >= usize::from(MAX_SEATS) {
            return false;
        }
        self.live_batches[idx].push(input);
        if self.live_batches[idx].len() >= BUNDLE_TICKS as usize {
            self.flush_live_seat(seat);
        }
        true
    }

    /// Flushes any buffered local live inputs immediately into the outbox.
    pub fn flush_live_inputs(&mut self) {
        for i in 0..usize::from(MAX_SEATS) {
            if !self.live_batches[i].is_empty() {
                self.flush_live_seat(SeatId(i as u8));
            }
        }
    }

    fn flush_live_seat(&mut self, seat: SeatId) {
        let idx = usize::from(seat.0);
        if idx < usize::from(MAX_SEATS) && !self.live_batches[idx].is_empty() {
            let frames = Frames::encode(&self.live_batches[idx]);
            self.live_batches[idx].clear();
            self.outbox.push(ClientMsg::LiveInput { seat, frames });
        }
    }

    /// Schedules a donor sim clone at exact tick `target_tick` (when the sequencer sends
    /// `ServerMsg::SnapshotWanted`). Captures immediately if `sim.tick_count() == target_tick`.
    pub fn request_donation(&mut self, transfer_id: u32, target_tick: u32) {
        let cur = self.d.sim.tick_count();
        if cur == target_tick {
            self.pending_donation = None;
            self.ready_donation = Some((transfer_id, target_tick, self.d.sim.clone()));
        } else if cur < target_tick {
            self.pending_donation = Some((transfer_id, target_tick));
        }
    }

    /// Cancels a pending or ready donation for `transfer_id` (on `ServerMsg::SnapshotAbort`).
    pub fn cancel_donation(&mut self, transfer_id: u32) {
        if self
            .pending_donation
            .is_some_and(|(id, _)| id == transfer_id)
        {
            self.pending_donation = None;
        }
        if self
            .ready_donation
            .as_ref()
            .is_some_and(|(id, _, _)| *id == transfer_id)
        {
            self.ready_donation = None;
        }
    }

    /// Takes a captured donor sim clone once `sim.tick_count() == target_tick`.
    pub fn take_ready_donation(&mut self) -> Option<(u32, u32, S)> {
        self.ready_donation.take()
    }

    /// Unapplied ticks currently queued in received Live / Open-Session bundles.
    pub fn live_buffered_ticks(&self) -> u32 {
        let mut ticks = self.d.live_bundle_remaining();
        for entry in self.log.get(self.d.cursor..).unwrap_or(&[]) {
            if matches!(entry, LogEntry::Bundle { .. }) {
                ticks = ticks.saturating_add(BUNDLE_TICKS);
            }
        }
        ticks
    }

    /// Recommended ticks to advance this 60 Hz frame in Live / Open-Session mode
    /// (`live-and-wego-spec.md` §2.1: adaptive 2–6 tick jitter buffer, up to 4 ticks/frame catch-up).
    pub fn recommended_live_step(&self, target_buffer_ticks: u32) -> u32 {
        let target = target_buffer_ticks.clamp(2, 6);
        let buffered = self.live_buffered_ticks();
        if buffered == 0 {
            0
        } else if buffered > target + 4 {
            buffered.min(4)
        } else if buffered > target + 1 {
            2
        } else {
            1
        }
    }

    /// Advances the sim through canonical entries and free-run ticks, at most `max_ticks` ticks.
    /// Events of the ticks run are appended to `events`. Returns the ticks run.
    pub fn advance(&mut self, max_ticks: u32, events: &mut Vec<SimEvent>) -> u32 {
        if self.desync.is_some() {
            return 0;
        }
        if self.d.sim.is_live() {
            let mut ticks = 0;
            while ticks < max_ticks {
                if let Some((transfer_id, target_tick)) = self.pending_donation
                    && self.d.sim.tick_count() == target_tick
                {
                    self.pending_donation = None;
                    self.ready_donation = Some((transfer_id, target_tick, self.d.sim.clone()));
                }
                match self.d.step(&self.log, false, &mut self.scratch, events) {
                    Step::Ticked => {
                        ticks += 1;
                        if let Some((transfer_id, target_tick)) = self.pending_donation
                            && self.d.sim.tick_count() == target_tick
                        {
                            self.pending_donation = None;
                            self.ready_donation =
                                Some((transfer_id, target_tick, self.d.sim.clone()));
                        }
                    }
                    Step::Read => {}
                    Step::Blocked => break,
                }
            }
            while self.released_live < self.d.live_hashes.len() {
                self.outbox
                    .push(ClientMsg::LiveHash(self.d.live_hashes[self.released_live]));
                self.released_live += 1;
            }
            if self.d.sim.is_open_sandbox() && self.released_live > OPEN_HASH_HISTORY {
                let old = self.released_live - OPEN_HASH_HISTORY;
                self.d.live_hashes.drain(..old);
                self.released_live -= old;
            }
            // Keep long-running live / open-session logs bounded on the client too. For a Live
            // Trial (the only mode that can be saved as a replay) the evicted entries are kept,
            // encoded, for `recording_log` — but only while a whole, within-limit recording is
            // still possible. Once it can't be (an Open Session, which is never saved; or the
            // combined entry count would pass the replay file's cap), the recording is marked
            // incomplete and the retained chunks are freed rather than grown for nothing.
            if self.d.cursor >= 256 {
                let n = self.d.cursor;
                let chunk: Vec<LogEntry> = self.log.drain(..n).collect();
                let combined = self.record_len + chunk.len() + self.log.len();
                let keep = self.complete_recording
                    && !self.d.sim.is_open_sandbox()
                    && combined <= crate::replay_file::MAX_LOG_ENTRIES;
                if keep {
                    self.record_len += chunk.len();
                    self.record.push((chunk.len(), crate::encode(&chunk)));
                } else {
                    self.complete_recording = false;
                    self.record.clear();
                    self.record_len = 0;
                }
                self.base_seq = self.base_seq.saturating_add(n as Seq);
                self.d.cursor = 0;
            }
            return ticks;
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

    /// Messages for the sequencer: input batches and turn/live hashes, in order.
    pub fn drain_outgoing(&mut self, out: &mut Vec<ClientMsg>) {
        out.append(&mut self.outbox);
    }

    /// Call after reconnecting with `resume_seq`, or once the room has answered everything sent
    /// before it refused a message: input may have been lost, so every unconfirmed local tick and unsent input is dropped and the sim returns to
    /// the canonical state. Queued `TurnHash`es / `LiveHash`es are kept (they are canonical) and
    /// recent ones are queued again.
    pub fn resync(&mut self) {
        if self.d.sim.is_open_sandbox() {
            // A transfer belongs to a single connection. Its id may be reused on
            // the next owner after a handoff.
            self.pending_donation = None;
            self.ready_donation = None;
        }
        self.batch.clear();
        self.batch_key = None;
        for b in &mut self.live_batches {
            b.clear();
        }
        self.outbox
            .retain(|m| !matches!(m, ClientMsg::Input { .. } | ClientMsg::LiveInput { .. }));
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
        let live_trail = self.live_hash_trail();
        let resend_live: Vec<LiveHash> = live_trail[live_trail.len().saturating_sub(2)..].to_vec();
        self.outbox
            .retain(|m| !matches!(m, ClientMsg::LiveHash(h) if resend_live.contains(h)));
        self.outbox
            .extend(resend_live.into_iter().map(ClientMsg::LiveHash));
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

    /// Confirmed live checkpoints, in order. Open sessions retain the latest
    /// [`OPEN_HASH_HISTORY`] reports. Live Trial retains every report.
    pub fn live_hash_trail(&self) -> &[LiveHash] {
        &self.d.live_hashes[..self.released_live.min(self.d.live_hashes.len())]
    }

    /// Compares this client's trail with an expected one (a replay's, or a peer's): the first
    /// turn that differs, if any. A shorter trail is not a mismatch.
    pub fn verify_trail(&self, expected: &[TurnHash]) -> Result<(), Turn> {
        match self.hash_trail().iter().zip(expected).find(|(a, b)| a != b) {
            Some((a, _)) => Err(a.turn),
            None => Ok(()),
        }
    }

    /// Publish a result only when all local input leading to it has been
    /// confirmed. A late room control can still replace the final turn,
    /// even after the displayed simulation has reached Resolve.
    pub fn outcome(&self) -> Option<Outcome> {
        if self.is_speculating() {
            return None;
        }
        match self.d.sim.needs() {
            Needs::Finished(o) => Some(o),
            _ => None,
        }
    }

    /// The sim as displayed (including the leader's unconfirmed ticks).
    pub fn sim(&self) -> &S {
        &self.d.sim
    }

    /// Mutable access to the sim (e.g. for computing `state_hash()` in tests/diagnostics).
    pub fn sim_mut(&mut self) -> &mut S {
        &mut self.d.sim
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

    /// All promised history has arrived and been applied, with nothing speculative.
    pub fn caught_up(&self) -> bool {
        self.next_seq() >= self.log_end
            && !self.d.frames_pending()
            && self.spec.is_none()
            && self.d.cursor == self.log.len()
            && self.d.live_bundle_remaining() == 0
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
    fn a_page_between_two_portions_does_not_play() {
        let start = three_seat_start();
        let active = sim::first_seat(start.seed, 3);
        let next = SeatId((active.0 + 1) % 3);
        for old in [false, true] {
            for bot in [false, true] {
                let mut ls = Lockstep::new(
                    FakeSim::from_start(&start, FakeRules::default()),
                    0,
                    vec![active, next],
                );
                ls.set_log_end(3);
                let mut ev = Vec::new();
                ls.advance(64, &mut ev);
                if bot {
                    ls.set_local_seats(vec![SeatId((active.0 + 2) % 3), active, next]);
                }
                assert_eq!(ls.local_turn(), None);
                ls.on_log(
                    1,
                    if old {
                        LogEntry::Ctl(Ctl::Forfeit(active))
                    } else {
                        LogEntry::Input {
                            seat: active,
                            turn: 0,
                            frames: Frames::encode(&[TickInput::default(); 4]),
                        }
                    },
                )
                .unwrap();
                ls.advance(64, &mut ev);
                assert!(!ls.caught_up());
                assert!(!ls.push_local(TickInput::default(), &mut ev));
                let mut sent = vec![];
                ls.drain_outgoing(&mut sent);
                assert!(!sent.iter().any(|m| matches!(m, ClientMsg::Input { .. })));
                if old {
                    assert!(sent.iter().any(|m| matches!(m, ClientMsg::TurnHash(_))));
                }
                let seat = if old { next } else { active };
                ls.on_log(
                    2,
                    LogEntry::Input {
                        seat,
                        turn: u32::from(old),
                        frames: Frames::encode(&[TickInput::default(); 4]),
                    },
                )
                .unwrap();
                ls.advance(1, &mut ev);
                assert!(!ls.caught_up());
                assert_eq!(ls.local_turn(), None);
                ls.advance(64, &mut ev);
                assert!(ls.caught_up());
                assert_eq!(ls.local_turn(), Some(seat));
                assert!(ls.push_local(TickInput::default(), &mut ev));
            }
        }
    }

    #[test]
    fn a_reconnect_puts_back_input_already_sent() {
        let start = three_seat_start();
        let active = sim::first_seat(start.seed, 3);
        let other = SeatId((active.0 + 1) % 3);
        let mut ls = Lockstep::new(
            FakeSim::from_start(&start, FakeRules::default()),
            0,
            vec![active],
        );
        let mut ev = Vec::new();
        ls.advance(64, &mut ev);
        let input = TickInput::default();
        for _ in 0..BATCH_TICKS {
            assert!(ls.push_local(input, &mut ev));
        }
        let mut sent = vec![];
        ls.drain_outgoing(&mut sent);
        assert!(matches!(sent.as_slice(), [ClientMsg::Input { .. }]));
        let tick = ls.sim().tick_count();
        ls.set_log_end(3);
        ls.on_log(1, LogEntry::Ctl(Ctl::SeatLeft(other))).unwrap();
        assert_eq!(ls.rollbacks(), 1);
        assert_eq!(ls.sim().tick_count(), tick);
        assert!(ls.is_speculating());
        assert_eq!(ls.local_turn(), None);
        ls.on_log(
            2,
            LogEntry::Input {
                seat: active,
                turn: 0,
                frames: Frames::encode(&[input; BATCH_TICKS]),
            },
        )
        .unwrap();
        assert!(ls.caught_up());
        assert_eq!(ls.local_turn(), Some(active));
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

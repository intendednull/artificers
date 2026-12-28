//! Headless replay playback, RAM-budgeted keyframe cache, moment-index derivation,
//! hash verification, and version-mismatch fallback (`docs/handoff/replays-and-inspect-spec.md`
//! §6–§7, §10).
//!
//! [`ReplayPlayer`] drives any [`ReplaySim`] (implemented for [`sim::Sim`] and
//! [`crate::testkit::FakeSim`]) using the exact live reading rule of [`crate::Lockstep`].
//!
//! - **Incremental indexing:** [`ReplayPlayer::step_index`] advances a background copy of the
//!   driver by up to `budget_ticks`, recording keyframes within [`KeyframeBudget`], building the
//!   derived moment index and cast-log highlights from real [`SimEvent`]s, and checking every
//!   settled [`TurnHash`] against [`Replay::turn_hashes`] without panicking on mismatch.
//! - **Deterministic seek:** [`ReplayPlayer::seek`] restores the nearest keyframe at or before
//!   `target_tick` (or steps directly if playback is already between that keyframe and the target)
//!   and fast-forwards silently, producing byte-identical `state_hash` to straight forward
//!   playback.
//! - **Version fallback (§10):** [`open_replay`] checks `(sim_version, content_hash)` against
//!   the current build before invoking the sim factory; incompatible replays return
//!   [`OpenedReplay::Incompatible`] exposing the advisory [`ReplaySummary`], seat builds, and
//!   embedded blobs without ever starting the sim.

use std::fmt;

use sim::{Act, ArtificerId, Needs, Outcome, SIM_VERSION, SeatId, SimEvent, TickInput, TurnPhase};

use crate::replay_file::{
    CastLogHighlight, MAX_REPLAY_TICKS, MAX_SUMMARY_CAST_HIGHLIGHTS, MAX_SUMMARY_MOMENTS,
    MomentKind, ReplayFile, ReplayMoment, ReplaySummary, SeatSummary, compute_sim_id,
};
use crate::{
    BUNDLE_TICKS, BlobHash, Ctl, Frames, LockstepSim, LogEntry, MAX_SEATS, Replay, SeatStart, Turn,
    TurnHash,
};

// ---------------------------------------------------------------------------------------------
// RAM budget & playback speed constants (§7)

/// Default desktop keyframe RAM budget: 48 MiB (§7).
pub const DESKTOP_KEYFRAME_BUDGET_BYTES: usize = 48 * 1024 * 1024;
/// Default phone keyframe RAM budget: 16 MiB (§7).
pub const PHONE_KEYFRAME_BUDGET_BYTES: usize = 16 * 1024 * 1024;
/// Minimum spacing between keyframes in ticks: 300 ticks = 5 seconds at 60 Hz (§7).
pub const MIN_KEYFRAME_INTERVAL_TICKS: u32 = 300;
/// Sim chunk edge in cells (mirrors `sim`'s 32×32 chunking).
const SIM_CHUNK_EDGE: u16 = 32;
/// Bytes per cell in `sim::Cell`.
const CELL_BYTES: usize = 4;
/// Per-chunk metadata bytes (`awake`, `chunk_hash`, dirty flags, woken cells, scan scratch).
const CHUNK_META_BYTES: usize = 156;
/// Fixed per-keyframe overhead (actors, bodies, spellbooks, driver state).
const KEYFRAME_BASE_OVERHEAD_BYTES: usize = 16 * 1024;

/// RAM budget tier for in-memory replay keyframes (§7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyframeBudget {
    /// 48 MiB desktop budget (§7).
    Desktop,
    /// 16 MiB mobile budget (§7).
    Phone,
    /// Explicit byte budget (primarily for tests or custom memory limits).
    CustomBytes(usize),
}

impl KeyframeBudget {
    /// Budget in bytes.
    pub const fn bytes(self) -> usize {
        match self {
            KeyframeBudget::Desktop => DESKTOP_KEYFRAME_BUDGET_BYTES,
            KeyframeBudget::Phone => PHONE_KEYFRAME_BUDGET_BYTES,
            KeyframeBudget::CustomBytes(b) => b,
        }
    }

    /// Maximum number of in-memory keyframes that fit in this budget for a `(grid_w, grid_h)` map
    /// (always at least 1, for tick 0).
    pub const fn max_keyframes(self, grid_w: u16, grid_h: u16) -> usize {
        let per_kf = estimated_keyframe_bytes(grid_w, grid_h);
        let n = self.bytes() / per_kf;
        if n == 0 { 1 } else { n }
    }

    /// Initial keyframe interval in ticks for a `(grid_w, grid_h)` map and `estimated_ticks`
    /// match duration (§7: never shorter than [`MIN_KEYFRAME_INTERVAL_TICKS`] = 300).
    pub const fn initial_interval(self, grid_w: u16, grid_h: u16, estimated_ticks: u32) -> u32 {
        let max_kf = self.max_keyframes(grid_w, grid_h);
        let max_kf_u32 = if max_kf > u32::MAX as usize {
            u32::MAX
        } else {
            max_kf as u32
        };
        let by_budget = estimated_ticks.div_ceil(max_kf_u32);
        if by_budget < MIN_KEYFRAME_INTERVAL_TICKS {
            MIN_KEYFRAME_INTERVAL_TICKS
        } else {
            by_budget
        }
    }
}

/// Estimated heap footprint of one cloned `Sim` + driver keyframe for a `(grid_w, grid_h)` map.
///
/// Matches the §7 table: ~0.6 MB (S: 512×288), ~1.3 MB (M: 768×432), ~2.4 MB (L: 1024×576).
pub const fn estimated_keyframe_bytes(grid_w: u16, grid_h: u16) -> usize {
    let w = grid_w as usize;
    let h = grid_h as usize;
    let cells = w * h * CELL_BYTES;
    let cw = grid_w.div_ceil(SIM_CHUNK_EDGE) as usize;
    let ch = grid_h.div_ceil(SIM_CHUNK_EDGE) as usize;
    let chunk_meta = cw * ch * CHUNK_META_BYTES;
    cells + chunk_meta + KEYFRAME_BASE_OVERHEAD_BYTES
}

/// Playback speed presets from §7 (`0.25× / 0.5× / 1× / 2× / 4×`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackSpeed {
    Quarter,
    Half,
    #[default]
    Normal,
    Double,
    Quad,
}

impl PlaybackSpeed {
    /// Number of sim ticks to step on `frame_index` (at 60 Hz display cadence).
    pub const fn ticks_for_frame(self, frame_index: u64) -> u32 {
        match self {
            PlaybackSpeed::Quarter => {
                if frame_index.is_multiple_of(4) {
                    1
                } else {
                    0
                }
            }
            PlaybackSpeed::Half => {
                if frame_index.is_multiple_of(2) {
                    1
                } else {
                    0
                }
            }
            PlaybackSpeed::Normal => 1,
            PlaybackSpeed::Double => 2,
            PlaybackSpeed::Quad => 4,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Compatibility & version-mismatch fallback (§10)

/// Whether a [`ReplayFile`] can play live on the current sim/content build (§10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayCompatibility {
    Playable,
    Incompatible {
        recorded_sim_version: u32,
        current_sim_version: u32,
        recorded_content_hash: u64,
        current_content_hash: u64,
    },
}

/// Checks whether `file` matches the current `sim::SIM_VERSION` and `current_content_hash` (§10).
pub fn check_compatibility(file: &ReplayFile, current_content_hash: u64) -> ReplayCompatibility {
    let expected_sim_id = compute_sim_id(SIM_VERSION, current_content_hash);
    if file.sim_version == SIM_VERSION
        && file.content_hash == current_content_hash
        && file.replay.sim_id == expected_sim_id
    {
        ReplayCompatibility::Playable
    } else {
        ReplayCompatibility::Incompatible {
            recorded_sim_version: file.sim_version,
            current_sim_version: SIM_VERSION,
            recorded_content_hash: file.content_hash,
            current_content_hash,
        }
    }
}

/// Read-only view of an incompatible replay (§10): exposes the advisory summary, cast-log
/// highlights, moments, seat builds, and embedded blobs without starting the sim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncompatibleReplay {
    file: ReplayFile,
    current_content_hash: u64,
}

impl IncompatibleReplay {
    pub fn new(file: ReplayFile, current_content_hash: u64) -> Self {
        Self {
            file,
            current_content_hash,
        }
    }

    pub fn compatibility(&self) -> ReplayCompatibility {
        check_compatibility(&self.file, self.current_content_hash)
    }

    pub fn recorded_sim_version(&self) -> u32 {
        self.file.sim_version
    }

    pub fn recorded_content_hash(&self) -> u64 {
        self.file.content_hash
    }

    /// Advisory summary (result, cast-log highlights, moments), viewable forever (§6, §10).
    pub fn summary(&self) -> &ReplaySummary {
        &self.file.summary
    }

    /// Every seat's spellbook, team, tombstone mask, and skin hash for build inspection (§1, §10).
    pub fn seats(&self) -> &[SeatStart] {
        &self.file.replay.start.seats
    }

    /// Embedded level and skin blobs (so skins can still be saved into the player's profile).
    pub fn blobs(&self) -> &[(BlobHash, Vec<u8>)] {
        &self.file.replay.blobs
    }

    /// Full decoded [`ReplayFile`].
    pub fn file(&self) -> &ReplayFile {
        &self.file
    }

    /// User-facing explanation matching Neon's §10 modal copy.
    pub fn modal_message(&self) -> String {
        let rec = self.file.sim_version;
        let cur = SIM_VERSION;
        if rec < cur {
            format!(
                "This replay was recorded on an earlier version (Sim v{rec}; current is v{cur}) \
                 and can't play back live. You can still view its Match Summary, Cast Log, and \
                 save any Spellbooks or Artificers used."
            )
        } else if rec > cur {
            format!(
                "This replay was recorded on a newer version (Sim v{rec}; current is v{cur}) \
                 and can't play back live. You can still view its Match Summary, Cast Log, and \
                 save any Spellbooks or Artificers used."
            )
        } else {
            format!(
                "This replay was recorded with different game data (Sim v{rec}, content \
                 {:016x}; current is {:016x}) and can't play back live. You can still view its \
                 Match Summary, Cast Log, and save any Spellbooks or Artificers used.",
                self.file.content_hash, self.current_content_hash
            )
        }
    }
}

/// Outcome of opening a [`ReplayFile`] for viewing (§10).
#[derive(Debug)]
pub enum OpenedReplay<S> {
    Playable(Box<ReplayPlayer<S>>),
    Incompatible(Box<IncompatibleReplay>),
}

/// Why [`open_replay`] failed even though versions matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayOpenError {
    /// The caller's sim factory (`content::resolve` + `Sim::new`) failed to construct the sim.
    BuildSim(String),
}

impl fmt::Display for ReplayOpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayOpenError::BuildSim(msg) => write!(f, "failed to construct replay sim: {msg}"),
        }
    }
}

impl std::error::Error for ReplayOpenError {}

/// Opens `file` for playback if `(sim_version, content_hash)` matches the current build, or
/// returns [`OpenedReplay::Incompatible`] without calling `build_sim` (§10).
pub fn open_replay<S: ReplaySim>(
    file: ReplayFile,
    current_content_hash: u64,
    budget: KeyframeBudget,
    build_sim: impl FnOnce(&Replay) -> Result<S, String>,
) -> Result<OpenedReplay<S>, ReplayOpenError> {
    match check_compatibility(&file, current_content_hash) {
        ReplayCompatibility::Incompatible { .. } => Ok(OpenedReplay::Incompatible(Box::new(
            IncompatibleReplay::new(file, current_content_hash),
        ))),
        ReplayCompatibility::Playable => {
            let sim = build_sim(&file.replay).map_err(ReplayOpenError::BuildSim)?;
            Ok(OpenedReplay::Playable(Box::new(ReplayPlayer::new(
                file, sim, budget,
            ))))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Simulation trait & driver

/// Simulation surface required by [`ReplayPlayer`].
pub trait ReplaySim: LockstepSim {
    /// Arena dimensions `(w, h)` in cells, used for RAM-budgeted keyframe sizing (§7).
    fn grid_size(&self) -> (u16, u16);
    /// The seat that owns `artificer`, if any (used to attribute moments and cast highlights).
    fn artificer_seat(&self, artificer: ArtificerId) -> Option<SeatId>;
    fn ultimate_at(&self, _seat: SeatId, _slot: u8) -> bool {
        false
    }
}

impl ReplaySim for sim::Sim {
    fn ultimate_at(&self, seat: SeatId, slot: u8) -> bool {
        sim::Sim::ultimate_at(self, seat, slot)
    }

    fn grid_size(&self) -> (u16, u16) {
        sim::Sim::size(self)
    }

    fn artificer_seat(&self, artificer: ArtificerId) -> Option<SeatId> {
        self.artificers()
            .into_iter()
            .find(|a| a.id == artificer)
            .and_then(|a| a.seat)
    }
}

impl ReplaySim for crate::testkit::FakeSim {
    fn grid_size(&self) -> (u16, u16) {
        (512, 288)
    }

    fn artificer_seat(&self, artificer: ArtificerId) -> Option<SeatId> {
        Some(SeatId(artificer.0))
    }
}

/// First mismatch between computed and stored [`TurnHash`]es (§5, §7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HashMismatch {
    pub turn: Turn,
    pub tick: u32,
    pub expected: TurnHash,
    pub actual: TurnHash,
}

impl fmt::Display for HashMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "replay hash mismatch at turn {} (tick {}): expected {:016x}, got {:016x}",
            self.turn, self.tick, self.expected.hash, self.actual.hash
        )
    }
}

/// Progress snapshot returned by [`ReplayPlayer::step_index`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexProgress {
    pub indexed_ticks: u32,
    pub total_ticks_estimate: u32,
    pub keyframes: usize,
    pub interval_ticks: u32,
    pub done: bool,
    pub hash_mismatch: Option<HashMismatch>,
}

/// Why [`ReplayPlayer::jump_to_moment`] or [`ReplayPlayer::seek`] could not complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeekError {
    /// Requested moment index does not exist.
    InvalidMomentIndex(usize),
}

impl fmt::Display for SeekError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SeekError::InvalidMomentIndex(i) => write!(f, "invalid moment index {i}"),
        }
    }
}

impl std::error::Error for SeekError {}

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

/// Snapshotable replay driver implementing the exact canonical reading rule of `Lockstep`.
#[derive(Clone, Debug)]
struct ReplayDriver<S> {
    sim: S,
    cursor: usize,
    frames: Option<FrameCursor>,
    /// Expanded current Live / Open-Session bundle, stepped one tick at a time. Mirrors the
    /// canonical reading of [`crate::Lockstep`], which this driver must match exactly.
    live_bundle: Option<LiveBundleCursor>,
    forfeit: Option<(SeatId, Turn)>,
    removed: Vec<SeatId>,
    turn: Turn,
    round: u16,
    pending_hash: Option<(Turn, u32, u64)>,
}

/// The ticks of the `LogEntry::Bundle` currently being replayed, one tick per `tick_multi`.
#[derive(Clone, Debug)]
struct LiveBundleCursor {
    ticks: Vec<[TickInput; MAX_SEATS as usize]>,
    slots: usize,
    offset: usize,
}

enum DriverStep {
    Ticked,
    Read,
    Blocked,
}

impl<S: ReplaySim> ReplayDriver<S> {
    fn new(sim: S) -> Self {
        Self {
            sim,
            cursor: 0,
            frames: None,
            live_bundle: None,
            forfeit: None,
            removed: Vec::new(),
            turn: 0,
            round: 0,
            pending_hash: None,
        }
    }

    fn tick(&mut self, input: TickInput, scratch: &mut Vec<SimEvent>, out: &mut Vec<SimEvent>) {
        scratch.clear();
        self.sim.tick(input, scratch);
        let mut resolve = false;
        for ev in scratch.iter() {
            if let SimEvent::PhaseChanged { phase, turn, round } = *ev {
                self.turn = turn;
                self.round = round;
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

    /// One real-time multi-seat tick (`Live Trial` / open `Sandbox`), mirroring
    /// [`crate::Lockstep`]'s canonical reading so playback is byte-identical.
    fn tick_multi(
        &mut self,
        inputs: &[TickInput],
        scratch: &mut Vec<SimEvent>,
        out: &mut Vec<SimEvent>,
    ) {
        scratch.clear();
        self.sim.tick_multi(inputs, scratch);
        for ev in scratch.iter() {
            if let SimEvent::PhaseChanged { turn, round, .. } = *ev {
                self.turn = turn;
                self.round = round;
            }
        }
        out.extend_from_slice(scratch);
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

    fn settle_hash(&mut self, needs: Needs) -> Option<TurnHash> {
        let next_seat = match needs {
            Needs::Input(seat) => Some(seat),
            Needs::Finished(_) => None,
            Needs::Nothing | Needs::All => return None,
        };
        self.pending_hash.take().map(|(turn, tick, hash)| TurnHash {
            turn,
            tick,
            hash,
            next_seat,
        })
    }

    fn step(
        &mut self,
        log: &[LogEntry],
        scratch: &mut Vec<SimEvent>,
        out: &mut Vec<SimEvent>,
        settled: &mut Vec<TurnHash>,
    ) -> DriverStep {
        let needs = self.sim.needs();
        if let Some(th) = self.settle_hash(needs) {
            settled.push(th);
        }
        if self.sim.tick_count() >= MAX_REPLAY_TICKS {
            return DriverStep::Blocked;
        }
        match needs {
            Needs::Finished(_) if self.cursor < log.len() => {
                self.cursor += 1;
                DriverStep::Read
            }
            Needs::Finished(_) => DriverStep::Blocked,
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
                    return DriverStep::Ticked;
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
                        DriverStep::Read
                    }
                    None => DriverStep::Blocked,
                }
            }
            Needs::Nothing => {
                self.frames = None;
                self.tick(TickInput::default(), scratch, out);
                DriverStep::Ticked
            }
            Needs::Input(seat) => {
                if self.forfeit == Some((seat, self.turn)) {
                    let end = TickInput {
                        act: Some(Act::EndTurn),
                        ..TickInput::default()
                    };
                    self.tick(end, scratch, out);
                    return DriverStep::Ticked;
                }
                if let Some(f) = &mut self.frames
                    && f.seat == seat
                    && f.turn == self.turn
                    && let Some(input) = f.next()
                {
                    self.tick(input, scratch, out);
                    return DriverStep::Ticked;
                }
                self.frames = None;
                match log.get(self.cursor) {
                    Some(entry) => {
                        self.cursor += 1;
                        self.read(entry, seat);
                        DriverStep::Read
                    }
                    None => DriverStep::Blocked,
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

    /// Runs up to `max_ticks` ticks, returning `(ticks_run, hit_end)`.
    fn run(
        &mut self,
        log: &[LogEntry],
        max_ticks: u32,
        scratch: &mut Vec<SimEvent>,
        out: &mut Vec<SimEvent>,
        settled: &mut Vec<TurnHash>,
    ) -> (u32, bool) {
        let mut ticks = 0u32;
        while ticks < max_ticks {
            match self.step(log, scratch, out, settled) {
                DriverStep::Ticked => ticks += 1,
                DriverStep::Read => {}
                DriverStep::Blocked => {
                    let needs = self.sim.needs();
                    if let Some(th) = self.settle_hash(needs) {
                        settled.push(th);
                    }
                    return (ticks, true);
                }
            }
        }
        let needs = self.sim.needs();
        if let Some(th) = self.settle_hash(needs) {
            settled.push(th);
        }
        (ticks, false)
    }
}

// ---------------------------------------------------------------------------------------------
// Derived moment & cast-highlight recorder (§6)

#[derive(Clone, Debug)]
struct ActiveCast {
    ultimate: bool,
    tick: u32,
    round: u16,
    seat: SeatId,
    slot: u8,
    damage: u32,
    chain: u16,
    knockouts: u8,
}

#[derive(Clone, Debug, Default)]
struct MomentRecorder {
    active_seat: Option<SeatId>,
    current_round: u16,
    turn_explosions: u16,
    chain_moment_idx: Option<usize>,
    active_cast: Option<ActiveCast>,
    outcome: Option<Outcome>,
    moments: Vec<ReplayMoment>,
    cast_highlights: Vec<CastLogHighlight>,
}

impl MomentRecorder {
    fn observe<S: ReplaySim>(&mut self, tick: u32, sim: &S, events: &[SimEvent]) {
        for ev in events {
            match *ev {
                SimEvent::PhaseChanged { phase, round, .. } => {
                    self.current_round = round;
                    if phase == TurnPhase::TurnIntro {
                        self.flush_active_cast();
                        self.turn_explosions = 0;
                        self.chain_moment_idx = None;
                    }
                }
                SimEvent::TurnBegan { seat, .. } => {
                    self.active_seat = Some(seat);
                }
                SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    self.flush_active_cast();
                    let seat = sim.artificer_seat(artificer).or(self.active_seat);
                    let ultimate = seat.is_some_and(|s| sim.ultimate_at(s, slot));
                    if let Some(s) = seat {
                        self.active_cast = Some(ActiveCast {
                            ultimate,
                            tick,
                            round: self.current_round,
                            seat: s,
                            slot,
                            damage: 0,
                            chain: 0,
                            knockouts: 0,
                        });
                    }
                    if ultimate {
                        self.push_moment(ReplayMoment {
                            tick,
                            kind: MomentKind::UltimateCast,
                            seat: seat.map(|s| s.0),
                            detail: format!("Ultimate slot {}", u16::from(slot) + 1),
                        });
                    }
                }
                SimEvent::Explosion { .. } => {
                    self.turn_explosions = self.turn_explosions.saturating_add(1);
                    if let Some(c) = &mut self.active_cast {
                        c.chain = c.chain.max(self.turn_explosions);
                    }
                    if self.turn_explosions == 3 {
                        let idx = self.push_moment(ReplayMoment {
                            tick,
                            kind: MomentKind::Chain3Plus,
                            seat: self.active_seat.map(|s| s.0),
                            detail: "Chain reaction (3x)".into(),
                        });
                        self.chain_moment_idx = idx;
                    } else if self.turn_explosions > 3
                        && let Some(idx) = self.chain_moment_idx
                        && let Some(m) = self.moments.get_mut(idx)
                    {
                        m.detail = format!("Chain reaction ({}x)", self.turn_explosions);
                    }
                }
                SimEvent::Damage { amount, .. } => {
                    if let Some(c) = &mut self.active_cast {
                        c.damage = c.damage.saturating_add(u32::from(amount));
                    }
                }
                SimEvent::Knockout { artificer, .. } => {
                    if let Some(c) = &mut self.active_cast {
                        c.knockouts = c.knockouts.saturating_add(1);
                    }
                    let seat = sim.artificer_seat(artificer);
                    self.push_moment(ReplayMoment {
                        tick,
                        kind: MomentKind::Knockout,
                        seat: seat.map(|s| s.0),
                        detail: format!("Artificer {} knocked out", u16::from(artificer.0) + 1),
                    });
                }
                SimEvent::RingOut { artificer, .. } => {
                    if let Some(c) = &mut self.active_cast {
                        c.knockouts = c.knockouts.saturating_add(1);
                    }
                    let seat = sim.artificer_seat(artificer);
                    self.push_moment(ReplayMoment {
                        tick,
                        kind: MomentKind::Knockout,
                        seat: seat.map(|s| s.0),
                        detail: format!("Artificer {} ring out", u16::from(artificer.0) + 1),
                    });
                }
                SimEvent::MatchEnded { outcome } => {
                    self.flush_active_cast();
                    self.outcome = Some(outcome);
                    let detail = match outcome {
                        Outcome::Win(team) => format!("Team {} wins", u16::from(team.0) + 1),
                        Outcome::Draw => "Draw".into(),
                    };
                    self.push_moment(ReplayMoment {
                        tick,
                        kind: MomentKind::MatchEnd,
                        seat: None,
                        detail,
                    });
                }
                _ => {}
            }
        }
    }

    fn finish(&mut self) {
        self.flush_active_cast();
    }

    fn flush_active_cast(&mut self) {
        let Some(c) = self.active_cast.take() else {
            return;
        };
        let is_highlight = c.ultimate || c.knockouts > 0 || c.chain >= 3;
        if !is_highlight || self.cast_highlights.len() >= MAX_SUMMARY_CAST_HIGHLIGHTS {
            return;
        }
        let detail = if c.knockouts > 0 {
            format!("{} KO, {} dmg", c.knockouts, c.damage)
        } else if c.chain >= 3 {
            format!("{}x chain, {} dmg", c.chain, c.damage)
        } else {
            format!("Ultimate slot {}, {} dmg", u16::from(c.slot) + 1, c.damage)
        };
        self.cast_highlights.push(CastLogHighlight {
            tick: c.tick,
            round: c.round,
            seat: c.seat,
            slot: c.slot,
            damage: c.damage,
            chain: c.chain,
            knockouts: c.knockouts,
            detail,
        });
    }

    fn push_moment(&mut self, moment: ReplayMoment) -> Option<usize> {
        if self.moments.len() >= MAX_SUMMARY_MOMENTS {
            return None;
        }
        let idx = self.moments.len();
        self.moments.push(moment);
        Some(idx)
    }
}

// ---------------------------------------------------------------------------------------------
// ReplayPlayer (§6–§7)

#[derive(Clone, Debug)]
struct Keyframe<S> {
    tick: u32,
    driver: ReplayDriver<S>,
}

/// Headless replay viewer engine: drives live playback, incrementally indexes keyframes within
/// a fixed RAM budget, derives the moment index from real `SimEvent`s, verifies stored
/// `TurnHash`es, and supports exact forward/backward seeking (§6–§7).
#[derive(Debug)]
pub struct ReplayPlayer<S> {
    file: ReplayFile,
    budget: KeyframeBudget,
    max_keyframes: usize,
    interval_ticks: u32,
    next_keyframe_tick: u32,
    total_ticks_estimate: u32,

    /// Playback driver positioned at the viewer's current scrub/play tick.
    playback: ReplayDriver<S>,
    /// Background indexing driver advancing monotonically from tick 0 to end of match.
    indexer: ReplayDriver<S>,
    /// Strictly increasing-tick snapshots; index 0 is always tick 0; len <= `max_keyframes`.
    keyframes: Vec<Keyframe<S>>,
    indexed: bool,

    moments: MomentRecorder,
    verified_hashes: usize,
    hash_mismatch: Option<HashMismatch>,

    scratch: Vec<SimEvent>,
    index_events: Vec<SimEvent>,
    settled: Vec<TurnHash>,
}

impl<S: ReplaySim> ReplayPlayer<S> {
    /// Creates a new replay player from a validated [`ReplayFile`] and its freshly-constructed
    /// tick-0 simulation `sim`. Captures the tick-0 keyframe immediately.
    pub fn new(file: ReplayFile, sim: S, budget: KeyframeBudget) -> Self {
        let (grid_w, grid_h) = sim.grid_size();
        let max_keyframes = budget.max_keyframes(grid_w, grid_h);
        let estimated_ticks = file
            .replay
            .turn_hashes
            .last()
            .map(|h| h.tick)
            .unwrap_or(0)
            .max(file.summary.total_ticks)
            .min(MAX_REPLAY_TICKS);
        let interval_ticks = budget.initial_interval(grid_w, grid_h, estimated_ticks);

        let initial = ReplayDriver::new(sim);
        let keyframes = vec![Keyframe {
            tick: 0,
            driver: initial.clone(),
        }];

        Self {
            file,
            budget,
            max_keyframes,
            interval_ticks,
            next_keyframe_tick: interval_ticks,
            total_ticks_estimate: estimated_ticks,
            playback: initial.clone(),
            indexer: initial,
            keyframes,
            indexed: false,
            moments: MomentRecorder::default(),
            verified_hashes: 0,
            hash_mismatch: None,
            scratch: Vec::new(),
            index_events: Vec::new(),
            settled: Vec::new(),
        }
    }

    /// Advances the background indexing pass by up to `budget_ticks` ticks (§7).
    ///
    /// Records RAM-budgeted keyframes, extracts moments and cast-log highlights from real
    /// `SimEvent`s, and checks settled [`TurnHash`]es against `file.replay.turn_hashes` without
    /// panicking on mismatch.
    pub fn step_index(&mut self, budget_ticks: u32) -> IndexProgress {
        self.step_index_observing(budget_ticks, |_, _| {})
    }

    /// Run the same bounded pass as [Self::step_index]. Give the caller a read-only
    /// view of the simulation and its events once after each indexed tick. This lets
    /// a viewer derive turn markers and cast details without a second indexing sim.
    pub fn step_index_observing(
        &mut self,
        budget_ticks: u32,
        mut observe: impl FnMut(&S, &[SimEvent]),
    ) -> IndexProgress {
        if !self.indexed && budget_ticks > 0 {
            let mut remaining = budget_ticks;
            while remaining > 0 && !self.indexed {
                self.index_events.clear();
                self.settled.clear();
                let (ran, hit_end) = self.indexer.run(
                    &self.file.replay.log,
                    1,
                    &mut self.scratch,
                    &mut self.index_events,
                    &mut self.settled,
                );

                // Verify any settled TurnHashes.
                for actual in self.settled.drain(..) {
                    if let Some(&expected) = self.file.replay.turn_hashes.get(self.verified_hashes)
                        && expected != actual
                        && self.hash_mismatch.is_none()
                    {
                        self.hash_mismatch = Some(HashMismatch {
                            turn: actual.turn,
                            tick: actual.tick,
                            expected,
                            actual,
                        });
                    }
                    self.verified_hashes += 1;
                }

                if ran > 0 {
                    remaining -= ran;
                    let tick = self.indexer.sim.tick_count();
                    self.moments
                        .observe(tick, &self.indexer.sim, &self.index_events);
                    observe(&self.indexer.sim, &self.index_events);
                    if tick >= self.next_keyframe_tick {
                        self.record_keyframe(tick);
                    }
                }
                if hit_end {
                    self.indexed = true;
                    self.total_ticks_estimate = self.indexer.sim.tick_count();
                    self.moments.finish();
                }
            }
        }
        self.index_progress()
    }

    /// Runs the indexing pass to completion (bounded by [`MAX_REPLAY_TICKS`]).
    pub fn index_all(&mut self) -> IndexProgress {
        while !self.indexed {
            let p = self.step_index(4_096);
            if p.done {
                break;
            }
        }
        self.index_progress()
    }

    /// Current indexing status for the scrub bar (§7).
    pub fn index_progress(&self) -> IndexProgress {
        IndexProgress {
            indexed_ticks: self.indexer.sim.tick_count(),
            total_ticks_estimate: self.total_ticks_estimate.max(self.indexer.sim.tick_count()),
            keyframes: self.keyframes.len(),
            interval_ticks: self.interval_ticks,
            done: self.indexed,
            hash_mismatch: self.hash_mismatch,
        }
    }

    /// Advances live forward playback by up to `ticks` ticks, appending `SimEvent`s to `events`.
    pub fn step_playback(&mut self, ticks: u32, events: &mut Vec<SimEvent>) -> u32 {
        if ticks == 0 {
            return 0;
        }
        self.settled.clear();
        let (ran, _) = self.playback.run(
            &self.file.replay.log,
            ticks,
            &mut self.scratch,
            events,
            &mut self.settled,
        );
        ran
    }

    /// Restore the best available starting point for a scrub without running any
    /// simulation ticks. A caller with a frame budget can advance the index to the
    /// target first, then silently call [Self::step_playback] in small batches.
    pub fn restore_for_seek(&mut self, target: u32) -> u32 {
        let target = target.min(MAX_REPLAY_TICKS);
        let at = self.current_tick();
        if at != target {
            let index_tick = self.indexed_ticks();
            if index_tick == target && index_tick != 0 {
                self.playback = self.indexer.clone();
            } else {
                let k = self
                    .keyframes
                    .partition_point(|f| f.tick <= target)
                    .saturating_sub(1);
                if at > target || at < self.keyframes[k].tick {
                    self.playback = self.keyframes[k].driver.clone();
                }
            }
        }
        self.current_tick()
    }

    /// Seeks playback deterministically to `target_tick` (§7).
    ///
    /// If `target_tick` lies ahead of the background indexing pass, indexing advances to reach
    /// it first. Restores the nearest keyframe `<= target_tick` (or advances in place if playback
    /// is already between that keyframe and `target_tick`) and fast-forwards silently (events
    /// discarded, suppressing audio/effects). Returns the actual tick landed on (clamped to the
    /// replay's total length if `target_tick` is past the end).
    pub fn seek(&mut self, target_tick: u32) -> Result<u32, SeekError> {
        let clamped_target = target_tick.min(MAX_REPLAY_TICKS);

        // Ensure indexing has reached at least `clamped_target` (or match end).
        while !self.indexed && self.indexer.sim.tick_count() < clamped_target {
            let delta = clamped_target - self.indexer.sim.tick_count();
            self.step_index(delta.min(4_096));
        }

        let effective_target = if self.indexed {
            clamped_target.min(self.indexer.sim.tick_count())
        } else {
            clamped_target
        };

        let cur = self.playback.sim.tick_count();
        if cur == effective_target {
            return Ok(cur);
        }

        self.restore_for_seek(effective_target);

        let delta = effective_target.saturating_sub(self.playback.sim.tick_count());
        if delta > 0 {
            self.index_events.clear();
            self.settled.clear();
            self.playback.run(
                &self.file.replay.log,
                delta,
                &mut self.scratch,
                &mut self.index_events,
                &mut self.settled,
            );
        }
        Ok(self.playback.sim.tick_count())
    }

    /// Jumps to moment `moment_index` in the derived moment index, landing
    /// `moment.tick.saturating_sub(120)` ticks before the moment (§6).
    pub fn jump_to_moment(&mut self, moment_index: usize) -> Result<u32, SeekError> {
        let Some(moment) = self.moments.moments.get(moment_index) else {
            return Err(SeekError::InvalidMomentIndex(moment_index));
        };
        let target = moment.jump_tick();
        self.seek(target)
    }

    /// Builds a fresh, bounded [`ReplaySummary`] derived from the indexed simulation events (§6).
    pub fn derived_summary(&self, map_title: String, seat_names: &[String]) -> ReplaySummary {
        let seats = self
            .file
            .replay
            .start
            .seats
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let name = seat_names
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| format!("Artificer {}", i + 1));
                SeatSummary {
                    seat: SeatId(u8::try_from(i).unwrap_or(u8::MAX)),
                    name,
                    team: s.team,
                    spellbook_name: s.spellbook.name.clone(),
                }
            })
            .collect();
        ReplaySummary {
            map_title,
            seats,
            outcome: self.moments.outcome,
            total_ticks: self.indexer.sim.tick_count(),
            rounds: self.moments.current_round,
            cast_highlights: self.moments.cast_highlights.clone(),
            moments: self.moments.moments.clone(),
        }
    }

    pub fn current_tick(&self) -> u32 {
        self.playback.sim.tick_count()
    }

    pub fn indexed_ticks(&self) -> u32 {
        self.indexer.sim.tick_count()
    }

    pub fn is_indexed(&self) -> bool {
        self.indexed
    }

    pub fn budget(&self) -> KeyframeBudget {
        self.budget
    }

    pub fn max_keyframes(&self) -> usize {
        self.max_keyframes
    }

    pub fn keyframe_count(&self) -> usize {
        self.keyframes.len()
    }

    pub fn keyframe_interval(&self) -> u32 {
        self.interval_ticks
    }

    pub fn keyframe_ticks(&self) -> Vec<u32> {
        self.keyframes.iter().map(|k| k.tick).collect()
    }

    /// Derived moment index rebuilt from real `SimEvent`s (§6).
    pub fn moments(&self) -> &[ReplayMoment] {
        &self.moments.moments
    }

    /// Derived cast-log highlights rebuilt from real `SimEvent`s (§2, §6).
    pub fn cast_highlights(&self) -> &[CastLogHighlight] {
        &self.moments.cast_highlights
    }

    /// First hash mismatch seen during indexing, if any (§5, §7).
    pub fn hash_mismatch(&self) -> Option<HashMismatch> {
        self.hash_mismatch
    }

    pub fn verify_hashes(&self) -> Result<(), HashMismatch> {
        match self.hash_mismatch {
            Some(m) => Err(m),
            None => Ok(()),
        }
    }

    pub fn verified_hash_count(&self) -> usize {
        self.verified_hashes
    }

    pub fn sim(&self) -> &S {
        &self.playback.sim
    }

    pub fn sim_mut(&mut self) -> &mut S {
        &mut self.playback.sim
    }

    pub fn file(&self) -> &ReplayFile {
        &self.file
    }

    /// Records a keyframe at `tick`, thinning by 2× if the RAM budget is full so
    /// `self.keyframes.len() <= self.max_keyframes` always holds and tick 0 is never evicted.
    fn record_keyframe(&mut self, tick: u32) {
        if self.max_keyframes <= 1 {
            // Budget only fits tick 0.
            self.next_keyframe_tick = u32::MAX;
            return;
        }
        if self.keyframes.len() >= self.max_keyframes {
            self.interval_ticks = self.interval_ticks.saturating_mul(2);
            // Keep index 0 (tick 0) and every even index; guarantees `len < max_keyframes`.
            let mut keep = 0usize;
            for i in 0..self.keyframes.len() {
                if i % 2 == 0 {
                    self.keyframes.swap(keep, i);
                    keep += 1;
                }
            }
            self.keyframes.truncate(keep);
        }
        self.keyframes.push(Keyframe {
            tick,
            driver: self.indexer.clone(),
        });
        self.next_keyframe_tick = tick.saturating_add(self.interval_ticks);
    }
}

// ---------------------------------------------------------------------------------------------
// Unit & integration tests

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::replay_file::{decode_replay_file, encode_replay_file};
    use crate::testkit::{FakeRules, FakeSim};
    use crate::{Lockstep, MatchStart, SeatStart};
    use sim::tables::{
        BlastProps, DeliveryKind, MatProps, MatTags, ModuleKind, ModuleProps, ModuleStats,
        ReactionTable,
    };
    use sim::{
        Level, MatId, MatchConfig, MatchInit, ModuleRef, Phase, SeatInit, Sim, SpellRef, Tables,
        TeamId, TombstoneMask,
    };

    /// Builds a real `Tables` based on `Tables::minimal()` with an explosive bomb delivery and
    /// gunpowder material so real `sim::Sim` tests exercise Ultimate casts, 3+ chain explosions,
    /// knockouts, and full match end.
    fn explosive_tables() -> Arc<Tables> {
        let mut tables = Tables::minimal();
        // Add an explosive powder material (MatId 2) and a blast (index 0) for chain reactions.
        tables.blasts.push(BlastProps {
            name: "bomb".into(),
            radius: 26,
            power: 200,
            damage: 95,
            impulse: 600,
            debris: None,
            ignite_pct: 0,
            halo_spawn: None,
            shatter: false,
        });
        let air = tables.materials[0].clone();
        tables.materials.push(MatProps {
            name: "Gunpowder".into(),
            glyph: b'g',
            phase: Phase::Powder,
            density: 120,
            hardness: 10,
            tags: MatTags::EXPLOSIVE,
            obs_priority: 5,
            ..air
        });
        tables.reactions = ReactionTable::empty(tables.materials.len() as u8);
        tables.flags.chain_blast = Some(0);

        // Module 1: explosive lob bomb (used in standard and Ultimate slots).
        tables.modules.push(ModuleProps {
            id: "bomb".into(),
            kind: ModuleKind::Delivery(DeliveryKind::Lob),
            pts: 9,
            stats: ModuleStats {
                damage: 40,
                speed: 6 * sim::FX_ONE,
                gravity_pct: 100,
                wind_pct: 0,
                blast: Some(0),
                bounces: 0,
                cells: 0,
                range: 0,
                ..ModuleStats::default()
            },
            mods: Vec::new(),
            behaviours: Vec::new(),
            materials: Vec::new(),
            ultimate_only: false,
        });

        let bomb_spell = SpellRef(vec![ModuleRef {
            module: 1,
            material: None,
        }]);
        let mut book = tables.default_spellbook.clone();
        book.name = "Pyro".into();
        book.spells[0] = bomb_spell.clone();
        book.ultimates[0] = bomb_spell;
        tables.default_spellbook = book;
        tables.content_hash = tables.compute_content_hash();
        Arc::new(tables)
    }

    /// Builds a real `sim::Sim` match, plays it via `Lockstep` to record a genuine `Replay`,
    /// and returns `(tables, init, ReplayFile, reference_hashes_by_tick)`.
    fn record_real_sim_replay() -> (Arc<Tables>, MatchInit, ReplayFile, Vec<(u32, u64)>) {
        let tables = explosive_tables();
        let mut level = Level::flat(256, 160);
        // Place the two artificers close enough for a chain-reaction Ultimate blast!
        level.spawns = vec![(80, 158), (118, 158)];
        // Line of gunpowder cells between them so one blast triggers 3+ chain explosions.
        for x in 90usize..=112 {
            for y in 156usize..=158 {
                let idx = y * usize::from(level.w) + x;
                level.cells[idx] = MatId(2);
            }
        }
        let mut config = MatchConfig::duel();
        config.hp = 80;
        config.phase_ticks.intro = 10;
        config.phase_ticks.action = Some(300);
        config.phase_ticks.retreat = 30;
        config.phase_ticks.chaos_min = 30;
        config.phase_ticks.chaos_cap = 180;
        config.phase_ticks.resolve = 10;
        config.round_limit = 6;

        let init = MatchInit {
            seed: 6,
            config: config.clone(),
            level,
            seats: vec![
                SeatInit {
                    team: TeamId(0),
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: TombstoneMask::SOLID,
                },
                SeatInit {
                    team: TeamId(1),
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: TombstoneMask::SOLID,
                },
            ],
        };

        // Run a real `Sim` through `Lockstep` to produce canonical `LogEntry`s + `TurnHash`es.
        let sim = Sim::new(tables.clone(), &init).expect("sim builds");
        let mut ls = Lockstep::new(sim, 0, vec![SeatId(0), SeatId(1)]);
        let mut outgoing = Vec::new();
        let mut events = Vec::new();
        let mut next_seq = 1u32;

        // Also run a parallel direct reference sim driven by the exact same canonical log later,
        // once we finish recording.
        for _ in 0..4_000 {
            ls.advance(1, &mut events);
            if let Some(seat) = ls.local_turn() {
                let tv = ls.sim().turn();
                let ult_ready = ls
                    .sim()
                    .artificers()
                    .iter()
                    .find(|a| a.seat == Some(seat))
                    .is_some_and(|a| a.cooldowns[5] == 0);
                let input = match tv.phase {
                    TurnPhase::Action => match tv.ticks_in_phase {
                        // Once Ultimate slot 5 is off its starting cooldown, cast it into the
                        // gunpowder line to trigger UltimateCast + Chain3Plus + Knockout + MatchEnd.
                        5 if ult_ready => TickInput {
                            buttons: 0,
                            aim: if seat == SeatId(0) { 5_000 } else { 27_000 },
                            act: Some(Act::Cast { slot: 5, power: 50 }),
                        },
                        5 => TickInput {
                            buttons: 0,
                            aim: 0,
                            act: Some(Act::EndTurn),
                        },
                        _ => TickInput::default(),
                    },
                    _ => TickInput::default(),
                };
                ls.push_local(input, &mut events);
            }
            ls.drain_outgoing(&mut outgoing);
            for msg in outgoing.drain(..) {
                if let crate::ClientMsg::Input { seat, turn, frames } = msg {
                    ls.on_log(next_seq, LogEntry::Input { seat, turn, frames })
                        .unwrap();
                    next_seq += 1;
                }
            }
            if ls.outcome().is_some() {
                break;
            }
        }
        // Flush any remaining free-run ticks and hashes.
        ls.advance(500, &mut events);
        ls.drain_outgoing(&mut outgoing);
        for msg in outgoing.drain(..) {
            if let crate::ClientMsg::Input { seat, turn, frames } = msg {
                ls.on_log(next_seq, LogEntry::Input { seat, turn, frames })
                    .unwrap();
                next_seq += 1;
            }
        }
        ls.advance(500, &mut events);

        let log = ls.log().to_vec();
        let turn_hashes = ls.hash_trail().to_vec();
        let level_blob = b"synthetic-level-bytes-for-hash".to_vec();
        let level_hash = BlobHash::of(&level_blob);
        let start = MatchStart {
            seed: init.seed,
            config,
            level: level_hash,
            seats: init
                .seats
                .iter()
                .map(|s| SeatStart {
                    team: s.team,
                    artificers: s.artificers,
                    spellbook: s.spellbook.clone(),
                    tombstone: s.tombstone,
                    skin: None,
                })
                .collect(),
        };
        let replay = Replay {
            sim_id: sim::sim_id(tables.content_hash),
            start,
            blobs: vec![(level_hash, level_blob)],
            log: log.clone(),
            turn_hashes,
        };
        let file = ReplayFile {
            sim_version: SIM_VERSION,
            content_hash: tables.content_hash,
            summary: ReplaySummary {
                map_title: "Test Arena".into(),
                total_ticks: ls.sim().tick_count(),
                ..ReplaySummary::default()
            },
            replay,
        };

        // Record straight forward playback reference hashes at every 25 ticks using a clean Lockstep.
        let ref_sim = Sim::new(tables.clone(), &init).expect("ref sim");
        let mut ref_ls = Lockstep::new(ref_sim, 0, Vec::new());
        for (idx, entry) in log.iter().enumerate() {
            ref_ls.on_log(idx as u32 + 1, entry.clone()).unwrap();
        }
        let mut ref_hashes = Vec::new();
        let mut scratch_ev = Vec::new();
        let mut tmp_sim = ref_ls.sim().clone();
        ref_hashes.push((0, tmp_sim.state_hash()));
        loop {
            let ran = ref_ls.advance(1, &mut scratch_ev);
            if ran == 0 {
                break;
            }
            let t = ref_ls.sim().tick_count();
            if t % 25 == 0 || ref_ls.outcome().is_some() {
                let mut s_clone = ref_ls.sim().clone();
                ref_hashes.push((t, s_clone.state_hash()));
            }
        }
        (tables, init, file, ref_hashes)
    }

    /// A real `sim::Sim` Live Trial driven by a hand-built canonical bundle log
    /// (`BUNDLE_TICKS`-tick bundles, exactly the shape the sequencer writes), plus a reference
    /// `Lockstep` that consumes the same log so replay playback can be checked tick-for-tick.
    /// Returns `(tables, init, file, end_tick, end_hash)`; `file.replay.log` is the full log.
    fn record_real_live_replay(bundles: u32) -> (Arc<Tables>, MatchInit, ReplayFile, u32, u64) {
        let tables = explosive_tables();
        let mut level = Level::flat(256, 160);
        level.spawns = vec![(80, 158), (176, 158)];
        let mut config = MatchConfig::duel();
        config.mode = sim::MatchMode::Live;
        let init = MatchInit {
            seed: 9,
            config: config.clone(),
            level,
            seats: vec![
                SeatInit {
                    team: TeamId(0),
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: TombstoneMask::SOLID,
                },
                SeatInit {
                    team: TeamId(1),
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: TombstoneMask::SOLID,
                },
            ],
        };

        // Canonical live log: one `Bundle` per `BUNDLE_TICKS` ticks for two seats, exactly the
        // shape `RoomCore::close_live_bundle` writes. A down Artificer is never involved, so
        // neutral frames keep the match running without an early outcome.
        let neutral = Frames::encode(&vec![TickInput::default(); BUNDLE_TICKS as usize]);
        let log: Vec<LogEntry> = (0..bundles)
            .map(|i| LogEntry::Bundle {
                first_tick: i * BUNDLE_TICKS,
                ctl: Vec::new(),
                inputs: vec![neutral.clone(), neutral.clone()],
            })
            .collect();

        // Reference: a fresh Lockstep consuming the same canonical log to exhaustion.
        let ref_sim = Sim::new(tables.clone(), &init).expect("ref sim");
        let mut ref_ls = Lockstep::new(ref_sim, 0, Vec::new());
        for (i, entry) in log.iter().enumerate() {
            ref_ls.on_log(i as u32 + 1, entry.clone()).expect("ref log");
        }
        let mut scratch = Vec::new();
        while ref_ls.advance(10_000, &mut scratch) > 0 {}
        let ref_end = ref_ls.sim().tick_count();
        let ref_hash = ref_ls.sim().clone().state_hash();

        let level_blob = b"synthetic-live-level".to_vec();
        let level_hash = BlobHash::of(&level_blob);
        let start = MatchStart {
            seed: init.seed,
            config,
            level: level_hash,
            seats: init
                .seats
                .iter()
                .map(|s| SeatStart {
                    team: s.team,
                    artificers: s.artificers,
                    spellbook: s.spellbook.clone(),
                    tombstone: s.tombstone,
                    skin: None,
                })
                .collect(),
        };
        let file = ReplayFile {
            sim_version: SIM_VERSION,
            content_hash: tables.content_hash,
            summary: ReplaySummary {
                map_title: "Live Arena".into(),
                total_ticks: ref_end,
                ..ReplaySummary::default()
            },
            replay: Replay {
                sim_id: sim::sim_id(tables.content_hash),
                start,
                blobs: vec![(level_hash, level_blob)],
                log,
                turn_hashes: Vec::new(),
            },
        };
        (tables, init, file, ref_end, ref_hash)
    }

    fn index_then_seek(player: &mut ReplayPlayer<Sim>, tick: u32) -> u32 {
        let mut steps = 0;
        while !player.is_indexed() {
            player.step_index(600);
            steps += 1;
            assert!(steps < 5_000, "indexing must terminate");
        }
        player.seek(tick).expect("seek")
    }

    /// Round-trips a replay through the real file codec (encode, decode, validate) as a save and
    /// reload would, so a test exercises the same path and limits the game does.
    fn through_codec(file: ReplayFile) -> ReplayFile {
        let bytes = encode_replay_file(&file).expect("encode replay file");
        decode_replay_file(&bytes, &mut |_h, _b| Ok(())).expect("decode replay file")
    }

    // Regression: a saved Live Trial replay used to play back as zero ticks because the replay
    // driver blocked on `Needs::All` instead of consuming its `Bundle` entries.
    #[test]
    fn live_replay_plays_every_tick_not_zero() {
        let (tables, init, file, ref_end, ref_hash) = record_real_live_replay(5);
        assert!(ref_end >= BUNDLE_TICKS, "the short live match actually ran");
        let file = through_codec(file);
        let opened = open_replay(file, tables.content_hash, KeyframeBudget::Desktop, |_r| {
            Sim::new(tables.clone(), &init).map_err(|e| format!("{e:?}"))
        })
        .expect("opens");
        let OpenedReplay::Playable(mut player) = opened else {
            panic!("a live replay of the rules in force must play");
        };
        assert_eq!(
            index_then_seek(&mut player, ref_end),
            ref_end,
            "live replay must play through every recorded tick, not stop at zero"
        );
        assert_eq!(player.current_tick(), ref_end);
        assert_eq!(
            player.sim_mut().state_hash(),
            ref_hash,
            "live replay playback must match the recorded match bit-for-bit"
        );
    }

    // Regression: the client compacts its live log during a long match; the saved replay must
    // still carry every entry (via `recording_log`), not just the resident tail.
    #[test]
    fn live_replay_survives_log_compaction() {
        let (tables, init, file, _ref_end, _ref_hash) = record_real_live_replay(300);
        let mut log = file.replay.log.clone();
        // A seat leaving near the end, carried through the whole pipeline.
        if let Some(LogEntry::Bundle { ctl, .. }) = log.last_mut() {
            ctl.push(Ctl::Concede(SeatId(1)));
        }

        // A client-side Lockstep compacts its live log (`cursor >= 256`) as it plays.
        let client_sim = Sim::new(tables.clone(), &init).expect("client sim");
        let mut client = Lockstep::new(client_sim, 0, Vec::new());
        for (i, entry) in log.iter().enumerate() {
            client
                .on_log(i as u32 + 1, entry.clone())
                .expect("client log");
        }
        let mut scratch = Vec::new();
        while client.advance(10_000, &mut scratch) > 0 {}
        // The client, having consumed the whole log (incl. the Concede), is the reference.
        let end = client.sim().tick_count();
        let hash = client.sim().clone().state_hash();

        // Saving from the resident log alone (the old bug) would drop the compacted prefix.
        assert!(
            client.log().len() < log.len(),
            "the live log must compact so this exercises the bug"
        );
        assert!(
            client.recording_complete(),
            "a from-Start recording stays complete"
        );
        let recording = client.recording_log();
        assert_eq!(
            recording, log,
            "the recording log must retain the whole canonical log, in order"
        );

        // Save it through the real file codec, then play it back: every tick to the real end,
        // bit-for-bit, after a seat left.
        let saved = through_codec(ReplayFile {
            summary: ReplaySummary {
                total_ticks: end,
                ..file.summary.clone()
            },
            replay: Replay {
                log: recording,
                ..file.replay.clone()
            },
            ..file.clone()
        });
        let opened = open_replay(saved, tables.content_hash, KeyframeBudget::Desktop, |_r| {
            Sim::new(tables.clone(), &init).map_err(|e| format!("{e:?}"))
        })
        .expect("opens");
        let OpenedReplay::Playable(mut player) = opened else {
            panic!("playable");
        };
        assert_eq!(index_then_seek(&mut player, end), end);
        assert_eq!(player.sim_mut().state_hash(), hash);
    }

    fn two_seat_live() -> (Arc<Tables>, MatchInit) {
        let tables = explosive_tables();
        let mut level = Level::flat(256, 160);
        level.spawns = vec![(80, 158), (176, 158)];
        let mut config = MatchConfig::duel();
        config.mode = sim::MatchMode::Live;
        let seat = |team| SeatInit {
            team: TeamId(team),
            artificers: 1,
            spellbook: tables.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
        };
        let init = MatchInit {
            seed: 9,
            config,
            level,
            seats: vec![seat(0), seat(1)],
        };
        (tables, init)
    }

    fn live_file(
        tables: &Arc<Tables>,
        init: &MatchInit,
        log: Vec<LogEntry>,
        total_ticks: u32,
    ) -> ReplayFile {
        let level_blob = b"synthetic-live-level".to_vec();
        let level_hash = BlobHash::of(&level_blob);
        let start = MatchStart {
            seed: init.seed,
            config: init.config.clone(),
            level: level_hash,
            seats: init
                .seats
                .iter()
                .map(|s| SeatStart {
                    team: s.team,
                    artificers: s.artificers,
                    spellbook: s.spellbook.clone(),
                    tombstone: s.tombstone,
                    skin: None,
                })
                .collect(),
        };
        ReplayFile {
            sim_version: SIM_VERSION,
            content_hash: tables.content_hash,
            summary: ReplaySummary {
                map_title: "Live Arena".into(),
                total_ticks,
                ..ReplaySummary::default()
            },
            replay: Replay {
                sim_id: sim::sim_id(tables.content_hash),
                start,
                blobs: vec![(level_hash, level_blob)],
                log,
                turn_hashes: Vec::new(),
            },
        }
    }

    // `Lockstep` and `ReplayDriver` now read the canonical log in two places. Hold them together:
    // the same log, incl. a seat leaving and a respawn, must reach the same state through both.
    #[test]
    fn lockstep_and_replay_driver_read_the_same_log() {
        let (tables, init) = two_seat_live();
        let left = TickInput {
            buttons: 1,
            ..TickInput::default()
        };
        let respawn = TickInput {
            act: Some(Act::Respawn { x: 40, y: 158 }),
            ..TickInput::default()
        };
        let mut log = Vec::new();
        for i in 0..8u32 {
            let mut ctl = Vec::new();
            if i == 3 {
                ctl.push(Ctl::SeatLeft(SeatId(1)));
            }
            let s0 = if i == 2 {
                Frames::encode(&[respawn, left])
            } else {
                Frames::encode(&[left, TickInput::default()])
            };
            let s1 = Frames::encode(&[TickInput::default(); BUNDLE_TICKS as usize]);
            log.push(LogEntry::Bundle {
                first_tick: i * BUNDLE_TICKS,
                ctl,
                inputs: vec![s0, s1],
            });
        }

        // Reference: drive the log through a Lockstep to exhaustion.
        let mut ls = Lockstep::new(Sim::new(tables.clone(), &init).unwrap(), 0, Vec::new());
        for (i, e) in log.iter().enumerate() {
            ls.on_log(i as u32 + 1, e.clone()).unwrap();
        }
        let mut ev = Vec::new();
        while ls.advance(10_000, &mut ev) > 0 {}
        let (end, hash) = (ls.sim().tick_count(), ls.sim().clone().state_hash());

        // The same log through ReplayDriver (saved and reloaded via the real codec) must reach
        // the identical state.
        let file = through_codec(live_file(&tables, &init, log, end));
        let opened = open_replay(file, tables.content_hash, KeyframeBudget::Desktop, |_r| {
            Sim::new(tables.clone(), &init).map_err(|e| format!("{e:?}"))
        })
        .expect("opens");
        let OpenedReplay::Playable(mut player) = opened else {
            panic!("playable");
        };
        assert_eq!(index_then_seek(&mut player, end), end);
        assert_eq!(
            player.sim_mut().state_hash(),
            hash,
            "Lockstep and ReplayDriver must read the same log to the same state"
        );
    }

    // Task 3: who holds a complete recording, decided by how the driver was built. A session
    // built from the match Start (`Lockstep::new`) holds the whole log — this is a player, and
    // also a delayed viewer, which replays from Start. A session restored mid-match from a donor
    // snapshot (`from_snapshot` — an Open-Session reload, a donor-snapshot reconnect) never saw
    // the prefix, so the client refuses to offer it as a whole replay. (A viewer that falls too
    // far behind is cut off with a desync rather than a snapshot; that is gated separately by the
    // real-outcome check, exercised in `a_viewer_is_offered_only_once_the_ending_arrives`.)
    #[test]
    fn a_from_start_recording_is_complete_a_snapshot_restore_is_not() {
        let (tables, init) = two_seat_live();
        // From the Start (no owned seats here — a delayed viewer that followed from the Start).
        let from_start = Lockstep::new(Sim::new(tables.clone(), &init).unwrap(), 0, Vec::new());
        assert!(
            from_start.recording_complete(),
            "a session built from the Start holds the whole log"
        );
        // Restored from a donor snapshot — even at a low seq, the constructor (not the seq)
        // decides: the prefix was never seen.
        for tail in [1u32, 500] {
            let mid =
                Lockstep::from_snapshot(Sim::new(tables.clone(), &init).unwrap(), tail, Vec::new());
            assert!(
                !mid.recording_complete(),
                "a snapshot-restored session (tail={tail}) never saw the prefix"
            );
            assert!(mid.recording_log().is_empty());
        }
    }

    // Task 3 condition: a viewer (offered a replay only like a player — iff complete) must get
    // the offer only once the ending has reached them after the five-second delay, never earlier.
    // The offer gate is `finished() && recording_complete()`; the delay is just when the ending
    // bundle arrives in the viewer's delayed stream. Here a `Concede` ends the match: before it
    // the recording is already complete but NOT finished (so not offered); only once it arrives
    // does the viewer become offerable.
    #[test]
    fn a_viewer_is_offered_only_once_the_ending_arrives() {
        let (tables, init) = two_seat_live();
        let start = live_file(&tables, &init, Vec::new(), 0).replay.start;
        let sim = crate::testkit::FakeSim::from_start(&start, crate::testkit::FakeRules::default());
        // A viewer owns no seat; it followed from the Start, so the recording is complete.
        let mut viewer = Lockstep::new(sim, 0, Vec::new());
        let neutral = Frames::encode(&vec![TickInput::default(); BUNDLE_TICKS as usize]);
        let mut scratch = Vec::new();
        let mut seq = 1u32;
        // The delayed stream so far: the match is running, the ending has not reached the viewer.
        for i in 0..6u32 {
            viewer
                .on_log(
                    seq,
                    LogEntry::Bundle {
                        first_tick: i * BUNDLE_TICKS,
                        ctl: Vec::new(),
                        inputs: vec![neutral.clone(), neutral.clone()],
                    },
                )
                .unwrap();
            seq += 1;
        }
        while viewer.advance(10_000, &mut scratch) > 0 {}
        assert!(
            viewer.recording_complete(),
            "a from-Start viewer holds the whole log so far"
        );
        assert!(
            viewer.outcome().is_none(),
            "the ending has not reached the delayed viewer yet, so it is not offered"
        );

        // The ending reaches the viewer: a seat concedes, deciding the match.
        viewer
            .on_log(
                seq,
                LogEntry::Bundle {
                    first_tick: 6 * BUNDLE_TICKS,
                    ctl: vec![Ctl::Concede(SeatId(1))],
                    inputs: vec![neutral.clone(), neutral.clone()],
                },
            )
            .unwrap();
        while viewer.advance(10_000, &mut scratch) > 0 {}
        assert!(
            viewer.outcome().is_some(),
            "now the ending has arrived, so the viewer is finished"
        );
        assert!(
            viewer.recording_complete(),
            "and its recording is complete, so now — and only now — it may be offered"
        );
    }

    // Task 2: at the replay file's entry cap there must be no gap — a recording that cannot be
    // whole and within-limit is marked incomplete (chunks freed), never offered. Uses the cheap
    // `FakeSim` so the ~400k ticks it takes to cross the cap stay fast.
    #[test]
    fn a_recording_past_the_file_cap_is_marked_incomplete() {
        let (tables, init) = two_seat_live();
        let start = live_file(&tables, &init, Vec::new(), 0).replay.start;
        let sim = crate::testkit::FakeSim::from_start(&start, crate::testkit::FakeRules::default());
        assert!(sim.is_live(), "a Live start yields a live FakeSim");
        let mut ls = Lockstep::new(sim, 0, Vec::new());
        let cap = crate::replay_file::MAX_LOG_ENTRIES as u32;
        let neutral = Frames::encode(&vec![TickInput::default(); BUNDLE_TICKS as usize]);
        for i in 0..(cap + 600) {
            ls.on_log(
                i + 1,
                LogEntry::Bundle {
                    first_tick: i * BUNDLE_TICKS,
                    ctl: Vec::new(),
                    inputs: vec![neutral.clone(), neutral.clone()],
                },
            )
            .unwrap();
        }
        let mut scratch = Vec::new();
        while ls.advance(50_000, &mut scratch) > 0 {}
        assert!(
            !ls.recording_complete(),
            "past the file's entry cap the recording must be incomplete, not a silent partial"
        );
    }

    // Task 2 measurement (documents why the recording buffer is stored encoded): the longest
    // measured Live Trial (247 s), six seats, everybody moving so run-length coding never helps.
    #[test]
    fn live_recording_buffer_stays_small_when_encoded() {
        use std::mem::size_of;
        let seats = 6usize;
        let bundles = (247 * sim::TICKS_PER_SECOND) / BUNDLE_TICKS;
        let mut log: Vec<LogEntry> = Vec::with_capacity(bundles as usize);
        for i in 0..bundles {
            let first_tick = i * BUNDLE_TICKS;
            let inputs: Vec<Frames> = (0..seats)
                .map(|s| {
                    let runs: Vec<TickInput> = (0..BUNDLE_TICKS)
                        .map(|t| TickInput {
                            // Distinct every tick, so each 2-tick bundle holds two runs.
                            buttons: ((first_tick + t + s as u32) & 0xff) as u8,
                            ..TickInput::default()
                        })
                        .collect();
                    Frames::encode(&runs)
                })
                .collect();
            log.push(LogEntry::Bundle {
                first_tick,
                ctl: Vec::new(),
                inputs,
            });
        }

        // Decoded in-memory footprint (what a `Vec<LogEntry>` buffer would cost on the page).
        let mut decoded = log.capacity() * size_of::<LogEntry>();
        for e in &log {
            if let LogEntry::Bundle { ctl, inputs, .. } = e {
                decoded += ctl.capacity() * size_of::<Ctl>();
                decoded += inputs.capacity() * size_of::<Frames>();
                for f in inputs {
                    decoded += f.0.capacity() * size_of::<(TickInput, u16)>();
                }
            }
        }
        let encoded = crate::encode(&log).len();
        let mib = |b: usize| b as f64 / (1024.0 * 1024.0);
        println!(
            "live recording (247s, 6 seats moving): entries={} size_of(LogEntry)={}B decoded={:.2}MiB encoded={:.2}MiB",
            log.len(),
            size_of::<LogEntry>(),
            mib(decoded),
            mib(encoded),
        );
        // The encoded buffer we actually keep is comfortably under the 3 MiB budget, and the
        // decoded form would have exceeded it — which is why the buffer is stored encoded.
        assert!(
            encoded < 3 * 1024 * 1024,
            "encoded buffer must stay small: {encoded}"
        );
        assert!(decoded > encoded, "encoding must shrink the footprint");
    }

    // A live recording's bundles are contiguous from tick 0; a gap or a first tick far ahead is
    // refused on import. A seat leaving is a `ctl` inside a bundle, not a skipped tick, so honest
    // recordings pass.
    #[test]
    fn live_bundles_contiguous_accepts_honest_rejects_gaps() {
        use crate::replay_file::live_bundles_contiguous;
        let n = Frames::encode(&vec![TickInput::default(); BUNDLE_TICKS as usize]);
        let bundle = |ft, ctl: Vec<Ctl>| LogEntry::Bundle {
            first_tick: ft,
            ctl,
            inputs: vec![n.clone(), n.clone()],
        };
        // Honest, including a seat leaving mid-match.
        let honest = vec![
            bundle(0, Vec::new()),
            bundle(BUNDLE_TICKS, vec![Ctl::Concede(SeatId(1))]),
            bundle(BUNDLE_TICKS * 2, Vec::new()),
        ];
        assert!(live_bundles_contiguous(&honest));
        // A gap in the ticks.
        assert!(!live_bundles_contiguous(&[
            bundle(0, Vec::new()),
            bundle(BUNDLE_TICKS * 3, Vec::new())
        ]));
        // A first tick far ahead.
        assert!(!live_bundles_contiguous(&[bundle(100, Vec::new())]));
        // Turn-Based (no bundles) is trivially contiguous.
        assert!(live_bundles_contiguous(&[]));
    }

    // A hostile Live file whose bundle carries an input for a seat that isn't in the match (here a
    // Respawn in a third slot of a two-seat trial) plays without panic — the sim rejects the bad
    // pick, as it would live — and still reaches the real end.
    #[test]
    fn a_respawn_for_a_missing_seat_plays_without_panic() {
        let (tables, init) = two_seat_live();
        let neutral = Frames::encode(&vec![TickInput::default(); BUNDLE_TICKS as usize]);
        let rogue = Frames::encode(&[
            TickInput {
                act: Some(Act::Respawn { x: 10, y: 150 }),
                ..TickInput::default()
            },
            TickInput::default(),
        ]);
        let mut log = Vec::new();
        for i in 0..6u32 {
            // Slot 2 is not a seat in this two-seat match; the sim must ignore/reject it.
            let inputs = if i == 2 {
                vec![neutral.clone(), neutral.clone(), rogue.clone()]
            } else {
                vec![neutral.clone(), neutral.clone()]
            };
            log.push(LogEntry::Bundle {
                first_tick: i * BUNDLE_TICKS,
                ctl: Vec::new(),
                inputs,
            });
        }
        // Reference end from a Lockstep consuming the same log.
        let mut ls = Lockstep::new(Sim::new(tables.clone(), &init).unwrap(), 0, Vec::new());
        for (i, e) in log.iter().enumerate() {
            ls.on_log(i as u32 + 1, e.clone()).unwrap();
        }
        let mut ev = Vec::new();
        while ls.advance(10_000, &mut ev) > 0 {}
        let (end, hash) = (ls.sim().tick_count(), ls.sim().clone().state_hash());

        let file = through_codec(live_file(&tables, &init, log, end));
        let opened = open_replay(file, tables.content_hash, KeyframeBudget::Desktop, |_r| {
            Sim::new(tables.clone(), &init).map_err(|e| format!("{e:?}"))
        })
        .expect("opens");
        let OpenedReplay::Playable(mut player) = opened else {
            panic!("playable");
        };
        assert_eq!(index_then_seek(&mut player, end), end);
        assert_eq!(player.sim_mut().state_hash(), hash);
    }

    // A Live replay from another build opens as an advisory summary, exactly like a Turn-Based
    // one — it never tries to play on mismatched rules.
    #[test]
    fn an_incompatible_live_replay_opens_as_a_summary() {
        let (tables, _init, file, _end, _hash) = record_real_live_replay(5);
        let wrong_hash = tables.content_hash ^ 0x5151_5151_5151_5151;
        let opened = open_replay(file, wrong_hash, KeyframeBudget::Desktop, |_r| {
            Err::<Sim, _>("must not build an incompatible replay".to_owned())
        })
        .expect("opens as summary");
        assert!(
            matches!(opened, OpenedReplay::Incompatible(_)),
            "a Live replay from another build shows a summary, like a Turn-Based one"
        );
    }

    // Regression (Astra): a long legitimate Live match — ~25 minutes, six seats, everybody
    // neutral — fits the 4 MiB file but not the 64 MiB decode budget, so it must be refused by
    // the importer rather than saved as a file or code that can never re-open.
    #[test]
    fn a_very_long_live_recording_exceeds_the_decode_budget() {
        let (tables, init) = two_seat_live();
        let neutral = Frames::encode(&vec![TickInput::default(); BUNDLE_TICKS as usize]);
        let bundles = 45_000u32; // ~25 min at BUNDLE_TICKS per bundle, 60 Hz
        let log: Vec<LogEntry> = (0..bundles)
            .map(|i| LogEntry::Bundle {
                first_tick: i * BUNDLE_TICKS,
                ctl: Vec::new(),
                inputs: vec![neutral.clone(); 6],
            })
            .collect();
        let file = live_file(&tables, &init, log, bundles * BUNDLE_TICKS);
        let bytes = encode_replay_file(&file).expect("encodes within the 4 MiB file cap");
        assert!(
            bytes.len() <= crate::replay_file::MAX_REPLAY_FILE_BYTES,
            "the encoded file fits: {} bytes",
            bytes.len()
        );
        let decoded = decode_replay_file(&bytes, &mut |_h, _d| Ok(()));
        assert!(
            matches!(
                decoded,
                Err(crate::replay_file::ReplayFileError::DecodeBudgetExceeded { .. })
            ),
            "a long live recording must be refused by the decode budget: {decoded:?}"
        );
    }

    #[test]
    fn rbrp_round_trip_real_sim_index_and_seek_exact_hash_parity() {
        let (tables, init, file, ref_hashes) = record_real_sim_replay();
        assert!(ref_hashes.len() >= 5, "match ran multiple ticks");

        // Encode -> decode through the untrusted ARRP container.
        let bytes = encode_replay_file(&file).expect("encodes");
        let decoded = decode_replay_file(&bytes, &mut |_h, _b| Ok(())).expect("decodes");

        // Open with a tight custom budget to exercise multiple keyframes and adaptive thinning.
        let opened = open_replay(
            decoded,
            tables.content_hash,
            KeyframeBudget::CustomBytes(estimated_keyframe_bytes(256, 160) * 3),
            |_replay| Sim::new(tables.clone(), &init).map_err(|e| format!("{e:?}")),
        )
        .expect("opens");
        let OpenedReplay::Playable(mut player) = opened else {
            panic!("expected playable replay");
        };

        // Incremental indexing pass (50 ticks per step).
        let mut steps = 0;
        while !player.is_indexed() {
            let progress = player.step_index(50);
            steps += 1;
            assert!(progress.keyframes <= player.max_keyframes());
            assert!(steps < 500, "indexing must terminate");
        }
        assert_eq!(player.verify_hashes(), Ok(()));
        assert!(
            player.keyframe_count() <= player.max_keyframes(),
            "RAM budget respected"
        );
        assert_eq!(player.keyframe_ticks()[0], 0, "tick 0 keyframe retained");

        // Verify derived moments captured all four moment kinds: UltimateCast, Chain3Plus,
        // Knockout, and MatchEnd.
        let moments = player.moments();
        assert!(
            moments.iter().any(|m| m.kind == MomentKind::UltimateCast),
            "expected UltimateCast moment in {moments:?}"
        );
        assert!(
            moments.iter().any(|m| m.kind == MomentKind::Chain3Plus),
            "expected Chain3Plus moment in {moments:?}"
        );
        assert!(
            moments.iter().any(|m| m.kind == MomentKind::Knockout),
            "expected Knockout moment in {moments:?}"
        );
        assert!(
            moments.iter().any(|m| m.kind == MomentKind::MatchEnd),
            "expected MatchEnd moment in {moments:?}"
        );

        // Forward and backward seek parity against direct forward playback!
        // Test forward order, then reverse order, then ping-pong across keyframes.
        for &(tick, expected_hash) in &ref_hashes {
            let landed = player.seek(tick).expect("seek forward");
            assert_eq!(landed, tick);
            assert_eq!(
                player.sim_mut().state_hash(),
                expected_hash,
                "forward seek hash mismatch at tick {tick}"
            );
        }
        for &(tick, expected_hash) in ref_hashes.iter().rev() {
            let landed = player.seek(tick).expect("seek backward");
            assert_eq!(landed, tick);
            assert_eq!(
                player.sim_mut().state_hash(),
                expected_hash,
                "backward seek hash mismatch at tick {tick}"
            );
        }

        // Seek mid-match, then continue live forward playback and verify hash parity!
        if ref_hashes.len() >= 4 {
            let (start_tick, _) = ref_hashes[1];
            let (end_tick, end_hash) = ref_hashes[3];
            assert_eq!(player.seek(start_tick).unwrap(), start_tick);
            let mut ev = Vec::new();
            let ran = player.step_playback(end_tick - start_tick, &mut ev);
            assert_eq!(ran, end_tick - start_tick);
            assert_eq!(player.current_tick(), end_tick);
            assert_eq!(player.sim_mut().state_hash(), end_hash);
        }

        // Test jump_to_moment lands at `tick.saturating_sub(120)`.
        let ult_idx = player
            .moments()
            .iter()
            .position(|m| m.kind == MomentKind::UltimateCast)
            .unwrap();
        let expected_jump = player.moments()[ult_idx].tick.saturating_sub(120);
        assert_eq!(player.jump_to_moment(ult_idx), Ok(expected_jump));
        assert_eq!(player.current_tick(), expected_jump);

        // Derived summary should validate cleanly inside §6 caps.
        let summary =
            player.derived_summary("Test Arena".into(), &["Ignis".into(), "Volta".into()]);
        assert_eq!(
            crate::replay_file::validate_replay_summary(&summary, 2),
            Ok(())
        );
    }

    #[test]
    fn keyframe_budget_matches_section_7_table() {
        let ticks_10m = 36_000;
        // S (512×288), Desktop (48 MiB): ~80 keyframes, ~450 tick interval
        let s_desk_kf = KeyframeBudget::Desktop.max_keyframes(512, 288);
        let s_desk_iv = KeyframeBudget::Desktop.initial_interval(512, 288, ticks_10m);
        assert!((75..=85).contains(&s_desk_kf), "s_desk_kf={s_desk_kf}");
        assert!((400..=500).contains(&s_desk_iv), "s_desk_iv={s_desk_iv}");

        // L (1024×576), Desktop (48 MiB): ~20 keyframes, ~1800 tick interval
        let l_desk_kf = KeyframeBudget::Desktop.max_keyframes(1024, 576);
        let l_desk_iv = KeyframeBudget::Desktop.initial_interval(1024, 576, ticks_10m);
        assert!((19..=22).contains(&l_desk_kf), "l_desk_kf={l_desk_kf}");
        assert!((1600..=1900).contains(&l_desk_iv), "l_desk_iv={l_desk_iv}");

        // S (512×288), Phone (16 MiB): ~26 keyframes, ~1400 tick interval
        let s_phone_kf = KeyframeBudget::Phone.max_keyframes(512, 288);
        let s_phone_iv = KeyframeBudget::Phone.initial_interval(512, 288, ticks_10m);
        assert!((25..=29).contains(&s_phone_kf), "s_phone_kf={s_phone_kf}");
        assert!(
            (1250..=1500).contains(&s_phone_iv),
            "s_phone_iv={s_phone_iv}"
        );

        // L (1024×576), Phone (16 MiB): ~6 keyframes, ~6000 tick interval
        let l_phone_kf = KeyframeBudget::Phone.max_keyframes(1024, 576);
        let l_phone_iv = KeyframeBudget::Phone.initial_interval(1024, 576, ticks_10m);
        assert!((6..=8).contains(&l_phone_kf), "l_phone_kf={l_phone_kf}");
        assert!(
            (4500..=6200).contains(&l_phone_iv),
            "l_phone_iv={l_phone_iv}"
        );

        // Short match never drops below MIN_KEYFRAME_INTERVAL_TICKS (300).
        assert_eq!(
            KeyframeBudget::Desktop.initial_interval(512, 288, 1_000),
            MIN_KEYFRAME_INTERVAL_TICKS
        );
    }

    #[test]
    fn reports_hash_mismatch_without_panicking_and_handles_incompatible_version() {
        let tables = Tables::minimal();
        let start = MatchStart {
            seed: 9,
            config: MatchConfig::duel(),
            level: BlobHash::of(b"lvl"),
            seats: vec![
                SeatStart {
                    team: TeamId(0),
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: TombstoneMask::SOLID,
                    skin: None,
                },
                SeatStart {
                    team: TeamId(1),
                    artificers: 1,
                    spellbook: tables.default_spellbook.clone(),
                    tombstone: TombstoneMask::SOLID,
                    skin: None,
                },
            ],
        };
        let log = vec![
            LogEntry::Ctl(Ctl::Forfeit(SeatId(0))),
            LogEntry::Ctl(Ctl::Forfeit(SeatId(1))),
            LogEntry::Ctl(Ctl::Concede(SeatId(1))),
        ];
        // Deliberately store a bogus TurnHash to trigger HashMismatch.
        let bad_hash = TurnHash {
            turn: 0,
            tick: 12,
            hash: 0xBAD0_BAD0_BAD0_BAD0,
            next_seat: Some(SeatId(0)),
        };
        let file = ReplayFile {
            sim_version: SIM_VERSION,
            content_hash: tables.content_hash,
            summary: ReplaySummary {
                map_title: "Old Match".into(),
                total_ticks: 100,
                ..ReplaySummary::default()
            },
            replay: Replay {
                sim_id: sim::sim_id(tables.content_hash),
                start: start.clone(),
                blobs: Vec::new(),
                log,
                turn_hashes: vec![bad_hash],
            },
        };

        let mut player = ReplayPlayer::new(
            file.clone(),
            FakeSim::from_start(&start, FakeRules::default()),
            KeyframeBudget::Desktop,
        );
        let progress = player.index_all();
        assert!(progress.done);
        let mismatch = progress.hash_mismatch.expect("detected hash mismatch");
        assert_eq!(mismatch.expected, bad_hash);
        assert_ne!(mismatch.actual.hash, bad_hash.hash);

        // Incompatible sim_version never calls build_sim and exposes summary + builds (§10).
        let mut old_file = file;
        old_file.sim_version = SIM_VERSION.saturating_sub(1);
        old_file.replay.sim_id = compute_sim_id(old_file.sim_version, old_file.content_hash);
        let mut sim_factory_called = false;
        let opened: OpenedReplay<FakeSim> = open_replay(
            old_file,
            tables.content_hash,
            KeyframeBudget::Desktop,
            |_r| {
                sim_factory_called = true;
                Err("must not be called".into())
            },
        )
        .expect("incompatible returns Ok(Incompatible)");
        assert!(!sim_factory_called);
        let OpenedReplay::Incompatible(view) = opened else {
            panic!("expected Incompatible");
        };
        assert_eq!(view.summary().map_title, "Old Match");
        assert_eq!(view.seats().len(), 2);
        assert!(view.modal_message().contains("earlier version"));
        assert!(view.modal_message().contains("Match Summary"));

        // The same for a tab from before a release that opens a replay from after it.
        let mut new_file = view.file().clone();
        new_file.sim_version = SIM_VERSION + 1;
        new_file.replay.sim_id = compute_sim_id(new_file.sim_version, new_file.content_hash);
        let OpenedReplay::Incompatible(view) = open_replay::<FakeSim>(
            new_file,
            tables.content_hash,
            KeyframeBudget::Desktop,
            |_r| Err("must not be called".into()),
        )
        .expect("shown, not refused") else {
            panic!("expected Incompatible");
        };
        assert!(view.modal_message().contains("newer version"));
    }

    #[test]
    fn playback_speed_ticks_per_frame() {
        assert_eq!(
            (0..8)
                .map(|f| PlaybackSpeed::Quarter.ticks_for_frame(f))
                .sum::<u32>(),
            2
        );
        assert_eq!(
            (0..8)
                .map(|f| PlaybackSpeed::Half.ticks_for_frame(f))
                .sum::<u32>(),
            4
        );
        assert_eq!(PlaybackSpeed::Normal.ticks_for_frame(0), 1);
        assert_eq!(PlaybackSpeed::Double.ticks_for_frame(0), 2);
        assert_eq!(PlaybackSpeed::Quad.ticks_for_frame(0), 4);
    }
}

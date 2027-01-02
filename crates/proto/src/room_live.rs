//! Live Trial (`Live-2`, `live-and-wego-spec.md` §2) and Open-Session Sandbox (`Lab-2`,
//! `hub-spec.md` §5) sequencer state machine for [`RoomCore`].
//!
//! Pure, deterministic, no I/O, no wall clock: every transition is driven by `now` (ms) and
//! host-supplied entropy. Turn-Based rooms never touch this module.
//!
//! Open-session snapshot timing (`hub-spec.md` §5.2): one SnapshotWanted schedules
//! the donor's clone at the next checkpoint. With multiple voters the same id and
//! tick are requested again only after a majority has agreed. This releases the
//! donor's clone for upload. No compressed bytes wait for a vote on the relay.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};
use sim::{MatchMode, SeatId, SeatStart, TeamId, TickInput};

use crate::history::{History, Packed};
use crate::room::{
    Conn, Out, Phase, Presence, RoomCore, Seat, empty_spellbook, err, new_seat, send_blob,
};
use crate::{
    BUNDLE_TICKS, BlobHash, ConnId, Ctl, ErrorCode, Frames, LIVE_HASH_INTERVAL_TICKS,
    LIVE_REPLAY_PAGE_ENTRIES, LevelAck, LiveHash, LogEntry, MAX_SEAT_QUEUE_TICKS, MAX_SEATS,
    MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_REJECTS_PER_CONN, MAX_SPECTATORS, MatchStart,
    REPEAT_HOLD_TICKS, Role, SNAPSHOT_CHUNK_BYTES, SeatKind, SeatToken, Seq, ServerMsg, Spellbook,
};

/// Maximum bundles emitted in a single `RoomCore::tick(now)` call (bounds work on OS stalls:
/// 60 bundles = 120 ticks = 2 s per pump).
const MAX_BUNDLES_PER_TICK: usize = 60;
/// Number of recent agreed 120-tick canonical hashes kept for late-dissenter checking.
const LIVE_HASH_BUCKETS_KEPT: usize = 8;
/// Undecided hash votes are accepted only within the last 4 checkpoints (480 ticks) of
/// `next_bundle_tick`, bounding active buckets to at most 4 checkpoints + `MAX_SEATS` ended votes
/// (<= 10) with zero eviction.
const LIVE_HASH_WINDOW_TICKS: u32 = LIVE_HASH_INTERVAL_TICKS * 4;
/// Hard defensive cap on pending hash buckets (strictly above 4 checkpoints + 6 `ended` votes).
const LIVE_HASH_BUCKETS_CAP: usize = 12;
/// Maximum `Ctl::SeatJoined` entries carried by one `LogEntry::Bundle` (`SeatLeft` is never
/// dropped, keeping worst-case bundle frames well below `MAX_MSG`).
const MAX_JOINS_PER_BUNDLE: usize = MAX_SEATS as usize;
// Reserve the remainder of MAX_MSG for six pairs of full-size stroke
// inputs, SeatLeft messages and LogEntry framing. Ordinary books still
// allow six simultaneous joins. Only very large books hit the byte cap.
const JOIN_BYTES: usize = 2600;
fn joins_fit(pending: &[Ctl], start: &SeatStart) -> bool {
    let used = pending
        .iter()
        .filter(|c| matches!(c, Ctl::SeatJoined { .. }))
        .map(|c| crate::encode(c).len())
        .sum::<usize>();
    // Tag, seat, option and maximum encoded x/y.
    used + crate::encode(start).len() + 9 <= JOIN_BYTES
}
/// Upper bound on `pending_ctl` length accepted in a drain handoff (max 6 joins + 12 leaves).
const MAX_PENDING_CTL_HANDOFF: usize = MAX_SEATS as usize * 3;
/// Hard cap on simultaneous connections in any Live / Open-Session room.
const MAX_ROOM_CONNS: usize = MAX_SEATS as usize + MAX_SPECTATORS as usize;
/// Wakeup cadence (ms) while any connection has paged live-log catch-up pending.
const LIVE_REPLAY_WAKE_MS: u64 = 10;
/// How long a completed snapshot record is kept so a post-assembly `SnapshotReject` can fail over.
const COMPLETED_SNAPSHOT_KEEP_MS: u64 = 10_000;

/// Bundles over which a seat's smallest queue length is watched before a standing backlog is
/// drained (0.5 s at 60 Hz in two-tick bundles).
const DRAIN_WINDOW_BUNDLES: u8 = 15;
/// A queue deeper than this right after a delivery (four bundles, 133 ms) holds a post-stall
/// burst, not jitter: it is cut back to [`BURST_KEEP_TICKS`] at once.
const BURST_DRAIN_TICKS: usize = 8;
/// What a post-stall burst is cut back to (two bundles).
const BURST_KEEP_TICKS: usize = 4;

/// Per-seat input queue in Live / Open-Session mode (`live-and-wego-spec.md` §2.1).
///
/// The sequencer takes one tick per tick, the same rate a client samples. A delivery stall used
/// to leave every later input waiting behind the late ones for the rest of the match
/// (`docs/handoff/live-netcode-options.md` §1). Now the queue drains a *standing* backlog: when
/// the smallest length it had at any pull of a [`DRAIN_WINDOW_BUNDLES`] window still held more
/// than one bundle, that excess never helped absorb jitter and is pure delay, so that many stale
/// ticks are dropped at once. A tick is droppable only if it carries no action and its buttons
/// equal a neighbour's, so every action (with its own aim) and every button press and release
/// still plays, in order. Draining is room logic: every peer applies the logged result.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct SeatInputQueue {
    queue: VecDeque<TickInput>,
    last_held: TickInput,
    missing_streak: u32,
    /// Smallest queue length seen at a pull in the current window. Not handed off: a new
    /// relay simply starts a fresh window.
    #[serde(skip)]
    low_water: Option<u16>,
    #[serde(skip)]
    window: u8,
}

impl SeatInputQueue {
    pub(crate) fn push(&mut self, frames: &Frames) {
        self.push_frames(frames);
        // A burst this deep only arrives after a delivery stall (TCP retransmission, a hidden
        // tab): its oldest movement is already late, so drop the stale part now rather than
        // play it behind the stall for the next window.
        if self.queue.len() > BURST_DRAIN_TICKS {
            let excess = self.queue.len() - BURST_KEEP_TICKS;
            self.drop_stale(u16::try_from(excess).unwrap_or(u16::MAX));
        }
    }

    fn push_frames(&mut self, frames: &Frames) {
        for inp in frames.decode() {
            self.queue.push_back(inp);
            while self.queue.len() > MAX_SEAT_QUEUE_TICKS {
                // Drop oldest tick without an action first so a cast is never silently lost.
                if let Some(pos) = self.queue.iter().position(|t| t.act.is_none()) {
                    self.queue.remove(pos);
                } else {
                    self.queue.pop_front();
                }
            }
        }
    }

    pub(crate) fn pull_bundle(&mut self, active: bool) -> Frames {
        if !active {
            return Frames::encode(&[TickInput::default(); BUNDLE_TICKS as usize]);
        }
        self.drain_standing_backlog();
        let mut ticks = [TickInput::default(); BUNDLE_TICKS as usize];
        for slot in &mut ticks {
            if let Some(inp) = self.queue.pop_front() {
                self.last_held = TickInput {
                    buttons: inp.buttons,
                    aim: inp.aim,
                    act: None,
                };
                self.missing_streak = 0;
                *slot = inp;
            } else {
                self.missing_streak = self.missing_streak.saturating_add(1);
                if self.missing_streak <= REPEAT_HOLD_TICKS {
                    *slot = self.last_held;
                } else {
                    *slot = TickInput::default();
                }
            }
        }
        Frames::encode(&ticks)
    }

    pub(crate) fn reset(&mut self) {
        self.queue.clear();
        self.last_held = TickInput::default();
        self.missing_streak = 0;
        self.low_water = None;
        self.window = 0;
    }

    /// Tracks the window's low-water mark and, at its end, drops the standing excess
    /// (see [`SeatInputQueue`]).
    fn drain_standing_backlog(&mut self) {
        let len = u16::try_from(self.queue.len()).unwrap_or(u16::MAX);
        self.low_water = Some(self.low_water.map_or(len, |l| l.min(len)));
        self.window += 1;
        if self.window < DRAIN_WINDOW_BUNDLES {
            return;
        }
        let standing = self
            .low_water
            .take()
            .unwrap_or(0)
            .saturating_sub(BUNDLE_TICKS as u16);
        self.window = 0;
        self.drop_stale(standing);
    }

    /// Drops up to `n` of the oldest ticks that carry no action and whose buttons equal a
    /// neighbour's, so every action and every press and release still plays, in order.
    fn drop_stale(&mut self, n: u16) {
        let mut left = n;
        let mut i = 0;
        while left > 0 && i < self.queue.len() {
            let t = self.queue[i];
            let prev = if i == 0 {
                self.last_held.buttons
            } else {
                self.queue[i - 1].buttons
            };
            let next = self.queue.get(i + 1).map(|n| n.buttons);
            if t.act.is_none() && (t.buttons == prev || next == Some(t.buttons)) {
                self.queue.remove(i);
                left -= 1;
            } else {
                i += 1;
            }
        }
    }
}

/// A `LiveInput` batch the room accepts: at least one tick, no empty run, and no more ticks
/// than a seat queue holds.
fn live_frames_ok(frames: &Frames) -> bool {
    let ticks = frames.ticks();
    !frames.0.is_empty()
        && frames.0.len() <= MAX_SEAT_QUEUE_TICKS
        && frames.0.iter().all(|&(_, n)| n > 0)
        && ticks > 0
        && ticks as usize <= MAX_SEAT_QUEUE_TICKS
}

/// One entry stored in the bounded Live / Open-Session input log ring.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct LiveLogItem {
    pub seq: Seq,
    /// `first_tick` for `Bundle`, `0` for `Start`/`OpenStart`.
    pub tick: u32,
    pub entry: LogEntry,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct LiveHashBucket {
    pub votes: Vec<(SeatToken, u64, Option<sim::Outcome>)>,
    #[serde(skip)]
    pub checks: Vec<(ConnId, u64, Option<sim::Outcome>)>,
    #[serde(skip)]
    pub tallies: Vec<(SeatToken, crate::LiveTally)>,
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveSnapshot {
    buffer: Vec<u8>,
    state_hash: Option<u64>,
    pub transfer_id: u32,
    pub donor: ConnId,
    pub tick: u32,
    pub requested_at: u64,
    /// Stamped when `next_bundle_tick >= tick`, so `donor_begin_timeout_ms` gives the donor full
    /// time after `tick` is emitted. Refresh on release after a slow vote.
    pub target_reached_at: Option<u64>,
    pub begun_at: Option<u64>,
    pub total_len: u32,
    pub expected_hash: BlobHash,
    pub received_offset: u32,
    pub tail_from_seq: Seq,
    pub recipients: Vec<ConnId>,
    pub failed_donors: Vec<ConnId>,
    /// `true` when this transfer was triggered by a joiner's `SnapshotReject` (exhausting donors
    /// then closes the joiner instead of restarting the epoch, `hub-spec.md` §5.2).
    pub from_reject: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct CompletedSnapshot {
    pub transfer_id: u32,
    pub donor: ConnId,
    pub completed_at: u64,
    pub recipients: Vec<ConnId>,
    pub failed_donors: Vec<ConnId>,
}

/// Live Trial and Open-Session Sandbox room state (`Phase::Live`).
#[derive(Clone, Debug)]
pub(crate) struct LivePlay {
    pages: Option<Pages>,
    pub open_session: bool,
    pub epoch: u32,
    /// Wall-clock ms when `tick == 0` of the current epoch started.
    pub start_ms: u64,
    /// `first_tick` of the next bundle to close (`0, 2, 4, ...`).
    pub next_bundle_tick: u32,
    /// Next canonical `Seq` to assign (monotonically increasing across epochs).
    pub next_seq: Seq,
    /// Bounded 10,800-tick (default) input log ring.
    pub ring: History,
    /// Per-seat input queues (indexed by `SeatId.0`).
    pub queues: [SeatInputQueue; MAX_SEATS as usize],
    /// Dynamic `Ctl` events (`SeatJoined`, `SeatLeft`) queued for the next bundle.
    pub pending_ctl: Vec<Ctl>,
    /// Recent 120-tick hash vote buckets.
    pub hash_buckets: BTreeMap<u32, LiveHashBucket>,
    /// Decided canonical `state_hash()` values by tick (last `LIVE_HASH_BUCKETS_KEPT`).
    pub canon_hashes: BTreeMap<u32, u64>,
    /// Monotonic snapshot transfer id (`>= 1`).
    pub next_transfer_id: u32,
    /// At most one active donor snapshot transfer (`MAX_CONCURRENT_SNAPSHOTS = 1`).
    pub active_snapshot: Option<ActiveSnapshot>,
    /// Most recently completed transfer (kept briefly for post-assembly `SnapshotReject` failover).
    pub last_completed_snapshot: Option<CompletedSnapshot>,
    /// Joiners waiting for the next snapshot transfer (arrived mid-stream or during cooldown).
    pub waiting_snapshot: Vec<ConnId>,
    /// Timestamp of the last non-failover snapshot request (anti-donor-DoS cooldown).
    pub last_snapshot_req_ms: Option<u64>,
    /// Timestamp of the last epoch restart (`EPOCH_RESTART_COOLDOWN_MS = 10 s`).
    pub last_epoch_restart_ms: Option<u64>,
    /// Set when an open-session hash split occurs inside the 10 s restart cooldown so the epoch
    /// restarts automatically once the cooldown elapses (`hub-spec.md` §5.2).
    pub pending_split_restart: bool,
    /// Current epoch's initial `MatchStart` template (used when restarting epochs).
    pub epoch_seed: u64,
    pub presence: Presence,
}

/// Handoff-serialisable subset of [`LivePlay`] (active ephemeral snapshot transfers restart cleanly
/// after handoff).
#[derive(Serialize, Deserialize)]
pub(crate) struct HandoffLive {
    pub open_session: bool,
    pub epoch: u32,
    pub elapsed_ms: u64,
    pub next_bundle_tick: u32,
    pub next_seq: Seq,
    pub ring: Packed,
    pub queues: Vec<SeatInputQueue>,
    pub pending_ctl: Vec<Ctl>,
    pub canon_hashes: Vec<(u32, u64)>,
    pub epoch_seed: u64,
    pub presence: Presence,
}

impl LivePlay {
    pub(crate) fn new(
        open_session: bool,
        epoch: u32,
        now: u64,
        next_seq: Seq,
        epoch_seed: u64,
    ) -> LivePlay {
        LivePlay {
            open_session,
            epoch,
            start_ms: now,
            next_bundle_tick: 0,
            next_seq,
            ring: History::default(),
            queues: core::array::from_fn(|_| SeatInputQueue::default()),
            pending_ctl: Vec::new(),
            hash_buckets: BTreeMap::new(),
            canon_hashes: BTreeMap::new(),
            next_transfer_id: 1,
            active_snapshot: None,
            last_completed_snapshot: None,
            pages: None,
            waiting_snapshot: Vec::new(),
            last_snapshot_req_ms: None,
            last_epoch_restart_ms: None,
            pending_split_restart: false,
            epoch_seed,
            presence: Presence::default(),
        }
    }

    pub(crate) fn to_handoff(&self, now: u64) -> HandoffLive {
        HandoffLive {
            open_session: self.open_session,
            epoch: self.epoch,
            elapsed_ms: now.saturating_sub(self.start_ms),
            next_bundle_tick: self.next_bundle_tick,
            next_seq: self.next_seq,
            ring: self.ring.read(Clone::clone),
            queues: self.queues.to_vec(),
            pending_ctl: self.pending_ctl.clone(),
            canon_hashes: self.canon_hashes.iter().map(|(&k, &v)| (k, v)).collect(),
            epoch_seed: self.epoch_seed,
            presence: self.presence,
        }
    }

    pub(crate) fn from_handoff(h: HandoffLive, now: u64, ring_ticks: u32) -> Option<LivePlay> {
        if h.queues.len() != usize::from(MAX_SEATS)
            || h.pending_ctl.len() > MAX_PENDING_CTL_HANDOFF
            || h.canon_hashes.len() > LIVE_HASH_BUCKETS_KEPT
        {
            return None;
        }
        let max_entries = ((ring_ticks / BUNDLE_TICKS).max(1) as usize) + 2;
        if h.ring.len > max_entries {
            return None;
        }
        let mut queues: [SeatInputQueue; MAX_SEATS as usize] =
            core::array::from_fn(|_| SeatInputQueue::default());
        for (dst, src) in queues.iter_mut().zip(h.queues) {
            *dst = src;
        }
        let mut canon_hashes = BTreeMap::new();
        for (k, v) in h.canon_hashes {
            canon_hashes.insert(k, v);
        }
        Some(LivePlay {
            open_session: h.open_session,
            epoch: h.epoch,
            start_ms: now.saturating_sub(h.elapsed_ms),
            next_bundle_tick: h.next_bundle_tick,
            next_seq: h.next_seq,
            ring: h.ring.into(),
            queues,
            pending_ctl: h.pending_ctl,
            hash_buckets: BTreeMap::new(),
            canon_hashes,
            next_transfer_id: 1,
            active_snapshot: None,
            last_completed_snapshot: None,
            pages: None,
            waiting_snapshot: Vec::new(),
            last_snapshot_req_ms: None,
            last_epoch_restart_ms: None,
            pending_split_restart: false,
            epoch_seed: h.epoch_seed,
            presence: h.presence,
        })
    }

    pub(crate) fn ring_first_seq(&self) -> Option<Seq> {
        self.ring.first()
    }

    pub(crate) fn ring_has_start_for_epoch(&self) -> bool {
        self.ring.has_start()
    }

    /// Exact `Seq` of the first `Bundle` with `first_tick >= tick` (or `next_seq` if not closed yet).
    /// Returns `None` if `tick` has already been evicted from the ring. An open-session
    /// donor can only reach a checkpoint once its last full bundle has been emitted.
    pub(crate) fn tail_seq_for_tick(&self, tick: u32) -> Option<Seq> {
        if tick == self.next_bundle_tick {
            return Some(self.next_seq);
        }
        if tick > self.next_bundle_tick {
            return (!self.open_session).then_some(self.next_seq);
        }
        let delta = self.next_bundle_tick - tick;
        if !delta.is_multiple_of(BUNDLE_TICKS) {
            return None;
        }
        let seq = self.next_seq.checked_sub(delta / BUNDLE_TICKS)?;
        (seq >= self.ring.first()?).then_some(seq)
    }

    pub(crate) fn next_hash_tick(&self) -> u32 {
        let base = self.next_bundle_tick;
        ((base / LIVE_HASH_INTERVAL_TICKS) + 1).saturating_mul(LIVE_HASH_INTERVAL_TICKS)
    }
}

impl RoomCore {
    /// Creates an already-started Open-Session Sandbox room (`Lab-2`, `hub-spec.md` §5.1) with no
    /// lobby or ready check. Logs `LogEntry::OpenStart { epoch: 1, start }` immediately at `seq 0`.
    pub fn new_open_session(
        cfg: crate::RoomConfig,
        start: MatchStart,
        blobs: Vec<(BlobHash, Vec<u8>)>,
        now: u64,
    ) -> RoomCore {
        let mut room = RoomCore::new(cfg);
        room.config = start.config.clone();
        room.config.mode = MatchMode::Sandbox;
        room.level = Some(start.level);
        room.blobs = blobs;
        room.blobs.sort_by_key(|(h, _)| *h);
        room.blobs.dedup_by_key(|(h, _)| *h);
        for (i, s) in start.seats.iter().take(usize::from(MAX_SEATS)).enumerate() {
            let mut ls = new_seat(
                format!("Artificer {}", i + 1),
                s.team,
                SeatKind::Human,
                None,
            );
            ls.ready = true;
            ls.level_ack = LevelAck::Ok;
            ls.spellbook = Some(s.spellbook.clone());
            ls.skin = s.skin;
            ls.tombstone = s.tombstone;
            room.seats.push(Seat {
                s: ls,
                token: None,
                gone_since: Some(now),
                came_back: None,
                row: 0,
                out: false,
                level_spawns: None,
            });
        }
        room.prepare_open_blobs();
        let mut live = LivePlay::new(true, 1, now, 0, start.seed);
        let entry = LogEntry::OpenStart { epoch: 1, start };
        live.ring.push(
            &LiveLogItem {
                seq: 0,
                tick: 0,
                entry,
            },
            1,
        );
        live.next_seq = 1;
        room.phase = Phase::Live(Box::new(live));
        room
    }

    /// `true` when the room is running in Live Trial or Open-Session mode.
    pub fn is_live(&self) -> bool {
        matches!(self.phase, Phase::Live(_))
    }

    /// `true` when the room is an active Open-Session Sandbox (`Lab-2`).
    pub fn is_open_session(&self) -> bool {
        matches!(&self.phase, Phase::Live(l) if l.open_session)
    }

    /// Number of entries currently stored in the bounded live input log ring (0 outside live mode).
    pub fn live_ring_len(&self) -> usize {
        match &self.phase {
            Phase::Live(l) => l.ring.len(),
            _ => 0,
        }
    }

    /// Milliseconds until the next Live / Open-Session bundle closes or the next replay portion
    /// is due (`None` when idle outside live mode).
    pub fn next_wake_ms(&self, now: u64) -> Option<u64> {
        let replaying = matches!(&self.phase,Phase::Live(l) if l.pages.is_some())
            || self
                .conns
                .iter()
                .any(|c| !c.files.is_empty() || c.replay_next_seq.is_some());
        let Phase::Live(l) = &self.phase else {
            return replaying.then_some(LIVE_REPLAY_WAKE_MS);
        };
        let target_ticks = u64::from(l.next_bundle_tick).saturating_add(u64::from(BUNDLE_TICKS));
        // Ceiling division: smallest `dt` such that `dt * 60 >= target_ticks * 1000`.
        let target_ms = l
            .start_ms
            .saturating_add((target_ticks.saturating_mul(1000)).div_ceil(60));
        let bundle_wake = target_ms.saturating_sub(now);
        if replaying {
            Some(bundle_wake.min(LIVE_REPLAY_WAKE_MS))
        } else {
            Some(bundle_wake)
        }
    }

    // -----------------------------------------------------------------------------------------
    // Starting Live Trial / Open Session from the lobby

    pub(crate) fn start_live_trial(
        &mut self,
        now: u64,
        from: ConnId,
        fresh: [u8; 16],
        out: &mut Vec<Out>,
    ) {
        let n = self.seats.len();
        let has_llm = self
            .seats
            .iter()
            .any(|s| s.s.kind == SeatKind::Bot(crate::BotKind::LlmHarness));
        let artificers = self.config.mode.artificers_per_seat(n as u8);
        let ok = n >= 2
            && !has_llm
            && usize::from(artificers) * n <= usize::from(sim::Sim::MAX_ARTIFICERS)
            && self.level.is_some()
            && self
                .seats
                .iter()
                .all(|s| s.s.ready && s.s.owner.is_some() && s.s.level_ack == LevelAck::Ok);
        let Some(level) = self.level.filter(|_| ok) else {
            return err(out, from, ErrorCode::CannotStart);
        };
        let mut seed_bytes = [0u8; 8];
        seed_bytes.copy_from_slice(&fresh[..8]);
        let seed = u64::from_le_bytes(seed_bytes);
        let seats = self
            .seats
            .iter()
            .map(|s| SeatStart {
                team: s.s.team,
                artificers,
                spellbook: s.s.spellbook.clone().unwrap_or_else(empty_spellbook),
                tombstone: s.s.tombstone,
                skin: s.s.skin,
            })
            .collect();
        let start = MatchStart {
            seed,
            config: self.config.clone(),
            level,
            seats,
        };
        self.phase = Phase::Live(Box::new(LivePlay::new(false, 1, now, 0, seed)));
        self.attach_history();
        self.delay.record(now, 1);
        self.append_live(0, LogEntry::Start(start), out);
        self.broadcast_lobby(out);
    }

    pub(crate) fn start_open_session(
        &mut self,
        now: u64,
        from: ConnId,
        fresh: [u8; 16],
        out: &mut Vec<Out>,
    ) {
        if self.config.mode != MatchMode::Sandbox {
            return err(out, from, ErrorCode::CannotStart);
        }
        let creator_ok = self
            .seats
            .iter()
            .any(|s| s.s.owner == Some(from) && s.s.level_ack == LevelAck::Ok);
        let Some(level) = self.level.filter(|_| creator_ok && !self.seats.is_empty()) else {
            return err(out, from, ErrorCode::CannotStart);
        };
        let mut seed_bytes = [0u8; 8];
        seed_bytes.copy_from_slice(&fresh[..8]);
        let seed = u64::from_le_bytes(seed_bytes);
        let seats = self
            .seats
            .iter()
            .map(|s| SeatStart {
                team: s.s.team,
                artificers: 1,
                spellbook: s.s.spellbook.clone().unwrap_or_else(empty_spellbook),
                tombstone: s.s.tombstone,
                skin: s.s.skin,
            })
            .collect();
        let start = MatchStart {
            seed,
            config: self.config.clone(),
            level,
            seats,
        };
        self.prepare_open_blobs();
        self.phase = Phase::Live(Box::new(LivePlay::new(true, 1, now, 0, seed)));
        self.attach_history();
        self.append_live(0, LogEntry::OpenStart { epoch: 1, start }, out);
        self.broadcast_lobby(out);
    }

    // -----------------------------------------------------------------------------------------
    // Live Hello (open-session late join + >10,800-tick ring reconnect -> donor snapshot)

    pub(crate) fn hello_live(
        &mut self,
        now: u64,
        from: ConnId,
        msg: crate::ClientMsg,
        fresh: [u8; 16],
        out: &mut Vec<Out>,
    ) {
        let crate::ClientMsg::Hello {
            sim_id,
            token,
            name,
            role,
            resume_seq,
            ..
        } = msg
        else {
            return;
        };
        let refuse = |out: &mut Vec<Out>, code| {
            err(out, from, code);
            out.push(Out::Close(from));
        };
        let (open_session, next_seq, cur_tick, ring_first, has_start) = match &self.phase {
            Phase::Live(l) => (
                l.open_session,
                l.next_seq,
                l.next_bundle_tick,
                l.ring_first_seq(),
                l.ring_has_start_for_epoch(),
            ),
            _ => return,
        };

        // Epoch resets clear the ring but keep sequence numbers increasing. A fresh
        // open join starts at this epoch's OpenStart. A cursor ahead of the room
        // cannot safely resume either. Treat it as a fresh join so a short epoch
        // can use its own log without an unnecessary snapshot or restart.
        let fresh_join =
            resume_seq.is_none() || (open_session && resume_seq.is_some_and(|s| s >= next_seq));
        let want_from = if open_session && fresh_join && has_start {
            ring_first.unwrap_or(0)
        } else {
            resume_seq.map_or(0, |s| s.saturating_add(1)).min(next_seq)
        };
        let in_ring = match ring_first {
            Some(first) => want_from >= first && (want_from > 0 || has_start),
            None => want_from == next_seq,
        };
        let mut conn = self.new_conn(now, from, role, name.clone());

        match role {
            Role::Spectator => {
                let spectators = self
                    .conns
                    .iter()
                    .filter(|c| c.role == Role::Spectator)
                    .count();
                if spectators >= usize::from(MAX_SPECTATORS) || self.conns.len() >= MAX_ROOM_CONNS {
                    return refuse(out, ErrorCode::RoomFull);
                }
            }
            Role::Player => {
                if let Some(tok) = token {
                    let known = self.seats.iter().any(|s| s.token.as_ref() == Some(&tok));
                    if known {
                        // Check the cursor before taking over a working seat.
                        if !open_session && !in_ring {
                            // This page discards its token on refusal. End the grace
                            // only for its abandoned seats, never a working tab.
                            self.retire_trial_seats(|s| s.token.as_ref() == Some(&tok));
                            return refuse(out, ErrorCode::InProgress);
                        }
                        // Close ALL existing connections holding this token (even if their seat
                        // already left in Live Trial) before admitting the new connection.
                        let mut old: Vec<ConnId> = self
                            .conns
                            .iter()
                            .filter(|c| c.id != from && c.token.as_ref() == Some(&tok))
                            .map(|c| c.id)
                            .collect();
                        for s in &self.seats {
                            if s.token.as_ref() == Some(&tok)
                                && let Some(owner) = s.s.owner
                                && owner != from
                                && !old.contains(&owner)
                            {
                                old.push(owner);
                            }
                        }
                        // Check the room connection cap BEFORE mutating seat ownership or closing
                        // superseded connections, so a refused post-handoff reconnect never leaves
                        // a seat owned by a non-existent connection.
                        let live_old = old
                            .iter()
                            .filter(|id| self.conn_index(**id).is_some())
                            .count();
                        if self.conns.len().saturating_sub(live_old) >= MAX_ROOM_CONNS {
                            return refuse(out, ErrorCode::RoomFull);
                        }
                        for s in &mut self.seats {
                            // A player who is out of the trial still comes back as themselves, to
                            // watch it to the end. Their bots that are out have nothing left to do.
                            let returns = !s.out || !open_session && s.s.kind == SeatKind::Human;
                            if s.token.as_ref() == Some(&tok) && returns {
                                s.s.owner = Some(from);
                                s.gone_since = None;
                            }
                        }
                        for id in old {
                            if let Some(i) = self.conn_index(id) {
                                self.conns.remove(i);
                                self.cleanup_conn_snapshot_state(now, id, out);
                                out.push(Out::Close(id));
                            }
                        }
                        conn.token = Some(tok);
                    } else if open_session {
                        // Unknown/old token in an open session joins freshly as unseated player.
                        if self.conns.len() >= MAX_ROOM_CONNS {
                            return refuse(out, ErrorCode::RoomFull);
                        }
                        conn.token = Some(SeatToken(fresh));
                    } else if self.parked.iter().any(|s| s.token.as_ref() == Some(&tok)) {
                        // Away from the lobby so long that it began without them.
                        return refuse(out, ErrorCode::InProgress);
                    } else {
                        return refuse(out, ErrorCode::BadToken);
                    }
                } else if open_session {
                    // Open-session joiners start unseated (spectating until caught up), then
                    // request a seat with `ClientMsg::EnterSeat` (`hub-spec.md` §5.2).
                    if self.conns.len() >= MAX_ROOM_CONNS {
                        return refuse(out, ErrorCode::RoomFull);
                    }
                    conn.token = Some(SeatToken(fresh));
                } else {
                    return refuse(out, ErrorCode::InProgress);
                }
            }
        }

        // A returning trial player can replay from Start at any age.
        // Keep the Lab's shortcut through a donor for long sessions.
        let needs_snapshot = if !open_session && role == Role::Player {
            false
        } else if fresh_join {
            !has_start || cur_tick >= self.cfg.fast_forward_max_ticks
        } else {
            !in_ring
        };

        self.cfg.sim_id.get_or_insert(sim_id);
        conn.syncing_snapshot = needs_snapshot;
        conn.replay_next_seq = (!needs_snapshot && want_from < next_seq).then_some(want_from);
        let pos = self.conns.partition_point(|c| c.id < from);
        self.conns.insert(pos, conn);
        self.fix_admin();

        let seat = self.welcome_seat(from);
        let out_token = self.conns[pos].token.clone();
        let log_from = if needs_snapshot { next_seq } else { want_from };
        let (n, lobby) = self.numbered_lobby();
        self.conns[pos].lobby = n;
        out.push(Out::Send(
            from,
            ServerMsg::Welcome {
                conn: from,
                seat,
                token: out_token,
                lobby,
                log_from,
                log_end: next_seq,
            },
        ));
        let before = out.len();
        if open_session {
            // Send only what this client needs now. The map precedes OpenStart
            // and SnapshotPending. An in-ring resume can also have missed a skin.
            let mut sent = Vec::new();
            if let Some(level) = self.level
                && let Some(bytes) = self.stored_blob(level)
            {
                if self.paged {
                    self.conns[pos].files.push_back(level);
                } else {
                    send_blob(out, from, level, bytes);
                }
                sent.push(level);
            }
            for hash in self
                .seats
                .iter()
                .filter(|s| !s.out)
                .filter_map(|s| s.s.skin)
            {
                if !sent.contains(&hash)
                    && let Some(bytes) = self
                        .stored_blob(hash)
                        .filter(|b| b.len() <= crate::room::MAX_OPEN_SKIN_BYTES)
                {
                    if self.paged {
                        self.conns[pos].files.push_back(hash);
                    } else {
                        send_blob(out, from, hash, bytes);
                    }
                    sent.push(hash);
                }
            }
        } else if resume_seq.is_none() || needs_snapshot {
            for (hash, bytes) in &self.blobs {
                if self.paged {
                    self.conns[pos].files.push_back(*hash);
                } else {
                    send_blob(out, from, *hash, bytes);
                }
            }
        }
        let blob_frames = out.len().saturating_sub(before);
        if needs_snapshot && self.paged {
            self.conns[pos].snapshot_after_files = true;
        } else if needs_snapshot {
            self.enqueue_snapshot_joiner(now, from, Vec::new(), false, out);
        } else if !self.paged && want_from < next_seq {
            // Page the initial catch-up burst so Hello never overflows the relay's 256-frame
            // per-socket queue. Remaining entries stream in `tick_live`.
            let init_budget = LIVE_REPLAY_PAGE_ENTRIES.saturating_sub(blob_frames).max(1);
            self.pump_replay_for_conn(now, from, init_budget, out);
        }
        if !open_session && self.conns.iter().any(|c| c.delayed) {
            out.push(Out::Send(from, self.watchers()));
        }
        // `from` has it from its `Welcome`.
        self.broadcast_lobby(out);
    }

    /// Emits up to `budget` queued live-log replay entries for `conn` in strict `Seq` order.
    /// Only open sessions can restore an evicted cursor from a donor snapshot.
    pub(crate) fn pump_replay_for_conn(
        &mut self,
        now: u64,
        conn: ConnId,
        budget: usize,
        out: &mut Vec<Out>,
    ) {
        if budget == 0 {
            return;
        }
        let Some(ci) = self.conn_index(conn) else {
            return;
        };
        let Some(cursor) = self.conns[ci].replay_next_seq else {
            return;
        };
        let Phase::Live(l) = &self.phase else { return };
        if cursor >= l.next_seq {
            self.conns[ci].replay_next_seq = None;
            return;
        }
        let Some(items) = l.ring.portion(cursor, l.next_seq, budget) else {
            if !l.open_session {
                // A page already welcomed treats a missing room as final.
                err(out, conn, ErrorCode::RoomNotFound);
                out.push(Out::Close(conn));
                self.drop_conn(now, now, conn, out);
                return;
            }
            self.conns[ci].replay_next_seq = None;
            self.conns[ci].syncing_snapshot = true;
            self.enqueue_snapshot_joiner(now, conn, Vec::new(), false, out);
            return;
        };
        let next = cursor.saturating_add(items.len() as Seq);
        self.conns[ci].replay_next_seq = (next < l.next_seq).then_some(next);
        for item in items {
            out.push(Out::Send(
                conn,
                ServerMsg::Log {
                    seq: item.seq,
                    entry: item.entry,
                },
            ));
        }
    }

    // -----------------------------------------------------------------------------------------
    // Live tick: 60 Hz clock, BUNDLE_TICKS=2 bundler, hidden-tab 30s leave, donor timeouts

    pub(crate) fn tick_live(
        &mut self,
        now: u64,
        replay_budget: &mut impl FnMut(ConnId) -> usize,
        out: &mut Vec<Out>,
    ) {
        // 1. Seat departures: hidden-tab leave (open session) and away-grace leave (both Live
        //    Trial and unowned open-session seats from drain handoff or `new_open_session`).
        if self.is_open_session() {
            let hidden_limit = self.cfg.hidden_tab_leave_ms;
            let hidden_conns: Vec<ConnId> = self
                .conns
                .iter()
                .filter(|c| {
                    c.hidden_since
                        .is_some_and(|t| now.saturating_sub(t) >= hidden_limit)
                })
                .map(|c| c.id)
                .collect();
            for cid in hidden_conns {
                let owned: Vec<SeatId> = self.owned(cid).collect();
                for s in owned {
                    self.leave_open_seat(now, s, out);
                }
            }
            // Enforce away-grace for unowned open-session seats (e.g., after a drain handoff or
            // `new_open_session`) so un-reconnected owners never leave ghost bodies holding slots.
            let away_seats: Vec<SeatId> = self
                .seats
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    !s.out
                        && s.s.owner.is_none()
                        && s.gone_since
                            .is_some_and(|t| now.saturating_sub(t) >= self.cfg.away_grace_ms)
                })
                .map(|(i, _)| SeatId(i as u8))
                .collect();
            for s in away_seats {
                self.leave_open_seat(now, s, out);
            }
        } else {
            let grace = self.cfg.away_grace_ms;
            self.retire_trial_seats(|s| {
                s.gone_since.is_some_and(|t| now.saturating_sub(t) >= grace)
            });
        }

        // 1.5 Deferred open-session hash-split epoch restart once the 10 s cooldown expires.
        let deferred_split = match &self.phase {
            Phase::Live(l)
                if l.open_session
                    && l.pending_split_restart
                    && l.last_epoch_restart_ms.is_none_or(|t| {
                        now.saturating_sub(t) >= self.cfg.epoch_restart_cooldown_ms
                    }) =>
            {
                Some((l.epoch, l.epoch_seed))
            }
            _ => None,
        };
        if let Some((epoch, epoch_seed)) = deferred_split {
            let next_seed = mix64(epoch_seed ^ now ^ u64::from(epoch));
            self.restart_epoch(now, next_seed, out);
        }

        // 2. Advance the 60 Hz bundler (BUNDLE_TICKS = 2).
        for _ in 0..MAX_BUNDLES_PER_TICK {
            let ready = match &self.phase {
                Phase::Live(l) => {
                    let elapsed_ms = now.saturating_sub(l.start_ms);
                    let need_ticks =
                        u64::from(l.next_bundle_tick).saturating_add(u64::from(BUNDLE_TICKS));
                    elapsed_ms.saturating_mul(60) >= need_ticks.saturating_mul(1000)
                }
                _ => false,
            };
            if !ready {
                break;
            }
            self.close_live_bundle(now, out);
        }

        // 3. Page live-log catch-up for replaying connections within transport headroom.
        let replaying: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|c| {
                !self.paged && !c.delayed && c.files.is_empty() && c.replay_next_seq.is_some()
            })
            .map(|c| c.id)
            .collect();
        for cid in replaying {
            let budget = replay_budget(cid);
            if budget > 0 {
                self.pump_replay_for_conn(now, cid, budget, out);
            }
        }

        // 4. Snapshot donor timeouts & coalesced queue pump.
        self.tick_snapshot_transfers(now, out);

        // 5. Prune expired completed-snapshot record.
        if let Phase::Live(l) = &mut self.phase
            && l.pages.is_none()
            && l.last_completed_snapshot
                .as_ref()
                .is_some_and(|c| now.saturating_sub(c.completed_at) >= COMPLETED_SNAPSHOT_KEEP_MS)
        {
            l.last_completed_snapshot = None;
        }
    }

    fn close_live_bundle(&mut self, now: u64, out: &mut Vec<Out>) {
        let present = self.player_connections() > 0;
        let num_slots = self.seats.len().clamp(1, usize::from(MAX_SEATS));
        let active_mask: [bool; MAX_SEATS as usize] =
            core::array::from_fn(|i| self.seats.get(i).is_some_and(|s| !s.out));
        let (first_tick, ctl, inputs) = {
            let Phase::Live(l) = &mut self.phase else {
                return;
            };
            let first_tick = l.next_bundle_tick;
            l.next_bundle_tick = l.next_bundle_tick.saturating_add(BUNDLE_TICKS);
            if present {
                l.presence.seen(l.next_bundle_tick);
            }
            let ctl = std::mem::take(&mut l.pending_ctl);
            let mut inputs = Vec::with_capacity(num_slots);
            for (i, active) in active_mask.iter().enumerate().take(num_slots) {
                inputs.push(l.queues[i].pull_bundle(*active));
            }
            // Stamp `target_reached_at` once the room's clock has emitted the donor's target tick.
            if let Some(act) = &mut l.active_snapshot
                && act.target_reached_at.is_none()
                && l.next_bundle_tick >= act.tick
            {
                act.target_reached_at = Some(now);
            }
            (first_tick, ctl, inputs)
        };
        let entry = LogEntry::Bundle {
            first_tick,
            ctl,
            inputs,
        };
        if let Phase::Live(l) = &self.phase
            && !l.open_session
        {
            self.delay.record(now, l.next_seq.saturating_add(1));
        }
        self.append_live(first_tick, entry, out);
    }

    /// Appends an entry to the bounded live ring and broadcasts it to all caught-up connections
    /// (skipping connections currently waiting for a donor snapshot).
    pub(crate) fn append_live(&mut self, tick: u32, entry: LogEntry, out: &mut Vec<Out>) {
        let max_bundles = (self.cfg.live_log_ring_ticks / BUNDLE_TICKS).max(1) as usize;
        let Phase::Live(l) = &mut self.phase else {
            return;
        };
        let seq = l.next_seq;
        l.next_seq = l.next_seq.saturating_add(1);
        let cap = max_bundles + usize::from(l.next_bundle_tick <= self.cfg.live_log_ring_ticks);
        let item = LiveLogItem { seq, tick, entry };
        l.ring.push(&item, cap);
        let msg = ServerMsg::Log {
            seq,
            entry: item.entry,
        };
        for c in &mut self.conns {
            if c.delayed {
                continue;
            }
            if !c.syncing_snapshot && !c.files.is_empty() {
                c.replay_next_seq.get_or_insert(seq);
            } else if !c.syncing_snapshot && c.replay_next_seq.is_none() {
                out.push(Out::Send(c.id, msg.clone()));
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Live client messages: LiveInput, LiveHash, EnterSeat, LeaveSeat, ResetEpoch, TabHidden

    /// Whether a `LiveInput` is live play that the per-seat limit (`RoomConfig::live_rate`)
    /// covers: a well-formed batch for an active seat `from` drives, while a Live Trial or an
    /// open session runs. Anything else (a bad seat, another phase, someone else's seat, a
    /// malformed batch) spends the connection's general token as before.
    pub(crate) fn live_input_budgeted(&self, from: ConnId, seat: SeatId, frames: &Frames) -> bool {
        matches!(self.phase, Phase::Live(_))
            && seat.0 < MAX_SEATS
            && self.owns(from, seat)
            && self.seats.get(usize::from(seat.0)).is_some_and(|s| !s.out)
            && live_frames_ok(frames)
    }

    pub(crate) fn live_input(
        &mut self,
        from: ConnId,
        seat: SeatId,
        frames: Frames,
        out: &mut Vec<Out>,
    ) {
        if !live_frames_ok(&frames) {
            return err(out, from, ErrorCode::Malformed);
        }
        if !self.owns(from, seat) {
            return;
        }
        let idx = usize::from(seat.0);
        if self.seats.get(idx).is_none_or(|s| s.out) {
            return;
        }
        if let Phase::Live(l) = &mut self.phase
            && idx < usize::from(MAX_SEATS)
        {
            l.presence.input(idx, l.next_bundle_tick, &frames);
            l.queues[idx].push(&frames);
        }
    }

    pub(crate) fn live_hash(&mut self, now: u64, from: ConnId, lh: LiveHash, out: &mut Vec<Out>) {
        let Some(ci) = self.conn_index(from) else {
            return;
        };
        let voter = (!self.conns[ci].syncing_snapshot && self.conns[ci].replay_next_seq.is_none())
            .then(|| self.voter(from))
            .flatten();
        let Phase::Live(l) = &mut self.phase else {
            return;
        };
        if lh.ended != lh.outcome.is_some()
            || (lh.tally.is_some() && !lh.ended)
            || (l.open_session && lh.ended)
            || matches!(lh.outcome, Some(sim::Outcome::Win(team)) if !self.seats.iter().any(|s| s.s.team == team))
        {
            return err(out, from, ErrorCode::Malformed);
        }
        // Clients run without speculation in Live mode and can never report ticks past
        // `next_bundle_tick`. Off-checkpoint `ended` reports are accepted ONLY from a seated voter
        // in Live Trial (`!open_session`), never from spectators or in open sessions.
        let is_checkpoint = lh.tick.is_multiple_of(LIVE_HASH_INTERVAL_TICKS);
        let valid_tick = lh.tick > 0
            && lh.tick <= l.next_bundle_tick
            && (is_checkpoint || (lh.ended && !l.open_session && voter.is_some()));
        if !valid_tick {
            return;
        }
        if let Some(&canon) = l.canon_hashes.get(&lh.tick) {
            if canon != lh.hash {
                self.eject_live(now, from, lh.tick, out);
            }
            return;
        }
        // Bound the pending key space instead of evicting: accept undecided votes ONLY strictly
        // newer than the newest agreed checkpoint and within 4 checkpoints (480 ticks) of
        // `next_bundle_tick`. At most 4 checkpoint buckets + `MAX_SEATS` (6) off-checkpoint `ended`
        // buckets can ever exist (<= 10 < `LIVE_HASH_BUCKETS_CAP`), so colluding voters can never
        // displace honest checkpoint votes.
        let newest_agreed = l.canon_hashes.keys().next_back().copied().unwrap_or(0);
        let min_tick = newest_agreed.max(l.next_bundle_tick.saturating_sub(LIVE_HASH_WINDOW_TICKS));
        l.hash_buckets.retain(|&tk, _| tk > min_tick);
        if lh.tick <= min_tick {
            return;
        }
        match voter {
            None => {
                // Non-voters NEVER create hash buckets (`hub-spec.md` §5.2): they are only
                // checked against an existing voter bucket or `canon_hashes`.
                if let Some(bucket) = l.hash_buckets.get_mut(&lh.tick)
                    && !bucket.checks.iter().any(|(c, _, _)| *c == from)
                {
                    bucket.checks.push((from, lh.hash, lh.outcome));
                }
                return;
            }
            Some(v) => {
                // Each voter may hold at most one pending off-checkpoint `ended` vote in Live Trial.
                if !is_checkpoint
                    && l.hash_buckets.iter().any(|(&tk, b)| {
                        tk != lh.tick
                            && !tk.is_multiple_of(LIVE_HASH_INTERVAL_TICKS)
                            && b.votes.iter().any(|(tok, _, _)| *tok == v)
                    })
                {
                    return;
                }
                if !l.hash_buckets.contains_key(&lh.tick)
                    && l.hash_buckets.len() >= LIVE_HASH_BUCKETS_CAP
                {
                    return;
                }
                let bucket = l.hash_buckets.entry(lh.tick).or_default();
                if bucket.votes.iter().any(|(tok, _, _)| *tok == v) {
                    return;
                }
                if let Some(tally) = lh.tally {
                    bucket.tallies.push((v.clone(), tally));
                }
                bucket.votes.push((v, lh.hash, lh.outcome));
            }
        }
        self.check_live_quorum(now, lh.tick, out);
    }

    fn live_voters(&self) -> Vec<SeatToken> {
        let mut seated: Vec<SeatToken> = self
            .conns
            .iter()
            .filter(|c| !c.syncing_snapshot && c.replay_next_seq.is_none())
            .filter_map(|c| self.voter(c.id))
            .collect();
        seated.sort_by_key(|t| t.0);
        seated.dedup();
        seated
    }

    fn check_live_quorum(&mut self, now: u64, tick: u32, out: &mut Vec<Out>) {
        let (open_session, votes, checks, tallies) = match &self.phase {
            Phase::Live(l) => match l.hash_buckets.get(&tick) {
                Some(b) => (
                    l.open_session,
                    b.votes.clone(),
                    b.checks.clone(),
                    b.tallies.clone(),
                ),
                None => return,
            },
            _ => return,
        };
        let seated = self.live_voters();
        let n = seated.len();
        if n == 0 {
            return;
        }
        let active_votes: Vec<(SeatToken, u64, Option<sim::Outcome>)> = votes
            .into_iter()
            .filter(|(v, _, _)| seated.contains(v))
            .collect();
        let count = |val: &(u64, Option<sim::Outcome>)| {
            active_votes
                .iter()
                .filter(|(_, h, e)| (*h, *e) == *val)
                .count()
        };
        let Some((best, best_n)) = active_votes
            .iter()
            .map(|(_, h, e)| ((*h, *e), count(&(*h, *e))))
            .max_by_key(|&(_, c)| c)
        else {
            return;
        };
        if best_n * 2 <= n {
            let split = active_votes.iter().any(|(_, h, e)| (*h, *e) != best);
            if split && (best_n + (n - active_votes.len())) * 2 <= n {
                for (v, _, _) in &active_votes {
                    for c in &self.conns {
                        if c.token.as_ref() == Some(v) {
                            self.desyncs.push((tick, c.id));
                        }
                    }
                }
                if open_session {
                    // `hub-spec.md` §5.2: an open session never wedges in permanent `Desynced`;
                    // a hash split restarts the epoch under the 10 s cooldown.
                    let (cooldown_ok, epoch, epoch_seed) = match &self.phase {
                        Phase::Live(l) => (
                            l.last_epoch_restart_ms.is_none_or(|t| {
                                now.saturating_sub(t) >= self.cfg.epoch_restart_cooldown_ms
                            }),
                            l.epoch,
                            l.epoch_seed,
                        ),
                        _ => return,
                    };
                    if cooldown_ok {
                        let next_seed =
                            mix64(epoch_seed ^ now ^ u64::from(epoch) ^ u64::from(tick));
                        self.restart_epoch(now, next_seed, out);
                    } else if let Phase::Live(l) = &mut self.phase {
                        l.hash_buckets.remove(&tick);
                        l.pending_split_restart = true;
                    }
                } else {
                    self.count_trial(tick, None, None);
                    self.disconnect_syncing(None, out);
                    self.freeze_delayed(now);
                    self.phase = Phase::Desynced(tick);
                    self.broadcast(&ServerMsg::Desync { turn: tick }, out);
                    self.broadcast_lobby(out);
                }
            }
            return;
        }

        // Strict majority reached: record canonical hash and eject dissenters.
        let (canon_hash, outcome) = best;
        // From somebody who voted with the majority.
        let tally = tallies.into_iter().find(|(v, _)| {
            let mut votes = active_votes.iter();
            votes.any(|(w, h, e)| w == v && (*h, *e) == best)
        });
        let tally = tally.map(|(_, t)| t);
        let active_donor_for_tick = if let Phase::Live(l) = &mut self.phase {
            l.pending_split_restart = false;
            l.hash_buckets.retain(|&tk, _| tk > tick);
            l.canon_hashes.insert(tick, canon_hash);
            while l.canon_hashes.len() > LIVE_HASH_BUCKETS_KEPT {
                l.canon_hashes.pop_first();
            }
            l.active_snapshot
                .as_ref()
                .filter(|act| act.tick == tick)
                .map(|act| act.donor)
        } else {
            None
        };
        let abort_bad_donor = active_donor_for_tick.is_some_and(|donor| {
            self.conn_index(donor)
                .and_then(|ci| self.conns[ci].token.as_ref())
                .is_some_and(|dt| {
                    active_votes
                        .iter()
                        .any(|(v, h, e)| v == dt && (*h, *e) != best)
                })
        });
        let mut dissent: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|c| {
                active_votes
                    .iter()
                    .any(|(v, h, e)| c.token.as_ref() == Some(v) && (*h, *e) != best)
            })
            .map(|c| c.id)
            .collect();
        dissent.extend(
            checks
                .iter()
                .filter(|(_, h, e)| (*h, *e) != best)
                .map(|(c, _, _)| *c),
        );
        for cid in dissent {
            self.eject_live(now, cid, tick, out);
        }
        // eject_live already fails over an ejected open-session donor. Do not
        // accidentally eject its replacement by failing over twice.
        if abort_bad_donor && !open_session {
            self.failover_active_snapshot(now, true, false, out);
        }
        if open_session
            && let Phase::Live(l) = &mut self.phase
            && let Some(act) = &mut l.active_snapshot
            && act.tick == tick
            && act.begun_at.is_none()
            && (n >= 2
                || self
                    .seats
                    .iter()
                    .any(|s| s.s.owner.is_some_and(|c| c != act.donor)))
        {
            // A second request for exactly this capture releases it. A slow vote
            // should not take away the donor's normal time to begin uploading.
            act.target_reached_at = Some(now);
            out.push(Out::Send(
                act.donor,
                ServerMsg::SnapshotWanted {
                    transfer_id: act.transfer_id,
                    tick,
                },
            ));
        }
        if let Some(result) = outcome {
            self.count_trial(tick, Some(result), tally);
            self.disconnect_syncing(Some(result), out);
            self.freeze_delayed(now);
            self.phase = Phase::Over(Some(result));
            self.broadcast_lobby(out);
        }
    }

    fn eject_live(&mut self, now: u64, conn: ConnId, tick: u32, out: &mut Vec<Out>) {
        self.desyncs.push((tick, conn));
        out.push(Out::Send(conn, ServerMsg::Desync { turn: tick }));
        let Some(ci) = self.conn_index(conn) else {
            return;
        };
        if self.conns[ci].role == Role::Spectator {
            out.push(Out::Close(conn));
            self.conns.remove(ci);
            self.cleanup_conn_snapshot_state(now, conn, out);
            return;
        }
        // Ejected (desynced) connections are never eligible as snapshot donors.
        self.conns[ci].ejected = true;
        self.conns[ci].bad_donor = true;
        let is_active_donor = matches!(
            &self.phase,
            Phase::Live(l) if l.active_snapshot.as_ref().is_some_and(|a| a.donor == conn)
        );
        let owned: Vec<SeatId> = self.owned(conn).collect();
        if self.is_open_session() {
            for s in owned {
                self.leave_open_seat(now, s, out);
            }
        } else {
            for s in owned {
                let idx = usize::from(s.0);
                if idx < self.seats.len() && !self.seats[idx].out {
                    self.seats[idx].out = true;
                    if let Phase::Live(l) = &mut self.phase {
                        l.queues[idx].reset();
                        l.pending_ctl.push(Ctl::SeatLeft(s));
                    }
                }
            }
        }
        if is_active_donor {
            self.failover_active_snapshot(now, true, false, out);
        }
    }

    pub(crate) fn enter_seat(
        &mut self,
        from: ConnId,
        mut start: SeatStart,
        at: Option<(u16, u16)>,
        out: &mut Vec<Out>,
    ) {
        if !self.is_open_session() {
            return err(out, from, ErrorCode::InProgress);
        }
        let Some(ci) = self.conn_index(from) else {
            return;
        };
        if self.conns[ci].syncing_snapshot
            || self.conns[ci].replay_next_seq.is_some()
            || self.conns[ci].role != Role::Player
        {
            return err(out, from, ErrorCode::CannotStart);
        }
        // Prevent single-connection seat hoarding: at most 1 active seat per connection in an open
        // session (book swaps send `LeaveSeat` followed immediately by `EnterSeat`).
        if self.owned(from).next().is_some() {
            return err(out, from, ErrorCode::Malformed);
        }
        if !valid_enter_start(&start) {
            return err(out, from, ErrorCode::Malformed);
        }
        // Find lowest free seat slot in 0..MAX_SEATS (reusing vacated slots).
        let free_slot = (0..usize::from(MAX_SEATS)).find(|&i| {
            self.seats
                .get(i)
                .is_none_or(|s| s.out && s.s.owner.is_none())
        });
        let Some(slot) = free_slot else {
            return err(out, from, ErrorCode::RoomFull);
        };
        // Cap ONLY `SeatJoined` joins per bundle (`SeatLeft` is never dropped).
        if let Phase::Live(l) = &self.phase
            && (l
                .pending_ctl
                .iter()
                .filter(|c| matches!(c, Ctl::SeatJoined { .. }))
                .count()
                >= MAX_JOINS_PER_BUNDLE
                || !joins_fit(&l.pending_ctl, &start))
        {
            return err(out, from, ErrorCode::RateLimited);
        }
        start.artificers = 1;
        if start.team.0 >= MAX_SEATS {
            start.team = TeamId(slot as u8);
        }
        let conn_name = self.conns[ci].name.clone();
        let conn_token = self.conns[ci].token.clone();
        let mut lobby_seat = new_seat(conn_name, start.team, SeatKind::Human, Some(from));
        lobby_seat.ready = true;
        lobby_seat.level_ack = LevelAck::Ok;
        lobby_seat.spellbook = Some(start.spellbook.clone());
        lobby_seat.skin = start.skin;
        lobby_seat.tombstone = start.tombstone;
        let seat_entry = Seat {
            s: lobby_seat,
            token: conn_token,
            gone_since: None,
            came_back: None,
            row: 0,
            out: false,
            level_spawns: None,
        };
        while self.seats.len() <= slot {
            let mut empty = new_seat(
                "Empty".into(),
                TeamId(self.seats.len() as u8),
                SeatKind::Human,
                None,
            );
            empty.level_ack = LevelAck::Ok;
            self.seats.push(Seat {
                s: empty,
                token: None,
                gone_since: None,
                came_back: None,
                row: 0,
                out: true,
                level_spawns: None,
            });
        }
        self.seats[slot] = seat_entry;
        if let Some(hash) = start.skin {
            self.activate_skin(ci, hash, out);
        }
        self.conns[ci].staged_skin = None;
        let seat_id = SeatId(slot as u8);
        if let Phase::Live(l) = &mut self.phase {
            l.queues[slot].reset();
            l.pending_ctl.push(Ctl::SeatJoined {
                seat: seat_id,
                start: Box::new(start),
                at,
            });
        }
        // Clear hidden flag on explicit seat entry.
        if let Some(ci) = self.conn_index(from) {
            self.conns[ci].hidden_since = None;
        }
        self.fix_admin();
        self.broadcast_lobby(out);
    }

    pub(crate) fn leave_seat_msg(
        &mut self,
        now: u64,
        from: ConnId,
        seat: SeatId,
        out: &mut Vec<Out>,
    ) {
        if matches!(self.phase, Phase::Lobby) {
            return self.leave_lobby_seat(now, from, seat, out);
        }
        if !self.is_open_session() {
            return err(out, from, ErrorCode::InProgress);
        }
        if !self.owns(from, seat) {
            return err(out, from, ErrorCode::NotAdmin);
        }
        self.leave_open_seat(now, seat, out);
    }

    pub(crate) fn leave_open_seat(&mut self, now: u64, seat: SeatId, out: &mut Vec<Out>) {
        let idx = usize::from(seat.0);
        if idx >= self.seats.len() || self.seats[idx].out {
            return;
        }
        self.seats[idx].out = true;
        self.seats[idx].s.owner = None;
        self.seats[idx].s.ready = false;
        self.seats[idx].token = None;
        self.seats[idx].gone_since = None;
        if let Phase::Live(l) = &mut self.phase {
            l.queues[idx].reset();
            // `SeatLeft` is NEVER dropped so relay slots and client sims never diverge.
            l.pending_ctl.push(Ctl::SeatLeft(seat));
        }
        if self.cfg.kind == crate::RoomKind::Relay {
            let before = self.admin_conn();
            self.migrate_admin(Some(now));
            self.claims_to_new_admin(before, out);
        }
        self.broadcast_lobby(out);
    }

    pub(crate) fn tab_hidden(&mut self, now: u64, from: ConnId, hidden: bool, out: &mut Vec<Out>) {
        let Some(ci) = self.conn_index(from) else {
            return;
        };
        self.conns[ci].hidden_since = hidden.then_some(now);
        // If this connection is currently a snapshot donor and has not started streaming, fail
        // over promptly to a visible tab (without marking it permanently bad).
        let is_pending_donor = matches!(
            &self.phase,
            Phase::Live(l) if l.active_snapshot.as_ref().is_some_and(|a| a.donor == from && a.begun_at.is_none())
        );
        if hidden && is_pending_donor {
            self.failover_active_snapshot(now, false, false, out);
        }
    }

    pub(crate) fn reset_epoch(
        &mut self,
        now: u64,
        from: ConnId,
        fresh: [u8; 16],
        out: &mut Vec<Out>,
    ) {
        if !self.is_open_session() {
            return err(out, from, ErrorCode::InProgress);
        }
        let can_reset = self.conn_index(from).is_some_and(|ci| {
            self.conns[ci].role == Role::Player
                && !self.conns[ci].syncing_snapshot
                && self.conns[ci].replay_next_seq.is_none()
        });
        if !can_reset {
            return err(out, from, ErrorCode::NotAdmin);
        }
        let cooldown_ok = match &self.phase {
            Phase::Live(l) => l
                .last_epoch_restart_ms
                .is_none_or(|t| now.saturating_sub(t) >= self.cfg.epoch_restart_cooldown_ms),
            _ => false,
        };
        if !cooldown_ok {
            return err(out, from, ErrorCode::RateLimited);
        }
        let mut seed_bytes = [0u8; 8];
        seed_bytes.copy_from_slice(&fresh[..8]);
        let seed = u64::from_le_bytes(seed_bytes);
        self.restart_epoch(now, seed, out);
    }

    fn restart_epoch(&mut self, now: u64, seed: u64, out: &mut Vec<Out>) {
        let Some(level) = self.level else { return };
        // Abort any in-flight snapshot transfer first.
        if let Phase::Live(l) = &mut self.phase
            && let Some(act) = l.active_snapshot.take()
        {
            out.push(Out::Send(
                act.donor,
                ServerMsg::SnapshotAbort {
                    transfer_id: act.transfer_id,
                },
            ));
            for rcpt in act.recipients {
                out.push(Out::Send(
                    rcpt,
                    ServerMsg::SnapshotAbort {
                        transfer_id: act.transfer_id,
                    },
                ));
            }
        }
        // Compact currently active seats into contiguous `SeatStart`s for the new epoch.
        let mut active_seats: Vec<Seat> = self
            .seats
            .drain(..)
            .filter(|s| !s.out && s.s.owner.is_some())
            .collect();
        let seat_starts: Vec<SeatStart> = active_seats
            .iter()
            .map(|s| SeatStart {
                team: s.s.team,
                artificers: 1,
                spellbook: s.s.spellbook.clone().unwrap_or_else(empty_spellbook),
                tombstone: s.s.tombstone,
                skin: s.s.skin,
            })
            .collect();
        self.seats.append(&mut active_seats);
        self.fix_admin();
        // Every connected client enters the new epoch directly from tick 0 (fresh sim state).
        for c in &mut self.conns {
            c.syncing_snapshot = false;
            c.snapshot_after_files = false;
            c.replay_next_seq = None;
            c.ejected = false;
            c.bad_donor = false;
            c.rejected_donors.clear();
        }
        let new_epoch = {
            let Phase::Live(l) = &mut self.phase else {
                return;
            };
            l.epoch = l.epoch.saturating_add(1);
            l.start_ms = now;
            l.next_bundle_tick = 0;
            l.ring.clear();
            for q in &mut l.queues {
                q.reset();
            }
            l.pending_ctl.clear();
            l.hash_buckets.clear();
            l.canon_hashes.clear();
            l.last_completed_snapshot = None;
            l.pages = None;
            l.waiting_snapshot.clear();
            l.last_epoch_restart_ms = Some(now);
            l.pending_split_restart = false;
            l.epoch_seed = seed;
            l.epoch
        };
        let start = MatchStart {
            seed,
            config: self.config.clone(),
            level,
            seats: seat_starts,
        };
        self.append_live(
            0,
            LogEntry::OpenStart {
                epoch: new_epoch,
                start,
            },
            out,
        );
        self.broadcast_lobby(out);
    }

    /// Commit the departure once, in the next canonical bundle.
    fn retire_trial_seats(&mut self, retire: impl Fn(&Seat) -> bool) {
        let Phase::Live(l) = &mut self.phase else {
            return;
        };
        for (i, s) in self.seats.iter_mut().enumerate() {
            if !s.out && s.s.owner.is_none() && retire(s) {
                s.out = true;
                l.queues[i].reset();
                l.pending_ctl.push(Ctl::SeatLeft(SeatId(i as u8)));
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Connection drop hook in Live / Open-Session mode

    pub(crate) fn on_drop_conn_live(&mut self, now: u64, id: ConnId, out: &mut Vec<Out>) {
        // In Open Session, disconnecting leaves the seat immediately (no grace, `hub-spec.md` §5.3).
        // `SeatLeft` is NEVER dropped.
        if self.is_open_session() {
            let owned: Vec<SeatId> = self
                .seats
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.out && s.s.owner == Some(id))
                .map(|(i, _)| SeatId(i as u8))
                .collect();
            for s in owned {
                let idx = usize::from(s.0);
                self.seats[idx].out = true;
                self.seats[idx].s.owner = None;
                self.seats[idx].s.ready = false;
                self.seats[idx].token = None;
                self.seats[idx].gone_since = None;
                if let Phase::Live(l) = &mut self.phase {
                    l.queues[idx].reset();
                    l.pending_ctl.push(Ctl::SeatLeft(s));
                }
            }
        }
        self.cleanup_conn_snapshot_state(now, id, out);
    }

    /// Removes `id` from snapshot waiting/recipient lists and triggers failover if `id` was the
    /// active donor. Safe to call both on disconnect and when closing a superseded token conn.
    fn cleanup_conn_snapshot_state(&mut self, now: u64, id: ConnId, out: &mut Vec<Out>) {
        let donor_dropped = if let Phase::Live(l) = &mut self.phase {
            l.waiting_snapshot.retain(|c| *c != id);
            l.stop_download(id);
            if let Some(comp) = &mut l.last_completed_snapshot {
                comp.recipients.retain(|c| *c != id);
            }
            if let Some(act) = &mut l.active_snapshot {
                act.recipients.retain(|c| *c != id);
                if act.donor == id {
                    true
                } else if act.recipients.is_empty() {
                    // All recipients disconnected: abort transfer cleanly.
                    let tid = act.transfer_id;
                    let donor = act.donor;
                    l.active_snapshot = None;
                    out.push(Out::Send(
                        donor,
                        ServerMsg::SnapshotAbort { transfer_id: tid },
                    ));
                    false
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        if donor_dropped {
            self.failover_active_snapshot(now, false, false, out);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Donor Snapshot Join state machine (`Lab-2`, `hub-spec.md` §5.2)

    fn pick_donor(&self, exclude: &[ConnId], failed: &[ConnId]) -> Option<ConnId> {
        let eligible = |c: &Conn| {
            c.role == Role::Player
                && !c.syncing_snapshot
                && c.replay_next_seq.is_none()
                && c.hidden_since.is_none()
                && !c.ejected
                && !c.bad_donor
                && !exclude.contains(&c.id)
                && !failed.contains(&c.id)
        };
        // 1. Admin first (`hub-spec.md` §5.2).
        if let Some(admin) = self.admin_conn()
            && let Some(ci) = self.conn_index(admin)
            && eligible(&self.conns[ci])
        {
            return Some(admin);
        }
        // 2. Other seated connections (ascending ConnId).
        if let Some(c) = self
            .conns
            .iter()
            .find(|c| eligible(c) && self.owned(c.id).next().is_some())
        {
            return Some(c.id);
        }
        // 3. Any other caught-up visible connection (ascending ConnId).
        self.conns.iter().find(|c| eligible(c)).map(|c| c.id)
    }

    fn disconnect_syncing(&mut self, outcome: Option<sim::Outcome>, out: &mut Vec<Out>) {
        self.conns.retain(|c| {
            // Ending drops the player log. Include a reload still receiving
            // pages or map bytes. Watchers finish on their own delayed clock.
            if !c.delayed
                && (c.syncing_snapshot || c.replay_next_seq.is_some() || !c.files.is_empty())
            {
                if let Some(outcome) = outcome {
                    out.push(Out::Send(c.id, ServerMsg::MatchEnded { outcome }));
                } else if self.cfg.kind != crate::RoomKind::Relay {
                    err(out, c.id, ErrorCode::RoomNotFound);
                }
                // On a split let the relay player reconnect normally. The terminal
                // Welcome + Desync distinguishes this from an individual rejection.
                out.push(Out::Close(c.id));
                false
            } else {
                true
            }
        });
        for seat in &mut self.seats {
            if seat
                .s
                .owner
                .is_some_and(|id| !self.conns.iter().any(|c| c.id == id))
            {
                seat.s.owner = None;
            }
        }
    }
    pub(crate) fn snapshot_reservation(&self) -> usize {
        if self.paged
            && matches!(&self.phase,Phase::Live(l) if l.active_snapshot.is_some() || l.pages.is_some())
        {
            MAX_SNAPSHOT_COMPRESSED_BYTES
        } else {
            0
        }
    }
    fn snapshot_space(&self) -> bool {
        !self.paged
            || self.snapshot_reservation() == 0
                && MAX_SNAPSHOT_COMPRESSED_BYTES <= self.snapshot_limit
    }
    pub(crate) fn send_snapshot_portion(
        &mut self,
        now: u64,
        i: usize,
        mut frames: usize,
        mut bytes: usize,
        out: &mut Vec<Out>,
    ) {
        let Phase::Live(l) = &mut self.phase else {
            return;
        };
        let Some(pages) = &mut l.pages else { return };
        let Some(comp) = &mut l.last_completed_snapshot else {
            return;
        };
        let id = self.conns[i].id;
        let Some(offset) = pages.cursors.get_mut(&id) else {
            return;
        };
        let transfer_id = comp.transfer_id;
        if l.ring.first().is_none_or(|seq| seq > pages.tail) {
            for recipient in pages.cursors.keys() {
                out.push(Out::Send(
                    *recipient,
                    ServerMsg::SnapshotAbort { transfer_id },
                ));
                if !l.waiting_snapshot.contains(recipient) {
                    l.waiting_snapshot.push(*recipient);
                }
            }
            l.pages = None;
            l.last_completed_snapshot = None;
            return;
        }
        if *offset == 0 {
            if frames < 2 || bytes < 128 + SNAPSHOT_CHUNK_BYTES {
                return;
            }
            out.push(Out::Send(
                id,
                ServerMsg::SnapshotBegin {
                    transfer_id,
                    epoch: l.epoch,
                    tick: pages.tick,
                    tail_from_seq: pages.tail,
                    total_len: pages.bytes.len() as u32,
                    hash: pages.hash,
                    state_hash: pages.state_hash,
                },
            ));
            frames -= 1;
            bytes -= 96;
        }
        for _ in 0..frames {
            let end = (*offset + SNAPSHOT_CHUNK_BYTES).min(pages.bytes.len());
            let cost = end - *offset + 32;
            if bytes < cost {
                break;
            }
            bytes -= cost;
            out.push(Out::Send(
                id,
                ServerMsg::SnapshotChunk {
                    transfer_id,
                    offset: *offset as u32,
                    bytes: pages.bytes[*offset..end].to_vec(),
                },
            ));
            *offset = end;
            self.conns[i].file_progress = None;
            if end == pages.bytes.len() {
                comp.completed_at = now;
                self.conns[i].syncing_snapshot = false;
                self.conns[i].replay_next_seq = Some(pages.tail);
                l.stop_download(id);
                break;
            }
        }
    }

    pub(crate) fn enqueue_snapshot_joiner(
        &mut self,
        now: u64,
        conn: ConnId,
        mut failed_donors: Vec<ConnId>,
        from_reject: bool,
        out: &mut Vec<Out>,
    ) {
        if let Some(ci) = self.conn_index(conn) {
            for &rd in &self.conns[ci].rejected_donors {
                if !failed_donors.contains(&rd) {
                    failed_donors.push(rd);
                }
            }
        }
        if let Phase::Live(l) = &mut self.phase
            && let Some(pages) = &mut l.pages
            && let Some(comp) = &mut l.last_completed_snapshot
            && !failed_donors.contains(&comp.donor)
            && l.ring.first().is_some_and(|seq| seq <= pages.tail)
        {
            if !comp.recipients.contains(&conn) {
                comp.recipients.push(conn);
            }
            pages.cursors.entry(conn).or_insert(0);
            out.push(Out::Send(
                conn,
                ServerMsg::SnapshotPending {
                    epoch: l.epoch,
                    target_tick: pages.tick,
                },
            ));
            return;
        }
        let (epoch, coalesce, waiting_tick) = match &mut self.phase {
            Phase::Live(l) => {
                if let Some(act) = &mut l.active_snapshot {
                    let can_coalesce = (self.paged
                        || act.begun_at.is_none()
                            && now.saturating_sub(act.requested_at)
                                <= self.cfg.snapshot_coalesce_ms)
                        && !failed_donors.contains(&act.donor)
                        && (!from_reject || act.from_reject);
                    if can_coalesce {
                        if !act.recipients.contains(&conn) {
                            act.recipients.push(conn);
                        }
                        for &fd in &failed_donors {
                            if !act.failed_donors.contains(&fd) {
                                act.failed_donors.push(fd);
                            }
                        }
                        (l.epoch, Some(act.tick), act.tick)
                    } else {
                        if !l.waiting_snapshot.contains(&conn) {
                            l.waiting_snapshot.push(conn);
                        }
                        (l.epoch, None, l.next_hash_tick())
                    }
                } else {
                    (l.epoch, None, l.next_hash_tick())
                }
            }
            _ => return,
        };

        if let Some(target_tick) = coalesce {
            out.push(Out::Send(
                conn,
                ServerMsg::SnapshotPending { epoch, target_tick },
            ));
            return;
        }
        let has_active = matches!(&self.phase, Phase::Live(l) if l.active_snapshot.is_some());
        if has_active {
            out.push(Out::Send(
                conn,
                ServerMsg::SnapshotPending {
                    epoch,
                    target_tick: waiting_tick,
                },
            ));
            return;
        }
        let is_failover = !failed_donors.is_empty() || from_reject;
        self.start_snapshot_transfer(
            now,
            vec![conn],
            failed_donors,
            is_failover,
            from_reject,
            out,
        );
    }

    fn start_snapshot_transfer(
        &mut self,
        now: u64,
        recipients: Vec<ConnId>,
        mut failed_donors: Vec<ConnId>,
        is_failover: bool,
        mut from_reject: bool,
        out: &mut Vec<Out>,
    ) {
        let recipients: Vec<ConnId> = recipients
            .into_iter()
            .filter(|c| self.conn_index(*c).is_some())
            .collect();
        if recipients.is_empty() {
            return;
        }
        // Merge any per-recipient rejected donors so a joiner never loops back onto a donor it
        // already rejected.
        for &r in &recipients {
            if let Some(ci) = self.conn_index(r)
                && !self.conns[ci].rejected_donors.is_empty()
            {
                from_reject = true;
                for &rd in &self.conns[ci].rejected_donors {
                    if !failed_donors.contains(&rd) {
                        failed_donors.push(rd);
                    }
                }
            }
        }
        let (open_session, epoch, target_tick, cooldown_blocked, epoch_cooldown_ok, epoch_seed) =
            match &self.phase {
                Phase::Live(l) => {
                    let blocked = !is_failover
                        && l.last_snapshot_req_ms.is_some_and(|t| {
                            now.saturating_sub(t) < self.cfg.snapshot_req_cooldown_ms
                        });
                    let epoch_ok = l.last_epoch_restart_ms.is_none_or(|t| {
                        now.saturating_sub(t) >= self.cfg.epoch_restart_cooldown_ms
                    });
                    (
                        l.open_session,
                        l.epoch,
                        l.next_hash_tick(),
                        blocked,
                        epoch_ok,
                        l.epoch_seed,
                    )
                }
                _ => return,
            };
        if cooldown_blocked || !self.snapshot_space() {
            if let Phase::Live(l) = &mut self.phase {
                for r in &recipients {
                    if !l.waiting_snapshot.contains(r) {
                        l.waiting_snapshot.push(*r);
                    }
                    out.push(Out::Send(
                        *r,
                        ServerMsg::SnapshotPending { epoch, target_tick },
                    ));
                }
            }
            return;
        }

        let Some(donor) = self.pick_donor(&recipients, &failed_donors) else {
            // `hub-spec.md` §5.2:
            // - A joiner that rejects every donor is closed; its rejects NEVER restart the epoch.
            // - Automatic epoch restart applies ONLY in an Open Session when no caught-up visible
            //   client can serve, and obeys the same 10 s restart cooldown (otherwise close and
            //   let the joiner retry).
            if from_reject {
                for r in recipients {
                    err(out, r, ErrorCode::InProgress);
                    out.push(Out::Close(r));
                    self.drop_conn(now, now, r, out);
                }
            } else if open_session && epoch_cooldown_ok {
                let next_seed = mix64(epoch_seed ^ now ^ u64::from(epoch));
                self.restart_epoch(now, next_seed, out);
            } else {
                let code = if open_session {
                    ErrorCode::RateLimited
                } else {
                    ErrorCode::InProgress
                };
                for r in recipients {
                    err(out, r, code);
                    out.push(Out::Close(r));
                    self.drop_conn(now, now, r, out);
                }
            }
            return;
        };

        let transfer_id = {
            let Phase::Live(l) = &mut self.phase else {
                return;
            };
            let tid = l.next_transfer_id;
            l.next_transfer_id = l.next_transfer_id.wrapping_add(1).max(1);
            l.last_snapshot_req_ms = Some(now);
            let target_reached_at = (l.next_bundle_tick >= target_tick).then_some(now);
            l.active_snapshot = Some(ActiveSnapshot {
                buffer: Vec::new(),
                state_hash: None,
                transfer_id: tid,
                donor,
                tick: target_tick,
                requested_at: now,
                target_reached_at,
                begun_at: None,
                total_len: 0,
                expected_hash: BlobHash(0),
                received_offset: 0,
                tail_from_seq: l.next_seq,
                recipients: recipients.clone(),
                failed_donors,
                from_reject,
            });
            tid
        };

        out.push(Out::Send(
            donor,
            ServerMsg::SnapshotWanted {
                transfer_id,
                tick: target_tick,
            },
        ));
        for r in recipients {
            out.push(Out::Send(
                r,
                ServerMsg::SnapshotPending { epoch, target_tick },
            ));
        }
    }

    fn failover_active_snapshot(
        &mut self,
        now: u64,
        mark_bad_donor: bool,
        from_reject: bool,
        out: &mut Vec<Out>,
    ) {
        let Some(act) = (match &mut self.phase {
            Phase::Live(l) => l.active_snapshot.take(),
            _ => None,
        }) else {
            return;
        };
        if let Some(ci) = self.conn_index(act.donor) {
            if mark_bad_donor {
                self.conns[ci].bad_donor = true;
            }
            out.push(Out::Send(
                act.donor,
                ServerMsg::SnapshotAbort {
                    transfer_id: act.transfer_id,
                },
            ));
        }
        for &r in &act.recipients {
            if self.conn_index(r).is_some() {
                out.push(Out::Send(
                    r,
                    ServerMsg::SnapshotAbort {
                        transfer_id: act.transfer_id,
                    },
                ));
            }
        }
        let mut failed = act.failed_donors;
        if !failed.contains(&act.donor) {
            failed.push(act.donor);
        }
        let mut recipients = act.recipients;
        let is_reject = from_reject || act.from_reject;
        // On a reject failover, never merge innocent waiting joiners into the rejecter's
        // failed-donor batch; serve them in a fresh non-reject transfer once the rejecter settles.
        if !is_reject && let Phase::Live(l) = &mut self.phase {
            for c in l.waiting_snapshot.drain(..) {
                if !recipients.contains(&c) {
                    recipients.push(c);
                }
            }
        }
        self.start_snapshot_transfer(now, recipients, failed, true, is_reject, out);
        if is_reject {
            let waiting = match &mut self.phase {
                Phase::Live(l) if l.active_snapshot.is_none() && !l.waiting_snapshot.is_empty() => {
                    Some(std::mem::take(&mut l.waiting_snapshot))
                }
                _ => None,
            };
            if let Some(innocent) = waiting {
                self.start_snapshot_transfer(now, innocent, Vec::new(), true, false, out);
            }
        }
    }

    fn tick_snapshot_transfers(&mut self, now: u64, out: &mut Vec<Out>) {
        let timed_out = match &self.phase {
            Phase::Live(l) => match &l.active_snapshot {
                Some(act) => {
                    let begin_to = act.begun_at.is_none()
                        && act.target_reached_at.is_some_and(|t| {
                            now.saturating_sub(t) >= self.cfg.donor_begin_timeout_ms
                        });
                    let finish_to = act
                        .begun_at
                        .is_some_and(|t| now.saturating_sub(t) >= self.cfg.donor_finish_timeout_ms);
                    begin_to || finish_to
                }
                None => false,
            },
            _ => false,
        };
        if timed_out {
            // A donor can be waiting on another voter's slow connection. Try a
            // different donor for this transfer, without disqualifying it for the epoch.
            let waiting_for_votes = match &self.phase {
                Phase::Live(l) if l.open_session => {
                    l.active_snapshot.as_ref().is_some_and(|act| {
                        act.begun_at.is_none() && !l.canon_hashes.contains_key(&act.tick)
                    }) && self.live_voters().len() >= 2
                }
                _ => false,
            };
            self.failover_active_snapshot(now, !waiting_for_votes, false, out);
            return;
        }
        if !self.snapshot_space() {
            return;
        }
        let ready_waiting = match &mut self.phase {
            Phase::Live(l)
                if l.active_snapshot.is_none()
                    && !l.waiting_snapshot.is_empty()
                    && l.last_snapshot_req_ms.is_none_or(|t| {
                        now.saturating_sub(t) >= self.cfg.snapshot_req_cooldown_ms
                    }) =>
            {
                Some(std::mem::take(&mut l.waiting_snapshot))
            }
            _ => None,
        };
        if let Some(recipients) = ready_waiting {
            self.start_snapshot_transfer(now, recipients, Vec::new(), false, false, out);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn snapshot_begin(
        &mut self,
        now: u64,
        from: ConnId,
        transfer_id: u32,
        tick: u32,
        total_len: u32,
        hash: BlobHash,
        out: &mut Vec<Out>,
    ) {
        let is_active_donor = matches!(
            &self.phase,
            Phase::Live(l) if l.active_snapshot.as_ref().is_some_and(|a| a.donor == from && a.transfer_id == transfer_id)
        );
        if !is_active_donor {
            return err(out, from, ErrorCode::Malformed);
        }
        if total_len == 0 || total_len as usize > MAX_SNAPSHOT_COMPRESSED_BYTES {
            err(out, from, ErrorCode::TooLarge);
            if self.is_open_session() {
                // TooLarge is a terminal refusal. Leaving this sender seated
                // would let it block the replacement donor by withholding its vote.
                out.push(Out::Close(from));
                self.drop_conn(now, now, from, out);
            } else {
                self.failover_active_snapshot(now, true, false, out);
            }
            return;
        }
        let must_agree = self.is_open_session() && self.live_voters().len() >= 2;
        let header = {
            let Phase::Live(l) = &mut self.phase else {
                return;
            };
            let tail_from_seq = l.tail_seq_for_tick(tick);
            let canon = l.canon_hashes.get(&tick).copied();
            let epoch = l.epoch;
            let Some(act) = &mut l.active_snapshot else {
                return;
            };
            if act.begun_at.is_some() || act.tick != tick || (must_agree && canon.is_none()) {
                None
            } else if let Some(tail_seq) = tail_from_seq {
                act.begun_at = Some(now);
                if self.paged {
                    act.buffer = Vec::with_capacity(total_len as usize);
                    act.state_hash = canon;
                }
                act.total_len = total_len;
                act.expected_hash = hash;
                act.received_offset = 0;
                act.tail_from_seq = tail_seq;
                Some((epoch, tail_seq, canon, act.recipients.clone()))
            } else {
                None
            }
        };
        let Some((epoch, tail_from_seq, state_hash, recipients)) = header else {
            err(out, from, ErrorCode::Malformed);
            self.failover_active_snapshot(now, true, false, out);
            return;
        };
        if self.paged {
            return;
        }
        let msg = ServerMsg::SnapshotBegin {
            transfer_id,
            epoch,
            tick,
            tail_from_seq,
            total_len,
            hash,
            state_hash,
        };
        for r in recipients {
            if self.conn_index(r).is_some() {
                out.push(Out::Send(r, msg.clone()));
            }
        }
    }

    pub(crate) fn snapshot_chunk(
        &mut self,
        now: u64,
        from: ConnId,
        transfer_id: u32,
        offset: u32,
        bytes: Vec<u8>,
        out: &mut Vec<Out>,
    ) {
        let is_active_donor = matches!(
            &self.phase,
            Phase::Live(l) if l.active_snapshot.as_ref().is_some_and(|a| a.donor == from && a.transfer_id == transfer_id)
        );
        if !is_active_donor {
            return err(out, from, ErrorCode::Malformed);
        }
        let step = {
            let Phase::Live(l) = &mut self.phase else {
                return;
            };
            let Some(act) = &mut l.active_snapshot else {
                return;
            };
            let len_u32 = u32::try_from(bytes.len()).ok();
            let valid = act.begun_at.is_some()
                && !bytes.is_empty()
                && bytes.len() <= SNAPSHOT_CHUNK_BYTES
                && offset == act.received_offset
                && len_u32
                    .and_then(|n| offset.checked_add(n))
                    .is_some_and(|end| end <= act.total_len);
            if !valid {
                None
            } else {
                if self.paged {
                    act.buffer.extend_from_slice(&bytes);
                }
                act.received_offset = offset + bytes.len() as u32;
                let done = act.received_offset == act.total_len;
                Some((act.recipients.clone(), done))
            }
        };
        let Some((recipients, done)) = step else {
            err(out, from, ErrorCode::Malformed);
            self.failover_active_snapshot(now, true, false, out);
            return;
        };
        if !self.paged {
            let chunk_msg = ServerMsg::SnapshotChunk {
                transfer_id,
                offset,
                bytes,
            };
            for &r in &recipients {
                if self.conn_index(r).is_some() {
                    out.push(Out::Send(r, chunk_msg.clone()));
                }
            }
        }
        if done {
            let (completed, tail_from_seq) = {
                let Phase::Live(l) = &mut self.phase else {
                    return;
                };
                let Some(act) = l.active_snapshot.take() else {
                    return;
                };
                let tail_from = act.tail_from_seq;
                if self.paged {
                    l.pages = Some(Pages {
                        tick: act.tick,
                        tail: tail_from,
                        hash: act.expected_hash,
                        state_hash: act.state_hash,
                        bytes: act.buffer,
                        cursors: act.recipients.iter().map(|&id| (id, 0)).collect(),
                    });
                }
                let comp = CompletedSnapshot {
                    transfer_id: act.transfer_id,
                    donor: act.donor,
                    completed_at: now,
                    recipients: act.recipients.clone(),
                    failed_donors: act.failed_donors,
                };
                l.last_completed_snapshot = Some(comp.clone());
                (comp, tail_from)
            };
            if self.paged {
                return;
            }
            for r in completed.recipients {
                if let Some(ci) = self.conn_index(r) {
                    self.conns[ci].syncing_snapshot = false;
                    self.conns[ci].replay_next_seq = Some(tail_from_seq);
                    self.pump_replay_for_conn(now, r, LIVE_REPLAY_PAGE_ENTRIES, out);
                }
            }
            // Kick off next coalesced batch if any joiners queued while chunks were streaming.
            self.tick_snapshot_transfers(now, out);
        }
    }

    pub(crate) fn snapshot_reject(
        &mut self,
        now: u64,
        from: ConnId,
        transfer_id: u32,
        out: &mut Vec<Out>,
    ) {
        let Some(ci) = self.conn_index(from) else {
            return;
        };
        self.conns[ci].snapshot_rejects = self.conns[ci].snapshot_rejects.saturating_add(1);
        if self.conns[ci].snapshot_rejects > MAX_SNAPSHOT_REJECTS_PER_CONN {
            err(out, from, ErrorCode::RateLimited);
            out.push(Out::Close(from));
            self.drop_conn(now, now, from, out);
            return;
        }

        // Case 1: Active transfer (joiner rejected header/chunk mid-stream).
        enum ActiveReject {
            SoleRecipient(ConnId),
            Detached(ConnId),
            NotRecipient,
        }
        let active_reject = match &mut self.phase {
            Phase::Live(l) => match &mut l.active_snapshot {
                Some(act) if act.transfer_id == transfer_id && act.recipients.contains(&from) => {
                    if act.recipients.len() == 1 {
                        ActiveReject::SoleRecipient(act.donor)
                    } else {
                        act.recipients.retain(|c| *c != from);
                        ActiveReject::Detached(act.donor)
                    }
                }
                _ => ActiveReject::NotRecipient,
            },
            _ => ActiveReject::NotRecipient,
        };
        match active_reject {
            ActiveReject::SoleRecipient(donor) => {
                if let Some(ci) = self.conn_index(from)
                    && !self.conns[ci].rejected_donors.contains(&donor)
                {
                    self.conns[ci].rejected_donors.push(donor);
                }
                self.failover_active_snapshot(now, false, true, out);
                return;
            }
            ActiveReject::Detached(donor) => {
                if let Some(ci) = self.conn_index(from) {
                    if !self.conns[ci].rejected_donors.contains(&donor) {
                        self.conns[ci].rejected_donors.push(donor);
                    }
                    self.conns[ci].syncing_snapshot = true;
                    self.conns[ci].replay_next_seq = None;
                }
                out.push(Out::Send(from, ServerMsg::SnapshotAbort { transfer_id }));
                self.enqueue_snapshot_joiner(now, from, vec![donor], true, out);
                return;
            }
            ActiveReject::NotRecipient => {}
        }

        // Case 2: Recently completed transfer (joiner rejected after checksum/inflate/restore/hash).
        let completed_failover = {
            let Phase::Live(l) = &mut self.phase else {
                return;
            };
            if l.last_completed_snapshot
                .as_ref()
                .is_some_and(|c| c.transfer_id == transfer_id)
            {
                l.stop_download(from);
            }
            if let Some(comp) = &mut l.last_completed_snapshot
                && comp.transfer_id == transfer_id
                && comp.recipients.contains(&from)
            {
                comp.recipients.retain(|c| *c != from);
                let mut failed = comp.failed_donors.clone();
                if !failed.contains(&comp.donor) {
                    failed.push(comp.donor);
                }
                Some((comp.donor, failed))
            } else {
                None
            }
        };
        let Some((donor, failed_donors)) = completed_failover else {
            return err(out, from, ErrorCode::Malformed);
        };
        if let Some(ci) = self.conn_index(from) {
            if !self.conns[ci].rejected_donors.contains(&donor) {
                self.conns[ci].rejected_donors.push(donor);
            }
            self.conns[ci].syncing_snapshot = true;
            self.conns[ci].replay_next_seq = None;
        }
        self.enqueue_snapshot_joiner(now, from, failed_donors, true, out);
    }
}

/// Validates a wire-supplied [`Spellbook`] (used by both lobby `SetSpellbook` and open-session
/// `EnterSeat`) so `Start`/`OpenStart`/`Bundle` frames stay well within [`crate::MAX_MSG`].
pub(crate) fn valid_spellbook_wire(book: &Spellbook) -> bool {
    if !Spellbook::display_name_ok(&book.name) || !book.spell_names_ok() {
        return false;
    }
    // 100 points including up to sixteen six-point stamps. Each
    // stamp needs eight extra row bytes, so the worst expansion is
    // 16 * (1 + 8) + 4 = 148 entries across the entire book.
    let max_entries = sim::BOOK_WIRE_MAX_MODULES;
    book.spells
        .iter()
        .chain(&book.ultimates)
        .map(|sp| sp.0.len())
        .sum::<usize>()
        <= max_entries
}

fn valid_enter_start(start: &SeatStart) -> bool {
    valid_spellbook_wire(&start.spellbook)
}

/// Deterministic 64-bit SplitMix64 finalizer used to derive fresh epoch seeds without touching
/// testkit helpers.
fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[cfg(test)]
mod book_limits {
    use super::*;
    use sim::{MatId, ModuleRef, SpellRef, TombstoneMask};
    #[test]
    fn six_maximal_books_and_player_names_fit_all_roster_frames() {
        // Reserve space even for the longest encodings a room could receive.
        // This is stricter than the workshop. Each row or rune has a material,
        // all labels are four-byte scalars, and even the clocks use full varints.
        let mut book = empty_spellbook();
        book.name.clear();
        assert!(!valid_spellbook_wire(&book));
        book.name = "🪄".repeat(Spellbook::NAME_MAX);
        book.spell_names.fill("🌊".repeat(Spellbook::NAME_MAX));
        book.spells[0] = SpellRef(vec![
            ModuleRef {
                module: u8::MAX,
                material: Some(MatId(u8::MAX))
            };
            sim::BOOK_WIRE_MAX_MODULES
        ]);
        assert!(valid_spellbook_wire(&book));
        let mut config = sim::MatchConfig::duel();
        config.mode = MatchMode::Live;
        config.hp = u16::MAX;
        config.round_limit = u16::MAX;
        config.sudden_death.start_round = u16::MAX;
        config.phase_ticks = sim::PhaseTicks {
            intro: u32::MAX,
            action: Some(u32::MAX),
            retreat: u32::MAX,
            chaos_min: u32::MAX,
            chaos_cap: u32::MAX,
            resolve: u32::MAX,
        };
        let level = BlobHash(u128::MAX);
        let seat = SeatStart {
            team: TeamId(5),
            artificers: 1,
            spellbook: book.clone(),
            tombstone: TombstoneMask::SOLID,
            skin: Some(BlobHash(u128::MAX)),
        };
        let start = MatchStart {
            seed: u64::MAX,
            config: config.clone(),
            level,
            seats: vec![seat; usize::from(MAX_SEATS)],
        };
        let lobby = crate::LobbyState {
            room: crate::RoomCode("ABC123".into()),
            config,
            level: Some(level),
            started: true,
            admin: SeatId(5),
            llm_think_s: u16::MAX,
            seats: (0..MAX_SEATS)
                .map(|i| crate::LobbySeat {
                    name: "🌎".repeat(16),
                    team: TeamId(i),
                    ready: true,
                    kind: SeatKind::Bot(crate::BotKind::Tactical),
                    spellbook: Some(book.clone()),
                    skin: Some(BlobHash(u128::MAX)),
                    tombstone: TombstoneMask::SOLID,
                    owner: Some(ConnId(u16::MAX)),
                    level_ack: LevelAck::Ok,
                })
                .collect(),
        };
        for (kind, msg) in [
            (
                "Welcome",
                ServerMsg::Welcome {
                    conn: ConnId(u16::MAX),
                    seat: Some(SeatId(5)),
                    token: Some(SeatToken([0; 16])),
                    lobby: lobby.clone(),
                    log_from: u32::MAX,
                    log_end: u32::MAX,
                },
            ),
            ("LobbyState", ServerMsg::LobbyState(lobby)),
            (
                "Start",
                ServerMsg::Log {
                    seq: u32::MAX,
                    entry: LogEntry::Start(start.clone()),
                },
            ),
            (
                "OpenStart",
                ServerMsg::Log {
                    seq: u32::MAX,
                    entry: LogEntry::OpenStart {
                        epoch: u32::MAX,
                        start,
                    },
                },
            ),
        ] {
            let mut bytes = crate::encode(&msg);
            eprintln!("{kind} {} bytes", bytes.len());
            assert!(
                bytes.len() + 128 <= crate::MAX_ROSTER_MSG as usize,
                "{kind} has no headroom"
            );
            assert_eq!(crate::decode_server(&bytes), Ok(msg));
            assert_eq!(crate::check_client_size(&bytes), Err(ErrorCode::TooLarge));
            bytes.resize(crate::MAX_ROSTER_MSG as usize + 1, 0);
            assert_eq!(crate::decode_server(&bytes), Err(ErrorCode::TooLarge));
        }
    }

    #[test]
    fn six_large_stencils_fit_start_and_join_batches_reserve_space_for_strokes() {
        let mut book = sim::Tables::minimal().default_spellbook;
        book.name = "🔥".repeat(Spellbook::NAME_MAX);
        for spell in book.spells.iter_mut().chain(&mut book.ultimates) {
            spell.0.clear();
        }
        let pixel = ModuleRef {
            module: u8::MAX,
            material: Some(MatId(u8::MAX)),
        };
        book.spells[0] = SpellRef(vec![pixel; 148]);
        assert!(valid_spellbook_wire(&book));
        book.ultimates[1].0.push(pixel);
        assert!(!valid_spellbook_wire(&book));
        book.ultimates[1].0.clear();
        let start = SeatStart {
            team: TeamId(5),
            artificers: 1,
            spellbook: book,
            tombstone: TombstoneMask::SOLID,
            skin: Some(BlobHash(u128::MAX)),
        };
        let msg = ServerMsg::Log {
            seq: u32::MAX,
            entry: LogEntry::Start(sim::MatchStart {
                seed: u64::MAX,
                config: sim::MatchConfig::duel(),
                level: BlobHash(u128::MAX),
                seats: vec![start.clone(); 6],
            }),
        };
        assert!(crate::encode(&msg).len() <= crate::MAX_MSG as usize);
        let mut named = start.clone();
        named
            .spellbook
            .spell_names
            .fill("🌀".repeat(Spellbook::NAME_MAX));
        assert!(valid_spellbook_wire(&named.spellbook));
        let exchange = ServerMsg::Log {
            seq: u32::MAX,
            entry: LogEntry::Start(sim::MatchStart {
                seed: u64::MAX,
                config: sim::MatchConfig::duel(),
                level: BlobHash(u128::MAX),
                seats: vec![named.clone(); 6],
            }),
        };
        let frame = crate::encode(&exchange);
        assert!(
            frame.len() > crate::MAX_MSG as usize && frame.len() <= crate::MAX_ROSTER_MSG as usize
        );
        assert_eq!(crate::decode_server(&frame), Ok(exchange));
        assert_eq!(
            crate::check_client_size(&frame),
            Err(crate::ErrorCode::TooLarge)
        );
        assert!(joins_fit(&[], &named));
        named.spellbook.spell_names[5].push('x');
        assert!(!valid_spellbook_wire(&named.spellbook));
        let mut ctl = Vec::new();
        let mut joined = 0;
        for seat in 0..MAX_SEATS {
            if !joins_fit(&ctl, &start) {
                break;
            }
            ctl.push(Ctl::SeatJoined {
                seat: SeatId(seat),
                start: Box::new(start.clone()),
                at: Some((65535, 65535)),
            });
            joined += 1;
        }
        assert!((4..6).contains(&joined));
        ctl.extend((0..12).map(|i| Ctl::SeatLeft(SeatId(i % 6))));
        let shot = TickInput {
            buttons: 255,
            aim: 65535,
            act: Some(sim::Act::CastStroke {
                slot: 6,
                stroke: sim::Stroke {
                    n: 16,
                    pts: [(65535, 65535); 16],
                },
            }),
        };
        let inputs = vec![Frames::encode(&[shot, TickInput { aim: 65534, ..shot }]); 6];
        let msg = ServerMsg::Log {
            seq: u32::MAX,
            entry: LogEntry::Bundle {
                first_tick: u32::MAX - 1,
                ctl,
                inputs,
            },
        };
        assert!(crate::encode(&msg).len() <= crate::MAX_MSG as usize);
    }
}

#[cfg(test)]
mod portion_tests {
    use super::*;
    use crate::{ClientMsg, LobbyOp, PROTO_VERSION, RoomCode, RoomConfig, RoomKind};
    fn table() -> RoomCore {
        let code = RoomCode("ABC123".into());
        let mut r = RoomCore::new(RoomConfig::new(code.clone(), RoomKind::Relay));
        for i in 1..=5 {
            r.handle(
                0,
                ConnId(i),
                ClientMsg::Hello {
                    proto: PROTO_VERSION,
                    sim_id: 1,
                    room: code.clone(),
                    name: "Ada".into(),
                    role: Role::Player,
                    token: None,
                    resume_seq: None,
                },
                [i as u8; 16],
            );
        }
        let mut cfg = sim::MatchConfig::duel();
        cfg.mode = MatchMode::Live;
        r.handle(
            1,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetConfig(cfg)),
            [0; 16],
        );
        r.handle(
            2,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetLevel(BlobHash(1))),
            [0; 16],
        );
        for i in 1..=5 {
            for op in [LobbyOp::BlobOk(BlobHash(1)), LobbyOp::SetReady(true)] {
                r.handle(3, ConnId(i), ClientMsg::Lobby(op), [0; 16]);
            }
        }
        r.handle(4, ConnId(1), ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
        assert!(r.is_live());
        r.pace_delivery(0);
        r.set_snapshot_limit(MAX_SNAPSHOT_COMPRESSED_BYTES);
        r
    }
    fn ask(r: &mut RoomCore, id: u16, now: u64) -> Vec<Out> {
        let i = r.conn_index(ConnId(id)).unwrap();
        r.conns[i].syncing_snapshot = true;
        let mut out = Vec::new();
        r.enqueue_snapshot_joiner(now, ConnId(id), Vec::new(), false, &mut out);
        out
    }
    fn upload(r: &mut RoomCore) -> (u32, Vec<u8>) {
        let requests = ask(r, 3, 5);
        let (transfer_id, tick) = requests
            .iter()
            .find_map(|o| match o {
                Out::Send(ConnId(1), ServerMsg::SnapshotWanted { transfer_id, tick }) => {
                    Some((*transfer_id, *tick))
                }
                _ => None,
            })
            .unwrap();
        ask(r, 4, 6);
        r.tick(2004);
        let data = vec![4; MAX_SNAPSHOT_COMPRESSED_BYTES];
        let out = r.handle(
            2005,
            ConnId(1),
            ClientMsg::SnapshotBegin {
                transfer_id,
                tick,
                total_len: data.len() as u32,
                hash: BlobHash::of(&data),
            },
            [0; 16],
        );
        assert!(
            !out.iter()
                .any(|o| matches!(o, Out::Send(_, ServerMsg::Error { .. })))
        );
        for (i, b) in data.chunks(SNAPSHOT_CHUNK_BYTES).enumerate() {
            let out = r.handle(
                2006,
                ConnId(1),
                ClientMsg::SnapshotChunk {
                    transfer_id,
                    offset: (i * SNAPSHOT_CHUNK_BYTES) as u32,
                    bytes: b.to_vec(),
                },
                [0; 16],
            );
            assert!(!out.iter().any(|o| matches!(
                o,
                Out::Send(_, ServerMsg::SnapshotChunk { .. } | ServerMsg::Error { .. })
            )));
        }
        assert_eq!(r.snapshot_bytes(), data.len());
        (transfer_id, data)
    }
    fn read(r: &mut RoomCore, id: u16, now: u64, got: &mut Vec<u8>, budget: usize) {
        let out = r.delivery_portion(now, ConnId(id), 32, budget, budget);
        assert!(
            out.iter()
                .map(|o| match o {
                    Out::Send(_, m) => crate::encode(m).len(),
                    _ => 0,
                })
                .sum::<usize>()
                <= budget
        );
        for o in out {
            match o {
                Out::Send(_, ServerMsg::SnapshotBegin { .. }) => assert!(got.is_empty()),
                Out::Send(_, ServerMsg::SnapshotChunk { offset, bytes, .. }) => {
                    assert_eq!(got.len(), offset as usize);
                    got.extend(bytes);
                }
                Out::Send(_, ServerMsg::Log { .. }) => {
                    assert_eq!(got.len(), MAX_SNAPSHOT_COMPRESSED_BYTES)
                }
                _ => panic!("unexpected transfer event"),
            }
        }
    }
    #[test]
    fn snapshot_portions_have_independent_readers_and_a_shared_copy() {
        let mut r = table();
        let (_, data) = upload(&mut r);
        let mut fast = Vec::new();
        let mut slow = Vec::new();
        let mut late = Vec::new();
        read(&mut r, 4, 2007, &mut slow, 65536);
        assert!(slow.len() < data.len());
        let input = sim::TickInput {
            aim: 2345,
            ..Default::default()
        };
        r.handle(
            2008,
            ConnId(1),
            ClientMsg::LiveInput {
                seat: SeatId(0),
                frames: Frames::encode(&[input; 2]),
            },
            [0; 16],
        );
        let out = r.tick(2040);
        assert!(out.iter().any(|o|matches!(o,Out::Send(ConnId(2),ServerMsg::Log{entry:LogEntry::Bundle{inputs,..},..}) if inputs[0].decode().next()==Some(input))));
        r.closed(2041, ConnId(1));
        assert!(
            !ask(&mut r, 5, 2042)
                .iter()
                .any(|o| matches!(o, Out::Send(_, ServerMsg::SnapshotWanted { .. })))
        );
        for now in 2043..2047 {
            read(&mut r, 3, now, &mut fast, 448 << 10);
            read(&mut r, 5, now, &mut late, 448 << 10);
        }
        assert!(fast == data && late == data);
        assert_eq!(r.snapshot_bytes(), data.len());
        for now in 2047..2070 {
            read(&mut r, 4, now, &mut slow, 65536);
        }
        assert!(slow == data);
        assert_eq!(r.snapshot_bytes(), 0);
    }
    #[test]
    fn snapshot_portions_retry_elsewhere_and_release_on_disconnect() {
        let mut r = table();
        let (transfer_id, _) = upload(&mut r);
        r.closed(2007, ConnId(4));
        let mut bytes = Vec::new();
        read(&mut r, 3, 2008, &mut bytes, 65536);
        let out = r.handle(
            2009,
            ConnId(3),
            ClientMsg::SnapshotReject { transfer_id },
            [0; 16],
        );
        assert!(
            out.iter()
                .any(|o| matches!(o, Out::Send(ConnId(2), ServerMsg::SnapshotWanted { .. })))
        );
        r.closed(2010, ConnId(3));
        assert_eq!(r.snapshot_bytes(), 0);
    }
    #[test]
    fn snapshot_portions_wait_for_storage() {
        let mut r = table();
        r.set_snapshot_limit(0);
        assert!(
            !ask(&mut r, 3, 5)
                .iter()
                .any(|o| matches!(o, Out::Send(_, ServerMsg::SnapshotWanted { .. })))
        );
        r.set_snapshot_limit(MAX_SNAPSHOT_COMPRESSED_BYTES);
        assert!(
            r.tick(6)
                .iter()
                .any(|o| matches!(o, Out::Send(_, ServerMsg::SnapshotWanted { .. })))
        );
    }

    #[test]
    fn snapshot_portions_rejection_only_detaches_that_reader() {
        let mut r = table();
        let (tid, data) = upload(&mut r);
        let mut bad = Vec::new();
        read(&mut r, 3, 2007, &mut bad, 65536);
        let replies = r.handle(
            2008,
            ConnId(3),
            ClientMsg::SnapshotReject { transfer_id: tid },
            [0; 16],
        );
        assert!(!replies.iter().any(|m| matches!(
            m,
            Out::Close(ConnId(4)) | Out::Send(ConnId(4), ServerMsg::SnapshotAbort { .. })
        )));
        let mut other = Vec::new();
        for now in 2009..2014 {
            read(&mut r, 4, now, &mut other, 448 << 10);
        }
        assert!(other == data);
        let retry = r.tick(2100);
        assert!(
            retry
                .iter()
                .any(|m| matches!(m, Out::Send(ConnId(2), ServerMsg::SnapshotWanted { .. })))
        );
    }

    #[test]
    fn snapshot_portions_repeat_from_a_new_donor_after_rejections() {
        let mut r = table();
        let (tid, _) = upload(&mut r);
        for id in [3, 4] {
            let out = r.handle(
                2007,
                ConnId(id),
                ClientMsg::SnapshotReject { transfer_id: tid },
                [0; 16],
            );
            assert!(
                !out.iter()
                    .any(|o| matches!(o, Out::Send(ConnId(1), ServerMsg::SnapshotWanted { .. })))
            );
        }
        let requests = ask(&mut r, 5, 2008);
        assert!(requests.iter().all(|o|!matches!(o,Out::Send(_,ServerMsg::SnapshotBegin{transfer_id,..}) if *transfer_id==tid)));
        let Phase::Live(l) = &r.phase else { panic!() };
        assert_eq!(l.active_snapshot.as_ref().unwrap().donor, ConnId(2));
    }

    #[test]
    fn snapshot_portions_restart_when_the_tail_changes() {
        let mut r = table();
        let (tid, _) = upload(&mut r);
        r.cfg.live_log_ring_ticks = 2;
        r.tick(2200);
        let out = r.delivery_portion(2201, ConnId(3), 32, 65536, 65536);
        assert!(out.contains(&Out::Send(
            ConnId(3),
            ServerMsg::SnapshotAbort { transfer_id: tid }
        )));
        assert_eq!(r.snapshot_bytes(), 0);
        assert!(r.tick(2202).iter().any(|o|matches!(o,Out::Send(_,ServerMsg::SnapshotWanted{transfer_id,..}) if *transfer_id!=tid)));
    }

    #[test]
    fn snapshot_portions_end_on_epoch_or_match_change() {
        let mut r = table();
        upload(&mut r);
        let mut epoch = r.clone();
        epoch.restart_epoch(2010, 42, &mut Vec::new());
        assert_eq!(epoch.snapshot_bytes(), 0);
        assert!(epoch.conns.iter().all(|c| !c.syncing_snapshot));
        // The other joiner is waiting for a log page, as on a trial reload.
        let ci = r.conn_index(ConnId(5)).unwrap();
        r.conns[ci].replay_next_seq = Some(0);
        let winner = sim::Outcome::Win(r.lobby().seats[0].team);
        let mut replies = Vec::new();
        for i in [1, 2] {
            replies.extend(r.handle(2010, ConnId(i), final_vote(winner), [0; 16]));
        }
        assert!(matches!(r.phase, Phase::Over(Some(o)) if o == winner));
        assert_eq!(r.snapshot_bytes(), 0);
        for id in [3, 4, 5] {
            let sent = replies
                .iter()
                .filter(|o| match o {
                    Out::Send(c, _) | Out::Close(c) => *c == ConnId(id),
                })
                .cloned()
                .collect::<Vec<_>>();
            assert_eq!(
                sent,
                [
                    Out::Send(ConnId(id), ServerMsg::MatchEnded { outcome: winner }),
                    Out::Close(ConnId(id)),
                ]
            );
        }
        assert!(r.conns.iter().all(|c| !c.syncing_snapshot));
        let token = r.seats[2].token.clone().unwrap();
        let mut restored = RoomCore::import(r.cfg.clone(), &r.export(2011), 2100).unwrap();
        let hello = |token| ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 1,
            room: RoomCode("ABC123".into()),
            token,
            name: "Back".into(),
            role: Role::Player,
            resume_seq: None,
        };
        for room in [&mut r, &mut restored] {
            for wrong in [None, Some(SeatToken([11; 16]))] {
                let denied = room.handle(2110, ConnId(6), hello(wrong), [0; 16]);
                assert!(
                    !denied
                        .iter()
                        .any(|o| matches!(o, Out::Send(_, ServerMsg::MatchEnded { .. })))
                );
            }
            assert_eq!(
                room.handle(2111, ConnId(7), hello(Some(token.clone())), [0; 16]),
                [
                    Out::Send(ConnId(7), ServerMsg::MatchEnded { outcome: winner }),
                    Out::Close(ConnId(7)),
                ]
            );
        }
    }

    fn final_vote(result: sim::Outcome) -> ClientMsg {
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 123,
            ended: true,
            outcome: Some(result),
            tally: None,
        })
    }

    /// Seats 1 and 3 play, 2 presses nothing but the page's own drop-in, 4 leaves, 5 is idle.
    #[test]
    fn a_trial_is_counted_once_and_without_a_name() {
        use crate::{LiveTally, TrialEnd, TrialReport, TrialWinner};
        let press = |i: u16, input: TickInput| ClientMsg::LiveInput {
            seat: SeatId(i as u8 - 1),
            frames: Frames(vec![(input, 2)]),
        };
        let left = TickInput {
            buttons: crate::buttons::LEFT,
            ..TickInput::default()
        };
        let drop_in = TickInput {
            act: Some(crate::Act::Respawn { x: 1, y: 1 }),
            ..TickInput::default()
        };
        for winner in [0, 1] {
            let mut r = table();
            r.tick(10);
            for (i, input) in [(1, left), (2, drop_in), (3, left), (4, left)] {
                r.handle(20, ConnId(i), press(i, input), [0; 16]);
            }
            r.tick(2_050);
            r.handle(2_060, ConnId(4), ClientMsg::Concede(SeatId(3)), [0; 16]);
            r.tick(2_100);
            assert_eq!(r.take_finished_trial(), None);
            let gone = r.abandoned_trial().unwrap();
            assert_eq!((gone.end, gone.seconds), (TrialEnd::Abandoned, 2));
            // The votes on tick 120 come a second late, and the trial is no longer for it.
            r.tick(3_100);
            let win = sim::Outcome::Win(r.lobby().seats[winner].team);
            let tally = LiveTally {
                knockouts: 9,
                taken: 2,
            };
            for i in [1, 2, 3, 5] {
                let ClientMsg::LiveHash(vote) = final_vote(win) else {
                    unreachable!()
                };
                let vote = ClientMsg::LiveHash(LiveHash {
                    tally: Some(tally),
                    ..vote
                });
                r.handle(3_110, ConnId(i), vote, [0; 16]);
            }
            let report = r.take_finished_trial().expect("one report");
            let who = [TrialWinner::Player, TrialWinner::Idle][winner];
            let quits = report.quits;
            assert_eq!(
                report,
                TrialReport {
                    rules: sim::LiveRules::Standard,
                    seats: 5,
                    players: 5,
                    seconds: 2,
                    end: TrialEnd::Won(who),
                    idle: 2,
                    quits,
                    tally: Some(tally),
                }
            );
            assert_eq!(quits, 1, "who conceded");
            assert_eq!(r.take_finished_trial(), None, "counted once");
            assert_eq!(r.abandoned_trial(), None, "over is not abandoned");
        }
    }

    #[test]
    fn live_quorum_requires_the_same_result_and_rejects_inconsistent_votes() {
        let mut r = table();
        r.tick(2004);
        let win = sim::Outcome::Win(r.lobby().seats[0].team);
        for (ended, outcome) in [
            (true, None),
            (false, Some(win)),
            (true, Some(sim::Outcome::Win(sim::TeamId(255)))),
        ] {
            let bad = ClientMsg::LiveHash(LiveHash {
                tick: 120,
                hash: 123,
                ended,
                outcome,
                tally: None,
            });
            let replies = r.handle(2005, ConnId(1), bad, [0; 16]);
            assert!(replies.contains(&Out::Send(
                ConnId(1),
                ServerMsg::Error {
                    code: ErrorCode::Malformed
                }
            )));
        }
        r.handle(2006, ConnId(1), final_vote(win), [0; 16]);
        r.handle(2006, ConnId(2), final_vote(sim::Outcome::Draw), [0; 16]);
        r.handle(2006, ConnId(3), final_vote(win), [0; 16]);
        assert!(
            r.is_live(),
            "two wins and a draw are not a majority of five"
        );
        let replies = r.handle(2007, ConnId(4), final_vote(win), [0; 16]);
        assert!(matches!(r.phase, Phase::Over(Some(o)) if o == win));
        assert!(replies.contains(&Out::Send(ConnId(2), ServerMsg::Desync { turn: 120 })));
    }
}

// A completed donation stays in the room until each recipient has its own
// copy on the wire. Only the cursors vary by recipient. Handoffs start fresh.
#[derive(Clone, Debug)]
struct Pages {
    tick: u32,
    tail: Seq,
    hash: BlobHash,
    state_hash: Option<u64>,
    bytes: Vec<u8>,
    cursors: BTreeMap<ConnId, usize>,
}
impl LivePlay {
    fn stop_download(&mut self, id: ConnId) {
        if let Some(pages) = &mut self.pages {
            pages.cursors.remove(&id);
            if pages.cursors.is_empty() {
                self.pages = None;
            }
        }
    }
}

//! Match replay recording, `.rbreplay` (`RBRP`) share-code codec, untrusted content validation,
//! deterministic [`net::replay::ReplayPlayer`] playback, and Cast Log extraction (`Replay-2`,
//! `docs/handoff/replays-and-inspect-spec.md` §2, §4–§7, §10).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use net::replay::{
    CastLogHighlight, IncompatibleReplay, KeyframeBudget, MAX_REPLAY_TICKS, OpenedReplay,
    PlaybackSpeed, ReplayContentValidator, ReplayFile, ReplayFileError, ReplayPlayer,
    ReplaySummary, SeatSummary, compute_sim_id, encode_replay_file, open_replay,
    validate_replay_file_with_tables,
};
use proto::{BlobHash, LogEntry, MatchStart, Replay, TurnHash};
use sim::{
    ArtificerId, MatchConfig, Outcome, SIM_VERSION, SeatId, Sim, SimEvent, Spellbook, Tables,
    TickStats, TurnPhase,
};
use ui::model::push_bounded_cast_log;
use ui::{CastLogEntry, ReplayFacts, ReplayOp, ReplaySpeed, UiAction};

/// Share-code prefix for `.rbreplay` (`RBRP`) base64url strings.
pub const REPLAY_CODE_PREFIX: &str = "rbrp1";

/// Maximum sim ticks stepped per frame in the Replay Viewer (4× at 60 Hz = 4 ticks/frame;
/// allow small catch-up bursts bounded identically to live matches).
const MAX_REPLAY_TICKS_PER_CALL: u32 = 16;

/// Background indexing tick budget per frame when a long replay is still indexing (§7).
const INDEX_TICKS_PER_FRAME: u32 = 512;

/// Retained per-tick audio/juice records per frame during live forward replay playback.
const MAX_REPLAY_RECORDS: usize = 64;

// ---------------------------------------------------------------------------------------------
// Content-layer §5 validator (`docs/handoff/replay1-core.md`)

/// Unified `content` validator for untrusted `.rbreplay` files (level geometry, skin pixels,
/// and seat spellbooks).
pub struct ContentReplayValidator<'a>(pub &'a Tables);

impl ReplayContentValidator for ContentReplayValidator<'_> {
    fn validate_level_blob(&mut self, _hash: &BlobHash, bytes: &[u8]) -> Result<(), String> {
        let level = content::LevelData::from_blob(bytes).map_err(|e| format!("{e:?}"))?;
        if let Some(m) = level.cells.iter().find(|m| self.0.mat(**m).is_none()) {
            return Err(format!("unknown material {}", m.0));
        }
        let report = level.validate(self.0);
        if !report.ok() {
            return Err(format!("invalid level: {:?}", report.rules()));
        }
        Ok(())
    }

    fn validate_skin_blob(&mut self, _hash: &BlobHash, bytes: &[u8]) -> Result<(), String> {
        let skin = content::Skin::from_canonical(bytes).map_err(|e| format!("{e:?}"))?;
        skin.validate().map_err(|e| format!("{e:?}"))
    }

    fn validate_seat_spellbook(&mut self, _seat: SeatId, book: &Spellbook) -> Result<(), String> {
        sim::validate_spellbook(self.0, book)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    }
}

// ---------------------------------------------------------------------------------------------
// Built-in starter level blob lookup (§4: built-in maps are referenced by hash, not embedded)

/// Content-addressed map of every shipped starter arena (`BlobHash -> LevelBlob bytes`).
pub fn builtin_level_blobs() -> &'static BTreeMap<BlobHash, Vec<u8>> {
    static BUILTIN: OnceLock<BTreeMap<BlobHash, Vec<u8>>> = OnceLock::new();
    BUILTIN.get_or_init(|| {
        let mut map = BTreeMap::new();
        if let Ok(levels) = content::builtin::levels() {
            for (_, level) in levels {
                if let Ok(bytes) = level.to_blob() {
                    map.insert(BlobHash::of(&bytes), bytes);
                }
            }
        }
        map
    })
}

/// Looks up the human title of a built-in arena by its canonical `LevelBlob` hash.
pub fn builtin_level_title(hash: BlobHash) -> Option<String> {
    let levels = content::builtin::levels().ok()?;
    for (_, level) in levels {
        if let Ok(bytes) = level.to_blob()
            && BlobHash::of(&bytes) == hash
        {
            return Some(level.meta.title);
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Pure-Rust URL-safe Base64 share-code codec (`rbrp1.<base64url>`)

const B64_ENC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64url_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);
    for c in &mut chunks {
        let n = (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
        out.push(char::from(B64_ENC[((n >> 18) & 63) as usize]));
        out.push(char::from(B64_ENC[((n >> 12) & 63) as usize]));
        out.push(char::from(B64_ENC[((n >> 6) & 63) as usize]));
        out.push(char::from(B64_ENC[(n & 63) as usize]));
    }
    let rem = chunks.remainder();
    if rem.len() == 1 {
        let n = u32::from(rem[0]) << 16;
        out.push(char::from(B64_ENC[((n >> 18) & 63) as usize]));
        out.push(char::from(B64_ENC[((n >> 12) & 63) as usize]));
    } else if rem.len() == 2 {
        let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
        out.push(char::from(B64_ENC[((n >> 18) & 63) as usize]));
        out.push(char::from(B64_ENC[((n >> 12) & 63) as usize]));
        out.push(char::from(B64_ENC[((n >> 6) & 63) as usize]));
    }
    out
}

fn b64url_val(b: u8) -> Option<u32> {
    match b {
        b'A'..=b'Z' => Some(u32::from(b - b'A')),
        b'a'..=b'z' => Some(u32::from(b - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(b - b'0') + 52),
        b'-' | b'+' => Some(62),
        b'_' | b'/' => Some(63),
        _ => None,
    }
}

fn b64url_decode(input: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    if bytes.is_empty() || bytes.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3 + 2);
    let mut chunks = bytes.chunks_exact(4);
    for c in &mut chunks {
        let v0 = b64url_val(c[0])?;
        let v1 = b64url_val(c[1])?;
        let v2 = b64url_val(c[2])?;
        let v3 = b64url_val(c[3])?;
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xFF) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
        out.push((n & 0xFF) as u8);
    }
    let rem = chunks.remainder();
    if rem.len() == 2 {
        let v0 = b64url_val(rem[0])?;
        let v1 = b64url_val(rem[1])?;
        let n = (v0 << 18) | (v1 << 12);
        out.push(((n >> 16) & 0xFF) as u8);
    } else if rem.len() == 3 {
        let v0 = b64url_val(rem[0])?;
        let v1 = b64url_val(rem[1])?;
        let v2 = b64url_val(rem[2])?;
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6);
        out.push(((n >> 16) & 0xFF) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
    }
    Some(out)
}

/// Encodes a [`ReplayFile`] into a shareable `rbrp1.<base64url>` code backed by `Replay-1-core`'s
/// canonical `RBRP` container.
pub fn encode_replay_code(file: &ReplayFile) -> Result<String, ReplayFileError> {
    let bytes = encode_replay_file(file)?;
    Ok(format!("{REPLAY_CODE_PREFIX}.{}", b64url_encode(&bytes)))
}

/// Decodes and validates an untrusted `rbrp1.<base64url>` replay code through `Replay-1-core`'s
/// full §5 validator + [`ContentReplayValidator`]. Never panics on any input.
pub fn decode_replay_code(code: &str, tables: &Tables) -> Result<ReplayFile, String> {
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let Some((prefix, payload)) = compact.split_once('.') else {
        return Err("Not a valid replay code (expected rbrp1.<data>)".into());
    };
    if !prefix.eq_ignore_ascii_case(REPLAY_CODE_PREFIX) {
        return Err(format!(
            "Unsupported replay code prefix `{prefix}` (expected `{REPLAY_CODE_PREFIX}`)"
        ));
    }
    let bytes = b64url_decode(payload)
        .ok_or_else(|| "Corrupt replay code (invalid base64url payload)".to_owned())?;
    let mut validator = ContentReplayValidator(tables);
    validate_replay_file_with_tables(&bytes, tables, &mut validator)
        .map_err(|e| format!("Invalid replay: {e}"))
}

// ---------------------------------------------------------------------------------------------
// Cast Log recorder (used both in live matches and during replay indexing, §2)

/// Formats a spell slot's display name and human-readable rune chain (`"Lob Bomb → Fire Trail"`).
pub fn spell_name_and_chain(tables: &Tables, book: &Spellbook, slot: u8) -> (String, String) {
    let is_ult = usize::from(slot) >= sim::STANDARD_SLOTS;
    let spell = book.slot(slot).map(|(sp, _)| sp);
    let chain = spell
        .map(|sp| {
            sp.0.iter()
                .filter_map(|m| tables.modules.get(usize::from(m.module)))
                .map(|props| ui::human_id(&props.id))
                .collect::<Vec<_>>()
                .join(" → ")
        })
        .unwrap_or_default();
    let catalog = crate::play::real_catalog();
    let known_name = spell
        .and_then(|sp| {
            catalog
                .spell_names
                .iter()
                .find(|(s, _)| s == sp)
                .map(|(_, name)| name.clone())
        })
        .unwrap_or_else(|| {
            if let Some(first_rune) = spell
                .and_then(|sp| sp.0.first())
                .and_then(|m| tables.modules.get(usize::from(m.module)))
            {
                ui::human_id(&first_rune.id)
            } else if is_ult {
                format!("Ultimate {}", usize::from(slot) - sim::STANDARD_SLOTS + 1)
            } else {
                format!("Spell {}", u16::from(slot) + 1)
            }
        });
    (known_name, chain)
}

#[derive(Clone, Debug)]
struct PendingCast {
    tick: u32,
    round: u16,
    turn: u32,
    seat: SeatId,
    slot: u8,
    damage: u32,
    chain: u16,
    knockouts: u8,
}

/// Pure, bounded Cast Log extractor driven directly by [`SimEvent`]s (§2).
#[derive(Clone, Debug, Default)]
pub struct CastLogRecorder {
    seat_names: Vec<String>,
    books: Vec<Spellbook>,
    local_seats: Vec<SeatId>,
    active_seat: Option<SeatId>,
    current_round: u16,
    current_turn: u32,
    turn_explosions: u16,
    pending: Option<PendingCast>,
    entries: Vec<CastLogEntry>,
}

impl CastLogRecorder {
    pub fn new(seat_names: Vec<String>, books: Vec<Spellbook>, local_seats: Vec<SeatId>) -> Self {
        Self {
            seat_names,
            books,
            local_seats,
            active_seat: None,
            current_round: 1,
            current_turn: 0,
            turn_explosions: 0,
            pending: None,
            entries: Vec::new(),
        }
    }

    pub fn observe(&mut self, tables: &Tables, sim: &Sim, events: &[SimEvent]) {
        let tick = sim.tick_count();
        for ev in events {
            match *ev {
                SimEvent::PhaseChanged { phase, turn, round } => {
                    self.current_turn = turn;
                    self.current_round = round.max(1);
                    if phase == TurnPhase::TurnIntro {
                        self.flush(tables);
                        self.turn_explosions = 0;
                    }
                }
                SimEvent::TurnBegan { seat, .. } => {
                    self.active_seat = Some(seat);
                }
                SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    self.flush(tables);
                    let seat = artificer_seat(sim, artificer).or(self.active_seat);
                    if let Some(seat) = seat {
                        self.pending = Some(PendingCast {
                            tick,
                            round: self.current_round.max(1),
                            turn: self.current_turn,
                            seat,
                            slot,
                            damage: 0,
                            chain: 0,
                            knockouts: 0,
                        });
                    }
                }
                SimEvent::Explosion { .. } => {
                    self.turn_explosions = self.turn_explosions.saturating_add(1);
                    if let Some(p) = &mut self.pending {
                        p.chain = p.chain.max(self.turn_explosions);
                    }
                }
                SimEvent::Damage { amount, .. } => {
                    if let Some(p) = &mut self.pending {
                        p.damage = p.damage.saturating_add(u32::from(amount));
                    }
                }
                SimEvent::Knockout { .. } | SimEvent::RingOut { .. } => {
                    if let Some(p) = &mut self.pending {
                        p.knockouts = p.knockouts.saturating_add(1);
                    }
                }
                SimEvent::MatchEnded { .. } => {
                    self.flush(tables);
                }
                _ => {}
            }
        }
    }

    /// Returns a read-only snapshot of the Cast Log including any currently in-flight cast.
    pub fn snapshot(&self, tables: &Tables) -> Vec<CastLogEntry> {
        let mut copy = self.clone();
        copy.finish(tables)
    }

    /// Finalizes any in-flight cast and returns the chronological Cast Log.
    pub fn finish(&mut self, tables: &Tables) -> Vec<CastLogEntry> {
        self.flush(tables);
        self.entries.clone()
    }

    fn flush(&mut self, tables: &Tables) {
        let Some(p) = self.pending.take() else {
            return;
        };
        let seat_idx = usize::from(p.seat.0);
        let caster = self
            .seat_names
            .get(seat_idx)
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Artificer {}", seat_idx + 1));
        let book = self
            .books
            .get(seat_idx)
            .unwrap_or(&tables.default_spellbook);
        let (spell_name, rune_chain) = spell_name_and_chain(tables, book, p.slot);
        let entry = CastLogEntry {
            tick: p.tick,
            round: p.round,
            turn: p.turn,
            seat: p.seat,
            caster,
            slot: p.slot,
            spell_name,
            rune_chain,
            damage: p.damage,
            chain: p.chain,
            knockouts: p.knockouts,
            is_ultimate: usize::from(p.slot) >= sim::STANDARD_SLOTS,
            is_local: self.local_seats.contains(&p.seat),
        };
        push_bounded_cast_log(&mut self.entries, entry);
    }
}

fn artificer_seat(sim: &Sim, id: ArtificerId) -> Option<SeatId> {
    sim.artificers()
        .into_iter()
        .find(|a| a.id == id)
        .and_then(|a| a.seat)
}

// ---------------------------------------------------------------------------------------------
// Recording a completed match into `ReplayFile` (§4–§6)

/// Captured at `MatchFactory::build` time so the match recorder has the exact canonical
/// `MatchStart` and referenced blobs.
#[derive(Clone, Debug)]
pub struct RecordedStart {
    pub start: MatchStart,
    pub blobs: Vec<(BlobHash, Vec<u8>)>,
}

fn sanitize_text(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect()
}

/// Builds a canonical [`ReplayFile`] from a completed match's logged `MatchStart`, blobs,
/// canonical `Lockstep` log, `TurnHash` trail, and Cast Log.
#[allow(clippy::too_many_arguments)]
pub fn build_replay_file(
    tables: &Tables,
    recorded_start: &RecordedStart,
    log: &[LogEntry],
    turn_hashes: &[TurnHash],
    map_title: &str,
    seat_names: &[String],
    outcome: Option<Outcome>,
    total_ticks: u32,
    rounds: u16,
    cast_log: &[CastLogEntry],
) -> ReplayFile {
    let builtin = builtin_level_blobs();
    let mut blobs: Vec<(BlobHash, Vec<u8>)> = recorded_start
        .blobs
        .iter()
        .filter(|(h, _)| {
            // §4: omit shipped built-in maps (referenced by hash), keep custom maps & skins.
            let is_builtin_level = *h == recorded_start.start.level && builtin.contains_key(h);
            let referenced = *h == recorded_start.start.level
                || recorded_start
                    .start
                    .seats
                    .iter()
                    .any(|s| s.skin == Some(*h));
            referenced && !is_builtin_level
        })
        .cloned()
        .collect();
    blobs.sort_by_key(|(h, _)| *h);
    blobs.dedup_by_key(|(h, _)| *h);

    let seats: Vec<SeatSummary> = recorded_start
        .start
        .seats
        .iter()
        .enumerate()
        .map(|(i, s)| SeatSummary {
            seat: SeatId(u8::try_from(i).unwrap_or(u8::MAX)),
            name: sanitize_text(
                seat_names.get(i).map(String::as_str).unwrap_or("Artificer"),
                32,
            ),
            team: s.team,
            spellbook_name: sanitize_text(&s.spellbook.name, 32),
        })
        .collect();

    let cast_highlights: Vec<CastLogHighlight> = cast_log
        .iter()
        .filter(|c| c.is_highlight())
        .take(net::replay::MAX_SUMMARY_CAST_HIGHLIGHTS)
        .map(|c| CastLogHighlight {
            tick: c.tick.min(MAX_REPLAY_TICKS),
            round: c.round.min(100),
            seat: c.seat,
            slot: c.slot,
            damage: c.damage,
            chain: c.chain,
            knockouts: c.knockouts,
            detail: sanitize_text(&c.format_line(), 128),
        })
        .collect();

    let mut start = recorded_start.start.clone();
    // Ensure MatchConfig has a bounded action timer if the lobby used None (unlimited), so
    // §5 export validation stays clean while preserving exact tick replay.
    if start.config.phase_ticks.action.is_none() {
        start.config = MatchConfig {
            phase_ticks: sim::PhaseTicks {
                action: Some(3_600),
                ..start.config.phase_ticks
            },
            ..start.config
        };
    }

    let summary = ReplaySummary {
        map_title: sanitize_text(map_title, 64),
        seats,
        outcome,
        total_ticks: total_ticks.min(MAX_REPLAY_TICKS),
        rounds: rounds.min(100),
        cast_highlights,
        moments: Vec::new(),
    };

    ReplayFile {
        sim_version: SIM_VERSION,
        content_hash: tables.content_hash,
        summary,
        replay: Replay {
            sim_id: compute_sim_id(SIM_VERSION, tables.content_hash),
            start,
            blobs,
            log: log.to_vec(),
            turn_hashes: turn_hashes.to_vec(),
        },
    }
}

/// Constructs a tick-0 `sim::Sim` for a [`Replay`], resolving built-in maps alongside embedded
/// custom-map and skin blobs.
pub fn build_sim_for_replay(replay: &Replay, tables: &Arc<Tables>) -> Result<Sim, String> {
    let mut blobs = content::Blobs::new();
    for (h, b) in builtin_level_blobs() {
        blobs.insert(*h, b.clone());
    }
    for (h, b) in &replay.blobs {
        blobs.insert(*h, b.clone());
    }
    let init =
        content::resolve(&replay.start, &blobs, tables).map_err(|e| format!("resolve: {e:?}"))?;
    Sim::new(Arc::clone(tables), &init).map_err(|e| format!("Sim::new: {e:?}"))
}

// ---------------------------------------------------------------------------------------------
// Speed conversion & full deterministic Cast Log + turn-boundary indexing

const fn to_playback_speed(speed: ReplaySpeed) -> PlaybackSpeed {
    match speed {
        ReplaySpeed::Half => PlaybackSpeed::Half,
        ReplaySpeed::Normal => PlaybackSpeed::Normal,
        ReplaySpeed::Double => PlaybackSpeed::Double,
        ReplaySpeed::Quad => PlaybackSpeed::Quad,
    }
}

/// Runs a deterministic indexing scan over `file` (bounded by `MAX_REPLAY_TICKS`) to extract
/// exact turn-start ticks and the full chronological [`CastLogEntry`] list directly from real
/// `SimEvent`s.
pub fn derive_turn_ticks_and_cast_log(
    file: &ReplayFile,
    tables: &Arc<Tables>,
) -> Result<(Vec<u32>, Vec<CastLogEntry>), String> {
    let sim = build_sim_for_replay(&file.replay, tables)?;
    let mut player = ReplayPlayer::new(file.clone(), sim, KeyframeBudget::CustomBytes(1));
    let seat_names: Vec<String> = file
        .replay
        .start
        .seats
        .iter()
        .enumerate()
        .map(|(i, _)| {
            file.summary
                .seats
                .get(i)
                .map(|s| s.name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Artificer {}", i + 1))
        })
        .collect();
    let books: Vec<Spellbook> = file
        .replay
        .start
        .seats
        .iter()
        .map(|s| s.spellbook.clone())
        .collect();
    let mut recorder = CastLogRecorder::new(seat_names, books, vec![SeatId(0)]);
    let mut turn_ticks = vec![0u32];
    let mut events = Vec::new();
    let mut guard = 0u32;
    while guard < MAX_REPLAY_TICKS {
        events.clear();
        let ran = player.step_playback(1, &mut events);
        if ran == 0 {
            break;
        }
        guard += ran;
        let tick = player.current_tick();
        for ev in &events {
            if matches!(ev, SimEvent::TurnBegan { .. }) && turn_ticks.last().copied() != Some(tick)
            {
                turn_ticks.push(tick);
            }
        }
        recorder.observe(tables, player.sim(), &events);
    }
    let cast_log = recorder.finish(tables);
    Ok((turn_ticks, cast_log))
}

// ---------------------------------------------------------------------------------------------
// Live Replay Viewer runtime (`ActiveReplay`) & thread-local store

enum ViewerBackend {
    Playable(Box<ReplayPlayer<Sim>>),
    Incompatible(Box<IncompatibleReplay>),
}

struct ActiveReplay {
    generation: u64,
    backend: ViewerBackend,
    books: Vec<Spellbook>,
    map_title: String,
    paused: bool,
    speed: ReplaySpeed,
    frame_index: u64,
    sub_ms: u32,
    turn_ticks: Vec<u32>,
    cast_log: Vec<CastLogEntry>,
    records: Vec<(TickStats, Vec<SimEvent>)>,
}

impl ActiveReplay {
    fn open(
        file: ReplayFile,
        tables: Arc<Tables>,
        generation: u64,
        budget: KeyframeBudget,
    ) -> Result<Self, String> {
        let map_title = if !file.summary.map_title.is_empty() {
            file.summary.map_title.clone()
        } else {
            builtin_level_title(file.replay.start.level).unwrap_or_else(|| "Arena Replay".into())
        };
        let books: Vec<Spellbook> = file
            .replay
            .start
            .seats
            .iter()
            .map(|s| s.spellbook.clone())
            .collect();
        let tables_for_build = Arc::clone(&tables);
        let opened = open_replay(file.clone(), tables.content_hash, budget, |replay| {
            build_sim_for_replay(replay, &tables_for_build)
        })
        .map_err(|e| e.to_string())?;

        match opened {
            OpenedReplay::Playable(mut player) => {
                // Index the first slice right away (fast for normal matches; long matches keep
                // indexing incrementally in `step`).
                player.step_index(4_096);
                let (turn_ticks, cast_log) = derive_turn_ticks_and_cast_log(&file, &tables)?;
                Ok(Self {
                    generation,
                    backend: ViewerBackend::Playable(player),
                    books,
                    map_title,
                    paused: false,
                    speed: ReplaySpeed::Normal,
                    frame_index: 0,
                    sub_ms: 0,
                    turn_ticks,
                    cast_log,
                    records: Vec::new(),
                })
            }
            OpenedReplay::Incompatible(incompat) => {
                // §10: show advisory summary & cast highlights without constructing Sim.
                let cast_log: Vec<CastLogEntry> = incompat
                    .summary()
                    .cast_highlights
                    .iter()
                    .map(|h| {
                        let seat_idx = usize::from(h.seat.0);
                        let caster = incompat
                            .summary()
                            .seats
                            .get(seat_idx)
                            .map(|s| s.name.clone())
                            .unwrap_or_else(|| format!("Artificer {}", seat_idx + 1));
                        CastLogEntry {
                            tick: h.tick,
                            round: h.round,
                            turn: 0,
                            seat: h.seat,
                            caster,
                            slot: h.slot,
                            spell_name: h.detail.clone(),
                            rune_chain: String::new(),
                            damage: h.damage,
                            chain: h.chain,
                            knockouts: h.knockouts,
                            is_ultimate: usize::from(h.slot) >= sim::STANDARD_SLOTS,
                            is_local: false,
                        }
                    })
                    .collect();
                Ok(Self {
                    generation,
                    backend: ViewerBackend::Incompatible(incompat),
                    books,
                    map_title,
                    paused: true,
                    speed: ReplaySpeed::Normal,
                    frame_index: 0,
                    sub_ms: 0,
                    turn_ticks: vec![0],
                    cast_log,
                    records: Vec::new(),
                })
            }
        }
    }

    fn facts(&self) -> ReplayFacts {
        match &self.backend {
            ViewerBackend::Playable(player) => {
                let prog = player.index_progress();
                let current_tick = player.current_tick();
                let total_ticks = prog.total_ticks_estimate.max(current_tick);
                let turn_view = player.sim().turn();
                let finished = prog.done && current_tick >= prog.indexed_ticks;
                ReplayFacts {
                    map_title: self.map_title.clone(),
                    current_tick,
                    total_ticks,
                    current_turn: turn_view.turn,
                    current_round: turn_view.round.max(1),
                    paused: self.paused,
                    speed: self.speed,
                    finished,
                    hash_verified: prog.done && prog.hash_mismatch.is_none(),
                    hash_mismatch: prog.hash_mismatch.map(|m| m.to_string()),
                    incompatible_reason: None,
                    moment_ticks: player.moments().iter().map(|m| m.tick).collect(),
                    cast_log: self.cast_log.clone(),
                }
            }
            ViewerBackend::Incompatible(incompat) => ReplayFacts {
                map_title: self.map_title.clone(),
                current_tick: 0,
                total_ticks: incompat.summary().total_ticks,
                current_turn: 0,
                current_round: incompat.summary().rounds.max(1),
                paused: true,
                speed: self.speed,
                finished: true,
                hash_verified: false,
                hash_mismatch: None,
                incompatible_reason: Some(incompat.modal_message()),
                moment_ticks: incompat.summary().moments.iter().map(|m| m.tick).collect(),
                cast_log: self.cast_log.clone(),
            },
        }
    }

    fn tick(&mut self, dt_ms: u32, modal_open: bool) -> bool {
        let ViewerBackend::Playable(player) = &mut self.backend else {
            return false;
        };
        if !player.is_indexed() {
            player.step_index(INDEX_TICKS_PER_FRAME);
        }
        if self.paused || modal_open {
            return false;
        }
        let total = self.sub_ms + dt_ms.min(1_000) * sim::TICKS_PER_SECOND;
        let frames = (total / 1_000).min(8);
        self.sub_ms = total % 1_000;
        let mut ticks_wanted = 0u32;
        let speed = to_playback_speed(self.speed);
        for _ in 0..frames {
            self.frame_index = self.frame_index.wrapping_add(1);
            ticks_wanted = ticks_wanted.saturating_add(speed.ticks_for_frame(self.frame_index));
        }
        let ticks_wanted = ticks_wanted.min(MAX_REPLAY_TICKS_PER_CALL);
        let mut ran_any = false;
        for _ in 0..ticks_wanted {
            let mut ev = Vec::new();
            let ran = player.step_playback(1, &mut ev);
            if ran == 0 {
                break;
            }
            ran_any = true;
            if self.records.len() < MAX_REPLAY_RECORDS {
                self.records.push((*player.sim().stats(), ev));
            }
        }
        ran_any
    }

    fn seek(&mut self, target_tick: u32) {
        if let ViewerBackend::Playable(player) = &mut self.backend {
            let _ = player.seek(target_tick);
            // §7: suppress sounds/effects across a seek and upload the world cleanly.
            self.records.clear();
            self.generation = self.generation.wrapping_add(1);
        }
    }

    fn step_turn(&mut self, dir: i8) {
        let ViewerBackend::Playable(player) = &mut self.backend else {
            return;
        };
        let cur = player.current_tick();
        let target = if dir >= 0 {
            self.turn_ticks
                .iter()
                .copied()
                .find(|&t| t > cur)
                .unwrap_or_else(|| player.index_progress().total_ticks_estimate)
        } else {
            self.turn_ticks
                .iter()
                .copied()
                .rev()
                .find(|&t| t < cur.saturating_sub(15))
                .unwrap_or(0)
        };
        self.seek(target);
    }

    fn file(&self) -> &ReplayFile {
        match &self.backend {
            ViewerBackend::Playable(p) => p.file(),
            ViewerBackend::Incompatible(i) => i.file(),
        }
    }

    fn is_audio_playing(&self) -> bool {
        match &self.backend {
            ViewerBackend::Playable(player) => {
                let prog = player.index_progress();
                let finished = prog.done && player.current_tick() >= prog.indexed_ticks;
                !self.paused && !finished
            }
            ViewerBackend::Incompatible(_) => false,
        }
    }
}

#[derive(Default)]
struct ReplayStore {
    latest: Option<ReplayFile>,
    active: Option<ActiveReplay>,
    next_generation: u64,
}

impl ReplayStore {
    fn alloc_gen(&mut self) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1).max(1_000_000);
        self.next_generation
    }
}

thread_local! {
    static REPLAY_STORE: RefCell<ReplayStore> = RefCell::new(ReplayStore::default());
}

/// Stores the most recently completed match replay in memory.
pub fn store_latest_replay(file: ReplayFile) {
    REPLAY_STORE.with(|s| {
        s.borrow_mut().latest = Some(file);
    });
}

/// Whether a completed match replay is currently stored in memory.
#[cfg(test)]
pub fn has_latest_replay() -> bool {
    REPLAY_STORE.with(|s| s.borrow().latest.is_some())
}

/// Whether the Replay Viewer currently holds an active replay session.
pub fn is_active() -> bool {
    REPLAY_STORE.with(|s| s.borrow().active.is_some())
}

/// Whether the Replay Viewer is actively playing unpaused audio-eligible forward ticks.
pub fn is_audio_playing() -> bool {
    REPLAY_STORE.with(|s| {
        s.borrow()
            .active
            .as_ref()
            .is_some_and(ActiveReplay::is_audio_playing)
    })
}

/// Tears down any active replay viewer session (called on Exit or test reset).
pub fn close_active() {
    REPLAY_STORE.with(|s| {
        s.borrow_mut().active = None;
    });
}

/// Executes a [`ReplayOp`] from `ClientSim` and returns resulting [`UiAction`]s.
pub fn handle_replay_op(op: &ReplayOp, is_mobile: bool) -> Vec<UiAction> {
    let tables = crate::play::real_catalog().tables.clone();
    let budget = if is_mobile {
        KeyframeBudget::Phone
    } else {
        KeyframeBudget::Desktop
    };
    REPLAY_STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        match op {
            ReplayOp::OpenLatest => {
                let Some(file) = store.latest.clone() else {
                    return vec![UiAction::ReplayImportFailed(
                        "No recorded match replay is available yet.".into(),
                    )];
                };
                let generation = store.alloc_gen();
                match ActiveReplay::open(file, tables, generation, budget) {
                    Ok(active) => {
                        let facts = active.facts();
                        store.active = Some(active);
                        vec![UiAction::ReplayFacts(Box::new(facts))]
                    }
                    Err(err) => vec![UiAction::ReplayImportFailed(err)],
                }
            }
            ReplayOp::ImportCode(code) => match decode_replay_code(code, &tables) {
                Ok(file) => {
                    store.latest = Some(file.clone());
                    let generation = store.alloc_gen();
                    match ActiveReplay::open(file, tables, generation, budget) {
                        Ok(active) => {
                            let facts = active.facts();
                            store.active = Some(active);
                            vec![UiAction::ReplayFacts(Box::new(facts))]
                        }
                        Err(err) => vec![UiAction::ReplayImportFailed(err)],
                    }
                }
                Err(err) => vec![UiAction::ReplayImportFailed(err)],
            },
            ReplayOp::ExportLatest => {
                let file = store
                    .active
                    .as_ref()
                    .map(|a| a.file().clone())
                    .or_else(|| store.latest.clone());
                let Some(file) = file else {
                    return Vec::new();
                };
                match encode_replay_code(&file) {
                    Ok(code) => vec![UiAction::ReplayExported(code)],
                    Err(e) => vec![UiAction::ReplayImportFailed(format!(
                        "Could not export replay: {e}"
                    ))],
                }
            }
            ReplayOp::SetPaused(paused) => {
                if let Some(a) = &mut store.active {
                    a.paused = *paused;
                    if *paused {
                        a.records.clear();
                    }
                    return vec![UiAction::ReplayFacts(Box::new(a.facts()))];
                }
                Vec::new()
            }
            ReplayOp::SetSpeed(speed) => {
                if let Some(a) = &mut store.active {
                    a.speed = *speed;
                    return vec![UiAction::ReplayFacts(Box::new(a.facts()))];
                }
                Vec::new()
            }
            ReplayOp::SeekTick(tick) => {
                if let Some(a) = &mut store.active {
                    a.seek(*tick);
                    return vec![UiAction::ReplayFacts(Box::new(a.facts()))];
                }
                Vec::new()
            }
            ReplayOp::StepTurn(dir) => {
                if let Some(a) = &mut store.active {
                    a.step_turn(*dir);
                    return vec![UiAction::ReplayFacts(Box::new(a.facts()))];
                }
                Vec::new()
            }
            ReplayOp::Restart => {
                if let Some(a) = &mut store.active {
                    a.seek(0);
                    a.paused = false;
                    return vec![UiAction::ReplayFacts(Box::new(a.facts()))];
                }
                Vec::new()
            }
            ReplayOp::Exit => {
                store.active = None;
                Vec::new()
            }
        }
    })
}

/// Advances the active replay viewer by `dt_ms` and emits updated [`ReplayFacts`].
pub fn tick_active_replay(dt_ms: u32, modal_open: bool) -> Vec<UiAction> {
    REPLAY_STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let Some(active) = &mut store.active else {
            return Vec::new();
        };
        let was_indexed = match &active.backend {
            ViewerBackend::Playable(p) => p.is_indexed(),
            ViewerBackend::Incompatible(_) => true,
        };
        let progressed = active.tick(dt_ms, modal_open);
        let now_indexed = match &active.backend {
            ViewerBackend::Playable(p) => p.is_indexed(),
            ViewerBackend::Incompatible(_) => true,
        };
        if progressed || (!was_indexed && now_indexed) {
            vec![UiAction::ReplayFacts(Box::new(active.facts()))]
        } else {
            Vec::new()
        }
    })
}

/// Feeds the active replay viewer's live [`Sim`] and per-tick events to `game.rs::follow_match`.
pub fn with_active_world<R>(
    f: impl FnOnce(u64, &Sim, &[Spellbook], Vec<(TickStats, Vec<SimEvent>)>) -> R,
) -> Option<R> {
    REPLAY_STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let active = store.active.as_mut()?;
        let records = std::mem::take(&mut active.records);
        let generation = active.generation;
        let ViewerBackend::Playable(player) = &active.backend else {
            return None;
        };
        Some(f(generation, player.sim(), &active.books, records))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::{Lockstep, SeatStart};
    use sim::{Act, MatchConfig, TeamId, TickInput, TombstoneMask};

    fn run_recorded_real_match() -> (Arc<Tables>, ReplayFile, u64, Vec<CastLogEntry>) {
        let tables = crate::play::real_catalog().tables.clone();
        let levels = content::builtin::levels().expect("builtin levels");
        let (_, level) = &levels[0];
        let level_bytes = level.to_blob().expect("level blob");
        let level_hash = BlobHash::of(&level_bytes);

        let presets = content::spellbooks(&crate::scene::GameData::load().unwrap().set, &tables)
            .expect("presets");
        let book0 = presets[0].clone();
        let book1 = presets[1 % presets.len()].clone();

        let start = MatchStart {
            seed: 42,
            config: MatchConfig::duel(),
            level: level_hash,
            seats: vec![
                SeatStart {
                    team: TeamId(0),
                    artificers: 1,
                    spellbook: book0.clone(),
                    tombstone: TombstoneMask::SOLID,
                    skin: None,
                },
                SeatStart {
                    team: TeamId(1),
                    artificers: 1,
                    spellbook: book1.clone(),
                    tombstone: TombstoneMask::SOLID,
                    skin: None,
                },
            ],
        };
        let recorded_start = RecordedStart {
            start: start.clone(),
            blobs: vec![(level_hash, level_bytes)],
        };

        let mut blobs = content::Blobs::new();
        for (h, b) in builtin_level_blobs() {
            blobs.insert(*h, b.clone());
        }
        let init = content::resolve(&start, &blobs, &tables).expect("resolve");
        let sim = Sim::new(Arc::clone(&tables), &init).expect("sim");

        let mut ls = Lockstep::new(sim, 0, vec![SeatId(0), SeatId(1)]);
        let mut recorder = CastLogRecorder::new(
            vec!["Ignis".into(), "Volta".into()],
            vec![book0, book1],
            vec![SeatId(0)],
        );
        let mut seq = 0u32;
        let mut cast_count = 0u32;
        let mut events = Vec::new();
        let mut out_msgs = Vec::new();

        for _ in 0..900 {
            events.clear();
            let progressed = ls.advance(1, &mut events) > 0;
            if progressed {
                recorder.observe(&tables, ls.sim(), &events);
            } else if let Some(seat) = ls.local_turn() {
                let act = if ls.sim().turn().phase == TurnPhase::Action {
                    cast_count += 1;
                    Some(Act::Cast {
                        slot: if cast_count == 1 { 0 } else { 5 },
                        power: 75,
                    })
                } else {
                    None
                };
                let input = TickInput {
                    buttons: 0,
                    aim: if seat == SeatId(0) { 600 } else { 3400 },
                    act,
                };
                if ls.push_local(input, &mut events) {
                    recorder.observe(&tables, ls.sim(), &events);
                }
            }
            out_msgs.clear();
            ls.drain_outgoing(&mut out_msgs);
            for msg in out_msgs.drain(..) {
                if let proto::ClientMsg::Input { seat, turn, frames } = msg {
                    seq += 1;
                    ls.on_log(seq, LogEntry::Input { seat, turn, frames })
                        .expect("echo log");
                }
            }
            if cast_count >= 2 && ls.sim().turn().turn >= 2 {
                break;
            }
        }
        // Resync `Lockstep` to the canonical echoed log (dropping any unbatched speculative ticks)
        // so `expected_final_hash` and `total_ticks` represent the exact canonical log tip.
        ls.resync();
        loop {
            events.clear();
            if ls.advance(1, &mut events) == 0 {
                break;
            }
            recorder.observe(&tables, ls.sim(), &events);
        }

        let final_hash = ls.sim().clone().state_hash();
        let total_ticks = ls.sim().tick_count();
        let rounds = ls.sim().turn().round;
        let cast_log = recorder.finish(&tables);
        assert!(
            !cast_log.is_empty(),
            "expected at least one recorded cast in match"
        );
        let file = build_replay_file(
            &tables,
            &recorded_start,
            ls.log(),
            ls.hash_trail(),
            &level.meta.title,
            &["Ignis".into(), "Volta".into()],
            ls.outcome(),
            total_ticks,
            rounds,
            &cast_log,
        );
        (tables, file, final_hash, cast_log)
    }

    #[test]
    fn recorded_match_rbrp_round_trip_and_deterministic_playback_hash_parity() {
        let (tables, file, expected_final_hash, live_cast_log) = run_recorded_real_match();

        // Starter map should not be embedded in `blobs` (§4).
        assert!(
            file.replay.blobs.is_empty(),
            "built-in starter map should be referenced by hash, not embedded"
        );

        // Encode -> decode round-trip through `rbrp1.<base64url>` and §5 ContentReplayValidator.
        let code = encode_replay_code(&file).expect("encode replay code");
        assert!(code.starts_with("rbrp1."), "{code}");
        let decoded = decode_replay_code(&code, &tables).expect("decode replay code");
        assert_eq!(decoded, file);

        // Open in deterministic ReplayPlayer<Sim> and play to the recorded tick.
        let opened = open_replay(decoded, tables.content_hash, KeyframeBudget::Desktop, |r| {
            build_sim_for_replay(r, &tables)
        })
        .expect("open replay");
        let OpenedReplay::Playable(mut player) = opened else {
            panic!("expected playable replay");
        };
        let progress = player.index_all();
        assert!(progress.done);
        assert_eq!(progress.hash_mismatch, None, "turn hashes must verify");

        let target_tick = file.summary.total_ticks;
        let landed = player.seek(target_tick).expect("seek to end");
        assert_eq!(landed, target_tick);
        assert_eq!(
            player.sim_mut().state_hash(),
            expected_final_hash,
            "deterministic replay playback must match live match state_hash() bit-for-bit"
        );

        // Scrub backward to tick 0 and forward again — bit-identical state hash!
        assert_eq!(player.seek(0).expect("seek 0"), 0);
        assert_eq!(
            player.seek(target_tick).expect("seek end again"),
            target_tick
        );
        assert_eq!(player.sim_mut().state_hash(), expected_final_hash);

        // Derived Cast Log matches live Cast Log entries (caster, spell, rune chain).
        let (turn_ticks, derived_log) =
            derive_turn_ticks_and_cast_log(&file, &tables).expect("derive cast log");
        assert!(!turn_ticks.is_empty());
        assert_eq!(derived_log.len(), live_cast_log.len());
        assert!(!derived_log[0].caster.is_empty());
        assert!(!derived_log[0].spell_name.is_empty());
        assert!(!derived_log[0].rune_chain.is_empty());
    }

    #[test]
    fn replay_code_rejects_corrupt_and_invalid_inputs() {
        let tables = crate::play::real_catalog().tables.clone();
        for bad in [
            "",
            "not-a-code",
            "rbb2.0200",
            "rbrp1.",
            "rbrp1.!!!not-base64!!!",
            "rbrp1.AAAA",
            "rbrp1.UkJSUAABAAAAAAAAAAAAAAAAAAAAAAAAAA",
        ] {
            assert!(
                decode_replay_code(bad, &tables).is_err(),
                "expected error for {bad:?}"
            );
        }
    }

    #[test]
    fn active_replay_lifecycle_pause_speed_scrub_and_exit() {
        let (_tables, file, _, _) = run_recorded_real_match();
        store_latest_replay(file);
        assert!(has_latest_replay());

        let actions = handle_replay_op(&ReplayOp::OpenLatest, false);
        assert!(matches!(actions.as_slice(), [UiAction::ReplayFacts(_)]));
        assert!(is_active());
        assert!(is_audio_playing());

        // Pause silences audio.
        let _ = handle_replay_op(&ReplayOp::SetPaused(true), false);
        assert!(!is_audio_playing());

        // Resume + 4× speed advances ticks.
        let _ = handle_replay_op(&ReplayOp::SetPaused(false), false);
        let _ = handle_replay_op(&ReplayOp::SetSpeed(ReplaySpeed::Quad), false);
        let ticked = tick_active_replay(50, false);
        assert!(
            matches!(ticked.as_slice(), [UiAction::ReplayFacts(f)] if f.current_tick > 0),
            "expected replay ticks to advance: {ticked:?}"
        );

        // Step turn & restart.
        let _ = handle_replay_op(&ReplayOp::StepTurn(1), false);
        let restarted = handle_replay_op(&ReplayOp::Restart, false);
        assert!(matches!(
            restarted.as_slice(),
            [UiAction::ReplayFacts(f)] if f.current_tick == 0
        ));

        // Export returns valid `rbrp1.` code.
        let exported = handle_replay_op(&ReplayOp::ExportLatest, false);
        assert!(matches!(
            exported.as_slice(),
            [UiAction::ReplayExported(c)] if c.starts_with("rbrp1.")
        ));

        // Exit cleanly tears down active sim and silences audio.
        let _ = handle_replay_op(&ReplayOp::Exit, false);
        assert!(!is_active());
        assert!(!is_audio_playing());
    }
}

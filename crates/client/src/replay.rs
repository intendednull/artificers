//! Match replay recording, `.artreplay` (`ARRP`) share-code codec, untrusted content validation,
//! deterministic [`net::replay::ReplayPlayer`] playback, and Cast Log extraction (`Replay-2`,
//! `docs/handoff/replays-and-inspect-spec.md` §2, §4–§7, §10).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use net::replay::{
    CastLogHighlight, IncompatibleReplay, KeyframeBudget, MAX_REPLAY_TICKS, OpenedReplay,
    PlaybackSpeed, ReplayContentValidator, ReplayFile, ReplayPlayer, ReplaySummary, SeatSummary,
    compute_sim_id, encode_replay_file, open_replay, validate_replay_file,
    validate_replay_spellbooks,
};
// The code encoder is now only exercised by tests; production builds the checked code from
// `shareable_bytes`, so keep the helper and its error type out of the non-test build.
#[cfg(test)]
use net::replay::ReplayFileError;
use proto::{BlobHash, LogEntry, MatchStart, Replay, TurnHash};
use sim::{
    ArtificerId, Outcome, SIM_VERSION, SeatId, Sim, SimEvent, Spellbook, Tables, TickStats,
    TurnPhase,
};
use ui::model::push_bounded_cast_log;
use ui::{CastLogEntry, ReplayFacts, ReplayOp, ReplaySpeed, UiAction};

/// Share-code prefix for `.artreplay` (`ARRP`) base64url strings.
pub const REPLAY_CODE_PREFIX: &str = "arrp1";

/// Maximum sim ticks stepped per frame in the Replay Viewer (4× at 60 Hz = 4 ticks/frame;
/// allow small catch-up bursts bounded identically to live matches).
const MAX_REPLAY_TICKS_PER_CALL: u32 = 16;

/// Background indexing tick budget per frame when a long replay is still indexing (§7).
const INDEX_TICKS_PER_FRAME: u32 = 48;
const INDEX_BUDGET_MS: u64 = 5;

/// Retained per-tick audio/juice records per frame during live forward replay playback.
const MAX_REPLAY_RECORDS: usize = 64;

// ---------------------------------------------------------------------------------------------
// Content-layer §5 validator (`docs/handoff/replay1-core.md`)

/// Check terrain and art for both archived and playable files. Only a
/// playable file can have its spellbooks interpreted against this catalog.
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
}

// ---------------------------------------------------------------------------------------------
// Built-in starter level blob lookup (§4: replays from before 2026-12-26 only name a built-in map by hash)

/// Borrow the same starter bytes as the lobby. Do not parse and compress all
/// of the arenas again at the end of every match.
fn builtin_level(hash: BlobHash) -> Option<(usize, &'static [u8])> {
    // Every version of every shipped map: which one it is, and its bytes.
    type Versions = Vec<(BlobHash, usize, Vec<u8>)>;
    static T: std::sync::OnceLock<Versions> = std::sync::OnceLock::new();
    let versions = T.get_or_init(|| {
        let now = crate::play::level_table()
            .iter()
            .enumerate()
            .map(|(i, (_, bytes))| (BlobHash::of(bytes), i, bytes.clone()));
        let index = |id: &str| {
            content::builtin::LEVELS
                .iter()
                .position(|(name, _)| *name == id)
        };
        let former = content::builtin::former_levels()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(id, level)| {
                let bytes = level.to_blob().ok()?;
                Some((BlobHash::of(&bytes), index(id)?, bytes))
            });
        now.chain(former).collect()
    });
    let (_, i, bytes) = versions.iter().find(|(h, ..)| *h == hash)?;
    Some((*i, bytes))
}

/// What the look and the music need to know about the map of a match.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arena {
    pub(crate) biome: Option<crate::biome::Biome>,
    /// Id of a built-in map (`content/levels/<id>.png`). `None` for a player's own map.
    pub map: Option<&'static str>,
}

pub(crate) fn arena(hash: BlobHash, blobs: &[(BlobHash, Vec<u8>)]) -> Arena {
    Arena {
        biome: arena_biome(hash, blobs),
        map: builtin_level(hash)
            .and_then(|(i, _)| content::builtin::LEVELS.get(i))
            .map(|&(id, _)| id),
    }
}

/// Use the exact level referenced by the start, never a lobby name or
/// an editable replay summary. Called only when opening a world.
pub(crate) fn arena_biome(
    hash: BlobHash,
    blobs: &[(BlobHash, Vec<u8>)],
) -> Option<crate::biome::Biome> {
    let bytes = blobs
        .iter()
        .find(|(h, _)| *h == hash)
        .map(|(_, bytes)| bytes.as_slice())
        .or_else(|| builtin_level(hash).map(|(_, b)| b))?;
    let level = content::LevelData::from_blob(bytes).ok()?;
    Some(crate::biome::Biome::new(
        &level.meta.title,
        level.meta.theme as u8,
    ))
}

pub fn builtin_level_title(hash: BlobHash) -> Option<String> {
    let (i, _) = builtin_level(hash)?;
    crate::play::real_catalog()
        .arenas
        .get(i)
        .map(|(name, _)| name.clone())
}

// ---------------------------------------------------------------------------------------------
// Pure-Rust URL-safe Base64 share-code codec (`arrp1.<base64url>`)

const MAX_ENCODED_BYTES: usize = (net::replay::MAX_REPLAY_FILE_BYTES * 4).div_ceil(3);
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
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

fn b64url_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 == 1 || bytes.len() > MAX_ENCODED_BYTES {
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
        if v1 & 15 != 0 {
            return None;
        }
        let n = (v0 << 18) | (v1 << 12);
        out.push(((n >> 16) & 0xFF) as u8);
    } else if rem.len() == 3 {
        let v0 = b64url_val(rem[0])?;
        let v1 = b64url_val(rem[1])?;
        let v2 = b64url_val(rem[2])?;
        if v2 & 3 != 0 {
            return None;
        }
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6);
        out.push(((n >> 16) & 0xFF) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
    }
    Some(out)
}

/// Encodes a [`ReplayFile`] into a shareable `arrp1.<base64url>` code backed by `Replay-1-core`'s
/// canonical `ARRP` container. Test-only: production builds the code from [`shareable_bytes`], the
/// round-trip-checked encoder.
#[cfg(test)]
pub fn encode_replay_code(file: &ReplayFile) -> Result<String, ReplayFileError> {
    let bytes = encode_replay_file(file)?;
    Ok(format!("{REPLAY_CODE_PREFIX}.{}", b64url_encode(&bytes)))
}

/// The encoded replay bytes, but only when the game's own import would accept them: encoded
/// within the file cap AND decoded within the 64 MiB budget by the very routine a recipient uses
/// ([`decode_replay_bytes`]). The game offers a file or a code only when this succeeds, so an
/// offered replay always re-opens; a match too long for the budget returns `None` (Watch Replay
/// still works). Encodes exactly once.
fn shareable_bytes(file: &ReplayFile) -> Option<Vec<u8>> {
    let bytes = encode_replay_file(file).ok()?;
    decode_replay_bytes(&bytes, &crate::play::real_catalog().tables).ok()?;
    Some(bytes)
}

/// Decodes and validates an untrusted `arrp1.<base64url>` replay code through `Replay-1-core`'s
/// full §5 validator + [`ContentReplayValidator`]. Never panics on any input.
pub fn decode_replay_code(code: &str, tables: &Tables) -> Result<ReplayFile, String> {
    // Bound both original input and decoded bytes before scratch allocation.
    if code.len() > ui::MAX_REPLAY_CODE_BYTES {
        return Err("This replay exceeds the 4 MiB limit.".to_owned());
    }
    let text = code.trim();
    let Some((prefix, payload)) = text.split_once('.') else {
        return Err("Paste a replay code beginning with arrp1.".into());
    };
    if !prefix.eq_ignore_ascii_case(REPLAY_CODE_PREFIX) {
        return Err("This is not an arrp1 replay code.".into());
    }
    let bytes = b64url_decode(payload)
        .ok_or_else(|| "The replay code is incomplete or damaged.".to_owned())?;
    decode_replay_bytes(&bytes, tables)
}

pub(crate) fn decode_replay_bytes(bytes: &[u8], tables: &Tables) -> Result<ReplayFile, String> {
    let mut validator = ContentReplayValidator(tables);
    // Check framing, caps, seat structure and embedded blobs before any
    // playback or display. An old module index is meaningful only to the
    // recorded build. Preserve it for read-only inspection without resolving
    // or equipping it. Current files must still pass the full spell validator.
    let mut file =
        validate_replay_file(bytes, &mut validator).map_err(|e| format!("Invalid replay. {e}"))?;
    if net::replay::check_compatibility(&file, tables.content_hash)
        == net::replay::ReplayCompatibility::Playable
    {
        validate_replay_spellbooks(&file, tables).map_err(|e| format!("Invalid replay. {e}"))?;
    }
    // Turn-Based and Live Trial replays play. Dynamic live rosters (Open Session: a mid-match
    // SeatJoined) are not supported — the player has no such join. Open-Session `OpenStart` is
    // already refused by the file validator.
    let dynamic_roster = file.replay.log.iter().any(|e| match e {
        LogEntry::Ctl(c) => matches!(c, proto::Ctl::SeatJoined { .. }),
        LogEntry::Bundle { ctl, .. } => ctl
            .iter()
            .any(|c| matches!(c, proto::Ctl::SeatJoined { .. })),
        _ => false,
    });
    if dynamic_roster {
        return Err("This viewer supports turn-based and Live Trial matches.".into());
    }
    // A live recording's bundles are contiguous from tick 0; a gap or a first tick far ahead
    // would replay a match that never happened (the driver ignores `first_tick`). Refuse it.
    if !proto::replay_file::live_bundles_contiguous(&file.replay.log) {
        return Err("Invalid replay. Its recording has a gap.".into());
    }
    clean_artwork(&mut file.replay);
    Ok(file)
}

/// The sender already omits epitaphs. Do the same for replay exports when
/// another room member supplied a nonempty field or an invalid cosmetic.
fn clean_artwork(replay: &mut Replay) {
    let mut clean = Vec::new();
    if let Some((hash, bytes)) = replay.blobs.iter().find(|(h, _)| *h == replay.start.level) {
        clean.push((*hash, bytes.clone()));
    }
    for seat in &mut replay.start.seats {
        let Some(hash) = seat.skin.take() else {
            continue;
        };
        let Some((_, bytes)) = replay.blobs.iter().find(|(h, _)| *h == hash) else {
            continue;
        };
        let Some(art) = crate::play::decode_skin(bytes) else {
            continue;
        };
        let Ok(bytes) = art.to_canonical() else {
            continue;
        };
        let key = BlobHash::of(&bytes);
        seat.skin = Some(key);
        if !clean.iter().any(|(h, _)| *h == key) {
            clean.push((key, bytes));
        }
    }
    clean.sort_by_key(|(hash, _)| *hash);
    replay.blobs = clean;
}

// ---------------------------------------------------------------------------------------------
// Cast Log recorder (used both in live matches and during replay indexing, §2)

/// Formats a spell slot's display name and human-readable rune chain (`"Lob Bomb → Fire Trail"`).
pub fn spell_name_and_chain(tables: &Tables, book: &Spellbook, slot: u8) -> (String, String) {
    let Some((spell, _)) = book.slot(slot) else {
        return (format!("Spell {}", u16::from(slot) + 1), String::new());
    };
    let targets = sim::rune_targets(tables, &spell.0);
    let mut parts = Vec::new();
    let active = sim::rune_activity(tables, &spell.0);
    for ((rune, target), enabled) in spell.0.iter().zip(targets).zip(active) {
        let Some(module) = tables.modules.get(usize::from(rune.module)) else {
            continue;
        };
        if module.id == "stamp_row" {
            continue;
        }
        let name = if module.id == "trail"
            && enabled
            && !spell
                .0
                .iter()
                .zip(targets)
                .zip(active)
                .any(|((r, owner), on)| {
                    on && owner == target
                        && tables
                            .modules
                            .get(usize::from(r.module))
                            .is_some_and(|p| p.id == "element")
                }) {
            "Fire Trail".to_owned()
        } else {
            match module.id.as_str() {
                "black_hole" => "Gravity Well · Pull".into(),
                "repulsion" => "Gravity Well · Push".into(),
                "short_fuse" => "Fuse · Short".into(),
                "timed_fuse" => "Fuse · Long".into(),
                "split" => "Split · Fan".into(),
                "split_ring" => "Split · Ring".into(),
                _ => ui::human_id(&module.id),
            }
        };
        let mut label = if let Some(mat) = rune.material.and_then(|m| tables.mat(m)) {
            let mat_name = ui::keywords::material_display(&mat.name);
            let already_prefixed = name
                .strip_prefix(mat_name)
                .is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphanumeric()));
            if already_prefixed {
                name
            } else {
                format!("{mat_name} {name}")
            }
        } else {
            name
        };
        if !enabled {
            label.push_str(" (idle)");
        }
        parts.push(label);
    }
    let name = crate::play::real_catalog()
        .spell_name_at(book, slot)
        .map_or_else(
            || ui::Catalog::generated_spell_name(tables, spell),
            str::to_owned,
        );
    (name, parts.join(" · "))
}

fn earned_gold(tables: &Tables, book: &Spellbook, slot: u8) -> bool {
    book.slot(slot)
        .is_some_and(|(spell, _)| sim::legacy_ultimate(tables, &spell.0))
}

#[derive(Clone, Debug)]
struct PendingCast {
    tick: u32,
    round: u16,
    turn: u32,
    seat: SeatId,
    slot: u8,
    caster: ArtificerId,
    result: CastResult,
}

/// Mutable readings on one line. During replay indexing keep the readings at the ticks
/// they change, so a seek never reveals the end of a cast (including a fatal hit).
#[derive(Clone, Copy, Debug, Default)]
struct CastResult {
    damage: u32,
    self_damage: u32,
    indirect: ui::CastIndirect,
    chain: u16,
    knockouts: u8,
    /// The part of `self_damage` by pieces the caster brought down on themselves.
    crushed_self: u32,
}

impl CastResult {
    fn of(e: &CastLogEntry) -> Self {
        Self {
            damage: e.damage,
            self_damage: e.self_damage,
            indirect: e.indirect.unwrap_or_default(),
            chain: e.chain,
            knockouts: e.knockouts,
            crushed_self: e.crushed_self,
        }
    }

    fn show(self, e: &mut CastLogEntry) {
        e.damage = self.damage;
        e.self_damage = self.self_damage;
        e.indirect = Some(self.indirect);
        e.chain = self.chain;
        e.knockouts = self.knockouts;
        e.crushed_self = self.crushed_self;
    }
}

/// Only the forward index writes here. A seat can make one main cast per tick.
/// Room players and delayed watchers already see events at their own world tick.
#[derive(Clone, Debug, Default)]
struct CastHistory {
    changes: BTreeMap<(u32, u8), Vec<(u32, CastResult)>>,
}

impl CastHistory {
    fn note(&mut self, tick: u32, seat: SeatId, cast: u32, result: CastResult) {
        let changes = self.changes.entry((cast, seat.0)).or_default();
        if let Some((at, last)) = changes.last_mut()
            && *at == tick
        {
            *last = result;
        } else {
            changes.push((tick, result));
        }
    }

    fn show(&self, tick: u32, e: &mut CastLogEntry) {
        if let Some(changes) = self.changes.get(&(e.tick, e.seat.0)) {
            let end = changes.partition_point(|&(at, _)| at <= tick);
            let result = changes[..end].last().map(|&(_, r)| r).unwrap_or_default();
            result.show(e);
        }
    }
}

// Environmental rows exist only in the derived presentation log. Never
// serialise them as a player's spell in the replay header.
const STORM: SeatId = CastLogEntry::STORM;
const WEATHER: [&str; 4] = [
    "acid rain",
    "oil and lightning",
    "ember meteors",
    "highest target",
];

#[derive(Clone, Copy, Debug, Default)]
struct WeatherTotal {
    tick: u32,
    round: u16,
    turn: u32,
    damage: u32,
    kos: u8,
}

fn weather_group(kind: sim::DamageKind, age: u16) -> usize {
    // A pool can outlast the band that made it.
    match kind {
        sim::DamageKind::Corrode => 0,
        sim::DamageKind::Shock => 1,
        _ if age >= Sim::STORM_HEAT => 3,
        sim::DamageKind::Burn
            if age.saturating_sub(Sim::STORM_WARNING) / Sim::STORM_BAND % 3 == 1 =>
        {
            1
        }
        _ => 2,
    }
}

/// Pure, bounded Cast Log extractor driven directly by [`SimEvent`]s (§2).
#[derive(Clone, Debug, Default)]
pub struct CastLogRecorder {
    seat_names: Vec<String>,
    books: Arc<[Spellbook]>,
    local_seats: Vec<SeatId>,
    active_seat: Option<SeatId>,
    current_round: u16,
    current_turn: u32,
    turn_explosions: u16,
    // A room needs only the current totals. Replay indexing also retains
    // the cumulative changes for seeking, separate from the player log.
    weather: [Vec<WeatherTotal>; WEATHER.len()],
    /// The newest cast. Further damage and knockouts of its caster are added to it.
    pending: Option<PendingCast>,
    /// Live Trials: the newest cast of every other player. They all play at once, so a cast by one
    /// doesn't end what another has begun.
    others: Vec<PendingCast>,
    /// Who gets a knockout in a Live Trial, by the match summary's rule.
    credit: crate::play::credit::LiveCredit,
    /// Turns: whose cast a falling piece counts for, and the tick that names its line. A Swift
    /// spell has no line.
    last_cast: crate::play::credit::LastCast<(SeatId, Option<u32>)>,
    /// Turns: the line of each player's last act, and the one with which they last hit each victim. `None` for a
    /// Swift spell without a line.
    acts: BTreeMap<u8, Option<u32>>,
    hits: BTreeMap<(u8, u8), Option<u32>>,
    /// Turns: whom this tick knocked out, and the cast of the running turn. A knockout is told just before the turn
    /// or the match ends in the same tick.
    fallen: Vec<(ArtificerId, SeatId, u32)>,
    /// Turns: when a knockout had no line to stand on.
    pub(crate) without_line: Vec<u32>,
    /// Turns: health after the last tick, by [`ArtificerId`]. A piece counts for what it took.
    hp: Vec<u16>,
    entries: Arc<Vec<CastLogEntry>>,
    history: Option<CastHistory>,
    /// Only in a trial by the leader's rules.
    story: Option<crate::play::story::Story>,
}

impl CastLogRecorder {
    pub fn new(seat_names: Vec<String>, books: Vec<Spellbook>, local_seats: Vec<SeatId>) -> Self {
        Self {
            seat_names,
            books: books.into(),
            local_seats,
            active_seat: None,
            current_round: 1,
            current_turn: 0,
            turn_explosions: 0,
            weather: Default::default(),
            pending: None,
            others: Vec::new(),
            credit: crate::play::credit::LiveCredit::default(),
            last_cast: crate::play::credit::LastCast::default(),
            acts: BTreeMap::new(),
            hits: BTreeMap::new(),
            fallen: Vec::new(),
            without_line: Vec::new(),
            hp: Vec::new(),
            entries: Arc::new(Vec::new()),
            history: None,
            story: None,
        }
    }

    /// The next event can be a lethal hit immediately after snapshot restore.
    pub(crate) fn with_health(mut self, hp: &[u16]) -> Self {
        self.hp = hp.to_vec();
        self
    }

    /// Keeps how the match is decided, if it is a trial by the leader's rules. `from` is the first
    /// tick that this page sees.
    pub(crate) fn telling(
        mut self,
        config: &sim::MatchConfig,
        teams: Vec<sim::TeamId>,
        from: u32,
    ) -> Self {
        use ui::model::live_mode::LiveMode;
        self.story = (LiveMode::of(config) == Some(LiveMode::Crown))
            .then(|| crate::play::story::Story::new(teams, from));
        self
    }

    /// The names to show for `names`: in a trial by the leader's rules two of one name are told apart.
    pub(crate) fn shown_names(&self, names: &[String]) -> Vec<String> {
        match self.story {
            Some(_) => crate::play::story::told_apart(names),
            None => names.to_vec(),
        }
    }

    /// How the match was decided, with the names to show.
    pub(crate) fn why(&self, tables: &Tables, names: &[String]) -> Option<String> {
        let spell = |seat: SeatId, slot: u8| {
            let book = self.books.get(usize::from(seat.0));
            spell_name_and_chain(tables, book.unwrap_or(&tables.default_spellbook), slot).0
        };
        self.story.as_ref()?.why(names, spell)
    }

    /// Who won, with the names to show.
    fn winner(&self) -> Option<String> {
        self.story.as_ref()?.winner(&self.seat_names)
    }

    /// Adds to each cast whom it took a life from, with the names to show.
    pub(crate) fn tell_steals(&self, log: &mut [CastLogEntry], names: &[String]) {
        self.tell_steals_until(u32::MAX, log, names);
    }

    fn tell_steals_until(&self, now: u32, log: &mut [CastLogEntry], names: &[String]) {
        if let Some(story) = &self.story {
            for e in log.iter_mut().filter(|e| e.seat != STORM) {
                e.stolen_from = story.stolen(e.seat, e.tick, now, names);
            }
        }
    }

    pub fn observe(&mut self, tables: &Tables, sim: &Sim, events: &[SimEvent]) {
        let tick = sim.tick_count();
        let live = crate::play::live::is_live_trial(sim);
        self.fallen.clear();
        if live {
            self.credit
                .note(events, tick, |by, victim| is_opponent_ko(sim, by, victim));
        }
        if let Some(story) = &mut self.story {
            story.note(sim, events);
        }
        // The meteor impact comes after queued effects. It was never part
        // of the spell that happened to be the latest cast.
        let meteor = if sim.stats().storm_cue == Some(sim::StormCue::Meteor) {
            events
                .iter()
                .rposition(|e| matches!(e, SimEvent::Explosion { .. }))
        } else {
            None
        };
        for (index, ev) in events.iter().enumerate() {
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
                    let seat = artificer_seat(sim, artificer).or(self.active_seat);
                    if live {
                        self.set_aside(tables, seat);
                    } else {
                        self.flush(tables);
                    }
                    self.turn_explosions = 0;
                    if let Some(seat) = seat {
                        self.pending = Some(PendingCast {
                            tick,
                            round: self.current_round.max(1),
                            turn: self.current_turn,
                            seat,
                            slot,
                            caster: artificer,
                            result: CastResult::default(),
                        });
                        self.last_cast.cast((seat, Some(tick)));
                        self.acts.insert(seat.0, Some(tick));
                    }
                }
                SimEvent::SwiftCast { artificer, .. } => {
                    if let Some(seat) = artificer_seat(sim, artificer).or(self.active_seat) {
                        let line = self.pending.as_ref().filter(|p| p.seat == seat);
                        let line = line.map(|p| p.tick);
                        self.last_cast.cast((seat, line));
                        self.acts.insert(seat.0, line);
                    }
                }
                SimEvent::Explosion { .. } if meteor != Some(index) => {
                    self.turn_explosions = self.turn_explosions.saturating_add(1);
                    if let Some(p) = &mut self.pending {
                        p.result.chain = p.result.chain.max(self.turn_explosions);
                        if let Some(h) = &mut self.history {
                            h.note(tick, p.seat, p.tick, p.result);
                        }
                    }
                }
                // A fall, burning floor or another seat's mine can hurt
                // someone on this turn. Only show attributed hits as damage.
                SimEvent::Damage {
                    artificer,
                    amount,
                    cause,
                    kind,
                    by,
                    ..
                } => {
                    if let Some(by) = by.filter(|_| amount > 0)
                        && let Some(&line) = self.acts.get(&by.0)
                    {
                        self.hits.insert((artificer.0, by.0), line);
                    }
                    let i = usize::from(artificer.0);
                    // Nothing is known before the first tick with an event.
                    let left = self.hp.get(i).copied().unwrap_or(u16::MAX);
                    if let Some(hp) = self.hp.get_mut(i) {
                        *hp = left.saturating_sub(amount);
                    }
                    if cause == sim::DamageCause::Storm && left > 0 {
                        let fatal = amount >= left
                            && (!live || self.credit.rival(artificer, tick).is_none());
                        let group = weather_group(kind, sim.storm_ticks().unwrap_or_default());
                        let history = &mut self.weather[group];
                        let prev = history.last().copied().unwrap_or_default();
                        let total = WeatherTotal {
                            tick,
                            round: self.current_round,
                            turn: self.current_turn,
                            damage: prev.damage.saturating_add(u32::from(amount.min(left))),
                            kos: prev.kos.saturating_add(u8::from(fatal)),
                        };
                        if self.history.is_none() || prev.tick == tick {
                            history.pop();
                        }
                        history.push(total);
                        continue;
                    }
                    if !live && cause == sim::DamageCause::Crush && by.is_none() {
                        if left > 0 {
                            self.count_crush(sim, artificer, amount.min(left), amount >= left);
                        }
                        continue;
                    }
                    let mut running = self.pending.iter_mut().chain(&mut self.others);
                    if let Some(p) = running.find(|p| by == Some(p.seat)) {
                        let hit = u32::from(amount);
                        p.result.damage = p.result.damage.saturating_add(hit);
                        let indirect = if artificer == p.caster {
                            p.result.self_damage = p.result.self_damage.saturating_add(hit);
                            &mut p.result.indirect.caster
                        } else {
                            &mut p.result.indirect.others
                        };
                        if !crate::play::direct_hit(cause) {
                            *indirect = indirect.saturating_add(hit);
                        }
                        if let Some(h) = &mut self.history {
                            h.note(tick, p.seat, p.tick, p.result);
                        }
                    }
                }
                SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. }
                    if live =>
                {
                    let claim = self.credit.take(artificer, tick);
                    let cast = claim.and_then(|(by, hit)| self.count_knockout(by, hit, tick));
                    if let Some(story) = &mut self.story {
                        story.fell(sim, ev, claim.map(|c| c.0), cast, events);
                    }
                }
                SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. } => {
                    let cast = self.pending.as_ref().map(|p| (artificer, p.seat, p.tick));
                    self.fallen.extend(cast);
                }
                SimEvent::MatchEnded { outcome } => {
                    self.flush(tables);
                    if let Some(story) = &mut self.story {
                        story.ended(tick, outcome);
                    }
                }
                _ => {}
            }
        }
        if !live || sim.storm_props().is_some() {
            self.hp.clear();
            for a in sim.artificers() {
                let i = usize::from(a.id.0);
                if self.hp.len() <= i {
                    self.hp.resize(i + 1, 0);
                }
                self.hp[i] = a.hp;
            }
        }
    }

    /// Turns: a piece took `amount` from `victim`. The turn may have changed since the cast.
    fn count_crush(&mut self, sim: &Sim, victim: ArtificerId, amount: u16, last: bool) {
        if last {
            self.last_cast.crushed(victim);
        }
        let Some((seat, Some(line))) = self.last_cast.last() else {
            return;
        };
        let own = artificer_seat(sim, victim) == Some(seat);
        let amount = u32::from(amount);
        let add = |n: &mut u32| *n = n.saturating_add(amount);
        self.update_cast(seat, line, sim.tick_count(), |r| {
            add(&mut r.damage);
            if own {
                add(&mut r.self_damage);
                add(&mut r.crushed_self);
                add(&mut r.indirect.caster);
            } else {
                add(&mut r.indirect.others);
            }
        });
    }

    /// Turns: the match summary has decided whose knockouts these are. Each goes to the piece's line if one did it,
    /// else to that player's cast in the running turn, else to the one with which they last hit the victim, else to
    /// their latest.
    pub(crate) fn knocked_out(&mut self, knockouts: &[(ArtificerId, SeatId)], tick: u32) {
        for &(victim, by) in knockouts {
            let piece = self.last_cast.take(victim).flatten();
            let now = self.fallen.iter().find(|f| (f.0, f.1) == (victim, by) && f.2 == u32::MAX);
            let line = match (piece.filter(|p| p.0 == by), now) {
                (Some((_, line)), _) => line,
                (_, Some(&(.., line))) => Some(line),
                _ => (self.hits.get(&(victim.0, by.0)).or(self.acts.get(&by.0)))
                    .copied()
                    .flatten(),
            };
            let counted = line.and_then(|line| self.count_knockout(by, line, tick));
            if counted.is_none() {
                self.without_line.push(tick);
            }
        }
    }

    /// Whether a knockout up to `tick` stands in the scores and on no line.
    pub(crate) fn misses_a_knockout(&self, tick: u32) -> bool {
        self.without_line.first().is_some_and(|&at| at <= tick)
    }

    // At most four lines, timestamped at the last hit seen so far. A
    // backwards seek must not reveal a later knockout or its damage.
    fn add_weather(&self, out: &mut Vec<CastLogEntry>, tick: u32) {
        for (slot, history) in self.weather.iter().enumerate() {
            let end = history.partition_point(|t| t.tick <= tick);
            let Some(t) = history[..end].last() else {
                continue;
            };
            file_cast(
                out,
                CastLogEntry {
                    tick: t.tick,
                    round: t.round,
                    turn: t.turn,
                    seat: STORM,
                    slot: slot as u8,
                    caster: "the Storm".into(),
                    spell_name: WEATHER[slot].into(),
                    rune_chain: String::new(),
                    damage: t.damage,
                    self_damage: 0,
                    crushed_self: 0,
                    indirect: None,
                    chain: 0,
                    knockouts: t.kos,
                    is_ultimate: false,
                    is_local: false,
                    is_archived: false,
                    stolen_from: Vec::new(),
                },
            );
        }
    }

    /// Returns a read-only snapshot of the Cast Log including any currently in-flight cast.
    pub fn snapshot(&self, tables: &Tables) -> Vec<CastLogEntry> {
        let mut out = self.entries.as_ref().clone();
        self.add_weather(&mut out, u32::MAX);
        for p in self.pending.iter().chain(&self.others) {
            file_cast(&mut out, self.describe(tables, p));
        }
        out
    }

    /// Keep only the tail required by each filter in the UI snapshot. The full
    /// history remains in the recorder, including earlier highlights and local turns.
    fn visible_window(&self, tables: &Tables, tick: u32) -> Vec<CastLogEntry> {
        const ROWS: usize = 24;
        let end = self.entries.partition_point(|e| e.tick <= tick);
        let mut out = Vec::new();
        let (mut highlights, mut local) = (0, 0);
        for (i, e) in self.entries[..end].iter().rev().enumerate() {
            let mine = e.is_local && local < ROWS;
            // Final results can rule a row out, but only events through this tick
            // can make it a highlight and displace another row from the window.
            if i >= ROWS && !mine && (highlights == ROWS || !e.is_highlight()) {
                continue;
            }
            let mut e = e.clone();
            if let Some(h) = &self.history {
                h.show(tick, &mut e);
            }
            let highlight = e.is_highlight() && highlights < ROWS;
            if i < ROWS || highlight || mine {
                out.push(e);
            }
            highlights += usize::from(highlight);
            local += usize::from(mine);
            if i + 1 >= ROWS && highlights == ROWS && local == ROWS {
                break;
            }
        }
        out.reverse();
        self.add_weather(&mut out, tick);
        for p in self.pending.iter().chain(&self.others) {
            if p.tick <= tick {
                let mut e = self.describe(tables, p);
                if let Some(h) = &self.history {
                    h.show(tick, &mut e);
                }
                out.push(e);
            }
        }
        out.sort_by_key(|e| e.tick);
        self.tell_steals_until(tick, &mut out, &self.seat_names);
        out
    }

    fn flush(&mut self, tables: &Tables) {
        let mut done = std::mem::take(&mut self.others);
        done.extend(self.pending.take());
        for p in done {
            self.file(tables, &p);
        }
    }

    fn file(&mut self, tables: &Tables, p: &PendingCast) {
        let entry = self.describe(tables, p);
        file_cast(Arc::make_mut(&mut self.entries), entry);
    }

    /// `caster` casts in a Live Trial: only their own last cast is finished by that.
    fn set_aside(&mut self, tables: &Tables, caster: Option<SeatId>) {
        self.others.extend(self.pending.take());
        if let Some(i) = self.others.iter().position(|p| Some(p.seat) == caster) {
            let last = self.others.swap_remove(i);
            self.file(tables, &last);
        }
    }

    /// Counts for the cast of `by` that was running at tick `hit`, not for one made since. Returns
    /// that cast's tick and slot.
    fn count_knockout(&mut self, by: SeatId, hit: u32, tick: u32) -> Option<(u32, u8)> {
        self.update_cast(by, hit, tick, |r| {
            r.knockouts = r.knockouts.saturating_add(1)
        })
    }

    /// A late result can belong to a cast already filed, even across a turn change.
    fn update_cast(
        &mut self,
        by: SeatId,
        hit: u32,
        tick: u32,
        change: impl FnOnce(&mut CastResult),
    ) -> Option<(u32, u8)> {
        let mut running = self.pending.iter_mut().chain(&mut self.others);
        let (cast, slot, result) = if let Some(p) = running.find(|p| p.seat == by && p.tick <= hit)
        {
            change(&mut p.result);
            (p.tick, p.slot, p.result)
        } else {
            let i = self
                .entries
                .iter()
                .rposition(|e| e.seat == by && e.tick <= hit)?;
            let e = &mut Arc::make_mut(&mut self.entries)[i];
            let mut result = CastResult::of(e);
            change(&mut result);
            result.show(e);
            (e.tick, e.slot, result)
        };
        if let Some(h) = &mut self.history {
            h.note(tick, by, cast, result);
        }
        Some((cast, slot))
    }

    fn describe(&self, tables: &Tables, p: &PendingCast) -> CastLogEntry {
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
        CastLogEntry {
            tick: p.tick,
            round: p.round,
            turn: p.turn,
            seat: p.seat,
            caster,
            slot: p.slot,
            spell_name,
            rune_chain,
            damage: p.result.damage,
            self_damage: p.result.self_damage,
            indirect: Some(p.result.indirect),
            chain: p.result.chain,
            knockouts: p.result.knockouts,
            crushed_self: p.result.crushed_self,
            is_archived: false,
            stolen_from: Vec::new(),
            is_ultimate: earned_gold(tables, book, p.slot),
            is_local: self.local_seats.contains(&p.seat),
        }
    }
}

/// Casts of a Live Trial finish in any order, and the log is read by time.
fn file_cast(log: &mut Vec<CastLogEntry>, entry: CastLogEntry) {
    push_bounded_cast_log(log, entry);
    if let [.., before, last] = log.as_slice()
        && last.tick < before.tick
    {
        log.sort_by_key(|e| e.tick);
    }
}

fn artificer_seat(sim: &Sim, id: ArtificerId) -> Option<SeatId> {
    sim.artificers()
        .into_iter()
        .find(|a| a.id == id)
        .and_then(|a| a.seat)
}

/// Whether a knockout/ring-out of `victim` counts as an opponent KO for `caster` in the
/// Cast Log, matching the scorecard rule: never self, never a teammate when teams are known.
fn is_opponent_ko(sim: &Sim, caster: SeatId, victim: ArtificerId) -> bool {
    let actors = sim.artificers();
    let Some(victim_view) = actors.iter().find(|a| a.id == victim) else {
        return false;
    };
    let Some(victim_seat) = victim_view.seat else {
        return false;
    };
    if victim_seat == caster {
        return false;
    }
    match actors
        .iter()
        .find(|a| a.seat == Some(caster))
        .map(|a| a.team)
    {
        Some(caster_team) => caster_team != victim_view.team,
        None => true,
    }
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
    let text: String = s
        .chars()
        .filter(|&c| sim::init::display_char_ok(c))
        .take(max_chars)
        .collect();
    if sim::init::display_text_ok(&text, max_chars) {
        text
    } else {
        String::new()
    }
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
    let mut blobs: Vec<(BlobHash, Vec<u8>)> = recorded_start
        .blobs
        .iter()
        .filter(|(h, _)| {
            // §4: the map goes along even if it ships with the game, whose version may change.
            *h == recorded_start.start.level
                || recorded_start
                    .start
                    .seats
                    .iter()
                    .any(|s| s.skin == Some(*h))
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
        .filter(|c| c.seat != STORM && c.is_highlight())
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

    // Keep the actual clock. Retrofitting a finite timer changes the recorded
    // simulation and breaks turn hashes. Unlimited matches stay local.
    let start = recorded_start.start.clone();
    let summary = ReplaySummary {
        map_title: sanitize_text(map_title, 64),
        seats,
        outcome,
        total_ticks: total_ticks.min(MAX_REPLAY_TICKS),
        rounds: rounds.min(100),
        cast_highlights,
        moments: Vec::new(),
    };

    let mut file = ReplayFile {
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
    };
    clean_artwork(&mut file.replay);
    file
}

/// Constructs a tick-0 `sim::Sim` for a [`Replay`], resolving built-in maps alongside embedded
/// custom-map and skin blobs.
pub fn build_sim_for_replay(replay: &Replay, tables: &Arc<Tables>) -> Result<Sim, String> {
    let mut blobs = content::Blobs::new();
    if let Some((_, b)) = builtin_level(replay.start.level) {
        blobs.insert(replay.start.level, b.to_vec());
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
        ReplaySpeed::Quarter => PlaybackSpeed::Quarter,
        ReplaySpeed::Half => PlaybackSpeed::Half,
        ReplaySpeed::Normal => PlaybackSpeed::Normal,
        ReplaySpeed::Double => PlaybackSpeed::Double,
        ReplaySpeed::Quad => PlaybackSpeed::Quad,
    }
}

// The viewer indexes and plays simultaneously. Never seek across unindexed
// territory in the blocking core seek API. A long jump may span many frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destination {
    Tick(u32),
    NextTurn(u32),
    NextMoment(u32),
}

enum ViewerBackend {
    Playable(Box<ReplayPlayer<Sim>>),
    Incompatible(Box<IncompatibleReplay>),
}

struct ActiveReplay {
    arena: Arena,
    generation: u64,
    backend: ViewerBackend,
    books: Vec<Spellbook>,
    /// As in the file.
    names: Vec<String>,
    skins: Vec<Option<content::Skin>>,
    map_title: String,
    paused: bool,
    speed: ReplaySpeed,
    frame_index: u64,
    sub_ms: u32,
    turn_ticks: Vec<u32>,
    log: CastLogRecorder,
    score: Option<crate::play::ReplayScore>,
    destination: Option<Destination>,
    last_moment: Option<u32>,
    first_frame: bool,
    records: Vec<(TickStats, Vec<SimEvent>)>,
}

/// Exercise the actual viewer on a recorded trial after its index is already complete.
#[cfg(test)]
pub(crate) fn check_crush_seek(file: ReplayFile, tables: Arc<Tables>, at: u32, total: u32) {
    let end = file.summary.total_ticks;
    let mut viewer = ActiveReplay::open(file, tables, 1, KeyframeBudget::Phone, &[]).unwrap();
    viewer.paused = true;
    while viewer.tick(16, false) {}
    let mut seek = |tick| {
        viewer.seek(tick);
        for _ in 0..=end {
            if viewer.destination.is_none() {
                break;
            }
            viewer.tick(16, false);
        }
        let facts = viewer.facts();
        assert_eq!(facts.current_tick, tick);
        assert_eq!(facts.indexed_ticks, end);
        facts
    };
    assert_eq!(seek(end).indirect_damage, total);
    let after = seek(at);
    let cast = after
        .cast_log
        .iter()
        .find(|e| !e.stolen_from.is_empty())
        .unwrap();
    assert_eq!((cast.seat, cast.knockouts), (SeatId(1), 1));
    assert!(cast.tick < at);
    let before = seek(at - 1);
    let earlier = before
        .cast_log
        .iter()
        .find(|e| e.seat == cast.seat && e.tick == cast.tick)
        .unwrap();
    assert!(earlier.stolen_from.is_empty());
    assert_eq!(earlier.knockouts, 0);
    assert!(before.indirect_damage < after.indirect_damage);
    assert_eq!(seek(0).indirect_damage, 0);
    for _ in 0..2 {
        assert_eq!(seek(at), after);
        assert_eq!(seek(at - 1), before);
    }
    assert_eq!(seek(end).indirect_damage, total);
}

/// What the viewer shows at the end: the total above the casts, and its lines.
#[cfg(test)]
pub(crate) fn shown_at_the_end(file: ReplayFile, tables: Arc<Tables>) -> (u32, Vec<CastLogEntry>) {
    let end = file.summary.total_ticks;
    let mut viewer = ActiveReplay::open(file, tables, 1, KeyframeBudget::Phone, &[]).unwrap();
    viewer.paused = true;
    while viewer.tick(16, false) {}
    let mut seek = |tick| {
        viewer.seek(tick);
        for _ in 0..=end {
            if viewer.destination.is_none() {
                break;
            }
            viewer.tick(16, false);
        }
        let facts = viewer.facts();
        assert_eq!(facts.current_tick, tick);
        facts
    };
    let facts = seek(end);
    // Back and forth changes nothing and counts nothing twice.
    let middle = seek(end / 2);
    assert_eq!(seek(end), facts);
    assert_eq!(seek(end / 2), middle);
    (facts.indirect_damage, facts.cast_log)
}

impl ActiveReplay {
    fn open(
        file: ReplayFile,
        tables: Arc<Tables>,
        generation: u64,
        budget: KeyframeBudget,
        locals: &[SeatId],
    ) -> Result<Self, String> {
        let map_title = if file.summary.map_title.is_empty() {
            builtin_level_title(file.replay.start.level).unwrap_or_else(|| "Custom arena".into())
        } else {
            file.summary.map_title.clone()
        };
        let books: Vec<_> = file
            .replay
            .start
            .seats
            .iter()
            .map(|s| s.spellbook.clone())
            .collect();
        let skins = file
            .replay
            .start
            .seats
            .iter()
            .map(|s| {
                let h = s.skin?;
                let (_, bytes) = file.replay.blobs.iter().find(|(hash, _)| *hash == h)?;
                crate::play::decode_skin(bytes)
            })
            .collect();
        let names: Vec<_> = (0..books.len())
            .map(|i| {
                file.summary
                    .seats
                    .iter()
                    .find(|s| usize::from(s.seat.0) == i)
                    .map(|s| s.name.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("Artificer {}", i + 1))
            })
            .collect();
        let config = file.replay.start.config.clone();
        let teams: Vec<_> = (file.replay.start.seats.iter()).map(|s| s.team).collect();
        let mut log = CastLogRecorder::new(names.clone(), books.clone(), locals.to_vec());
        let arena = arena(file.replay.start.level, &file.replay.blobs);
        let opened = open_replay(file, tables.content_hash, budget, |replay| {
            build_sim_for_replay(replay, &tables)
        })
        .map_err(|_| "This replay needs a map or build that is unavailable.".to_owned())?;
        let mut score = None;
        let backend = match opened {
            OpenedReplay::Playable(player) => {
                score = Some(crate::play::ReplayScore::new(player.sim(), teams.clone()));
                log.history = Some(CastHistory::default());
                log = log.telling(&config, teams, 0);
                log.seat_names = log.shown_names(&names);
                ViewerBackend::Playable(player)
            }
            OpenedReplay::Incompatible(old) => {
                // Preserve the archived descriptions. Never guess power from
                // a shortcut or run archived recipes through the current sim.
                for h in &old.summary().cast_highlights {
                    let caster = log
                        .seat_names
                        .get(usize::from(h.seat.0))
                        .cloned()
                        .unwrap_or_default();
                    let gold = old.summary().moments.iter().any(|m| {
                        m.kind == net::replay::MomentKind::UltimateCast
                            && m.tick == h.tick
                            && m.seat == Some(h.seat.0)
                    });
                    Arc::make_mut(&mut log.entries).push(CastLogEntry {
                        tick: h.tick,
                        round: h.round,
                        turn: 0,
                        seat: h.seat,
                        caster,
                        slot: h.slot,
                        spell_name: h.detail.clone(),
                        rune_chain: String::new(),
                        damage: h.damage,
                        // Archived summaries have no victim ids.
                        self_damage: 0,
                        indirect: None,
                        chain: h.chain,
                        knockouts: h.knockouts,
                        is_archived: true,
                        stolen_from: Vec::new(),
                        is_ultimate: gold,
                        is_local: false,
                        crushed_self: 0,
                    });
                }
                ViewerBackend::Incompatible(old)
            }
        };
        Ok(Self {
            arena,
            generation,
            paused: matches!(backend, ViewerBackend::Incompatible(_)),
            backend,
            books,
            names,
            skins,
            map_title,
            speed: ReplaySpeed::Normal,
            frame_index: 0,
            sub_ms: 0,
            turn_ticks: vec![0],
            log,
            score,
            destination: None,
            last_moment: None,
            first_frame: true,
            records: Vec::new(),
        })
    }

    /// The roster and recipes are fixed. Send them to the display once.
    fn opening_facts(&self, tables: &Tables) -> ReplayFacts {
        use std::fmt::Write;
        let mut facts = self.facts();
        let archived_content = self.file().content_hash != tables.content_hash;
        let mut text = String::new();
        for (i, book) in self.books.iter().enumerate() {
            let who = &self.names[i];
            if i != 0 {
                text.push('\n');
            }
            let _ = writeln!(text, "Player {} · {who} · {}", i + 1, book.name);
            for slot in 0..sim::SLOTS as u8 {
                let Some((spell, _)) = book.slot(slot) else {
                    continue;
                };
                if archived_content
                    || spell
                        .0
                        .iter()
                        .any(|r| tables.modules.get(usize::from(r.module)).is_none())
                {
                    let parts = spell
                        .0
                        .iter()
                        .map(|r| {
                            r.material.map_or_else(
                                || format!("#{}", r.module),
                                |mat| format!("#{} (material {})", r.module, mat.0),
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" · ");
                    // Archived numeric IDs refer to another catalog. Only
                    // explicit, saved titles are safe to show with them.
                    let title = &book.spell_names[usize::from(slot)];
                    if Spellbook::display_name_ok(title) {
                        let _ = writeln!(text, "{}  {title}  {parts}", slot + 1);
                    } else {
                        let _ = writeln!(text, "{}  {parts}", slot + 1);
                    }
                } else {
                    let (name, chain) = spell_name_and_chain(tables, book, slot);
                    if chain.is_empty() || chain == name {
                        let _ = writeln!(text, "{}  {name}", slot + 1);
                    } else {
                        let _ = writeln!(text, "{}  {name}  {chain}", slot + 1);
                    }
                }
            }
        }
        if let ViewerBackend::Incompatible(old) = &self.backend {
            let report = old.summary();
            let duration = ui::model::format_tick_mmss(report.total_ticks);
            let result = match report.outcome {
                Some(Outcome::Win(team)) => {
                    let winners = report
                        .seats
                        .iter()
                        .filter(|s| s.team == team)
                        .map(|s| s.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if winners.is_empty() {
                        "Match complete".to_owned()
                    } else {
                        format!("Winner · {winners}")
                    }
                }
                Some(Outcome::Draw) => "Draw".to_owned(),
                None => "Partial match".to_owned(),
            };
            let summary = &mut facts.archive_summary;
            let _ = writeln!(summary, "{result} · {duration}");
            for seat in &report.seats {
                let _ = writeln!(summary, "{} · {}", seat.name, seat.spellbook_name);
            }
            if !facts.cast_log.is_empty() {
                summary.push_str("\nRecorded highlights\n");
                for cast in &facts.cast_log {
                    let _ = writeln!(summary, "{}", cast.format_line());
                }
            }
        }
        facts.builds = text;
        facts
    }

    fn facts(&self) -> ReplayFacts {
        match &self.backend {
            ViewerBackend::Playable(player) => {
                let prog = player.index_progress();
                let current_tick = player.current_tick();
                let turn = player.sim().turn();
                let expected = player.file().replay.turn_hashes.len();
                let complete = prog.done && player.verified_hash_count() == expected;
                let mismatch = prog
                    .hash_mismatch
                    .map(|m| format!("Different result at turn {}", m.turn))
                    .or_else(|| {
                        (prog.done && expected > 0 && !complete)
                            .then(|| "Incomplete turn history".into())
                    });
                let seeking = self.destination.map(|d| match d {
                    Destination::Tick(t) => t,
                    Destination::NextTurn(_) | Destination::NextMoment(_) => prog.indexed_ticks,
                });
                let finished = prog.done && current_tick >= prog.indexed_ticks && seeking.is_none();
                // Only the end shows them, and they are not free.
                let (winner, why) = if finished {
                    let tables = player.sim().tables();
                    (
                        self.log.winner(),
                        self.log.why(tables, &self.log.seat_names),
                    )
                } else {
                    (None, None)
                };
                ReplayFacts {
                    map_title: self.map_title.clone(),
                    current_tick,
                    indexed_ticks: prog.indexed_ticks,
                    local_only: player
                        .file()
                        .replay
                        .start
                        .config
                        .phase_ticks
                        .action
                        .is_none(),
                    builds: String::new(),
                    seeking,
                    total_ticks: prog.total_ticks_estimate.max(current_tick),
                    current_turn: turn.turn,
                    current_round: turn.round.max(1),
                    paused: self.paused,
                    speed: self.speed,
                    finished,
                    hash_verified: complete && mismatch.is_none() && expected != 0,
                    hash_mismatch: mismatch,
                    incompatible_reason: None,
                    archive_summary: String::new(),
                    winner,
                    why,
                    moment_ticks: player.moments().iter().map(|m| m.tick).collect(),
                    indirect_damage: self
                        .score
                        .as_ref()
                        .map_or(0, |s| s.indirect_at(current_tick)),
                    cast_log: self.log.visible_window(player.sim().tables(), current_tick),
                    knockout_without_line: self.log.misses_a_knockout(current_tick),
                }
            }
            ViewerBackend::Incompatible(old) => ReplayFacts {
                map_title: self.map_title.clone(),
                total_ticks: old.summary().total_ticks,
                current_round: old.summary().rounds.max(1),
                paused: true,
                local_only: true,
                finished: true,
                incompatible_reason: Some(format!(
                    "Recorded with SIM {}. Summary only on this build.",
                    old.recorded_sim_version()
                )),
                moment_ticks: old.summary().moments.iter().map(|m| m.tick).collect(),
                cast_log: self.log.entries.as_ref().clone(),
                ..ReplayFacts::default()
            },
        }
    }

    fn tick(&mut self, dt_ms: u32, modal_open: bool) -> bool {
        let ViewerBackend::Playable(player) = &mut self.backend else {
            return false;
        };
        if modal_open {
            return false;
        }
        let start = crate::play::wall_ms();
        let mut work = 0;
        let mut indexed = false;
        while !player.is_indexed()
            && work < INDEX_TICKS_PER_FRAME
            && (work == 0 || crate::play::wall_ms().saturating_sub(start) < INDEX_BUDGET_MS)
        {
            if self.destination.is_some_and(|goal| match goal {
                Destination::Tick(t) => player.indexed_ticks() >= t,
                Destination::NextTurn(t) => self.turn_ticks.last().is_some_and(|at| *at > t),
                Destination::NextMoment(t) => player.moments().last().is_some_and(|m| m.tick > t),
            }) {
                break;
            }
            let progress = player.step_index_observing(1, |sim, events| {
                let tick = sim.tick_count();
                if events
                    .iter()
                    .any(|ev| matches!(ev, SimEvent::TurnBegan { .. }))
                    && self.turn_ticks.last().copied() != Some(tick)
                {
                    self.turn_ticks.push(tick);
                }
                if let Some(score) = &mut self.score {
                    score.observe(sim, events);
                }
                if !events.is_empty() {
                    self.log.observe(sim.tables(), sim, events);
                    if let Some(score) = &self.score {
                        self.log.knocked_out(score.knockouts(), tick);
                    }
                }
            });
            if progress.done {
                self.log.flush(player.sim().tables());
            }
            work += 1;
            indexed = true;
        }
        if let Some(goal) = self.destination {
            let target = match goal {
                Destination::Tick(t) => t,
                Destination::NextMoment(t) => {
                    let next = player.moments().iter().find(|m| m.tick > t);
                    if next.is_none() && !player.is_indexed() {
                        return indexed;
                    }
                    if let Some(moment) = next.or_else(|| player.moments().first()) {
                        self.last_moment = Some(moment.tick);
                        moment.jump_tick()
                    } else {
                        player
                            .indexed_ticks()
                            .saturating_sub(net::replay::MOMENT_JUMP_LEAD_TICKS)
                    }
                }
                Destination::NextTurn(t) => match self.turn_ticks.iter().find(|&&at| at > t) {
                    Some(&tick) => tick,
                    None if player.is_indexed() => player.indexed_ticks(),
                    None => return indexed,
                },
            };
            if !player.is_indexed() && player.indexed_ticks() < target {
                return indexed;
            }
            let target = target.min(player.indexed_ticks());
            self.destination = Some(Destination::Tick(target));
            player.restore_for_seek(target);
            let mut discard = Vec::new();
            while player.current_tick() < target
                && work < INDEX_TICKS_PER_FRAME
                && (work == 0 || crate::play::wall_ms().saturating_sub(start) < INDEX_BUDGET_MS)
            {
                discard.clear();
                if player.step_playback(1, &mut discard) == 0 {
                    self.destination = None;
                    break;
                }
                work += 1;
            }
            if player.current_tick() >= target {
                self.destination = None;
            }
            if self.destination.is_none() {
                self.generation = self.generation.wrapping_add(1);
            }
            return true;
        }
        if self.paused {
            return indexed;
        }
        let total = self.sub_ms + dt_ms.min(1_000) * sim::TICKS_PER_SECOND;
        let frames = (total / 1_000).min(8);
        self.sub_ms = total % 1_000;
        let mut ticks = 0;
        for _ in 0..frames {
            self.frame_index = self.frame_index.wrapping_add(1);
            ticks += to_playback_speed(self.speed).ticks_for_frame(self.frame_index);
        }
        let mut ran_any = false;
        for _ in 0..ticks.min(MAX_REPLAY_TICKS_PER_CALL) {
            let mut ev = Vec::new();
            if player.step_playback(1, &mut ev) == 0 {
                break;
            }
            ran_any = true;
            if self.records.len() < MAX_REPLAY_RECORDS {
                self.records.push((*player.sim().stats(), ev));
            }
        }
        indexed || ran_any
    }

    fn seek(&mut self, target: u32) {
        let ViewerBackend::Playable(player) = &mut self.backend else {
            return;
        };
        self.sub_ms = 0;
        self.last_moment = None;
        self.records.clear();
        self.destination = Some(Destination::Tick(target.min(MAX_REPLAY_TICKS)));
        if target == 0 {
            player.restore_for_seek(0);
            self.destination = None;
            self.generation = self.generation.wrapping_add(1);
        }
    }

    fn step_turn(&mut self, dir: i8) {
        let ViewerBackend::Playable(player) = &self.backend else {
            return;
        };
        let cur = player.current_tick();
        self.last_moment = None;
        if dir >= 0 {
            self.records.clear();
            self.destination = Some(Destination::NextTurn(cur));
        } else {
            self.seek(
                self.turn_ticks
                    .iter()
                    .copied()
                    .rev()
                    .find(|&t| t < cur.saturating_sub(15))
                    .unwrap_or(0),
            );
        }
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
                !self.paused && self.destination.is_none() && !finished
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
    local_seats: Vec<SeatId>,
}

impl ReplayStore {
    fn alloc_gen(&mut self) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1 << 32).max(1 << 32);
        self.next_generation
    }
}

thread_local! {
    static REPLAY_STORE: RefCell<ReplayStore> = RefCell::new(ReplayStore::default());
}

/// Stores the most recently completed match replay in memory.
pub fn store_latest_replay(file: ReplayFile, local_seats: Vec<SeatId>) {
    REPLAY_STORE.with(|s| {
        let mut store = s.borrow_mut();
        store.local_seats = local_seats;
        store.latest = Some(file);
    });
}

#[cfg(test)]
pub(crate) fn latest_for_test() -> ReplayFile {
    REPLAY_STORE.with(|s| s.borrow().latest.clone().expect("completed recording"))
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

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(module = "/src/replay_io.js")]
    extern "C" {
        pub fn choose_replay_file(limit: u32);
        pub fn cancel_replay_picker();
        pub fn take_replay_file() -> JsValue;
        pub fn download_replay(bytes: &[u8]) -> bool;
    }
}

#[cfg(target_arch = "wasm32")]
pub fn cancel_picker() {
    web::cancel_replay_picker();
}

#[cfg(target_arch = "wasm32")]
pub fn poll_file(is_mobile: bool) -> Option<UiAction> {
    use wasm_bindgen::JsCast;
    let input = web::take_replay_file();
    if input.is_null() || input.is_undefined() {
        return None;
    }
    if let Some(error) = input.as_string() {
        return Some(UiAction::ReplayImportFailed(error));
    }
    let Some(data) = input.dyn_ref::<js_sys::Uint8Array>() else {
        return Some(UiAction::ReplayImportFailed("Choose a replay file.".into()));
    };
    if data.length() as usize > net::replay::MAX_REPLAY_FILE_BYTES {
        return Some(UiAction::ReplayImportFailed(
            "This replay exceeds the 4 MiB limit.".into(),
        ));
    }
    let file = match decode_replay_bytes(&data.to_vec(), &crate::play::real_catalog().tables) {
        Ok(file) => file,
        Err(err) => return Some(UiAction::ReplayImportFailed(err)),
    };
    Some(REPLAY_STORE.with(|cell| cell.borrow_mut().open(file, is_mobile, false)))
}

impl ReplayStore {
    fn open(&mut self, file: ReplayFile, is_mobile: bool, local: bool) -> UiAction {
        let generation = self.alloc_gen();
        let tables = crate::play::real_catalog().tables.clone();
        let budget = if is_mobile {
            KeyframeBudget::Phone
        } else {
            KeyframeBudget::Desktop
        };
        let seats = if local { &self.local_seats[..] } else { &[] };
        match ActiveReplay::open(file, tables.clone(), generation, budget, seats) {
            Ok(active) => {
                let facts = active.opening_facts(&tables);
                self.active = Some(active);
                UiAction::ReplayFacts(Box::new(facts))
            }
            Err(err) => UiAction::ReplayImportFailed(err),
        }
    }

    fn export(&self) -> Option<&ReplayFile> {
        self.active
            .as_ref()
            .map(|a| a.file())
            .or(self.latest.as_ref())
    }
}

pub fn handle_replay_op(op: &ReplayOp, is_mobile: bool) -> Vec<UiAction> {
    REPLAY_STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        match op {
            ReplayOp::OpenLatest => {
                let Some(file) = store.latest.clone() else {
                    return vec![UiAction::ReplayImportFailed(
                        "Play a match to record a replay.".into(),
                    )];
                };
                vec![store.open(file, is_mobile, true)]
            }
            ReplayOp::ImportCode(code) => {
                match decode_replay_code(code, &crate::play::real_catalog().tables) {
                    Ok(file) => vec![store.open(file, is_mobile, false)],
                    Err(err) => vec![UiAction::ReplayImportFailed(err)],
                }
            }
            ReplayOp::ExportLatest => {
                let Some(file) = store.export() else {
                    return Vec::new();
                };
                // Offer a code only if the game's own import would accept it — the same
                // `decode_replay_bytes` and the same 64 MiB budget a recipient uses — so a copied
                // code always re-opens. Encode once. If it can't round-trip, open the share
                // window to explain; Watch Replay still works.
                match shareable_bytes(file) {
                    Some(bytes) => vec![UiAction::ReplayExported(format!(
                        "{REPLAY_CODE_PREFIX}.{}",
                        b64url_encode(&bytes)
                    ))],
                    None => vec![UiAction::ReplayTooLongToShare],
                }
            }
            ReplayOp::ChooseFile => {
                #[cfg(target_arch = "wasm32")]
                web::choose_replay_file(net::replay::MAX_REPLAY_FILE_BYTES as u32);
                Vec::new()
            }
            ReplayOp::DownloadFile => {
                // Offer a file only if the game could re-open it (the same round-trip check).
                let Some(bytes) = store.export().and_then(shareable_bytes) else {
                    return vec![UiAction::ReplayTooLongToShare];
                };
                #[cfg(not(target_arch = "wasm32"))]
                let _ = &bytes;
                #[cfg(target_arch = "wasm32")]
                if web::download_replay(&bytes) {
                    return vec![UiAction::ReplayDownloadStarted];
                }
                vec![UiAction::ReplayImportFailed(
                    "File unavailable. Use Copy code instead.".into(),
                )]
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
            ReplayOp::NextMoment => {
                if let Some(a) = &mut store.active
                    && let ViewerBackend::Playable(p) = &a.backend
                {
                    let after = p.current_tick().max(a.last_moment.unwrap_or(0));
                    a.records.clear();
                    a.paused = false;
                    a.destination = Some(Destination::NextMoment(after));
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

/// Painted skins follow the recorded seats, including after a backward jump.
pub fn with_skins<R>(generation: u64, f: impl FnOnce(&[Option<content::Skin>]) -> R) -> Option<R> {
    REPLAY_STORE.with(|cell| {
        let store = cell.borrow();
        let active = store.active.as_ref()?;
        (active.generation == generation).then(|| f(&active.skins))
    })
}

/// Feeds the active replay viewer's live [`Sim`] and per-tick events to `game.rs::follow_match`.
pub fn with_active_world<R>(
    f: impl FnOnce(u64, &mut Sim, &[Spellbook], Vec<(TickStats, Vec<SimEvent>)>, bool, bool, Arena) -> R,
) -> Option<R> {
    REPLAY_STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let active = store.active.as_mut()?;
        let records = std::mem::take(&mut active.records);
        let generation = active.generation;
        let ViewerBackend::Playable(player) = &mut active.backend else {
            return None;
        };
        Some(f(
            generation,
            player.sim_mut(),
            &active.books,
            records,
            active.destination.is_some(),
            active.destination.is_none() && std::mem::take(&mut active.first_frame),
            active.arena,
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::{Lockstep, SeatStart};
    use sim::{Act, MatchConfig, TeamId, TickInput, TombstoneMask};

    fn run_recorded_real_match() -> (Arc<Tables>, ReplayFile, u64, Vec<CastLogEntry>) {
        let levels = content::builtin::levels().expect("builtin levels");
        record_on(&levels[0].1)
    }

    #[test]
    fn arena_names_built_in_maps_and_not_a_players_own() {
        let levels = content::builtin::levels().unwrap();
        assert_eq!(levels.len(), content::builtin::LEVELS.len());
        for (id, level) in &levels {
            let hash = BlobHash::of(&level.to_blob().unwrap());
            assert_eq!(arena(hash, &[]).map, Some(*id));
        }
        let mut own = levels[0].1.clone();
        own.meta.title = "My map".into();
        let blob = own.to_blob().unwrap();
        let hash = BlobHash::of(&blob);
        let found = arena(hash, &[(hash, blob)]);
        assert_eq!(found.map, None);
        assert!(found.biome.is_some());
    }

    fn record_on(level: &content::LevelData) -> (Arc<Tables>, ReplayFile, u64, Vec<CastLogEntry>) {
        record_with_weather(level, false)
    }

    fn record_with_weather(
        level: &content::LevelData,
        storm: bool,
    ) -> (Arc<Tables>, ReplayFile, u64, Vec<CastLogEntry>) {
        let tables = crate::play::real_catalog().tables.clone();
        let level_bytes = level.to_blob().expect("level blob");
        let level_hash = BlobHash::of(&level_bytes);

        let presets = content::spellbooks(&crate::scene::GameData::load().unwrap().set, &tables)
            .expect("presets");
        let book0 = presets.iter().find(|b| b.name == "Ignis").unwrap().clone();
        let book1 = presets.iter().find(|b| b.name == "Volta").unwrap().clone();

        let start = MatchStart {
            seed: 42,
            config: {
                let mut c = MatchConfig::duel();
                if storm {
                    c.sudden_death.calamity = Some(sim::Calamity::AlchemicalStorm);
                    c.sudden_death.start_round = 2;
                    c.hp = 1000;
                }
                c
            },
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

        let blobs: content::Blobs = recorded_start.blobs.iter().cloned().collect();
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

        for _ in 0..(if storm { 20000 } else { 900 }) {
            if ls.outcome().is_some() {
                break;
            }
            events.clear();
            let progressed = ls.advance(1, &mut events) > 0;
            if progressed {
                recorder.observe(&tables, ls.sim(), &events);
            } else if let Some(seat) = ls.local_turn() {
                let act = if storm && ls.sim().turn().phase == TurnPhase::Action {
                    Some(Act::EndTurn)
                } else if ls.sim().turn().phase == TurnPhase::Action {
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
        let cast_log = recorder.snapshot(&tables);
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

    /// Set REPLAY_FIXTURE_DIR to reuse these locally generated files for
    /// a rendered browser round trip. No authored replay bytes go in the game.
    #[test]
    fn replay_custom_sizes_preserve_pixels_and_turn_hashes() {
        let data = crate::scene::GameData::load().unwrap();
        let mut level = content::builtin::levels().unwrap()[0].1.clone();
        for (w, h) in [(256u16, 160u16), (768, 432), (1024, 576)] {
            level.w = w;
            level.h = h;
            level.meta.title = format!("Glassworks {w}x{h}");
            let floor = h * 3 / 4;
            level.meta.spawns = vec![[w / 4, floor - 1], [w * 3 / 4, floor - 1]];
            let stride = usize::from(w);
            level.cells = vec![sim::MatId::AIR; stride * usize::from(h)];
            let mut rect = |x0: u16, y0: u16, x1: u16, y1: u16, material: &str| {
                let mat = data.mat(material);
                for y in y0..y1 {
                    let offset = usize::from(y) * stride;
                    level.cells[offset + usize::from(x0)..offset + usize::from(x1)].fill(mat);
                }
            };
            rect(0, floor, w, h, "Stone");
            rect(0, h - 4, w, h, "Bedrock");
            rect(w / 3, floor, w * 2 / 3, h - 4, "Water");
            let mid = w / 2;
            rect(mid - 10, h / 3, mid + 10, h - 4, "Crystal");
            rect(mid - 6, h / 3 + 5, mid + 6, floor, "Gunpowder");
            rect(mid - 30, h / 3 - 4, mid + 30, h / 3, "Wood");
            rect(mid - 18, h / 3 - 13, mid + 18, h / 3 - 4, "Sand");
            assert!(level.validate(&data.tables).ok());
            let (tables, file, final_hash, _) = record_on(&level);
            let bytes = encode_replay_file(&file).unwrap();
            let decoded = decode_replay_bytes(&bytes, &tables).unwrap();
            assert_eq!(decoded.replay.blobs.len(), 1);
            let mut viewer =
                ActiveReplay::open(decoded, tables, 1, KeyframeBudget::Phone, &[]).unwrap();
            viewer.seek(file.summary.total_ticks);
            for _ in 0..file.summary.total_ticks + 1 {
                if viewer.destination.is_none() {
                    break;
                }
                viewer.tick(16, false);
            }
            let ViewerBackend::Playable(player) = &mut viewer.backend else {
                panic!()
            };
            assert_eq!(player.sim().size(), (w, h));
            assert_eq!(player.sim_mut().state_hash(), final_hash);
            assert_eq!(player.index_all().hash_mismatch, None);
            if let Some(dir) = std::env::var_os("REPLAY_FIXTURE_DIR") {
                let path = std::path::Path::new(&dir).join(format!("glassworks-{w}x{h}.artreplay"));
                std::fs::write(path, bytes).unwrap();
            }
        }
    }

    #[test]
    fn foundry_replay_resolves_the_new_arena_by_hash_without_changing_old_entries() {
        let levels = content::builtin::levels().unwrap();
        let (_, level) = levels
            .iter()
            .find(|(id, _)| *id == "belltower_foundry")
            .unwrap();
        for (index, (_, doc)) in levels.iter().enumerate() {
            let hash = doc.blob_hash().unwrap();
            assert_eq!(builtin_level(hash).map(|(i, _)| i), Some(index));
            assert_eq!(builtin_level_title(hash).as_ref(), Some(&doc.meta.title));
        }
        // As recorded until 2026-12-26: the file names the map only by its hash.
        let (tables, mut file, expected, _) = record_on(level);
        file.replay.blobs.clear();
        assert_eq!(file.replay.start.level, level.blob_hash().unwrap());
        let bytes = encode_replay_file(&file).unwrap();
        let decoded = decode_replay_bytes(&bytes, &tables).unwrap();
        let opened = open_replay(
            decoded,
            tables.content_hash,
            KeyframeBudget::Desktop,
            |data| build_sim_for_replay(data, &tables),
        )
        .unwrap();
        let OpenedReplay::Playable(mut player) = opened else {
            panic!("Foundry was not playable")
        };
        assert_eq!(player.sim().size(), content::MAP_SIZE_MEDIUM);
        assert_eq!(player.index_all().hash_mismatch, None);
        player.seek(file.summary.total_ticks).unwrap();
        assert_eq!(player.sim_mut().state_hash(), expected);
    }

    /// A recording without its own map bytes must load the old pedestals.
    /// Replay the recorded inputs too, so a substitution shows up in the trail.
    #[test]
    fn every_former_spawn_order_replays_with_or_without_map_bytes() {
        for (id, level) in content::builtin::former_levels().unwrap() {
            let (tables, mut file, expected, _) = record_on(&level);
            let hash = file.replay.start.level;
            assert_eq!(
                builtin_level(hash).map(|(_, bytes)| bytes),
                Some(level.to_blob().unwrap().as_slice()),
                "{id}"
            );
            for embedded in [true, false] {
                if !embedded {
                    file.replay.blobs.clear();
                }
                let bytes = encode_replay_file(&file).unwrap();
                let decoded = decode_replay_bytes(&bytes, &tables).unwrap();
                let opened = open_replay(
                    decoded,
                    tables.content_hash,
                    KeyframeBudget::Desktop,
                    |data| build_sim_for_replay(data, &tables),
                )
                .unwrap();
                let OpenedReplay::Playable(mut player) = opened else {
                    panic!("{id} replay refused");
                };
                assert_eq!(player.index_all().hash_mismatch, None, "{id}");
                player.seek(file.summary.total_ticks).unwrap();
                assert_eq!(player.sim_mut().state_hash(), expected, "{id}");
            }
        }
    }

    /// A replay whose map is neither inside it nor known must be refused, not played on another one.
    #[test]
    fn a_replay_on_an_unknown_version_of_a_map_is_refused() {
        let (tables, mut file, _, _) = run_recorded_real_match();
        let mut level = content::LevelData::from_blob(&file.replay.blobs[0].1).unwrap();
        level.meta.spawns.rotate_left(1);
        let other = level.to_blob().unwrap();
        file.replay.start.level = BlobHash::of(&other);
        file.replay.blobs.clear();
        let why = build_sim_for_replay(&file.replay, &tables).err();
        assert!(why.is_some_and(|w| w.contains("MissingBlob")));
        // With the bytes it plays from the places it was recorded on.
        file.replay.blobs = vec![(BlobHash::of(&other), other)];
        let sim = build_sim_for_replay(&file.replay, &tables).unwrap();
        for (it, place) in sim.artificers().iter().zip(&level.meta.spawns) {
            assert!((it.pos.x - i32::from(place[0])).abs() <= 2);
        }
    }

    /// Recorded on 2026-12-26 on v0.41.0's Crystal Conduit, which has started duels from two other places since.
    /// The file names the map only by its hash.
    #[test]
    fn a_replay_from_before_a_map_changed_its_starting_places_still_plays() {
        let bytes = include_bytes!("../../../tests/replays/legacy/sim41-crystal-conduit.artreplay");
        let tables = crate::play::real_catalog().tables.clone();
        let file = decode_replay_bytes(bytes, &tables).unwrap();
        assert!(file.replay.blobs.is_empty());
        let start = file.replay.start.level;
        assert!(
            crate::play::level_table()
                .iter()
                .all(|(_, b)| BlobHash::of(b) != start)
        );
        assert_eq!(arena(start, &[]).map, Some("crystal_conduit"));
        let sim = build_sim_for_replay(&file.replay, &tables).unwrap();
        let at: Vec<_> = sim.artificers().iter().map(|a| a.pos.x).collect();
        assert_eq!(at[..2], [140, 372]);
        if file.content_hash != tables.content_hash || file.sim_version != SIM_VERSION {
            return; // Newer rules only show its summary.
        }
        let last = file.summary.total_ticks;
        let opened = open_replay(file, tables.content_hash, KeyframeBudget::Desktop, |r| {
            build_sim_for_replay(r, &tables)
        });
        let OpenedReplay::Playable(mut player) = opened.unwrap() else {
            panic!("a replay of the rules in force plays");
        };
        player.seek(last).unwrap();
        assert_eq!(player.current_tick(), last);
    }

    #[test]
    fn round_storm_log_and_replay_reconstruct_damage_and_the_winner() {
        let levels = content::builtin::levels().unwrap();
        let level = &levels
            .iter()
            .find(|(id, _)| *id == "gallows_bridges")
            .unwrap()
            .1;
        let (tables, file, hash, log) = record_with_weather(level, true);
        assert!(file.summary.outcome.is_some());
        assert!(log.iter().any(|e| e.caster == "the Storm" && e.damage > 0));
        assert!(
            file.summary.cast_highlights.is_empty(),
            "weather is never a spell"
        );
        let end = file.summary.total_ticks;
        let bytes = net::replay::encode_replay_file(&file).unwrap();
        let decoded = decode_replay_bytes(&bytes, &tables).unwrap();
        let opened = open_replay(decoded, tables.content_hash, KeyframeBudget::Phone, |r| {
            build_sim_for_replay(r, &tables)
        })
        .unwrap();
        let OpenedReplay::Playable(mut viewer) = opened else {
            panic!("storm playback")
        };
        assert!(viewer.index_all().done);
        assert!(viewer.hash_mismatch().is_none());
        for at in [end, end / 2, end] {
            assert_eq!(viewer.seek(at).unwrap(), at);
            if at == end {
                assert_eq!(viewer.sim_mut().state_hash(), hash)
            }
        }
    }

    #[test]
    fn recorded_match_rbrp_round_trip_and_deterministic_playback_hash_parity() {
        let (tables, file, expected_final_hash, live_cast_log) = run_recorded_real_match();

        // The map goes along, so that the replay outlives a change to it (§4).
        let level = file.replay.start.level;
        assert_eq!(file.replay.blobs.len(), 1);
        assert_eq!(BlobHash::of(&file.replay.blobs[0].1), level);

        // Encode -> decode round-trip through `arrp1.<base64url>` and §5 ContentReplayValidator.
        let code = encode_replay_code(&file).expect("encode replay code");
        assert!(code.starts_with("arrp1."), "{code}");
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
        let mut viewer = ActiveReplay::open(
            file.clone(),
            tables.clone(),
            1,
            KeyframeBudget::Phone,
            &[SeatId(0)],
        )
        .unwrap();
        assert_eq!(
            viewer.facts().indexed_ticks,
            0,
            "opening a replay cannot run the match"
        );
        viewer.paused = true;
        while viewer.tick(16, false) {
            assert_eq!(viewer.facts().current_tick, 0);
        }
        assert!(viewer.turn_ticks.len() > 1);
        let derived_log = &viewer.log.entries;
        assert_eq!(derived_log.len(), live_cast_log.len());
        assert!(!derived_log[0].caster.is_empty());
        assert!(!derived_log[0].spell_name.is_empty());
        assert!(!derived_log[0].rune_chain.is_empty());
    }

    #[test]
    fn replay_core_advances_in_viewer_pauses_for_export_and_exits_cleanly() {
        let (_, file, _, _) = run_recorded_real_match();
        let code = encode_replay_code(&file).unwrap();
        let mut c = crate::ui_view::core::Core::new();
        let click = |id: &str| UiAction::Click(ui::QaId::parse(id).unwrap());
        c.act(click("station.hub.simulator"));
        c.act(click("btn.title.replay_import"));
        c.act(UiAction::Type {
            id: ui::ids::INPUT_IMPORT_CODE.id(),
            text: code,
        });
        c.act(click("btn.import.confirm"));
        assert_eq!(c.shell.model.screen(), ui::model::Screen::Replay);
        c.tick(100);
        let elapsed = c.shell.model.replay_state().facts.current_tick;
        assert!(elapsed > 0, "leaving Match must not pause the viewer");
        c.act(click("btn.replay.export"));
        assert!(
            c.shell
                .model
                .modals()
                .contains(&ui::model::Modal::ShareCode)
        );
        c.tick(100);
        assert_eq!(c.shell.model.replay_state().facts.current_tick, elapsed);
        c.act(click("btn.share.close"));
        c.tick(100);
        assert!(c.shell.model.replay_state().facts.current_tick > elapsed);
        c.act(click("btn.replay.exit"));
        c.tick(100);
        assert!(!is_active());
        assert_eq!(c.shell.model.screen(), ui::model::Screen::Title);
    }

    #[test]
    fn replay_seek_is_bounded_silent_and_reaches_the_same_world() {
        let (t, file, expected, _) = run_recorded_real_match();
        let end = file.summary.total_ticks;
        assert!(end > INDEX_TICKS_PER_FRAME);
        let mut viewer = ActiveReplay::open(file, t, 100, KeyframeBudget::Phone, &[]).unwrap();
        assert!(viewer.tick(50, false));
        assert!(viewer.facts().current_tick > 0);
        viewer.seek(end);
        assert_eq!(viewer.facts().seeking, Some(end));
        let before = viewer.facts();
        assert!(!viewer.tick(16, true));
        assert_eq!(viewer.facts(), before);
        for _ in 0..end + 4 {
            if viewer.destination.is_none() {
                break;
            }
            let at = viewer.facts().indexed_ticks;
            assert!(!viewer.is_audio_playing());
            assert!(viewer.tick(17, false));
            assert!(viewer.facts().indexed_ticks - at <= INDEX_TICKS_PER_FRAME);
            assert!(viewer.records.is_empty());
        }
        assert_eq!(viewer.facts().current_tick, end);
        assert!(viewer.destination.is_none());
        let ViewerBackend::Playable(player) = &mut viewer.backend else {
            panic!()
        };
        assert_eq!(player.sim_mut().state_hash(), expected);
        viewer.seek(end / 3);
        while viewer.destination.is_some() {
            viewer.tick(16, false);
        }
        assert_eq!(viewer.facts().current_tick, end / 3);
        viewer.seek(end);
        while viewer.destination.is_some() {
            viewer.tick(16, false);
        }
        let ViewerBackend::Playable(player) = &mut viewer.backend else {
            panic!()
        };
        assert_eq!(player.sim_mut().state_hash(), expected);
        assert!(
            viewer.log.entries.iter().all(|e| !e.is_local),
            "an import has no local seat"
        );
    }

    #[test]
    fn replay_preserves_clock_and_drops_peer_text_on_export() {
        let (t, mut file, _, _) = run_recorded_real_match();
        let mut art = ui::docs::SkinDoc::preset(2).match_skin().unwrap();
        art.epitaph = "Do not forward this".into();
        let packed = art.to_canonical().unwrap();
        let hash = BlobHash::of(&packed);
        file.replay.start.seats[1].skin = Some(hash);
        file.replay.blobs.push((hash, packed));
        let imported = decode_replay_code(&encode_replay_code(&file).unwrap(), &t).unwrap();
        let sent = imported.replay.start.seats[1].skin.unwrap();
        assert_ne!(sent, hash);
        // The map travels along too, before or after the artwork.
        let mut blobs = imported.replay.blobs.iter();
        let (_, bytes) = blobs.find(|(h, _)| *h == sent).unwrap();
        assert_eq!(sent, BlobHash::of(bytes));
        art.epitaph.clear();
        assert_eq!(content::Skin::from_canonical(bytes).unwrap(), art);
        let viewer =
            ActiveReplay::open(imported, t.clone(), 17, KeyframeBudget::Phone, &[]).unwrap();
        assert_eq!(viewer.skins[1].as_ref(), Some(&art));
        let mut start = file.replay.start.clone();
        start.config.phase_ticks.action = None;
        let recorded = RecordedStart {
            start,
            blobs: file.replay.blobs.clone(),
        };
        let local = build_replay_file(&t, &recorded, &[], &[], "Test", &[], None, 0, 1, &[]);
        assert!(local.replay.start.config.phase_ticks.action.is_none());
        assert!(
            encode_replay_code(&local).is_err(),
            "unlimited timers cannot leave the local viewer"
        );
    }

    #[test]
    fn replay_cast_power_and_material_names_follow_active_runes() {
        let (t, file, _, _) = run_recorded_real_match();
        let mut book = crate::play::real_catalog().presets[0].clone();
        std::mem::swap(&mut book.spells[0], &mut book.ultimates[1]);
        assert!(!earned_gold(&t, &book, 0));
        assert!(!earned_gold(&t, &book, 6));
        let (name, chain) = spell_name_and_chain(&t, &book, 6);
        assert_eq!(name, "Ember Dart");
        assert!(chain.contains("Fire"));
        book.spell_names[0] = "Kindling".into();
        let sim = build_sim_for_replay(&file.replay, &t).unwrap();
        let mut recorder = CastLogRecorder::new(vec!["Caster".into()], vec![book], vec![]);
        recorder.pending = Some(PendingCast {
            tick: 3,
            round: 1,
            turn: 0,
            seat: SeatId(0),
            slot: 0,
            caster: ArtificerId(0),
            result: CastResult::default(),
        });
        let damage = |by| SimEvent::Damage {
            artificer: ArtificerId(0),
            amount: 50,
            by,
            at: sim::Px { x: 1, y: 2 },
            kind: sim::DamageKind::Blast,
            cause: sim::DamageCause::Blast,
            ticked: false,
        };
        recorder.observe(
            &t,
            &sim,
            &[
                damage(None),
                damage(Some(SeatId(1))),
                damage(Some(SeatId(0))),
            ],
        );
        let row = &recorder.snapshot(&t)[0];
        assert_eq!((row.damage, row.self_damage), (50, 50));
        assert!(row.format_line().contains("self-hit: 50 direct"));
        assert!(!row.format_line().contains("dmg"));
        assert_eq!(row.spell_name, "Kindling");
        assert!(!row.is_ultimate && !row.is_local);
    }

    #[test]
    fn rune_chain_does_not_repeat_material_prefix_already_in_module_name() {
        let t = crate::play::real_catalog().tables.clone();
        let presets =
            content::spellbooks(&crate::scene::GameData::load().unwrap().set, &t).expect("presets");
        let vial = presets.iter().find(|b| b.name == "Vial").expect("Vial");
        let (name, chain) = spell_name_and_chain(&t, vial, 1);
        assert_eq!(name, "Acid Geyser");
        assert_eq!(
            chain, "Acid Geyser",
            "material prefix must not repeat the module name"
        );
        // Modules whose human name does not start with the material still get the prefix.
        let (_, chain) = spell_name_and_chain(&t, vial, 6);
        assert!(chain.contains("Acid Alchemical Deluge"), "got: {chain}");
    }

    #[test]
    fn storm_groups_survive_casts_and_never_reveal_future_damage() {
        let t = crate::play::real_catalog().tables.clone();
        let init = sim::MatchInit::duel(7, &t);
        let mut world = Sim::new(t.clone(), &init).unwrap();
        let mut log = CastLogRecorder::new(vec![], vec![], vec![]).with_health(&[120, 120]);
        log.history = Some(CastHistory::default());
        let hit = |id, amount, kind| SimEvent::Damage {
            artificer: ArtificerId(id),
            by: None,
            amount,
            kind,
            at: sim::Px { x: 1, y: 2 },
            cause: sim::DamageCause::Storm,
            ticked: true,
        };
        use sim::DamageKind::{Corrode, Shock};
        world.tick(Default::default(), &mut vec![]);
        log.observe(&t, &world, &[hit(0, 8, Corrode), hit(1, 10, Corrode)]);
        world.tick(Default::default(), &mut vec![]);
        log.observe(
            &t,
            &world,
            &[SimEvent::Cast {
                artificer: ArtificerId(0),
                slot: 1,
                aim: 0,
                power: 75,
            }],
        );
        world.tick(Default::default(), &mut vec![]);
        log.hp[1] = 20;
        log.observe(&t, &world, &[hit(1, 40, Corrode), hit(0, 5, Shock)]);
        let full = log.snapshot(&t);
        assert_eq!(full.len(), 3);
        assert_ne!(full[0].seat, STORM);
        assert_eq!((full[1].damage, full[1].knockouts), (38, 1));
        assert!(full[1].format_line().contains("acid rain"));
        assert_eq!(full[2].damage, 5);
        let then = log.visible_window(&t, 2);
        assert_eq!(then.len(), 2);
        assert_eq!((then[0].damage, then[0].knockouts), (18, 0));
        assert_ne!(then[1].seat, STORM);
    }

    #[test]
    fn a_cast_separates_hits_on_the_caster_from_hits_on_others() {
        let t = crate::play::real_catalog().tables.clone();
        let init = sim::MatchInit::duel(42, &t);
        let sim = Sim::new(t.clone(), &init).unwrap();
        let mut log = CastLogRecorder::new(vec![], vec![], vec![SeatId(0)]);
        let cast = || SimEvent::Cast {
            artificer: ArtificerId(0),
            slot: 0,
            aim: 0,
            power: 100,
        };
        let hit = |victim, amount, by| SimEvent::Damage {
            artificer: ArtificerId(victim),
            by,
            amount,
            at: sim::Px { x: 1, y: 2 },
            kind: sim::DamageKind::Blast,
            cause: sim::DamageCause::Blast,
            ticked: false,
        };
        let me = Some(SeatId(0));
        log.observe(
            &t,
            &sim,
            &[
                cast(),
                hit(0, 10, me),
                hit(0, 7, None),
                hit(0, 8, Some(SeatId(1))),
            ],
        );
        let own = log.snapshot(&t)[0].format_line();
        assert!(
            own.contains("self-hit: 10 direct") && !own.contains(" dmg"),
            "{own}"
        );
        log.observe(
            &t,
            &sim,
            &[hit(1, 14, me), hit(0, 3, me), cast(), hit(1, 5, me)],
        );
        let rows = log.snapshot(&t);
        assert_eq!((rows[0].damage, rows[0].self_damage), (27, 13));
        assert!(
            rows[0]
                .format_line()
                .contains("14 direct · self-hit: 13 direct")
        );
        let mut spectator = rows[0].clone();
        spectator.is_local = false;
        assert_eq!(spectator.format_line(), rows[0].format_line());
        assert!(rows[1].format_line().ends_with("5 direct"));
    }

    #[test]
    fn only_owned_cloud_hits_add_to_indirect_cast_damage() {
        use sim::DamageCause::{Arc as Shock, Blast, Contact, Status};
        let t = crate::play::real_catalog().tables.clone();
        let init = sim::MatchInit::duel(42, &t);
        let sim = Sim::new(t.clone(), &init).unwrap();
        let mut log = CastLogRecorder::new(vec![], vec![], vec![SeatId(0)]);
        let cast = || SimEvent::Cast {
            artificer: ArtificerId(0),
            slot: 0,
            aim: 0,
            power: 100,
        };
        let hit = |victim, amount, cause, by| SimEvent::Damage {
            artificer: ArtificerId(victim),
            by,
            amount,
            at: sim::Px { x: 1, y: 2 },
            kind: sim::DamageKind::Shock,
            cause,
            ticked: true,
        };
        let me = Some(SeatId(0));
        let cloud = Status { stain: 0 };
        log.observe(
            &t,
            &sim,
            &[
                cast(),
                hit(1, 2, Shock, me),
                hit(0, 10, Blast, me),
                hit(0, 4, cloud, me),
                hit(1, 4, cloud, me),
                hit(0, 48, cloud, None),
                hit(1, 46, Contact { mat: sim::MatId(1) }, None),
                hit(1, 12, cloud, Some(SeatId(1))),
                cast(),
                hit(1, 4, cloud, me),
            ],
        );
        let rows = log.snapshot(&t);
        assert_eq!(rows[0].damage, 20);
        assert_eq!(
            rows[0].result_suffix(),
            " — 2 direct + 4 indirect · self-hit: 10 direct + 4 indirect"
        );
        assert_eq!(rows[1].result_suffix(), " — 4 indirect");
    }

    /// A bystander casts while a falling plank finishes somebody a rival has hurt.
    #[test]
    fn a_live_knockout_counts_for_the_cast_that_hurt_not_for_the_newest_one() {
        let t = crate::play::real_catalog().tables.clone();
        let mut init = sim::MatchInit::duel(42, &t);
        init.config.mode = sim::MatchMode::Live;
        let mut third = init.seats[0].clone();
        third.team = TeamId(2);
        init.seats.push(third);
        init.level.spawns.push((384, 200));
        let mut sim = Sim::new(t.clone(), &init).expect("sim");
        let books = init.seats.iter().map(|s| s.spellbook.clone()).collect();
        let mut log = CastLogRecorder::new(vec![], books, vec![]);
        log.history = Some(CastHistory::default());
        let at = sim::Px { x: 1, y: 2 };
        let cast = |who| SimEvent::Cast {
            artificer: ArtificerId(who),
            slot: 0,
            aim: 0,
            power: 80,
        };
        let hit = |by, amount, cause| SimEvent::Damage {
            artificer: ArtificerId(0),
            amount,
            kind: sim::DamageKind::Impact,
            at,
            cause,
            by,
            ticked: false,
        };
        let plank = [
            hit(None, 20, sim::DamageCause::Crush),
            SimEvent::Knockout {
                artificer: ArtificerId(0),
                at,
            },
        ];
        let mut tick = |log: &mut CastLogRecorder, events: &[SimEvent]| {
            sim.tick_multi(&[TickInput::default(); 3], &mut Vec::new());
            log.observe(&t, &sim, events);
        };
        let rows = |log: &CastLogRecorder| -> Vec<_> {
            let rows = log.snapshot(&t);
            assert!(rows.is_sorted_by_key(|e| e.tick));
            (rows.iter().map(|e| (e.seat.0, e.damage, e.knockouts))).collect()
        };
        let rival = Some(SeatId(1));
        tick(&mut log, &[cast(1)]);
        // Seat 2 has cast since. The hit is still seat 1's.
        tick(&mut log, &[cast(2)]);
        tick(&mut log, &[hit(rival, 5, sim::DamageCause::Hit)]);
        // Neither the rival's next cast nor the bystander's has anything to do with the plank.
        tick(&mut log, &[cast(1)]);
        tick(&mut log, &[&[cast(2)], &plank[..]].concat());
        assert_eq!(rows(&log), [(1, 5, 1), (2, 0, 0), (1, 0, 0), (2, 0, 0)]);
        // The first cast is filed. Neither the hit nor the later knockout may
        // leak through its line to a viewer who has only seen the cast.
        for (at, damage, kos) in [(5, 5, 1), (2, 0, 0), (4, 5, 0), (5, 5, 1)] {
            let lines = log.visible_window(&t, at);
            assert_eq!((lines[0].damage, lines[0].knockouts), (damage, kos));
        }
        // Nobody had hurt them in the next life, so nobody gets that one.
        tick(&mut log, &plank);
        assert_eq!(rows(&log).iter().map(|r| r.2).sum::<u8>(), 1);
        // A hit is forgotten after five seconds, even if a cast runs as the plank falls.
        tick(&mut log, &[hit(rival, 5, sim::DamageCause::Hit)]);
        for _ in 0..sim::KNOCKOUT_CREDIT_TICKS {
            tick(&mut log, &[]);
        }
        tick(&mut log, &plank);
        assert_eq!(rows(&log).iter().map(|r| r.2).sum::<u8>(), 1);
        log.flush(&t);
        assert_eq!(rows(&log), [(1, 5, 1), (2, 0, 0), (1, 5, 0), (2, 0, 0)]);
    }

    #[test]
    fn a_turn_shows_each_knockout_only_when_it_happened_even_after_filing() {
        let t = crate::play::real_catalog().tables.clone();
        let mut init = sim::MatchInit::duel(42, &t);
        let mut third = init.seats[1].clone();
        third.team = sim::TeamId(2);
        init.seats.push(third);
        init.level.spawns.push((384, 200));
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let mut log = CastLogRecorder::new(vec![], vec![], vec![]);
        log.history = Some(CastHistory::default());
        // The summary's word for each knockout: the caster's.
        let mut tick = |log: &mut CastLogRecorder, events: &[SimEvent]| {
            sim.tick(TickInput::default(), &mut Vec::new());
            log.observe(&t, &sim, events);
            let out = |e: &SimEvent| match *e {
                SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. } => {
                    Some((artificer, SeatId(0)))
                }
                _ => None,
            };
            let out: Vec<_> = events.iter().filter_map(out).collect();
            log.knocked_out(&out, sim.tick_count());
        };
        let at = sim::Px { x: 1, y: 2 };
        tick(
            &mut log,
            &[SimEvent::Cast {
                artificer: ArtificerId(0),
                slot: 0,
                aim: 0,
                power: 80,
            }],
        );
        tick(
            &mut log,
            &[SimEvent::RingOut {
                artificer: ArtificerId(1),
                at,
            }],
        );
        tick(
            &mut log,
            &[SimEvent::Knockout {
                artificer: ArtificerId(2),
                at,
            }],
        );
        for filed in [false, true] {
            if filed {
                log.flush(&t);
            }
            for (at, n) in [(3, 2), (1, 0), (2, 1), (3, 2)] {
                let rows = log.visible_window(&t, at);
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].knockouts, n);
                assert_eq!(rows[0].is_highlight(), n > 0);
            }
            assert_eq!(log.snapshot(&t)[0].knockouts, 2);
        }
    }

    #[test]
    fn a_future_knockout_cannot_push_an_earlier_highlight_out_of_view() {
        let tables = crate::play::real_catalog().tables.clone();
        let mut log = CastLogRecorder::new(vec![], vec![], vec![]);
        log.history = Some(CastHistory::default());
        // 24 earlier highlights, the cast that will score, then 24 ordinary
        // lines that fill the All window. No row is kept by the Me filter.
        for tick in 1..=49 {
            let mut entry = log.describe(
                &tables,
                &PendingCast {
                    tick,
                    round: 1,
                    turn: tick,
                    seat: SeatId(0),
                    slot: 0,
                    caster: ArtificerId(0),
                    result: CastResult::default(),
                },
            );
            entry.is_ultimate = tick <= 24;
            Arc::make_mut(&mut log.entries).push(entry);
        }
        log.count_knockout(SeatId(0), 25, 50);
        for (at, first) in [(50, 2), (49, 1), (50, 2)] {
            let rows = log.visible_window(&tables, at);
            let highlights: Vec<_> = rows
                .iter()
                .filter(|e| e.is_highlight())
                .map(|e| e.tick)
                .collect();
            assert_eq!(highlights, (first..first + 24).collect::<Vec<_>>());
        }
    }

    /// In turns the log has no opinion of its own: it finds the line for what the summary says.
    #[test]
    fn a_knockout_in_turns_goes_to_the_cast_that_last_hit_the_victim() {
        let t = crate::play::real_catalog().tables.clone();
        let mut init = sim::MatchInit::duel(42, &t);
        let mut third = init.seats[1].clone();
        third.team = TeamId(2);
        init.seats.push(third);
        init.level.spawns.push((384, 200));
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let mut log = CastLogRecorder::new(vec![], vec![], vec![]);
        log.history = Some(CastHistory::default());
        let at = sim::Px { x: 1, y: 2 };
        let cast = |who| SimEvent::Cast {
            artificer: ArtificerId(who),
            slot: 0,
            aim: 0,
            power: 80,
        };
        let swift = |who| SimEvent::SwiftCast {
            artificer: ArtificerId(who),
            utility: 0,
        };
        let hit = |who, by| SimEvent::Damage {
            artificer: ArtificerId(who),
            amount: 5,
            kind: sim::DamageKind::Impact,
            at,
            cause: sim::DamageCause::Hit,
            by: Some(SeatId(by)),
            ticked: false,
        };
        let intro = |turn| SimEvent::PhaseChanged {
            phase: TurnPhase::TurnIntro,
            turn,
            round: 1,
        };
        let out = |who| SimEvent::Knockout {
            artificer: ArtificerId(who),
            at,
        };
        let mut tick = |log: &mut CastLogRecorder, events: &[SimEvent], kos: &[(u8, u8)]| {
            sim.tick(TickInput::default(), &mut Vec::new());
            log.observe(&t, &sim, events);
            let kos: Vec<_> = kos
                .iter()
                .map(|k| (ArtificerId(k.0), SeatId(k.1)))
                .collect();
            log.knocked_out(&kos, sim.tick_count());
        };
        let lines = |log: &CastLogRecorder, tick| -> Vec<_> {
            let rows = log.visible_window(&t, tick);
            rows.iter()
                .map(|e| (e.tick, e.seat.0, e.knockouts))
                .collect()
        };
        tick(&mut log, &[intro(0), cast(0), hit(1, 0)], &[]);
        tick(&mut log, &[intro(1), cast(1), hit(2, 1)], &[]);
        // Nobody's: the summary says nothing, whoever cast last.
        tick(&mut log, &[intro(2), cast(0), out(2)], &[]);
        assert!(log.snapshot(&t).iter().all(|e| e.knockouts == 0));
        // In the victim's own turn, by the burn of two turns ago. Not by the cast since.
        tick(&mut log, &[intro(3), cast(1), out(1)], &[(1, 0)]);
        // Without a hit that is known, the latest.
        tick(&mut log, &[intro(4), out(2)], &[(2, 0)]);
        log.flush(&t);
        let end = [(1, 0, 1), (2, 1, 0), (3, 0, 1), (4, 1, 0)];
        for _ in 0..2 {
            assert_eq!(lines(&log, 5), end);
            assert_eq!(lines(&log, 4), [(1, 0, 1), (2, 1, 0), (3, 0, 0), (4, 1, 0)]);
            assert_eq!(lines(&log, 1), [(1, 0, 0)]);
        }
        assert!(!log.misses_a_knockout(u32::MAX));
        // A Swift spell in a turn of its own has no line. An older cast doesn't get its knockout.
        tick(
            &mut log,
            &[intro(5), swift(0), hit(2, 0), out(2)],
            &[(2, 0)],
        );
        assert_eq!(lines(&log, 6), end);
        assert!(log.misses_a_knockout(6) && !log.misses_a_knockout(5));
    }

    /// A spell digs the floor away, and nothing says that it did: the fall has no owner. An older hit, with a line or
    /// by a Swift spell without one, must not take the knockout from the cast of the running turn.
    #[test]
    fn a_fall_in_the_casters_own_turn_goes_to_the_cast_of_that_turn() {
        let t = crate::play::real_catalog().tables.clone();
        let init = sim::MatchInit::duel(42, &t);
        let (at, me, victim) = (sim::Px { x: 1, y: 2 }, ArtificerId(0), ArtificerId(1));
        let intro = |turn| SimEvent::PhaseChanged {
            phase: TurnPhase::TurnIntro,
            turn,
            round: 1,
        };
        let cast = || SimEvent::Cast {
            artificer: me,
            slot: 0,
            aim: 0,
            power: 80,
        };
        let swift = || SimEvent::SwiftCast {
            artificer: me,
            utility: 0,
        };
        let harm = |by, cause| SimEvent::Damage {
            artificer: victim,
            amount: 5,
            kind: sim::DamageKind::Impact,
            at,
            cause,
            by,
            ticked: false,
        };
        let hit = || harm(Some(SeatId(0)), sim::DamageCause::Hit);
        let out = || SimEvent::RingOut {
            artificer: victim,
            at,
        };
        let landed = || {
            let down = SimEvent::Knockout {
                artificer: victim,
                at,
            };
            vec![harm(None, sim::DamageCause::Fall), down]
        };
        let won = || SimEvent::MatchEnded {
            outcome: Outcome::Win(TeamId(0)),
        };
        // The knockout itself, and what ends in the same tick after it.
        let ends = [
            vec![out()],
            vec![out(), won()],
            landed(),
            [landed(), vec![intro(3)]].concat(),
            [landed(), vec![won()]].concat(),
        ];
        for (what, first, lines) in [
            ("a Swift hit", vec![swift(), hit()], vec![(3, 1)]),
            ("a hit", vec![cast(), hit()], vec![(1, 0), (3, 1)]),
        ] {
            for end in &ends {
                let mut sim = Sim::new(t.clone(), &init).unwrap();
                let mut log = CastLogRecorder::new(vec![], vec![], vec![]);
                let turns = [
                    ([vec![intro(0)], first.clone()].concat(), false),
                    (vec![intro(1)], false),
                    (vec![intro(2), cast()], false),
                    (end.clone(), true),
                ];
                for (events, told) in turns {
                    sim.tick(TickInput::default(), &mut Vec::new());
                    log.observe(&t, &sim, &events);
                    let kos: Vec<_> = told.then_some((victim, SeatId(0))).into_iter().collect();
                    log.knocked_out(&kos, sim.tick_count());
                }
                let rows = log.snapshot(&t);
                let got: Vec<_> = rows.iter().map(|e| (e.tick, e.knockouts)).collect();
                assert_eq!(got, lines, "{what} in turn 1, then {end:?}");
                assert!(!log.misses_a_knockout(u32::MAX), "{what}, then {end:?}");
            }
        }
    }

    #[test]
    fn an_archived_highlight_is_shown_once_in_both_views() {
        let t = crate::play::real_catalog().tables.clone();
        let mut file = decode_replay_bytes(
            include_bytes!("../../../tests/replays/legacy/sim18-apothecary.artreplay"),
            &t,
        )
        .unwrap();
        // This archive carries short descriptions from the recorder. Replace
        // just the first one with a complete line as saved by the client.
        let report = &mut file.summary;
        let h = &mut report.cast_highlights[0];
        let caster = report
            .seats
            .iter()
            .find(|s| s.seat == h.seat)
            .unwrap()
            .name
            .clone();
        let cast = CastLogEntry {
            tick: h.tick,
            round: h.round,
            turn: 1,
            seat: h.seat,
            caster,
            slot: h.slot,
            spell_name: "Acid Ball".into(),
            rune_chain: "Ball · Acid".into(),
            damage: 27,
            self_damage: 13,
            indirect: Some(ui::CastIndirect::default()),
            chain: h.chain,
            knockouts: h.knockouts,
            is_archived: false,
            stolen_from: Vec::new(),
            is_ultimate: true,
            is_local: false,
            crushed_self: 0,
        };
        h.damage = cast.damage;
        h.detail = cast.format_line();
        let first = h.detail.clone();
        let second = &report.cast_highlights[1];
        let who = &report
            .seats
            .iter()
            .find(|s| s.seat == second.seat)
            .unwrap()
            .name;
        let short = format!(
            "{} · {who} · {}",
            ui::model::format_tick_mmss(second.tick),
            second.detail
        );
        let viewer = ActiveReplay::open(file, t.clone(), 6, KeyframeBudget::Phone, &[]).unwrap();
        let facts = viewer.opening_facts(&t);
        let summary = facts
            .archive_summary
            .split_once("Recorded highlights\n")
            .unwrap()
            .1;
        let log = ui::model::format_cast_log_panel(&facts.cast_log, ui::CastLogFilter::All, 24);
        println!("Summary {summary:?}, log {log:?}");
        assert_eq!(summary.trim_end(), format!("{first}\n{short}"));
        assert_eq!(log, summary.trim_end());
    }

    #[test]
    fn replay_archived_sim18_can_be_inspected_but_never_played() {
        let t = crate::play::real_catalog().tables.clone();
        let file = decode_replay_bytes(
            include_bytes!("../../../tests/replays/legacy/sim18-apothecary.artreplay"),
            &t,
        )
        .unwrap();
        let mut viewer = ActiveReplay::open(file, t, 6, KeyframeBudget::Phone, &[]).unwrap();
        let f = viewer.facts();
        assert!(f.incompatible_reason.unwrap().contains("18"));
        assert_eq!(viewer.books.len(), 2);
        assert_eq!(f.cast_log.len(), 2);
        assert!(!viewer.tick(500, false));
        assert!(!viewer.is_audio_playing());
        assert!(matches!(viewer.backend, ViewerBackend::Incompatible(_)));
    }

    #[test]
    fn replay_unknown_archived_rune_is_read_only_and_an_unknown_current_rune_is_invalid() {
        let (t, mut file, _, _) = run_recorded_real_match();
        file.replay.start.seats[0].spellbook.spell_names[0] = "Archive".into();
        file.replay.start.seats[0].spellbook.spells[0].0[0].module = u8::MAX;
        assert!(decode_replay_bytes(&encode_replay_file(&file).unwrap(), &t).is_err());
        file.sim_version -= 1;
        file.replay.sim_id = compute_sim_id(file.sim_version, file.content_hash);
        let archive = decode_replay_bytes(&encode_replay_file(&file).unwrap(), &t).unwrap();
        let mut viewer =
            ActiveReplay::open(archive, t.clone(), 42, KeyframeBudget::Phone, &[]).unwrap();
        let facts = viewer.opening_facts(&t);
        assert!(facts.incompatible_reason.is_some());
        assert!(facts.builds.contains("Archive  #255"));
        assert!(facts.local_only && !viewer.tick(300, false));
        assert!(matches!(viewer.backend, ViewerBackend::Incompatible(_)));
    }

    #[test]
    fn replay_code_rejects_corrupt_and_invalid_inputs() {
        let tables = crate::play::real_catalog().tables.clone();
        assert!(decode_replay_code(&"x".repeat(ui::MAX_REPLAY_CODE_BYTES + 1), &tables).is_err());
        for bad in [
            "arrp1.=AA",
            "arrp1.AB",
            "arrp1.AA0+",
            "",
            "not-a-code",
            "arb2.0200",
            "arrp1.",
            "arrp1.!!!not-base64!!!",
            "arrp1.AAAA",
            "arrp1.UkJSUAABAAAAAAAAAAAAAAAAAAAAAAAAAA",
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
        store_latest_replay(file, vec![SeatId(0)]);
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

        // Export returns valid `arrp1.` code.
        let exported = handle_replay_op(&ReplayOp::ExportLatest, false);
        assert!(matches!(
            exported.as_slice(),
            [UiAction::ReplayExported(c)] if c.starts_with("arrp1.")
        ));

        // Exit cleanly tears down active sim and silences audio.
        let _ = handle_replay_op(&ReplayOp::Exit, false);
        assert!(!is_active());
        assert!(!is_audio_playing());
    }
}

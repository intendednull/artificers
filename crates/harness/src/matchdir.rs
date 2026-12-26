//! Turn-file matches (`artificers-cli match …`, E2): a match whose state lives in a directory so an agent
//! that can only run shell commands (an LLM at a terminal) plays it one short command at a time.
//!
//! A match directory holds:
//!
//! - `match.json`: map, seed, seats (`llm`, `bot:easy`, `bot:tactical`, `pass`), books, HP.
//! - `start.json`: the `MatchStart` built from it (checked on every load against a rebuild, so
//!   a content change cannot silently alter an old match).
//! - `log.jsonl`: the canonical lockstep log after `Start`, one `LogEntry` per line.
//! - `trail.jsonl`: the turn-hash trail as of the last command.
//! - `meta.json`: plan/rejection counters, per-seat event cursors, invariant violations, errors.
//! - `transcript.md`: every observation, plan and result, appended automatically.
//!
//! A **joined** DIR (`artificers-cli join`, I2c) has the same files, but `log.jsonl`, `trail.jsonl` and
//! `start.json` are a mirror of a live relay room written by the `artificers-cli join` process, the level
//! (and skins) sit in `blobs/<hash>.bin`, `match.json` has a `joined` block, the other seats are
//! `remote`, and `join.json` is that process's state (whose turn, step reports). Commands read
//! it; only `act` writes `plan.json`, which the process picks up and plays (see
//! `crate::join`).
//!
//! Every command rebuilds the sim by replaying `log.jsonl` (no bot re-planning, so it is fast),
//! runs bots and non-interactive phases until an `llm` seat must decide (or the match ends) and
//! writes the files back atomically. Nothing is written for a rejected plan except the
//! rejection counter and the transcript. Replaying the log reproduces the trail (INV-1).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent::{Bot, BotKind, Controller, EventLog, MatchInfo, StepReport, TurnPlan};
use proto::{ClientMsg, Lockstep, LogEntry, MatchStart, TurnHash};
use serde_json::{Value, json};
use sim::{MatchConfig, Needs, Outcome, SeatId, Sim, TurnPhase};

use crate::play::{MatchSpec, SeatKind};

/// Event lines `act` prints at most (the rest are counted).
pub const MAX_ACT_LINES: usize = 40;
/// Violations kept in `meta.json`.
const MAX_VIOLATIONS: usize = 20;

/// What drives a seat of a turn-file match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    /// An agent at the keyboard: the match stops whenever it must decide.
    Llm,
    Bot(BotKind),
    Pass,
    /// Joined DIRs: played by another client in the relay room.
    Remote,
}

impl Seat {
    pub fn parse(s: &str) -> Result<Seat, String> {
        match s {
            "llm" => Ok(Seat::Llm),
            "remote" => Ok(Seat::Remote),
            _ => match SeatKind::parse(s) {
                Ok(SeatKind::Bot(k)) => Ok(Seat::Bot(k)),
                Ok(SeatKind::Pass) => Ok(Seat::Pass),
                Err(_) => Err(format!(
                    "unknown seat {s:?} (llm, bot:easy, bot:tactical, pass)"
                )),
            },
        }
    }
}

/// `match.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchFile {
    pub v: u32,
    pub sim_version: u32,
    pub map: String,
    pub seed: u64,
    pub seats: Vec<String>,
    pub books: Vec<Option<String>>,
    pub hp: u16,
    pub max_ticks: u32,
    /// Set for a DIR mirrored by `artificers-cli join`.
    pub joined: Option<Joined>,
}

/// `match.json`'s `joined` block: where the live match is and which seat is ours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    pub url: String,
    pub room: String,
    /// 0-based.
    pub seat: u8,
}

impl MatchFile {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "v": self.v, "sim_version": self.sim_version, "map": self.map, "seed": self.seed,
            "seats": self.seats, "books": self.books, "hp": self.hp, "max_ticks": self.max_ticks,
        });
        if let Some(j) = &self.joined {
            v["joined"] = json!({"url": j.url, "room": j.room, "seat": j.seat});
        }
        v
    }

    pub fn from_json(v: &Value) -> Result<MatchFile, String> {
        let bad = |k: &str| format!("match.json: bad or missing {k:?}");
        let num = |k: &str| v.get(k).and_then(Value::as_u64).ok_or_else(|| bad(k));
        let strs = |k: &str| -> Result<Vec<Option<String>>, String> {
            v.get(k)
                .and_then(Value::as_array)
                .ok_or_else(|| bad(k))?
                .iter()
                .map(|x| Ok(x.as_str().map(str::to_string)))
                .collect()
        };
        Ok(MatchFile {
            v: num("v")? as u32,
            sim_version: num("sim_version")? as u32,
            map: v
                .get("map")
                .and_then(Value::as_str)
                .ok_or_else(|| bad("map"))?
                .into(),
            seed: num("seed")?,
            seats: strs("seats")?.into_iter().flatten().collect(),
            books: strs("books")?,
            hp: u16::try_from(num("hp")?).map_err(|_| bad("hp"))?,
            max_ticks: u32::try_from(num("max_ticks")?).map_err(|_| bad("max_ticks"))?,
            joined: match v.get("joined") {
                None | Some(Value::Null) => None,
                Some(j) => Some(Joined {
                    url: j
                        .get("url")
                        .and_then(Value::as_str)
                        .ok_or_else(|| bad("joined.url"))?
                        .into(),
                    room: j
                        .get("room")
                        .and_then(Value::as_str)
                        .ok_or_else(|| bad("joined.room"))?
                        .into(),
                    seat: j
                        .get("seat")
                        .and_then(Value::as_u64)
                        .and_then(|s| u8::try_from(s).ok())
                        .ok_or_else(|| bad("joined.seat"))?,
                }),
            },
        })
    }

    pub fn seat(&self, i: usize) -> Seat {
        self.seats
            .get(i)
            .and_then(|s| Seat::parse(s).ok())
            .unwrap_or(Seat::Pass)
    }

    pub fn llm_seats(&self) -> Vec<usize> {
        (0..self.seats.len())
            .filter(|&i| self.seat(i) == Seat::Llm)
            .collect()
    }

    fn spec(&self) -> MatchSpec {
        let mut config = MatchConfig::duel();
        config.hp = self.hp;
        MatchSpec {
            map: self.map.clone(),
            seed: self.seed,
            seats: vec![SeatKind::Pass; self.seats.len()],
            books: self.books.clone(),
            teams: None,
            config,
            max_ticks: self.max_ticks,
        }
    }
}

/// `meta.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    /// Per seat: plans accepted.
    pub plans: Vec<u32>,
    /// Per seat: plans rejected (bad JSON, illegal, wrong seat claimed by this seat).
    pub rejected: Vec<u32>,
    /// Per seat: event-log length when the seat last submitted a plan (observe shows events
    /// since then).
    pub cursor: Vec<u32>,
    /// Steps the controller reported as failed, per seat.
    pub failed_steps: Vec<u32>,
    /// The first violations (capped) and how many there were.
    pub violations: Vec<String>,
    pub violation_total: u32,
    /// Errors that stopped a command after the plan was accepted (stalls, lockstep errors,
    /// panics). The DIR is left as it was before that command.
    pub errors: Vec<String>,
}

impl Meta {
    pub fn to_json(&self) -> Value {
        json!({
            "plans": self.plans, "rejected": self.rejected, "cursor": self.cursor,
            "failed_steps": self.failed_steps, "violations": self.violations,
            "violation_total": self.violation_total,
            "errors": self.errors,
        })
    }

    pub fn from_json(v: &Value) -> Result<Meta, String> {
        let nums = |k: &str| -> Vec<u32> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| a.iter().map(|x| x.as_u64().unwrap_or(0) as u32).collect())
                .unwrap_or_default()
        };
        let strs = |k: &str| -> Vec<String> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        if !v.is_object() {
            return Err("meta.json is not an object".into());
        }
        Ok(Meta {
            plans: nums("plans"),
            rejected: nums("rejected"),
            cursor: nums("cursor"),
            failed_steps: nums("failed_steps"),
            violations: strs("violations"),
            violation_total: v
                .get("violation_total")
                .and_then(Value::as_u64)
                .unwrap_or(0) as u32,
            errors: strs("errors"),
        })
    }

    /// Pads the per-seat vectors to `n` seats.
    fn fit(&mut self, n: usize) {
        for v in [
            &mut self.plans,
            &mut self.rejected,
            &mut self.cursor,
            &mut self.failed_steps,
        ] {
            v.resize(n, 0);
        }
    }
}

/// A loaded match: the sim replayed from the log up to the current decision point.
pub struct Live {
    pub dir: PathBuf,
    pub file: MatchFile,
    pub meta: Meta,
    pub info: MatchInfo,
    tables: Arc<sim::Tables>,
    /// The sim at `Start`, for replay checks.
    sim0: Sim,
    ls: Lockstep<Sim>,
    pub events: EventLog,
    /// Step reports of the last `llm` turn driven.
    pub last_reports: Vec<StepReport>,
    /// The active artificer and where it stood when its `Action` phase began.
    action_from: Option<(sim::ArtificerId, [i32; 2])>,
    /// Damage taken over the match: artificer, source (`seat 2`, `self: blast`, `lava tide`, …),
    /// total. For `artificers-cli match summarize`.
    pub damage: Vec<(sim::ArtificerId, String, u32)>,
    track: Track,
    /// Joined DIRs: `join.json` as read at load (the `artificers-cli join` process's state).
    pub join: Option<Value>,
}

/// What the event summaries need from earlier ticks (QA2 N1, N9, N12; QA3 R1, R2, R6, R7).
#[derive(Default)]
struct Track {
    /// The active artificer and where it stood when its `Retreat` phase began.
    retreat_from: Option<(sim::ArtificerId, [i32; 2])>,
    /// Airborne artificers: their highest point (apex, smallest `y`) since leaving footing.
    air: Vec<(sim::ArtificerId, [i32; 2])>,
    /// Artificers a settle line reported still falling; their landing gets a line.
    falling: Vec<sim::ArtificerId>,
    /// Bodies in flight after the last tick.
    bodies: Vec<sim::BodyView>,
    /// Positions after the last tick.
    pos: Vec<(sim::ArtificerId, [i32; 2])>,
    /// `(hp, alive)` after the last tick (for pre-turn-start-status HP in `settled`, QA3 R2).
    hp: Vec<(sim::ArtificerId, u16, bool)>,
}

/// Falls longer than this hurt (the sim's `FALL_SAFE_PX`, CD §1.2).
pub const FALL_SAFE_PX: i32 = 70;

/// Why [`Live::drive`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// An `llm` seat must submit a plan.
    Decision(SeatId),
    Over(Outcome),
    /// `max_ticks` reached: a softlock.
    TickCap,
}

fn io<E: std::fmt::Display>(path: &Path) -> impl Fn(E) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

pub fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(io(path))?;
    serde_json::from_str(&text).map_err(io(path))
}

/// Writes through a temp file and a rename, so a crash never leaves a half-written file.
pub fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(io(&tmp))?;
    std::fs::rename(&tmp, path).map_err(io(path))
}

pub fn append(path: &Path, text: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(text.as_bytes());
    }
}

fn seat_of(i: usize) -> SeatId {
    SeatId(i as u8) // ≤ 6 seats
}

impl Live {
    /// Creates `dir` for a new match and drives it to the first decision.
    pub fn create(dir: &Path, file: MatchFile) -> Result<(Live, Stop), String> {
        if file.seats.len() != 2 {
            return Err(format!(
                "duels only for now: --seats needs exactly 2 seats, got {}",
                file.seats.len()
            ));
        }
        for s in &file.seats {
            if Seat::parse(s)? == Seat::Remote {
                return Err("remote seats exist only in DIRs made by `artificers-cli join`".into());
            }
        }
        if dir.join("match.json").exists() {
            return Err(format!(
                "{} already holds a match; pick a new DIR",
                dir.display()
            ));
        }
        let (start, _) = Self::build_start(&file)?;
        std::fs::create_dir_all(dir).map_err(io(dir))?;
        write_atomic(
            &dir.join("match.json"),
            &serde_json::to_string_pretty(&file.to_json()).map_err(|e| e.to_string())?,
        )?;
        write_atomic(
            &dir.join("start.json"),
            &serde_json::to_string(&start).map_err(|e| e.to_string())?,
        )?;
        write_atomic(&dir.join("log.jsonl"), "")?;
        let n = file.seats.len();
        let mut meta = Meta::default();
        meta.fit(n);
        write_atomic(
            &dir.join("meta.json"),
            &serde_json::to_string_pretty(&meta.to_json()).map_err(|e| e.to_string())?,
        )?;
        append(
            &dir.join("transcript.md"),
            &format!(
                "# Match transcript\n\nmap `{}`, seed {}, seats {:?}, books {:?}, hp {}, \
                 sim_version {}\n\n",
                file.map, file.seed, file.seats, file.books, file.hp, file.sim_version
            ),
        );
        let mut live = Live::load(dir)?;
        let stop = live.drive(None)?;
        live.save()?;
        Ok((live, stop))
    }

    fn build_start(file: &MatchFile) -> Result<(MatchStart, sim::MatchInit), String> {
        let spec = file.spec();
        let (tables, books) = crate::play::content()?;
        let levels = content::builtin::levels().map_err(|e| format!("levels: {e:?}"))?;
        let Some((_, level)) = levels.iter().find(|(id, _)| *id == spec.map) else {
            let ids: Vec<&str> = levels.iter().map(|(id, _)| *id).collect();
            return Err(format!(
                "unknown map {:?}; maps: {}",
                spec.map,
                ids.join(", ")
            ));
        };
        let mut seats = Vec::new();
        for i in 0..file.seats.len() {
            let book = match spec.books.get(i).cloned().flatten() {
                None => tables.default_spellbook.clone(),
                Some(name) => books
                    .iter()
                    .find(|b| b.name.eq_ignore_ascii_case(&name))
                    .cloned()
                    .ok_or_else(|| {
                        let names: Vec<&str> = books.iter().map(|b| b.name.as_str()).collect();
                        format!("unknown spellbook {name:?}; books: {}", names.join(", "))
                    })?,
            };
            seats.push(content::LocalSeat {
                team: sim::TeamId(i as u8), // ≤ 2 seats
                spellbook: book,
                skin: None,
            });
        }
        let (start, blobs) = content::local_start(spec.seed, spec.config.clone(), level, &seats)
            .map_err(|e| format!("local_start: {e:?}"))?;
        let init =
            content::resolve(&start, &blobs, &tables).map_err(|e| format!("resolve: {e:?}"))?;
        Ok((start, init))
    }

    /// Loads `dir` and replays its log.
    pub fn load(dir: &Path) -> Result<Live, String> {
        if !dir.join("match.json").exists() {
            return Err(format!(
                "{} holds no match (no match.json); create one with `artificers-cli match new {}`",
                dir.display(),
                dir.display()
            ));
        }
        let file = MatchFile::from_json(&read_json(&dir.join("match.json"))?)?;
        if file.sim_version != sim::SIM_VERSION {
            return Err(format!(
                "this match was recorded with SIM_VERSION {} but this build is {}; it cannot be \
                 replayed",
                file.sim_version,
                sim::SIM_VERSION
            ));
        }
        let mut meta = Meta::from_json(&read_json(&dir.join("meta.json"))?)?;
        meta.fit(file.seats.len());
        let path = dir.join("start.json");
        let stored: MatchStart =
            serde_json::from_str(&std::fs::read_to_string(&path).map_err(io(&path))?)
                .map_err(io(&path))?;
        let (tables, _) = crate::play::content()?;
        let (init, join) = if file.joined.is_some() {
            // The start came from the relay; its blobs were saved beside it.
            let blobs = read_blobs(dir, &stored)?;
            let init = content::resolve(&stored, &blobs, &tables)
                .map_err(|e| format!("resolve: {e:?}"))?;
            (init, read_json(&dir.join("join.json")).ok())
        } else {
            let (start, init) = Self::build_start(&file)?;
            if stored != start {
                return Err(
                    "start.json differs from a rebuild of match.json: content changed \
                            since this match was created"
                        .into(),
                );
            }
            (init, None)
        };
        let sim0 = Sim::new(tables.clone(), &init).map_err(|e| format!("Sim::new: {e:?}"))?;
        let all: Vec<SeatId> = (0..file.seats.len()).map(seat_of).collect();
        let mut ls = Lockstep::new(sim0.clone(), 0, all);
        let text = std::fs::read_to_string(dir.join("log.jsonl")).map_err(io(dir))?;
        for (k, line) in text.lines().filter(|l| !l.is_empty()).enumerate() {
            let e: LogEntry =
                serde_json::from_str(line).map_err(|e| format!("log.jsonl line {}: {e}", k + 1))?;
            ls.on_log(k as u32 + 1, e) // < 2^32 entries
                .map_err(|e| format!("log.jsonl line {}: {e:?}", k + 1))?;
        }
        let track = Track {
            pos: sim0
                .artificers()
                .iter()
                .map(|w| (w.id, [w.pos.x, w.pos.y]))
                .collect(),
            hp: sim0
                .artificers()
                .iter()
                .map(|w| (w.id, w.hp, w.alive))
                .collect(),
            ..Track::default()
        };
        let mut live = Live {
            dir: dir.to_path_buf(),
            info: MatchInfo::from_init(&init),
            events: EventLog::for_match(&tables, &init),
            file,
            meta,
            tables,
            sim0,
            ls,
            last_reports: Vec::new(),
            action_from: None,
            damage: Vec::new(),
            track,
            join,
        };
        // Replay the log tick by tick, rebuilding the event lines.
        let mut ev = Vec::new();
        loop {
            ev.clear();
            let turn = live.ls.sim().turn().turn;
            if live.ls.advance(1, &mut ev) == 0 {
                break;
            }
            live.record(turn, &ev);
        }
        Ok(live)
    }

    pub fn mat_name(&self, m: sim::MatId) -> String {
        self.tables
            .mat(m)
            .map_or_else(|| format!("material {}", m.0), |p| p.name.clone())
    }

    pub fn sim(&self) -> &Sim {
        self.ls.sim()
    }

    pub fn trail(&self) -> &[TurnHash] {
        self.ls.hash_trail()
    }

    /// The `llm` seat that must act now, if any.
    pub fn deciding(&self) -> Option<SeatId> {
        let t = self.sim().turn();
        if t.outcome.is_some() {
            return None;
        }
        let s = self.ls.local_turn()?;
        if self.file.seat(usize::from(s.0)) != Seat::Llm || t.phase != TurnPhase::Action {
            return None;
        }
        // Joined: only once the `artificers-cli join` process says it waits for this turn's plan (not while
        // it is still playing the last one).
        if self.file.joined.is_some() {
            let j = self.join.as_ref()?;
            let waiting = j.get("state").and_then(Value::as_str) == Some("your_turn")
                && j.get("turn").and_then(Value::as_u64) == Some(u64::from(t.turn));
            return waiting.then_some(s);
        }
        Some(s)
    }

    /// `true` for a DIR mirrored by `artificers-cli join`.
    pub fn is_joined(&self) -> bool {
        self.file.joined.is_some()
    }

    fn violation(&mut self, what: String) {
        self.meta.violation_total += 1;
        if self.meta.violations.len() < MAX_VIOLATIONS {
            self.meta.violations.push(what);
        }
    }

    /// Runs bots and free-run phases; feeds `plan` to its seat at that seat's next decision;
    /// stops at the next `llm` decision after that (or the end).
    pub fn drive(&mut self, mut plan: Option<(SeatId, TurnPlan)>) -> Result<Stop, String> {
        let n = self.file.seats.len();
        let mut ctls: Vec<Controller> = (0..n).map(|i| Controller::new(seat_of(i))).collect();
        let mut events = Vec::new();
        let mut outbox = Vec::new();
        loop {
            events.clear();
            let turn_before = self.ls.sim().turn().turn;
            let ran = self.ls.advance(1, &mut events);
            if ran > 0 {
                self.record(turn_before, &events);
                self.check_tick();
            }
            let mut acted = false;
            if let Some(seat) = self.ls.local_turn() {
                let i = usize::from(seat.0);
                let step = {
                    let s = self.ls.sim();
                    let mut stop = false;
                    if ctls[i].wants_plan(s) {
                        match self.file.seat(i) {
                            Seat::Bot(k) => {
                                let p = Bot::new(k, seat).plan(s, &self.info);
                                ctls[i].set_plan(s, &p);
                            }
                            Seat::Remote => {
                                return Err("a remote seat cannot be driven locally".into());
                            }
                            Seat::Pass => {
                                let p = TurnPlan {
                                    steps: vec![agent::Step::EndTurn],
                                };
                                ctls[i].set_plan(s, &p);
                            }
                            Seat::Llm => match plan.take_if(|(ps, _)| *ps == seat) {
                                Some((_, p)) => ctls[i].set_plan(s, &p),
                                None => stop = true,
                            },
                        }
                    }
                    if stop {
                        None
                    } else {
                        // Count failures `input` reports (blocked moves) as well as sim rejections.
                        let failed_before = ctls[i].reports().iter().filter(|r| !r.ok).count();
                        let input = ctls[i].input(s, &self.info);
                        Some((input, s.turn().turn, failed_before))
                    }
                };
                let Some((input, turn, failed_before)) = step else {
                    self.flush(&mut outbox)?;
                    return Ok(Stop::Decision(seat));
                };
                events.clear();
                if self.ls.push_local(input, &mut events) {
                    acted = true;
                    ctls[i].observe(&events);
                    let failed = ctls[i].reports().iter().filter(|r| !r.ok).count();
                    self.meta.failed_steps[i] += failed.saturating_sub(failed_before) as u32;
                    if self.file.seat(i) == Seat::Llm {
                        self.last_reports = ctls[i].reports().to_vec();
                    }
                    self.record(turn, &events);
                    self.check_tick();
                }
            }
            self.flush(&mut outbox)?;
            if let Some(o) = self.ls.outcome()
                && self.ls.caught_up()
            {
                return Ok(Stop::Over(o));
            }
            if self.ls.sim().tick_count() >= self.file.max_ticks {
                return Ok(Stop::TickCap);
            }
            if ran == 0 && !acted && self.ls.local_turn().is_none() {
                if let Needs::Finished(o) = self.ls.sim().needs() {
                    return Ok(Stop::Over(o));
                }
                return Err(format!(
                    "stalled at tick {} needs {:?}",
                    self.ls.sim().tick_count(),
                    self.ls.sim().needs()
                ));
            }
        }
    }

    /// Appends a tick's event lines, plus the movement summary of each `Action` phase and
    /// every artificer's settled position and HP once a turn has fully resolved (after `Retreat`
    /// and `Chaos`: falls included).
    fn record(&mut self, turn_before: u32, events: &[sim::SimEvent]) {
        // QA3 R2: when a tick transitions from `TurnResolve` to the next turn's `TurnIntro`,
        // `begin_turn` emits the new turn's `WindChanged` and turn-start `Damage { cause: Status }`
        // before `PhaseChanged(TurnIntro)`. Split the tick at that boundary so:
        // 1. any remaining events of `turn_before` print first;
        // 2. `T{turn_before+1} settled` prints with pre-status-damage HP;
        // 3. the new turn's `round begins`, `wind now`, status damage and `to act` print after
        //    under the new turn's tag.
        let turn_intro = events.iter().enumerate().find_map(|(i, e)| match *e {
            sim::SimEvent::PhaseChanged {
                phase: TurnPhase::TurnIntro,
                turn,
                ..
            } if turn > 0 => Some((i, turn)),
            _ => None,
        });
        if let Some((intro_idx, next_turn)) = turn_intro {
            let begin_idx = events[..intro_idx]
                .iter()
                .position(|e| {
                    matches!(
                        e,
                        sim::SimEvent::WindChanged { .. }
                            | sim::SimEvent::Damage {
                                cause: sim::DamageCause::Status { .. },
                                ..
                            }
                    )
                })
                .unwrap_or(intro_idx);
            let before_begin = &events[..begin_idx];
            let from_begin = &events[begin_idx..];
            self.phase_notes(before_begin);
            self.events.push(&self.tables, turn_before, before_begin);
            self.close_retreat(next_turn - 1);
            let pre_hp = self.hp_after(before_begin);
            self.settle_note(next_turn, Some(&pre_hp));
            self.events.push(&self.tables, turn_before, from_begin);
            self.motion_notes(events);
        } else {
            // Summaries of the phase that just ended go before this tick's events (QA2 N9: the
            // action's `moved` before its cast, `settled` before the next `to act`).
            self.phase_notes(events);
            self.events.push(&self.tables, turn_before, events);
            self.motion_notes(events);
        }
        if events
            .iter()
            .any(|e| matches!(e, sim::SimEvent::MatchEnded { .. }))
        {
            let t = self.ls.sim().turn().turn.max(turn_before);
            self.close_retreat(t);
            self.settle_note(t + 1, None);
        }
        for e in events {
            if let sim::SimEvent::Damage {
                artificer,
                amount,
                cause,
                by,
                ..
            } = *e
            {
                let own = self
                    .ls
                    .sim()
                    .artificers()
                    .iter()
                    .find(|w| w.id == artificer)
                    .and_then(|w| w.seat);
                let what = match cause {
                    sim::DamageCause::Status { stain } => {
                        format!("{} status", agent::obs::stain_name(usize::from(stain)))
                    }
                    sim::DamageCause::Contact { mat } => format!("touching {}", self.mat_name(mat)),
                    c => format!("{c:?}").to_lowercase(),
                };
                let src = match by {
                    Some(s) if Some(s) == own => format!("self ({what})"),
                    Some(s) => format!("seat {} ({what})", s.0 + 1),
                    None => what,
                };
                match self
                    .damage
                    .iter_mut()
                    .find(|d| d.0 == artificer && d.1 == src)
                {
                    Some(d) => d.2 += u32::from(amount),
                    None => self.damage.push((artificer, src, u32::from(amount))),
                }
            }
        }
    }

    /// Each artificer's `(hp, alive)` after applying only `slice` of this tick's events to the
    /// previous tick's snapshot (`self.track.hp`). Used so `T{n} settled` reflects HP *before*
    /// `T{n+1}`'s turn-start status damage runs in the same tick (QA3 R2).
    fn hp_after(&self, slice: &[sim::SimEvent]) -> Vec<(sim::ArtificerId, u16, bool)> {
        let mut out: Vec<(sim::ArtificerId, u16, bool)> = self
            .ls
            .sim()
            .artificers()
            .iter()
            .map(|w| {
                self.track
                    .hp
                    .iter()
                    .find(|(id, _, _)| *id == w.id)
                    .copied()
                    .unwrap_or((w.id, w.hp, w.alive))
            })
            .collect();
        for e in slice {
            match *e {
                sim::SimEvent::Damage {
                    artificer, amount, ..
                } => {
                    if let Some((_, hp, _)) = out.iter_mut().find(|(id, _, _)| *id == artificer) {
                        *hp = hp.saturating_sub(amount);
                    }
                }
                sim::SimEvent::Knockout { artificer, .. }
                | sim::SimEvent::RingOut { artificer, .. } => {
                    if let Some((_, hp, alive)) = out.iter_mut().find(|(id, _, _)| *id == artificer)
                    {
                        *hp = 0;
                        *alive = false;
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The movement summaries of the `Action` and `Retreat` phases and the settle line.
    fn phase_notes(&mut self, events: &[sim::SimEvent]) {
        let label = |p: [i32; 2]| format!("[{}, {}]", p[0], p[1]);
        for e in events {
            let (phase, turn) = match *e {
                sim::SimEvent::PhaseChanged { phase, turn, .. } => (phase, turn),
                _ => continue,
            };
            let sim = self.ls.sim();
            let at = |id: sim::ArtificerId| {
                sim.artificers()
                    .into_iter()
                    .find(|w| w.id == id)
                    .map(|w| [w.pos.x, w.pos.y])
            };
            // Position at the start of this tick (before step_artificers ran in Retreat/TurnResolve):
            // the exact cast origin / action end position (QA3 R1).
            let prev_at = |id: sim::ArtificerId| {
                self.track
                    .pos
                    .iter()
                    .find(|(wid, _)| *wid == id)
                    .map(|(_, p)| *p)
                    .or_else(|| at(id))
            };
            match phase {
                TurnPhase::Action => {
                    self.action_from = sim
                        .turn()
                        .active_artificer
                        .and_then(|id| at(id).map(|p| (id, p)));
                }
                TurnPhase::Retreat | TurnPhase::TurnResolve => {
                    if let Some((id, a)) = self.action_from.take()
                        && let Some(b) = prev_at(id)
                    {
                        let text = if a == b {
                            format!(
                                "T{} {} stayed at {} in its action",
                                turn + 1,
                                agent::artificer_label(id),
                                label(a)
                            )
                        } else {
                            format!(
                                "T{} {} moved {} -> {} in its action",
                                turn + 1,
                                agent::artificer_label(id),
                                label(a),
                                label(b)
                            )
                        };
                        self.events.note(turn, text);
                        if phase == TurnPhase::Retreat {
                            self.track.retreat_from = Some((id, b));
                        }
                    }
                    if phase == TurnPhase::TurnResolve {
                        self.close_retreat(turn);
                    }
                }
                TurnPhase::Chaos => self.close_retreat(turn),
                TurnPhase::TurnIntro if turn > 0 => {
                    self.close_retreat(turn - 1);
                    self.settle_note(turn, None);
                }
                _ => {}
            }
        }
    }

    /// `T{turn} W1 retreated [a] -> [b]` once the retreat window is over (QA2 N1: retreats
    /// moved artificers with no line at all).
    fn close_retreat(&mut self, turn: u32) {
        let Some((id, a)) = self.track.retreat_from.take() else {
            return;
        };
        let Some(w) = self.ls.sim().artificers().into_iter().find(|w| w.id == id) else {
            return;
        };
        let b = [w.pos.x, w.pos.y];
        if a != b {
            let text = format!(
                "T{} {} retreated [{}, {}] -> [{}, {}]{}",
                turn + 1,
                agent::artificer_label(id),
                a[0],
                a[1],
                b[0],
                b[1],
                if w.grounded { "" } else { ", airborne" }
            );
            self.events.note(turn, text);
        }
    }

    /// Falls, landings after a settle line, and shots that leave the map (QA2 N9, N12).
    fn motion_notes(&mut self, events: &[sim::SimEvent]) {
        let sim = self.ls.sim();
        let turn = sim.turn().turn;
        let t = turn + 1;
        let (gw, gh) = sim.size();
        let (gw, gh) = (i32::from(gw), i32::from(gh));
        let artificers = sim.artificers();
        let mut notes = Vec::new();
        for w in &artificers {
            let p = [w.pos.x, w.pos.y];
            let prev = self
                .track
                .pos
                .iter()
                .find(|(id, _)| *id == w.id)
                .map_or(p, |x| x.1);
            let k = self.track.air.iter().position(|(id, _)| *id == w.id);
            if !w.alive {
                if let Some(k) = k {
                    self.track.air.remove(k);
                }
                continue;
            }
            match (w.grounded, k) {
                (false, None) => {
                    let apex = if p[1] < prev[1] { p } else { prev };
                    self.track.air.push((w.id, apex));
                }
                (false, Some(k)) => {
                    if p[1] < self.track.air[k].1[1] {
                        self.track.air[k].1 = p;
                    }
                }
                (true, Some(k)) => {
                    let (_, apex) = self.track.air.remove(k);
                    let drop = p[1] - apex[1];
                    let hurt = events.iter().any(|e| {
                        matches!(*e, sim::SimEvent::Damage { artificer, cause: sim::DamageCause::Fall, .. } if artificer == w.id)
                    });
                    if drop > FALL_SAFE_PX && !hurt {
                        notes.push(format!(
                            "T{t} {} fell {drop} px ([{}, {}] -> [{}, {}]) with no fall damage: \
                             hover thrust or liquid on the way breaks a fall (only an unbroken \
                             drop of more than {FALL_SAFE_PX} px hurts)",
                            agent::artificer_label(w.id),
                            apex[0],
                            apex[1],
                            p[0],
                            p[1]
                        ));
                    }
                    if let Some(i) = self.track.falling.iter().position(|id| *id == w.id) {
                        self.track.falling.remove(i);
                        notes.push(format!(
                            "T{t} {} landed at [{}, {}]",
                            agent::artificer_label(w.id),
                            p[0],
                            p[1]
                        ));
                    }
                }
                (true, None) => {}
            }
        }
        self.track.pos = artificers
            .iter()
            .map(|w| (w.id, [w.pos.x, w.pos.y]))
            .collect();
        self.track.hp = artificers.iter().map(|w| (w.id, w.hp, w.alive)).collect();
        // A body gone without an impact: left the map (including above y=0) or expired in flight
        // (QA2 N12, QA3 R6).
        let bodies = sim.bodies();
        let had_explosion = events
            .iter()
            .any(|e| matches!(*e, sim::SimEvent::Explosion { .. }));
        let had_spawn = events
            .iter()
            .any(|e| matches!(*e, sim::SimEvent::BodySpawned { .. }));
        for b in &self.track.bodies {
            if bodies.iter().any(|x| x.id == b.id)
                || events
                    .iter()
                    .any(|e| matches!(*e, sim::SimEvent::Impact { body, .. } if body == b.id))
            {
                continue;
            }
            let sim::BodyKind::Projectile { module } = b.kind;
            if self
                .tables
                .modules
                .get(usize::from(module))
                .is_some_and(|m| {
                    matches!(
                        m.kind,
                        sim::tables::ModuleKind::Delivery(
                            sim::tables::DeliveryKind::Brush | sim::tables::DeliveryKind::Paint
                        )
                    )
                })
            {
                continue;
            }
            // Account for sub-pixel position (0..255/256) and 1-tick acceleration so slow or
            // fractional-speed exits (e.g. 60° or 85° sky shots) are not missed by truncation.
            let step_x = if b.vx > 0 {
                (b.vx + 255) / 256 + 1
            } else if b.vx < 0 {
                (b.vx - 255) / 256 - 1
            } else {
                0
            };
            let step_y = if b.vy > 0 {
                (b.vy + 255) / 256 + 1
            } else if b.vy < 0 {
                (b.vy - 255) / 256 - 1
            } else {
                0
            };
            let (nx, ny) = (b.pos.x + step_x, b.pos.y + step_y);
            if nx < 0 || nx >= gw || ny >= gh {
                if b.pos.y < 0 {
                    notes.push(format!(
                        "T{t} {}'s shot left the map above the sky at [{}, {}] (no impact)",
                        agent::artificer_label(b.owner),
                        nx.clamp(0, gw - 1),
                        b.pos.y
                    ));
                } else {
                    notes.push(format!(
                        "T{t} {}'s shot left the map at [{}, {}] (no impact)",
                        agent::artificer_label(b.owner),
                        nx.clamp(0, gw - 1),
                        ny.clamp(0, gh - 1)
                    ));
                }
            } else if !had_explosion && !had_spawn {
                notes.push(format!(
                    "T{t} {}'s shot expired in flight at [{}, {}] (no impact)",
                    agent::artificer_label(b.owner),
                    b.pos.x.clamp(0, gw - 1),
                    b.pos.y
                ));
            }
        }
        self.track.bodies = bodies;
        for n in notes {
            self.events.note(turn, n);
        }
    }

    /// `T{turn} settled: …` for the turn that just resolved (1-based `turn`).
    /// When `hp_override` is `Some`, uses those `(hp, alive)` values (captured before the next
    /// turn's start-of-turn status damage, QA3 R2).
    fn settle_note(&mut self, turn: u32, hp_override: Option<&[(sim::ArtificerId, u16, bool)]>) {
        let mut falling = Vec::new();
        let parts: Vec<String> = self
            .ls
            .sim()
            .artificers()
            .iter()
            .map(|w| {
                let (hp, alive) = hp_override
                    .and_then(|v| v.iter().find(|(id, _, _)| *id == w.id).map(|x| (x.1, x.2)))
                    .unwrap_or((w.hp, w.alive));
                if alive && hp > 0 && !w.grounded && w.vy != 0 {
                    // QA2 N1 / Q4-8: the turn machine moves on while a artificer is still airborne.
                    falling.push(w.id);
                    format!(
                        "{} still falling at [{}, {}] hp {} (a 'landed' line follows)",
                        agent::artificer_label(w.id),
                        w.pos.x,
                        w.pos.y,
                        hp
                    )
                } else if alive && hp > 0 {
                    format!(
                        "{} at [{}, {}] hp {}",
                        agent::artificer_label(w.id),
                        w.pos.x,
                        w.pos.y,
                        hp
                    )
                } else {
                    format!("{} down", agent::artificer_label(w.id))
                }
            })
            .collect();
        self.events.note(
            turn.saturating_sub(1),
            format!("T{turn} settled: {}", parts.join("; ")),
        );
        self.track.falling = falling;
    }

    fn check_tick(&mut self) {
        if let Err(e) = self.ls.sim().check_actors() {
            let t = self.ls.sim().turn();
            self.violation(format!(
                "turn {} tick {}: {e}",
                t.turn + 1,
                self.ls.sim().tick_count()
            ));
        }
    }

    /// The local echo sequencer: every batch sent becomes the next log entry.
    fn flush(&mut self, outbox: &mut Vec<ClientMsg>) -> Result<(), String> {
        self.ls.drain_outgoing(outbox);
        for m in outbox.drain(..) {
            if let ClientMsg::Input { seat, turn, frames } = m {
                let seq = self.ls.next_seq();
                self.ls
                    .on_log(seq, LogEntry::Input { seat, turn, frames })
                    .map_err(|e| format!("lockstep refused its own input: {e:?}"))?;
            }
        }
        Ok(())
    }

    /// Writes the log, trail and meta back (joined DIRs: meta only; the `artificers-cli join` process owns
    /// the mirror).
    pub fn save(&self) -> Result<(), String> {
        if self.is_joined() {
            return self.save_meta();
        }
        let mut log = String::new();
        for e in self.ls.log() {
            log.push_str(&serde_json::to_string(e).map_err(|e| e.to_string())?);
            log.push('\n');
        }
        let mut trail = String::new();
        for h in self.trail() {
            trail.push_str(&serde_json::to_string(h).map_err(|e| e.to_string())?);
            trail.push('\n');
        }
        write_atomic(&self.dir.join("log.jsonl"), &log)?;
        write_atomic(&self.dir.join("trail.jsonl"), &trail)?;
        self.save_meta()
    }

    pub fn save_meta(&self) -> Result<(), String> {
        write_atomic(
            &self.dir.join("meta.json"),
            &serde_json::to_string_pretty(&self.meta.to_json()).map_err(|e| e.to_string())?,
        )
    }

    pub fn transcript(&self, text: &str) {
        append(&self.dir.join("transcript.md"), text);
    }

    /// Replays the log into a fresh observer and compares with `trail.jsonl` and the live trail.
    pub fn replay_check(&self) -> Result<usize, String> {
        let mut obs = Lockstep::new(self.sim0.clone(), 0, Vec::new());
        for (k, e) in self.ls.log().iter().enumerate() {
            obs.on_log(k as u32 + 1, e.clone()) // < 2^32 entries
                .map_err(|e| format!("replay: {e:?}"))?;
        }
        obs.advance(u32::MAX, &mut Vec::new());
        let text = std::fs::read_to_string(self.dir.join("trail.jsonl")).unwrap_or_default();
        let stored: Vec<TurnHash> = text
            .lines()
            .filter(|l| !l.is_empty())
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()
            .map_err(|e| format!("trail.jsonl: {e}"))?;
        if obs.hash_trail() != stored.as_slice() {
            let at = obs
                .hash_trail()
                .iter()
                .zip(&stored)
                .position(|(a, b)| a != b);
            return Err(format!(
                "replayed trail ({} hashes) differs from trail.jsonl ({} hashes){}",
                obs.hash_trail().len(),
                stored.len(),
                at.map_or(String::new(), |i| format!(
                    ", first at turn {}",
                    stored[i].turn + 1
                ))
            ));
        }
        if obs.hash_trail() != self.trail() {
            return Err("replayed trail differs from the live one".into());
        }
        Ok(stored.len())
    }
}

/// Where a joined DIR keeps blob `h`.
pub fn blob_path(dir: &Path, h: sim::BlobHash) -> PathBuf {
    dir.join("blobs").join(format!("{:032x}.bin", h.0))
}

/// The blobs `start` references, from `blobs/`.
fn read_blobs(dir: &Path, start: &MatchStart) -> Result<content::Blobs, String> {
    let mut blobs = content::Blobs::new();
    let wanted = std::iter::once(start.level).chain(start.seats.iter().filter_map(|s| s.skin));
    for h in wanted {
        let p = blob_path(dir, h);
        let bytes = std::fs::read(&p).map_err(io(&p))?;
        blobs.insert(h, bytes);
    }
    Ok(blobs)
}

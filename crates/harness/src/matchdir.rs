//! Turn-file matches (`sp match …`, E2): a match whose state lives in a directory so an agent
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
}

impl Seat {
    pub fn parse(s: &str) -> Result<Seat, String> {
        match s {
            "llm" => Ok(Seat::Llm),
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
}

impl MatchFile {
    pub fn to_json(&self) -> Value {
        json!({
            "v": self.v, "sim_version": self.sim_version, "map": self.map, "seed": self.seed,
            "seats": self.seats, "books": self.books, "hp": self.hp, "max_ticks": self.max_ticks,
        })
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
    /// The active wizard and where it stood when its `Action` phase began.
    action_from: Option<(sim::WizardId, [i32; 2])>,
    /// Damage taken over the match: wizard, source (`seat 2`, `self: blast`, `lava tide`, …),
    /// total. For `sp match summarize`.
    pub damage: Vec<(sim::WizardId, String, u32)>,
}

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

fn read_json(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(io(path))?;
    serde_json::from_str(&text).map_err(io(path))
}

/// Writes through a temp file and a rename, so a crash never leaves a half-written file.
fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(io(&tmp))?;
    std::fs::rename(&tmp, path).map_err(io(path))
}

fn append(path: &Path, text: &str) {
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
            Seat::parse(s)?;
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
                "{} holds no match (no match.json); create one with `sp match new {}`",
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
        let (start, init) = Self::build_start(&file)?;
        let path = dir.join("start.json");
        let stored: MatchStart =
            serde_json::from_str(&std::fs::read_to_string(&path).map_err(io(&path))?)
                .map_err(io(&path))?;
        if stored != start {
            return Err(
                "start.json differs from a rebuild of match.json: content changed \
                        since this match was created"
                    .into(),
            );
        }
        let (tables, _) = crate::play::content()?;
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
        let mut live = Live {
            dir: dir.to_path_buf(),
            info: MatchInfo::from_init(&init),
            file,
            meta,
            tables,
            sim0,
            ls,
            events: EventLog::new(),
            last_reports: Vec::new(),
            action_from: None,
            damage: Vec::new(),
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
        (self.file.seat(usize::from(s.0)) == Seat::Llm && t.phase == TurnPhase::Action).then_some(s)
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
                let s = self.ls.sim().clone();
                if ctls[i].wants_plan(&s) {
                    let p = match self.file.seat(i) {
                        Seat::Bot(k) => Bot::new(k, seat).plan(&s, &self.info),
                        Seat::Pass => TurnPlan {
                            steps: vec![agent::Step::EndTurn],
                        },
                        Seat::Llm => match plan.take_if(|(ps, _)| *ps == seat) {
                            Some((_, p)) => p,
                            None => {
                                self.flush(&mut outbox)?;
                                return Ok(Stop::Decision(seat));
                            }
                        },
                    };
                    ctls[i].set_plan(&s, &p);
                }
                // Count failures `input` reports (blocked moves) as well as sim rejections.
                let failed_before = ctls[i].reports().iter().filter(|r| !r.ok).count();
                let input = ctls[i].input(&s, &self.info);
                events.clear();
                if self.ls.push_local(input, &mut events) {
                    acted = true;
                    ctls[i].observe(&events);
                    let failed = ctls[i].reports().iter().filter(|r| !r.ok).count();
                    self.meta.failed_steps[i] += failed.saturating_sub(failed_before) as u32;
                    if self.file.seat(i) == Seat::Llm {
                        self.last_reports = ctls[i].reports().to_vec();
                    }
                    self.record(s.turn().turn, &events);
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
    /// every wizard's settled position and HP once a turn has fully resolved (after `Retreat`
    /// and `Chaos`: falls included).
    fn record(&mut self, turn_before: u32, events: &[sim::SimEvent]) {
        self.events.push(&self.tables, turn_before, events);
        for e in events {
            if let sim::SimEvent::Damage {
                wizard,
                amount,
                cause,
                by,
                ..
            } = *e
            {
                let own = self
                    .ls
                    .sim()
                    .wizards()
                    .iter()
                    .find(|w| w.id == wizard)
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
                match self.damage.iter_mut().find(|d| d.0 == wizard && d.1 == src) {
                    Some(d) => d.2 += u32::from(amount),
                    None => self.damage.push((wizard, src, u32::from(amount))),
                }
            }
        }
        let label = |p: [i32; 2]| format!("[{}, {}]", p[0], p[1]);
        for e in events {
            let (phase, turn) = match *e {
                sim::SimEvent::PhaseChanged { phase, turn, .. } => (phase, turn),
                sim::SimEvent::MatchEnded { .. } => {
                    let t = self.ls.sim().turn().turn;
                    self.settle_note(t + 1);
                    continue;
                }
                _ => continue,
            };
            let sim = self.ls.sim();
            match phase {
                TurnPhase::Action => {
                    self.action_from = sim.turn().active_wizard.and_then(|id| {
                        sim.wizards()
                            .into_iter()
                            .find(|w| w.id == id)
                            .map(|w| (id, [w.pos.x, w.pos.y]))
                    });
                }
                TurnPhase::Retreat | TurnPhase::TurnResolve => {
                    if let Some((id, a)) = self.action_from.take()
                        && let Some(w) = sim.wizards().into_iter().find(|w| w.id == id)
                    {
                        let b = [w.pos.x, w.pos.y];
                        let text = if a == b {
                            format!(
                                "T{} {} stayed at {}",
                                turn + 1,
                                agent::wizard_label(id),
                                label(a)
                            )
                        } else {
                            format!(
                                "T{} {} moved {} -> {} in its action",
                                turn + 1,
                                agent::wizard_label(id),
                                label(a),
                                label(b)
                            )
                        };
                        self.events.note(turn, text);
                    }
                }
                TurnPhase::TurnIntro if turn > 0 => self.settle_note(turn),
                _ => {}
            }
        }
    }

    /// `T{turn} settled: …` for the turn that just resolved (1-based `turn`).
    fn settle_note(&mut self, turn: u32) {
        let parts: Vec<String> = self
            .ls
            .sim()
            .wizards()
            .iter()
            .map(|w| {
                if w.alive && w.hp > 0 {
                    format!(
                        "{} at [{}, {}] hp {}",
                        agent::wizard_label(w.id),
                        w.pos.x,
                        w.pos.y,
                        w.hp
                    )
                } else {
                    format!("{} down", agent::wizard_label(w.id))
                }
            })
            .collect();
        self.events.note(
            turn.saturating_sub(1),
            format!(
                "T{turn} settled (after retreat and chaos): {}",
                parts.join("; ")
            ),
        );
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

    /// Writes the log, trail and meta back.
    pub fn save(&self) -> Result<(), String> {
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

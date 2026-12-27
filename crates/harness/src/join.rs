//! `artificers-cli join` and `artificers-cli host` (I2c): a headless lockstep client in a live relay room, over
//! `net::Session` and `net::WsNative` (`ws://`; `wss://` through the `net/wss` feature).
//!
//! The process stays in the foreground for the whole match (run it with `&`, in its own
//! terminal, or under `nohup`). It mirrors the room into a match DIR that the ordinary
//! `artificers-cli match observe|preview|act|status` commands read (`crate::matchdir`, "joined" DIRs):
//!
//! - `start.json`, `blobs/<hash>.bin`, `match.json` (with a `joined` block; other seats are
//!   `remote`) once the match starts; `log.jsonl` and `trail.jsonl` as the canonical log grows.
//! - `join.json`: this process's state, rewritten on every change and at least once a second
//!   (`updated_ms` is the heartbeat): `state` (`connecting`, `lobby`, `waiting`, `your_turn`,
//!   `running`, `over`, `ended`, `failed`), `turn` (0-based, while `your_turn`), `done_turn`
//!   (the last turn of ours that has resolved), `steps` (its step report lines), `note`,
//!   `error`, `outcome`, `trail_len`, `final_hash`, `reconnects`.
//! - `plan.json`: written by `artificers-cli match act` (`{turn, seat, plan}`), read and deleted here.
//!
//! With `--bot easy|tactical` the seat is played by `agent::Bot` instead of `plan.json`.
//! `artificers-cli host` additionally creates the room (`POST /api/rooms`, `http://` or `https://`), takes
//! seat 1 as admin with a bot brain, adds `LLM Harness Slot` seats, uploads the level, prints
//! each slot's claim token, and starts once every seat is ready.

use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agent::{Bot, BotKind, Controller, MatchInfo, TurnPlan};
use net::{
    BlobStore, MatchFactory, Session, SessionConfig, SessionEvent, SessionState, TransportKind,
    WsNative,
};
use proto::{BlobHash, LobbyOp, MatchStart, Role, RoomCode, SeatId, SeatToken};
use serde_json::{Value, json};
use sim::{MatchInit, Sim, Tables};

use crate::matchdir::{Joined, MatchFile, Meta, append, blob_path, read_json, write_atomic};

pub const USAGE: &str = "\
artificers-cli join URL --room CODE --dir D [--token HEX] [--bot easy|tactical] [--name N]
      join a relay room and keep the seat alive until the match ends. URL is the relay
      (ws://host:port, or a full ws://host:port/ws?room=CODE). With --token the client takes
      the LLM Harness Slot whose claim token the room admin was shown (and reconnects to it if
      this process is restarted); without it, it takes a seat of its own. Without --bot, the
      seat is played with `artificers-cli match observe|preview|act|status D` (turn files); with --bot, by
      the built-in bot.
artificers-cli host URL --dir D [--bot easy|tactical] [--llm-slots N] [--players N] [--map M] [--hp N]
      [--rounds N] [--llm-think SECS] [--name N]
      create a room on a relay (http:// or https://), seat yourself as admin
      with a bot brain (default easy), add N LLM Harness Slots (default 1), upload the map,
      print ROOM and TOKEN lines (also in D/room.json), start once N players (default 2) are
      seated and ready, and play to the end.
Both exit 0 when the match is over, 1 on failure, 2 on bad usage.";

/// Interactive ticks this client may send per second (over 3× real time): one input batch per 4
/// ticks makes 50 messages a second, under the room's limit of 60. The room drops what is over the
/// limit, and a match that lost an input or a turn hash stops for good.
const LOCAL_TICKS_PER_SEC: u64 = 200;
/// Unspent time counts for at most this many ticks.
const MAX_CREDIT_TICKS: u64 = 24;
/// Lingers this long after the outcome so the last turn hashes reach the room's quorum.
const LINGER_MS: u64 = 1500;

/// Who plays our seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Brain {
    Files,
    Bot(BotKind),
}

impl Brain {
    fn seat_label(self) -> &'static str {
        match self {
            Brain::Files => "llm",
            Brain::Bot(BotKind::Easy) => "bot:easy",
            Brain::Bot(BotKind::Tactical) => "bot:tactical",
        }
    }
}

/// `artificers-cli host` extras.
struct Host {
    llm_slots: u8,
    players: usize,
    map: String,
    level: Vec<u8>,
    hp: u16,
    rounds: u16,
    llm_think: Option<u16>,
    url: String,
    /// Lobby setup sent on the current connection.
    setup_done: bool,
    tokens: Vec<(SeatId, SeatToken)>,
    last_start: u64,
}

pub(crate) struct Factory {
    pub(crate) tables: Arc<Tables>,
    /// The last build's init and logged `Start` (the session keeps neither).
    pub(crate) init: Rc<RefCell<Option<(MatchInit, MatchStart)>>>,
}

impl MatchFactory<Sim> for Factory {
    fn check_level(&mut self, _hash: BlobHash, bytes: &[u8]) -> bool {
        content::LevelData::from_blob(bytes).is_ok()
    }

    fn level_spawns(&mut self, _hash: BlobHash, bytes: &[u8]) -> Option<u8> {
        let level = content::LevelData::from_blob(bytes).ok()?;
        Some(u8::try_from(level.meta.spawns.len()).unwrap_or(u8::MAX))
    }

    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<Sim, String> {
        let mut map = content::Blobs::new();
        for h in std::iter::once(start.level).chain(start.seats.iter().filter_map(|s| s.skin)) {
            if let Some(b) = blobs.get(h) {
                map.insert(h, b.to_vec());
            }
        }
        let init =
            content::resolve(start, &map, &self.tables).map_err(|e| format!("resolve: {e:?}"))?;
        let sim = Sim::new(self.tables.clone(), &init).map_err(|e| format!("Sim::new: {e:?}"))?;
        *self.init.borrow_mut() = Some((init, start.clone()));
        Ok(sim)
    }
}

type Sess = Session<WsNative, Sim, Factory>;

struct Client {
    dir: PathBuf,
    url: String,
    room: String,
    brain: Brain,
    session: Sess,
    init: Rc<RefCell<Option<(MatchInit, MatchStart)>>>,
    info: Option<MatchInfo>,
    host: Option<Host>,
    t0: Instant,
    /// The seat we play (set at `Start`).
    seat: Option<SeatId>,
    ctl: Option<Controller>,
    /// A bot plan being computed off the network thread.
    planning: Option<JoinHandle<TurnPlan>>,
    /// Our turn whose plan is running, and the turn we announced `your_turn` for.
    running: Option<u32>,
    asked: Option<u32>,
    done_turn: Option<u32>,
    steps: Vec<String>,
    note: String,
    /// Tick credit for pacing local input.
    credit: u64,
    last_credit: u64,
    mirrored: usize,
    trail_written: usize,
    dir_ready: bool,
    over_at: Option<u64>,
    reported: Option<proto::Outcome>,
    reconnects: u32,
    last_ready: u64,
    state: String,
    error: String,
    last_written: Option<(String, u64)>,
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64) // fits u64
}

fn say(line: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// `ws://host:port[/ws?room=CODE]` for `room`; `http(s)://` is accepted and converted.
pub fn ws_url(base: &str, room: &str) -> String {
    let base = base
        .strip_prefix("http://")
        .map(|r| format!("ws://{r}"))
        .or_else(|| base.strip_prefix("https://").map(|r| format!("wss://{r}")))
        .unwrap_or_else(|| base.to_string());
    if base.contains("room=") {
        return base;
    }
    if let Some((path, _)) = base.split_once('?') {
        return format!("{path}?room={room}");
    }
    let trimmed = base.trim_end_matches('/');
    if trimmed.ends_with("/ws") {
        format!("{trimmed}?room={room}")
    } else {
        format!("{trimmed}/ws?room={room}")
    }
}

/// `http(s)://host[:port]/api/rooms` for a relay base URL (`http://`, `https://`, `ws://`, `wss://`).
pub fn rooms_url(base: &str) -> Result<String, String> {
    let (scheme, rest) = if let Some(r) = base.strip_prefix("http://") {
        ("http", r)
    } else if let Some(r) = base.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = base.strip_prefix("ws://") {
        ("http", r)
    } else if let Some(r) = base.strip_prefix("wss://") {
        ("https", r)
    } else {
        return Err(format!(
            "artificers-cli host needs an http(s):// or ws(s):// relay URL, got {base:?}"
        ));
    };
    let authority = rest.split(['/', '?']).next().unwrap_or(rest);
    if authority.is_empty() {
        return Err(format!("missing host in {base:?}"));
    }
    Ok(format!("{scheme}://{authority}/api/rooms"))
}

/// `POST /api/rooms` on an `http://` or `https://` relay: returns the new room code.
pub fn create_room(base: &str) -> Result<String, String> {
    let url = rooms_url(base)?;
    let (status, body) = net::http_post(&url).map_err(|e| format!("{url}: {e}"))?;
    if status != 201 {
        return Err(format!("POST /api/rooms answered {status}: {body}"));
    }
    let v: Value = serde_json::from_str(&body).map_err(|e| format!("{body:?}: {e}"))?;
    v.get("room")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("no room in {body:?}"))
}

fn flag<'a>(flags: &'a [(String, String)], name: &str) -> Option<&'a str> {
    flags
        .iter()
        .rev()
        .find(|(f, _)| f == name)
        .map(|(_, v)| v.as_str())
}

fn parse(args: &[String], allowed: &[&str]) -> Result<(String, Vec<(String, String)>), String> {
    let mut url = None;
    let mut flags = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if let Some(f) = a.strip_prefix("--") {
            let (name, value) = match f.split_once('=') {
                Some((n, v)) => (format!("--{n}"), v.to_string()),
                None => (
                    a.clone(),
                    it.next()
                        .cloned()
                        .ok_or_else(|| format!("{a} needs a value"))?,
                ),
            };
            if !allowed.contains(&name.as_str()) {
                return Err(format!("unknown flag {name}"));
            }
            flags.push((name, value));
        } else if url.is_none() {
            url = Some(a.clone());
        } else {
            return Err(format!("unexpected argument {a:?}"));
        }
    }
    Ok((url.ok_or("missing URL")?, flags))
}

fn brain(flags: &[(String, String)], default: Option<BotKind>) -> Result<Brain, String> {
    match flag(flags, "--bot") {
        None => Ok(default.map_or(Brain::Files, Brain::Bot)),
        Some("easy") => Ok(Brain::Bot(BotKind::Easy)),
        Some("tactical") => Ok(Brain::Bot(BotKind::Tactical)),
        Some(b) => Err(format!("--bot must be easy or tactical, got {b:?}")),
    }
}

fn num<T: std::str::FromStr>(
    flags: &[(String, String)],
    name: &str,
    default: T,
) -> Result<T, String> {
    match flag(flags, name) {
        None => Ok(default),
        Some(v) => v.parse().map_err(|_| format!("{name}: bad number {v:?}")),
    }
}

/// `artificers-cli join …`; returns the exit code.
pub fn main_join(args: &[String]) -> u8 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return 0;
    }
    let run = || -> Result<Client, String> {
        let (url, flags) = parse(args, &["--room", "--dir", "--token", "--bot", "--name"])?;
        let room = flag(&flags, "--room")
            .map(str::to_string)
            .or_else(|| {
                url.split_once("room=")
                    .map(|(_, r)| r.split('&').next().unwrap_or(r).to_string())
            })
            .ok_or("missing --room CODE")?
            .to_uppercase();
        let dir = PathBuf::from(flag(&flags, "--dir").ok_or("missing --dir D")?);
        let token = match flag(&flags, "--token") {
            None => None,
            Some(t) => Some(
                SeatToken::from_hex(t)
                    .ok_or("--token must be the 32 hex digits the room admin was shown")?,
            ),
        };
        let brain = brain(&flags, None)?;
        if brain == Brain::Files && token.is_none() {
            say(
                "artificers-cli join: warning: no --token, so this takes a seat of its own (a human seat \
                 with no think allowance); LLM seats should claim the LLM Harness Slot",
            );
        }
        let name = flag(&flags, "--name").unwrap_or(match brain {
            Brain::Files => "LLM",
            Brain::Bot(BotKind::Easy) => "Easy Bot",
            Brain::Bot(BotKind::Tactical) => "Tactical Bot",
        });
        Client::new(dir, &url, &room, name, token, brain, None)
    };
    match run() {
        Ok(mut c) => c.run(),
        Err(e) => {
            eprintln!("artificers-cli join: {e}\n{USAGE}");
            2
        }
    }
}

/// `artificers-cli host …`; returns the exit code.
pub fn main_host(args: &[String]) -> u8 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return 0;
    }
    let run = || -> Result<Client, String> {
        let (url, flags) = parse(
            args,
            &[
                "--dir",
                "--bot",
                "--llm-slots",
                "--players",
                "--map",
                "--hp",
                "--rounds",
                "--name",
                "--llm-think",
            ],
        )?;
        let dir = PathBuf::from(flag(&flags, "--dir").ok_or("missing --dir D")?);
        let brain = brain(&flags, Some(BotKind::Easy))?;
        let llm_slots: u8 = num(&flags, "--llm-slots", 1)?;
        let players: usize = num(&flags, "--players", 2)?;
        if !(2..=usize::from(proto::MAX_SEATS)).contains(&players)
            || usize::from(llm_slots) >= players
        {
            return Err(format!(
                "--players must be 2..=6 and more than --llm-slots (got {players}, {llm_slots})"
            ));
        }
        let map = flag(&flags, "--map")
            .unwrap_or("drowned_apothecary")
            .to_string();
        let levels = content::builtin::levels().map_err(|e| format!("levels: {e:?}"))?;
        let level = levels
            .iter()
            .find(|(id, _)| *id == map)
            .ok_or_else(|| {
                let ids: Vec<&str> = levels.iter().map(|(id, _)| *id).collect();
                format!("unknown map {map:?}; maps: {}", ids.join(", "))
            })?
            .1
            .to_blob()
            .map_err(|e| format!("level blob: {e:?}"))?;
        let hp = num(&flags, "--hp", sim::MatchConfig::duel().hp)?;
        let rounds = num(&flags, "--rounds", sim::MatchConfig::duel().round_limit)?;
        if !(1..=100).contains(&rounds) {
            return Err(format!("--rounds must be 1..=100, got {rounds}"));
        }
        let llm_think = match flag(&flags, "--llm-think") {
            None => None,
            Some(_) => Some(num(&flags, "--llm-think", proto::DEFAULT_LLM_THINK_S)?),
        };
        let room = create_room(&url)?;
        let ws = ws_url(&url, &room);
        say(&format!("ROOM {room}"));
        say(&format!("URL {ws}"));
        let host = Host {
            llm_slots,
            players,
            map,
            level,
            hp,
            rounds,
            llm_think,
            url: ws.clone(),
            setup_done: false,
            tokens: Vec::new(),
            last_start: 0,
        };
        let name = flag(&flags, "--name").unwrap_or("Host");
        Client::new(dir, &ws, &room, name, None, brain, Some(host))
    };
    match run() {
        Ok(mut c) => c.run(),
        Err(e) => {
            eprintln!("artificers-cli host: {e}\n{USAGE}");
            2
        }
    }
}

impl Client {
    fn new(
        dir: PathBuf,
        url: &str,
        room: &str,
        name: &str,
        token: Option<SeatToken>,
        brain: Brain,
        host: Option<Host>,
    ) -> Result<Client, String> {
        let url = ws_url(url, room);
        if let Ok(v) = read_json(&dir.join("match.json")) {
            let f = MatchFile::from_json(&v)?;
            match &f.joined {
                Some(j) if j.room == room => {}
                _ => {
                    return Err(format!(
                        "{} already holds another match; pick a new --dir",
                        dir.display()
                    ));
                }
            }
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (tables, _) = crate::play::content()?;
        let init: Rc<RefCell<Option<(MatchInit, MatchStart)>>> = Rc::default();
        let factory = Factory {
            tables: tables.clone(),
            init: Rc::clone(&init),
        };
        let mut cfg = SessionConfig::new(
            RoomCode(room.into()),
            name,
            Role::Player,
            sim::sim_id(tables.content_hash),
            TransportKind::Relay,
        );
        cfg.token = token;
        let u = url.clone();
        let connect = Box::new(move || WsNative::connect(&u));
        let session = Session::new(cfg, connect, factory);
        Ok(Client {
            dir,
            url,
            room: room.into(),
            brain,
            session,
            init,
            info: None,
            host,
            t0: Instant::now(),
            seat: None,
            ctl: None,
            planning: None,
            running: None,
            asked: None,
            done_turn: None,
            steps: Vec::new(),
            note: String::new(),
            credit: 0,
            last_credit: 0,
            mirrored: 0,
            trail_written: 0,
            dir_ready: false,
            over_at: None,
            reported: None,
            reconnects: 0,
            last_ready: 0,
            state: "connecting".into(),
            error: String::new(),
            last_written: None,
        })
    }

    fn now(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64 // fits u64
    }

    /// The main loop; returns the exit code.
    fn run(&mut self) -> u8 {
        say(&format!(
            "artificers-cli join: connecting to {} (room {})",
            self.url, self.room
        ));
        loop {
            let now = self.now();
            self.session.pump(now);
            for ev in self.session.drain_events() {
                self.event(ev);
            }
            let state = self.session.state().clone();
            match state {
                SessionState::Connecting => self.state = "connecting".into(),
                SessionState::Lobby => {
                    self.state = "lobby".into();
                    self.lobby(now);
                }
                SessionState::Playing | SessionState::Reconnecting => {
                    if let Err(e) = self.play(now) {
                        self.error = e;
                        self.state = "failed".into();
                        self.write_state(true);
                        say(&format!("artificers-cli join: FAILED: {}", self.error));
                        self.session.leave();
                        return 1;
                    }
                    if let Some(at) = self.over_at
                        && now.saturating_sub(at) >= LINGER_MS
                    {
                        self.finish();
                        return 0;
                    }
                }
                SessionState::Ended => {
                    if self.over_at.is_some() {
                        self.finish();
                        return 0;
                    }
                    self.state = "ended".into();
                    if self.error.is_empty() {
                        self.error = "the session ended before the match did".into();
                    }
                    self.write_state(true);
                    say(&format!("artificers-cli join: ENDED: {}", self.error));
                    return 1;
                }
                SessionState::Failed(f) => {
                    self.state = "failed".into();
                    self.error = format!("{f:?}");
                    self.write_state(true);
                    say(&format!("artificers-cli join: FAILED: {}", self.error));
                    return 1;
                }
            }
            self.session.flush();
            self.write_state(false);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn event(&mut self, ev: SessionEvent) {
        match ev {
            SessionEvent::Welcome { seat, .. } => say(&format!(
                "artificers-cli join: welcomed{}",
                seat.map_or(String::new(), |s| format!(", seat {}", s.0 + 1))
            )),
            SessionEvent::Reconnecting => {
                self.reconnects += 1;
                say("artificers-cli join: connection lost, reconnecting with the seat token");
            }
            SessionEvent::Reconnected => say("artificers-cli join: reconnected"),
            SessionEvent::Started => say("artificers-cli join: match started"),
            SessionEvent::Error(code) => say(&format!("artificers-cli join: room says {code:?}")),
            SessionEvent::MatchEnded(outcome) => {
                self.reported = Some(outcome);
                self.over_at = Some(self.now());
            }
            SessionEvent::Desync(t) => {
                self.error = format!("desync at turn {}", t + 1);
                say(&format!("artificers-cli join: DESYNC at turn {}", t + 1));
            }
            SessionEvent::Draining => {
                say("artificers-cli join: the relay is draining; this match runs on")
            }
            SessionEvent::Failed(f) => self.error = format!("{f:?}"),
            SessionEvent::ClaimToken { seat, token } => {
                if let Some(h) = &mut self.host
                    && !h.tokens.iter().any(|(_, t)| *t == token)
                {
                    h.tokens.retain(|(s, _)| *s != seat);
                    h.tokens.push((seat, token.clone()));
                    say(&format!("TOKEN seat {} {}", seat.0 + 1, token.to_hex()));
                    let tokens: Vec<Value> = h
                        .tokens
                        .iter()
                        .map(|(s, t)| json!({"seat": s.0 + 1, "token": t.to_hex()}))
                        .collect();
                    let room = json!({"room": self.room, "url": h.url, "map": h.map,
                        "tokens": tokens});
                    let _ = write_atomic(&self.dir.join("room.json"), &room.to_string());
                }
            }
            SessionEvent::Lobby(_)
            | SessionEvent::WatchTicket(_)
            | SessionEvent::WatchChallenge(_)
            | SessionEvent::Watchers(_)
            | SessionEvent::BlobReady(_)
            | SessionEvent::Ephemeral { .. }
            | SessionEvent::SnapshotPending { .. }
            | SessionEvent::SnapshotRestored { .. }
            | SessionEvent::SnapshotRejected { .. }
            | SessionEvent::EpochRestarted { .. } => {}
        }
    }

    /// Lobby duties: ready our seat; as host, set the room up and start it.
    fn lobby(&mut self, now: u64) {
        let Some(l) = self.session.lobby().cloned() else {
            return;
        };
        let owned = self.session.owned_seats();
        if let Some(h) = &mut self.host
            && !h.setup_done
            && l.seats
                .first()
                .is_some_and(|s| s.owner == self.session.conn())
        {
            h.setup_done = true;
            let mut config = l.config.clone();
            config.hp = h.hp;
            config.round_limit = h.rounds;
            let _ = self.session.lobby_op(LobbyOp::SetConfig(config));
            if let Some(t) = h.llm_think {
                let _ = self.session.set_llm_think(t);
            }
            let have = l
                .seats
                .iter()
                .filter(|s| s.kind == proto::SeatKind::Bot(proto::BotKind::LlmHarness))
                .count();
            for _ in have..usize::from(h.llm_slots) {
                let _ = self
                    .session
                    .lobby_op(LobbyOp::AddBot(proto::BotKind::LlmHarness));
            }
            let _ = self.session.set_level(h.level.clone());
        }
        let unready = owned
            .iter()
            .any(|s| l.seats.get(usize::from(s.0)).is_some_and(|x| !x.ready));
        if unready && now.saturating_sub(self.last_ready) >= 1000 {
            self.last_ready = now;
            let _ = self.session.lobby_op(LobbyOp::SetReady(true));
        }
        if let Some(h) = &mut self.host {
            let ok = l.seats.len() >= h.players
                && l.level.is_some()
                && l.seats
                    .iter()
                    .all(|s| s.ready && s.owner.is_some() && s.level_ack == proto::LevelAck::Ok);
            if ok && now.saturating_sub(h.last_start) >= 1000 {
                h.last_start = now;
                say("artificers-cli host: everyone is ready; starting");
                let _ = self.session.lobby_op(LobbyOp::Start);
            }
        }
    }

    /// One frame of the match: advance, play our seat, mirror.
    fn play(&mut self, now: u64) -> Result<(), String> {
        if self.session.lockstep().is_none() {
            return Ok(());
        }
        if !self.dir_ready {
            self.prepare_dir()?;
        }
        let elapsed = now.saturating_sub(self.last_credit);
        self.last_credit = now;
        // In thousandths of a tick: this runs every few milliseconds, less than a tick each time.
        self.credit = (self.credit + elapsed * LOCAL_TICKS_PER_SEC).min(MAX_CREDIT_TICKS * 1000);
        let seat = self.seat.ok_or("no seat")?;
        let mut events = Vec::new();
        let ls = self.session.lockstep_mut().ok_or("no lockstep")?;
        ls.advance(2000, &mut events);
        let info = self.info.as_ref().ok_or("no match info")?;
        let ctl = self.ctl.get_or_insert_with(|| Controller::new(seat));
        while self.credit >= 1000 && ls.local_turn() == Some(seat) {
            let turn = ls.sim().turn().turn;
            if ctl.wants_plan(ls.sim()) {
                // A new decision: bot plan (threaded) or plan.json.
                let plan = match self.brain {
                    Brain::Bot(k) => match self.planning.take() {
                        Some(h) if h.is_finished() => h
                            .join()
                            .map_err(|_| "the bot planner panicked".to_string())?,
                        Some(h) => {
                            self.planning = Some(h);
                            break;
                        }
                        None => {
                            let (sim, info) = (ls.sim().clone(), info.clone());
                            self.planning = Some(std::thread::spawn(move || {
                                Bot::new(k, seat).plan(&sim, &info)
                            }));
                            break;
                        }
                    },
                    Brain::Files => match read_plan(&self.dir, turn) {
                        Some(p) => p,
                        None => {
                            if self.asked != Some(turn) {
                                self.asked = Some(turn);
                                self.steps.clear();
                                self.note.clear();
                                self.state = "your_turn".into();
                                self.last_written = None;
                                // The mirror must show this decision point first.
                                Self::mirror(
                                    &self.dir,
                                    ls,
                                    &mut self.mirrored,
                                    &mut self.trail_written,
                                )?;
                                say(&format!(
                                    "artificers-cli join: your turn (turn {})",
                                    turn + 1
                                ));
                            }
                            break;
                        }
                    },
                };
                let plan = match artificer_of(ls.sim(), seat) {
                    Some(w) => match plan.check(ls.sim(), info, w) {
                        Ok(()) => plan,
                        Err(e) => {
                            self.note = format!("plan refused here ({e}); the turn was passed");
                            TurnPlan {
                                steps: vec![agent::Step::EndTurn],
                            }
                        }
                    },
                    None => plan,
                };
                ctl.set_plan(ls.sim(), &plan);
                self.running = Some(turn);
                self.state = "running".into();
                self.last_written = None;
            }
            let input = ctl.input(ls.sim(), info);
            events.clear();
            if !ls.push_local(input, &mut events) {
                break;
            }
            ctl.observe(&events);
            self.credit -= 1000;
        }
        // Our turn (or the one we were asked for) has resolved in the canonical log.
        let caught_up = ls.caught_up();
        let cur = ls.sim().turn().turn;
        let over = ls.outcome().is_some();
        if caught_up {
            let pending = self
                .running
                .or(self.asked.filter(|_| self.brain == Brain::Files));
            if let Some(t) = pending
                && (cur > t || over)
            {
                if self.running.is_none() {
                    self.note = "no plan arrived before the room's deadline: the turn was \
                                 forfeited"
                        .into();
                    let _ = std::fs::remove_file(self.dir.join("plan.json"));
                }
                self.steps = crate::matchcmd::step_lines(ctl.reports());
                self.running = None;
                self.asked = None;
                Self::mirror(&self.dir, ls, &mut self.mirrored, &mut self.trail_written)?;
                self.done_turn = Some(t);
                self.state = "waiting".into();
                self.last_written = None;
            } else if self.running.is_none() && self.asked.is_none() && !over {
                self.state = "waiting".into();
            }
            if ls.log().len() != self.mirrored || ls.hash_trail().len() != self.trail_written {
                Self::mirror(&self.dir, ls, &mut self.mirrored, &mut self.trail_written)?;
            }
            if over && self.over_at.is_none() {
                self.over_at = Some(now);
                say(&format!(
                    "artificers-cli join: MATCH OVER ({:?})",
                    ls.outcome()
                ));
            }
        }
        Ok(())
    }

    /// Writes the canonical log and (caught up) trail.
    fn mirror(
        dir: &Path,
        ls: &proto::Lockstep<Sim>,
        mirrored: &mut usize,
        trail_written: &mut usize,
    ) -> Result<(), String> {
        let mut log = String::new();
        for e in ls.log() {
            log.push_str(&serde_json::to_string(e).map_err(|e| e.to_string())?);
            log.push('\n');
        }
        write_atomic(&dir.join("log.jsonl"), &log)?;
        *mirrored = ls.log().len();
        if ls.caught_up() {
            let mut trail = String::new();
            for h in ls.hash_trail() {
                trail.push_str(&serde_json::to_string(h).map_err(|e| e.to_string())?);
                trail.push('\n');
            }
            write_atomic(&dir.join("trail.jsonl"), &trail)?;
            *trail_written = ls.hash_trail().len();
        }
        Ok(())
    }

    /// At `Start`: our seat, match info, and the DIR files.
    fn prepare_dir(&mut self) -> Result<(), String> {
        let (init, start) = self
            .init
            .borrow()
            .clone()
            .ok_or("no MatchInit after Start")?;
        self.info = Some(MatchInfo::from_init(&init));
        let owned = self.session.owned_seats();
        let seat = *owned.first().ok_or("we own no seat in this match")?;
        self.seat = Some(seat);
        let blobs = std::iter::once(start.level).chain(start.seats.iter().filter_map(|s| s.skin));
        std::fs::create_dir_all(self.dir.join("blobs")).map_err(|e| e.to_string())?;
        for h in blobs {
            let bytes = self
                .session
                .blobs()
                .get(h)
                .ok_or("a start blob is missing")?;
            std::fs::write(blob_path(&self.dir, h), bytes).map_err(|e| e.to_string())?;
        }
        write_atomic(
            &self.dir.join("start.json"),
            &serde_json::to_string(&start).map_err(|e| e.to_string())?,
        )?;
        let n = start.seats.len();
        let seats: Vec<String> = (0..n)
            .map(|i| {
                if i == usize::from(seat.0) {
                    self.brain.seat_label().to_string()
                } else {
                    "remote".to_string()
                }
            })
            .collect();
        let map = self.host.as_ref().map_or_else(
            || format!("relay level {:08x}", (start.level.0 >> 96) as u32),
            |h| h.map.clone(),
        );
        let file = MatchFile {
            v: 1,
            sim_version: sim::SIM_VERSION,
            map,
            seed: start.seed,
            seats: seats.clone(),
            books: start
                .seats
                .iter()
                .map(|s| Some(s.spellbook.name.clone()))
                .collect(),
            hp: start.config.hp,
            max_ticks: 400_000,
            joined: Some(Joined {
                url: self.url.clone(),
                room: self.room.clone(),
                seat: seat.0,
            }),
        };
        let fresh = !self.dir.join("meta.json").exists();
        write_atomic(
            &self.dir.join("match.json"),
            &serde_json::to_string_pretty(&file.to_json()).map_err(|e| e.to_string())?,
        )?;
        if fresh {
            let mut meta = Meta::default();
            for v in [
                &mut meta.plans,
                &mut meta.rejected,
                &mut meta.cursor,
                &mut meta.failed_steps,
            ] {
                v.resize(n, 0);
            }
            write_atomic(
                &self.dir.join("meta.json"),
                &serde_json::to_string_pretty(&meta.to_json()).map_err(|e| e.to_string())?,
            )?;
            append(
                &self.dir.join("transcript.md"),
                &format!(
                    "# Match transcript (joined)\n\nroom {} at {}, seat {} of {:?}, books {:?}, \
                     hp {}, seed {}, sim_version {}\n\n",
                    self.room,
                    self.url,
                    seat.0 + 1,
                    seats,
                    file.books,
                    file.hp,
                    file.seed,
                    file.sim_version
                ),
            );
        } else {
            append(
                &self.dir.join("transcript.md"),
                &format!(
                    "## artificers-cli join (re)attached to room {}\n\n",
                    self.room
                ),
            );
        }
        // Rewrite the mirror at the next frame (a restarted process replaces an old one).
        self.mirrored = usize::MAX;
        self.dir_ready = true;
        say(&format!(
            "artificers-cli join: playing seat {} of {} ({}); DIR {}",
            seat.0 + 1,
            n,
            self.brain.seat_label(),
            self.dir.display()
        ));
        Ok(())
    }

    /// Rewrites `join.json` on change, or as a heartbeat once a second.
    fn write_state(&mut self, force: bool) {
        let now = unix_ms();
        if !force
            && let Some((s, at)) = &self.last_written
            && *s == self.state
            && now.saturating_sub(*at) < 1000
        {
            return;
        }
        let ls = self.session.lockstep();
        let turn = ls.map(|l| l.sim().turn().turn);
        let v = json!({
            "updated_ms": now,
            "pid": std::process::id(),
            "state": self.state,
            "room": self.room,
            "url": self.url,
            "seat": self.seat.map(|s| s.0 + 1),
            "brain": self.brain.seat_label(),
            "turn": if self.state == "your_turn" { self.asked } else { turn },
            "done_turn": self.done_turn,
            "steps": self.steps,
            "note": self.note,
            "error": self.error,
            "outcome": self.reported.or_else(|| ls.and_then(|l| l.outcome())).map(|o| format!("{o:?}")),
            "trail_len": ls.map(|l| l.hash_trail().len()),
            "final_hash": ls.and_then(|l| l.hash_trail().last()).map(|h| format!("{:016x}", h.hash)),
            "reconnects": self.reconnects,
            "rtt_ms": self.session.rtt(),
        });
        if write_atomic(&self.dir.join("join.json"), &v.to_string()).is_ok() {
            self.last_written = Some((self.state.clone(), now));
        }
    }

    fn finish(&mut self) {
        if let Some(ls) = self.session.lockstep() {
            let _ = Self::mirror(&self.dir, ls, &mut self.mirrored, &mut self.trail_written);
        }
        self.state = "over".into();
        self.write_state(true);
        let ls = self.session.lockstep();
        say(&format!(
            "artificers-cli join: done: outcome {:?}, {} turn hashes, final {}",
            self.reported.or_else(|| ls.and_then(|l| l.outcome())),
            ls.map_or(0, |l| l.hash_trail().len()),
            ls.and_then(|l| l.hash_trail().last())
                .map_or("-".into(), |h| format!("{:016x}", h.hash))
        ));
        self.session.leave();
    }
}

/// The artificer `seat` plays now (the active one on its turn).
fn artificer_of(sim: &Sim, seat: SeatId) -> Option<sim::ArtificerId> {
    let t = sim.turn();
    if t.active_seat == Some(seat) {
        return t.active_artificer;
    }
    sim.artificers()
        .into_iter()
        .find(|w| w.seat == Some(seat))
        .map(|w| w.id)
}

/// `plan.json` for `turn`, if present (a stale one is deleted).
fn read_plan(dir: &Path, turn: u32) -> Option<TurnPlan> {
    let path = dir.join("plan.json");
    let v = read_json(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    if v.get("turn").and_then(Value::as_u64) != Some(u64::from(turn)) {
        return None;
    }
    let plan = v.get("plan")?;
    TurnPlan::from_json(&plan.to_string()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_urls_from_any_relay_address() {
        let r = "ABC123";
        for (base, want) in [
            ("ws://127.0.0.1:8080", "ws://127.0.0.1:8080/ws?room=ABC123"),
            ("ws://127.0.0.1:8080/", "ws://127.0.0.1:8080/ws?room=ABC123"),
            (
                "http://127.0.0.1:8080",
                "ws://127.0.0.1:8080/ws?room=ABC123",
            ),
            (
                "https://artificers.fly.dev",
                "wss://artificers.fly.dev/ws?room=ABC123",
            ),
            ("wss://x.fly.dev/ws", "wss://x.fly.dev/ws?room=ABC123"),
            ("ws://h:1/ws?room=ZZZ999", "ws://h:1/ws?room=ZZZ999"),
        ] {
            assert_eq!(ws_url(base, r), want, "{base}");
        }
    }

    #[test]
    fn rooms_urls_from_http_https_ws_wss() {
        for (base, want) in [
            ("http://127.0.0.1:8080", "http://127.0.0.1:8080/api/rooms"),
            ("http://127.0.0.1:8080/", "http://127.0.0.1:8080/api/rooms"),
            (
                "https://artificers.fly.dev",
                "https://artificers.fly.dev/api/rooms",
            ),
            (
                "https://artificers.fly.dev/",
                "https://artificers.fly.dev/api/rooms",
            ),
            ("ws://127.0.0.1:8080/ws", "http://127.0.0.1:8080/api/rooms"),
            (
                "wss://artificers.fly.dev/ws?room=ABC123",
                "https://artificers.fly.dev/api/rooms",
            ),
        ] {
            assert_eq!(rooms_url(base).as_deref(), Ok(want), "{base}");
        }
        for bad in ["ftp://x.fly.dev", "x.fly.dev", "https://"] {
            assert!(rooms_url(bad).is_err(), "{bad} accepted");
        }
    }

    #[test]
    fn flags_parse() {
        let a: Vec<String> = [
            "ws://h:1",
            "--room",
            "abc123",
            "--bot=easy",
            "--rounds",
            "4",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (url, f) = parse(&a, &["--room", "--bot", "--rounds"]).unwrap();
        assert_eq!(url, "ws://h:1");
        assert_eq!(flag(&f, "--bot"), Some("easy"));
        assert_eq!(num(&f, "--rounds", 30u16), Ok(4));
        assert!(parse(&a, &["--room"]).is_err());
        assert_eq!(brain(&f, None), Ok(Brain::Bot(BotKind::Easy)));
    }
}

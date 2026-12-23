//! `artificers-cli match …`: the turn-file match commands over [`crate::matchdir`]. Every command prints its
//! whole answer to stdout (errors to stderr) and exits 0 on success, 1 on a rejected plan or a
//! failed check, 2 on bad usage.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use agent::{Detail, TurnPlan};
use serde_json::Value;
use sim::{ArtificerView, Outcome, SeatId};

use crate::matchdir::{Live, MAX_ACT_LINES, MatchFile, Stop};

/// The rules primer (`artificers-cli match rules`).
pub const RULES: &str = include_str!("../../../docs/playtest/rules-primer.md");

pub const USAGE: &str = "\
artificers-cli match new DIR [--map M] [--seed N] [--seats llm,bot:easy] [--books ignis,volta] [--hp N]
                                     start a match in DIR (seats: llm, bot:easy, bot:tactical, pass)
artificers-cli match rules                       the rules primer: read it first
artificers-cli match observe DIR [--seat N] [--detail brief|standard|full] [--driver shell|file]
                                     what your artificer sees, and your options (--driver file:
                                     for players who only write plan files; no commands shown)
artificers-cli match preview DIR (--slot N --aim DEG --power P | --plan JSON | --plan-file F)
                 [--ticks N] [--seat N]
                                     where a shot flies: 0.6 s by default (the HUD arc), up to
                                     180 ticks with --ticks; with a plan, from where its moves end
artificers-cli match act DIR (--plan JSON | --plan-file F) [--seat N]
                                     play your turn; prints what happened
artificers-cli match status DIR [--wait SECS]    whose turn, HP, result (--wait: in a DIR made by artificers-cli join,
                                     block until it is your turn or the match is over)
artificers-cli match replay-check DIR            replay the log and compare the hash trail
artificers-cli match summarize [--no-replay] DIR...
                                     one table over several matches (--no-replay skips re-verifying the hash trail)
artificers-cli match serve                       persistent stdio JSON-Lines daemon mode
Seats are numbered from 1 (seat 1 plays W1).";

/// Runs `artificers-cli match <args>`; returns the process exit code.
pub fn main(args: &[String]) -> u8 {
    if args.first().map(String::as_str) == Some("serve") {
        if args.len() > 1 {
            eprintln!("artificers-cli match serve: takes no arguments\n{USAGE}");
            return 2;
        }
        return cmd_serve();
    }
    let r = match args.first().map(String::as_str) {
        Some("rules") => {
            println!("{RULES}");
            Ok(0)
        }
        Some("new") => cmd_new(&args[1..], None).map(print_out),
        Some("observe") => cmd_observe(&args[1..], None).map(print_out),
        Some("preview") => cmd_preview(&args[1..], None).map(print_out),
        Some("act") => cmd_act(&args[1..], None).map(print_out),
        Some("status") => cmd_status(&args[1..], None).map(print_out),
        Some("replay-check") => cmd_replay_check(&args[1..], None).map(print_out),
        Some("summarize") => cmd_summarize(&args[1..]).map(print_out),
        _ => Err(Usage(String::new())),
    };
    match r {
        Ok(code) => code,
        Err(Usage(e)) => {
            if !e.is_empty() {
                eprintln!("artificers-cli match: {e}");
            }
            eprintln!("{USAGE}");
            2
        }
    }
}

fn print_out((code, out): (u8, String)) -> u8 {
    print!("{out}");
    code
}

/// A usage or load error (exit 2).
#[derive(Debug)]
struct Usage(String);

impl From<String> for Usage {
    fn from(s: String) -> Usage {
        Usage(s)
    }
}

/// `DIR` then `--flag value` pairs.
fn parse(args: &[String], flags: &[&str]) -> Result<(PathBuf, Vec<(String, String)>), Usage> {
    let Some(dir) = args.first().filter(|a| !a.starts_with("--")) else {
        return Err(Usage("missing DIR".into()));
    };
    Ok((PathBuf::from(dir), parse_flags(&args[1..], flags)?))
}

fn parse_flags(args: &[String], flags: &[&str]) -> Result<Vec<(String, String)>, Usage> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        // `--flag=value` as well as `--flag value`.
        let (f, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        if !flags.contains(&f.as_str()) {
            return Err(Usage(format!(
                "unknown flag {f:?} (expected one of {})",
                flags.join(", ")
            )));
        }
        let v = match inline {
            Some(v) => v,
            None => it
                .next()
                .cloned()
                .ok_or_else(|| Usage(format!("{f} needs a value")))?,
        };
        out.push((f, v));
    }
    Ok(out)
}

fn flag<'a>(flags: &'a [(String, String)], name: &str) -> Option<&'a str> {
    flags
        .iter()
        .rev()
        .find(|(f, _)| f == name)
        .map(|(_, v)| v.as_str())
}

fn cmd_replay_check(
    args: &[String],
    cache: Option<&mut ServeState>,
) -> Result<(u8, String), Usage> {
    let (dir, _) = parse(args, &[])?;
    let res = match cache {
        Some(state) => {
            let live = state.get_or_load(&dir)?;
            replay_check_output(live)
        }
        None => {
            let live = Live::load(&dir)?;
            replay_check_output(&live)
        }
    };
    Ok(res)
}

fn replay_check_output(live: &Live) -> (u8, String) {
    match live.replay_check() {
        Ok(n) => (
            0,
            format!(
                "replay-check ok: the log ({} entries) replays to the same {n} turn hashes\n",
                live_log_len(live)
            ),
        ),
        Err(e) => (1, format!("replay-check FAILED: {e}\n")),
    }
}

fn live_log_len(live: &Live) -> usize {
    std::fs::read_to_string(live.dir.join("log.jsonl"))
        .map(|t| t.lines().count())
        .unwrap_or(0)
}

/// `--seat N` (1-based) to a seat.
fn seat_flag(flags: &[(String, String)], n: usize) -> Result<Option<SeatId>, Usage> {
    match flag(flags, "--seat") {
        None => Ok(None),
        Some(v) => match v.trim_start_matches(['W', 'w']).parse::<usize>() {
            Ok(k) if (1..=n).contains(&k) => Ok(Some(SeatId((k - 1) as u8))), // ≤ 2
            _ => Err(Usage(format!("--seat must be 1..={n}, got {v:?}"))),
        },
    }
}

fn wiz(sim: &sim::Sim, seat: SeatId) -> Option<ArtificerView> {
    let t = sim.turn();
    let ws = sim.artificers();
    if t.active_seat == Some(seat)
        && let Some(id) = t.active_artificer
    {
        return ws.into_iter().find(|w| w.id == id);
    }
    ws.into_iter().find(|w| w.seat == Some(seat))
}

fn outcome_text(live: &Live, o: Outcome) -> String {
    match o {
        Outcome::Draw => "draw".into(),
        Outcome::Win(t) => {
            let seats: Vec<String> = live
                .sim()
                .artificers()
                .iter()
                .filter(|w| w.team == t)
                .filter_map(|w| w.seat)
                .map(|s| format!("seat {} {}", s.0 + 1, live.file.seats[usize::from(s.0)]))
                .collect();
            format!("team {} wins ({})", agent::team_label(t), seats.join(", "))
        }
    }
}

/// Whose turn and what to run next.
fn next_line(live: &Live) -> String {
    let d = live.dir.display();
    if let Some(o) = live.sim().turn().outcome {
        return format!(
            "MATCH OVER: {}. Report your findings (see docs/playtest/llm-playtest.md).",
            outcome_text(live, o)
        );
    }
    match live.deciding() {
        Some(s) => {
            let w = wiz(live.sim(), s).map_or("?".into(), |w| agent::artificer_label(w.id));
            let seat = if live.file.seats.iter().filter(|x| *x == "llm").count() > 1 {
                format!(" --seat {}", s.0 + 1)
            } else {
                String::new()
            };
            format!(
                "NEXT: seat {} ({w}, llm) to act. Run: artificers-cli match observe {d}{seat}",
                s.0 + 1
            )
        }
        None if live.is_joined() => joined_next(live),
        None => format!(
            "NEXT: no llm seat is waiting (tick {}); this is a softlock, report it",
            live.sim().tick_count()
        ),
    }
}

/// `next_line` for a joined DIR when it is not our turn.
fn joined_next(live: &Live) -> String {
    let d = live.dir.display();
    let j = live.join.as_ref();
    let state = j
        .and_then(|j| j.get("state"))
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let who = live
        .sim()
        .turn()
        .active_seat
        .map_or("the room".to_string(), |s| {
            format!(
                "seat {} ({})",
                s.0 + 1,
                live.file
                    .seats
                    .get(usize::from(s.0))
                    .map_or("?", String::as_str)
            )
        });
    match state {
        "failed" | "ended" => format!(
            "NEXT: the `artificers-cli join` process stopped ({state}: {}); see join.json",
            j.and_then(|j| j.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("no reason")
        ),
        "lobby" | "connecting" => {
            format!(
                "NEXT: the match has not started. Run: artificers-cli match status {d} --wait 300"
            )
        }
        _ => format!(
            "NEXT: waiting for {who} to play (live room). Run: artificers-cli match status {d} --wait 300"
        ),
    }
}

/// `artificers-cli match status DIR [--wait SECS]`: with `--wait` on a joined DIR, blocks until it is our
/// turn, the match is over, or SECS pass.
fn cmd_status(args: &[String], cache: Option<&mut ServeState>) -> Result<(u8, String), Usage> {
    let (dir, flags) = parse(args, &["--wait"])?;
    if let Some(w) = flag(&flags, "--wait") {
        let secs: u64 = w
            .parse()
            .map_err(|_| Usage(format!("--wait takes seconds, got {w:?}")))?;
        let t0 = Instant::now();
        while dir.join("join.json").exists() && t0.elapsed() < Duration::from_secs(secs) {
            let j = join_state(&dir)?;
            let state = j.get("state").and_then(Value::as_str).unwrap_or("");
            if matches!(state, "your_turn" | "over" | "failed" | "ended") {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    } else if dir.join("join.json").exists() {
        join_state(&dir)?;
    }
    let out = match cache {
        Some(state) => format!("{}\n", status(state.get_or_load(&dir)?)),
        None => {
            let live = Live::load(&dir)?;
            format!("{}\n", status(&live))
        }
    };
    Ok((0, out))
}

fn status(live: &Live) -> String {
    let sim = live.sim();
    let t = sim.turn();
    let mut s = format!(
        "match {} seed {} | turn {} round {} | wind {:+.2} | tick {}\n",
        live.file.map,
        live.file.seed,
        t.turn + 1,
        t.round,
        f64::from(t.wind) / 100.0,
        sim.tick_count()
    );
    for w in sim.artificers() {
        let seat = w.seat.map_or(0, |s| usize::from(s.0));
        let _ = writeln!(
            s,
            "  {} seat {} ({}) team {}: hp {}/{}{} at [{}, {}]",
            agent::artificer_label(w.id),
            seat + 1,
            live.file.seats.get(seat).map_or("?", String::as_str),
            agent::team_label(w.team),
            w.hp,
            w.max_hp,
            if w.alive && w.hp > 0 { "" } else { " DOWN" },
            w.pos.x,
            w.pos.y
        );
    }
    let m = &live.meta;
    let _ = writeln!(
        s,
        "  plans accepted {:?}, rejected {:?} (per seat); invariant violations {}; errors {}",
        m.plans,
        m.rejected,
        m.violation_total,
        m.errors.len()
    );
    s.push_str(&next_line(live));
    s
}

// ----------------------------------------------------------------------------------- new

fn cmd_new(args: &[String], cache: Option<&mut ServeState>) -> Result<(u8, String), Usage> {
    let (dir, flags) = parse(
        args,
        &[
            "--map",
            "--seed",
            "--seats",
            "--books",
            "--hp",
            "--max-ticks",
        ],
    )?;
    let num = |k: &str, d: u64| -> Result<u64, Usage> {
        flag(&flags, k).map_or(Ok(d), |v| {
            v.parse()
                .map_err(|_| Usage(format!("{k} needs a number, got {v:?}")))
        })
    };
    let seats: Vec<String> = flag(&flags, "--seats")
        .unwrap_or("llm,bot:easy")
        .split(',')
        .map(str::to_string)
        .collect();
    let books = match flag(&flags, "--books") {
        None => vec![None; seats.len()],
        Some(b) => b
            .split(',')
            .map(|b| (b != "default").then(|| b.to_string()))
            .collect(),
    };
    let file = MatchFile {
        v: 1,
        sim_version: sim::SIM_VERSION,
        map: flag(&flags, "--map").unwrap_or("drowned_apothecary").into(),
        seed: num("--seed", 1)?,
        seats,
        books,
        hp: u16::try_from(num("--hp", u64::from(sim::MatchConfig::duel().hp))?)
            .map_err(|_| Usage("--hp too large".into()))?,
        max_ticks: u32::try_from(num("--max-ticks", 400_000)?)
            .map_err(|_| Usage("--max-ticks too large".into()))?,
        joined: None,
    };
    let (live, stop) = Live::create(&dir, file)?;
    let mut out = format!("created match in {}\n", dir.display());
    if let Stop::TickCap = stop {
        out.push_str("tick cap reached: softlock\n");
    }
    out.push_str(&status(&live));
    out.push_str("\nNew to the game? Run: artificers-cli match rules\n");
    live.transcript(&format!("## new\n\n```\n{out}```\n\n"));
    if let Some(state) = cache {
        state.insert(dir, live);
    }
    Ok((0, out))
}

// ------------------------------------------------------------------------------- observe

/// The seat an observe/preview call is for: `--seat`, else the deciding llm seat, else the
/// first llm seat.
fn viewer(live: &Live, flags: &[(String, String)]) -> Result<SeatId, Usage> {
    if let Some(s) = seat_flag(flags, live.file.seats.len())? {
        return Ok(s);
    }
    if let Some(s) = live.deciding() {
        return Ok(s);
    }
    live.file
        .seats
        .iter()
        .position(|s| s == "llm")
        .map(|i| SeatId(i as u8)) // ≤ 2
        .ok_or_else(|| Usage("no llm seat in this match; pass --seat N".into()))
}

fn cmd_observe(args: &[String], cache: Option<&mut ServeState>) -> Result<(u8, String), Usage> {
    let (dir, flags) = parse(args, &["--seat", "--detail", "--driver"])?;
    let file_driver = match flag(&flags, "--driver") {
        None | Some("shell") => false,
        Some("file") => true,
        Some(d) => return Err(Usage(format!("--driver must be shell or file, got {d:?}"))),
    };
    let detail = match flag(&flags, "--detail") {
        None => Detail::Standard,
        Some(d) => Detail::parse(d).ok_or_else(|| {
            Usage(format!(
                "--detail must be brief, standard or full, got {d:?}"
            ))
        })?,
    };
    let owned;
    let live: &Live = match cache {
        Some(state) => state.get_or_load(&dir)?,
        None => {
            owned = Live::load(&dir)?;
            &owned
        }
    };
    let seat = viewer(live, &flags)?;
    let out = if live.sim().turn().outcome.is_some() {
        // After MATCH OVER there is nothing to decide: the result only.
        format!("{}\n", next_line(live))
    } else {
        observe_text(live, seat, detail, file_driver)
    };
    live.transcript(&format!(
        "## observe seat {} (turn {})\n\n```\n{out}```\n\n",
        seat.0 + 1,
        live.sim().turn().turn + 1
    ));
    Ok((0, out))
}

/// Minimum coarse-grid gas density reported in `match observe`.
const MIN_GAS_OBS_DENS: u16 = 100;
/// Maximum gas cloud components included in `match observe` (keeps JSON concise).
const MAX_GAS_CLOUDS: usize = 10;
const MAX_GAS_CLOUDS_BRIEF: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
struct GasCloudObs {
    species: &'static str,
    /// `[x0, y0, x1, y1]`, inclusive world pixels.
    bbox: [i32; 4],
    peak: u16,
    cells: u32,
    nearest_dist: Option<i32>,
    nearest: Option<String>,
}

impl GasCloudObs {
    fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("species".into(), Value::String(self.species.into()));
        obj.insert("bbox".into(), serde_json::json!(self.bbox));
        obj.insert("peak".into(), serde_json::json!(self.peak));
        obj.insert("cells".into(), serde_json::json!(self.cells));
        if let Some(d) = self.nearest_dist {
            obj.insert("nearest_dist".into(), serde_json::json!(d));
        }
        if let Some(ref who) = self.nearest {
            obj.insert("nearest".into(), Value::String(who.clone()));
        }
        Value::Object(obj)
    }
}

fn gas_cell_bbox(gx: usize, gy: usize, gw: usize, gh: usize, ww: i32, wh: i32) -> [i32; 4] {
    let x0 = (gx as i32 * ww / gw as i32).clamp(0, (ww - 1).max(0));
    let x1 = (((gx + 1) as i32 * ww / gw as i32) - 1).clamp(x0, (ww - 1).max(0));
    let y0 = (gy as i32 * wh / gh as i32).clamp(0, (wh - 1).max(0));
    let y1 = (((gy + 1) as i32 * wh / gh as i32) - 1).clamp(y0, (wh - 1).max(0));
    [x0, y0, x1, y1]
}

fn dist_to_bbox(px: i32, py: i32, b: [i32; 4]) -> i32 {
    let dx = if px < b[0] {
        b[0] - px
    } else if px > b[2] {
        px - b[2]
    } else {
        0
    };
    let dy = if py < b[1] {
        b[1] - py
    } else if py > b[3] {
        py - b[3]
    } else {
        0
    };
    let d2 = i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy);
    i32::try_from(sim::trig::isqrt(d2.unsigned_abs())).unwrap_or(i32::MAX)
}

/// Computes compact connected-component gas cloud summaries per non-empty species
/// (`Miasma`, `Brine`, `Ether`, `Steam`, `Flame`) using integer grid BFS.
fn gas_clouds(sim: &sim::Sim, max: usize) -> Vec<GasCloudObs> {
    let Some(snap) = sim.gas_snapshot() else {
        return Vec::new();
    };
    let gw = usize::from(snap.w);
    let gh = usize::from(snap.h);
    let n = gw.saturating_mul(gh);
    if gw == 0 || gh == 0 || max == 0 {
        return Vec::new();
    }
    let (ww_u, wh_u) = sim.size();
    let (ww, wh) = (i32::from(ww_u), i32::from(wh_u));
    let actors: Vec<(String, i32, i32)> = sim
        .artificers()
        .into_iter()
        .filter(|w| w.alive && w.hp > 0)
        .map(|w| (agent::artificer_label(w.id), w.pos.x, w.pos.y))
        .collect();

    let species_fields: [(&'static str, &[u16]); 5] = [
        ("Miasma", &snap.miasma),
        ("Brine", &snap.brine),
        ("Ether", &snap.ether),
        ("Steam", &snap.steam),
        ("Flame", &snap.flame),
    ];

    let mut out = Vec::new();
    let mut visited = vec![false; n];
    let mut queue = Vec::new();

    for (species, field) in species_fields {
        if field.len() < n {
            continue;
        }
        visited.fill(false);
        for sy in 0..gh {
            for sx in 0..gw {
                let si = sy * gw + sx;
                if visited[si] || field[si] < MIN_GAS_OBS_DENS {
                    continue;
                }
                visited[si] = true;
                queue.clear();
                queue.push((sx, sy));
                let mut q_head = 0usize;
                let mut peak = 0u16;
                let mut cells = 0u32;
                let mut bbox = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
                let mut nearest: Option<(i32, usize)> = None;

                while q_head < queue.len() {
                    let (gx, gy) = queue[q_head];
                    q_head += 1;
                    let idx = gy * gw + gx;
                    let val = field[idx].min(sim::GAS_DENS_MAX);
                    peak = peak.max(val);
                    cells = cells.saturating_add(1);
                    let cb = gas_cell_bbox(gx, gy, gw, gh, ww, wh);
                    bbox[0] = bbox[0].min(cb[0]);
                    bbox[1] = bbox[1].min(cb[1]);
                    bbox[2] = bbox[2].max(cb[2]);
                    bbox[3] = bbox[3].max(cb[3]);
                    for (ai, (_, ax, ay)) in actors.iter().enumerate() {
                        let d = dist_to_bbox(*ax, *ay, cb);
                        if nearest.is_none_or(|(bd, bi)| (d, ai) < (bd, bi)) {
                            nearest = Some((d, ai));
                        }
                    }
                    if gx > 0 {
                        let ni = idx - 1;
                        if !visited[ni] && field[ni] >= MIN_GAS_OBS_DENS {
                            visited[ni] = true;
                            queue.push((gx - 1, gy));
                        }
                    }
                    if gx + 1 < gw {
                        let ni = idx + 1;
                        if !visited[ni] && field[ni] >= MIN_GAS_OBS_DENS {
                            visited[ni] = true;
                            queue.push((gx + 1, gy));
                        }
                    }
                    if gy > 0 {
                        let ni = idx - gw;
                        if !visited[ni] && field[ni] >= MIN_GAS_OBS_DENS {
                            visited[ni] = true;
                            queue.push((gx, gy - 1));
                        }
                    }
                    if gy + 1 < gh {
                        let ni = idx + gw;
                        if !visited[ni] && field[ni] >= MIN_GAS_OBS_DENS {
                            visited[ni] = true;
                            queue.push((gx, gy + 1));
                        }
                    }
                }

                let (nearest_dist, nearest_label) = match nearest {
                    Some((d, ai)) => (Some(d), Some(actors[ai].0.clone())),
                    None => (None, None),
                };
                out.push(GasCloudObs {
                    species,
                    bbox,
                    peak,
                    cells,
                    nearest_dist,
                    nearest: nearest_label,
                });
            }
        }
    }

    // Prioritize the best (nearest/strongest) cloud of each active species so fragmented wisps
    // from one species never crowd out another species when capped (especially in `brief` mode).
    out.sort_by(|a, b| {
        a.species
            .cmp(b.species)
            .then(b.peak.cmp(&a.peak))
            .then(b.cells.cmp(&a.cells))
            .then(
                a.nearest_dist
                    .unwrap_or(i32::MAX)
                    .cmp(&b.nearest_dist.unwrap_or(i32::MAX)),
            )
            .then(a.bbox.cmp(&b.bbox))
    });
    let mut primary = Vec::new();
    let mut rest = Vec::new();
    let mut prev_species: Option<&'static str> = None;
    for c in out {
        if prev_species != Some(c.species) {
            prev_species = Some(c.species);
            primary.push(c);
        } else {
            rest.push(c);
        }
    }
    let rank = |a: &GasCloudObs, b: &GasCloudObs| {
        a.nearest_dist
            .unwrap_or(i32::MAX)
            .cmp(&b.nearest_dist.unwrap_or(i32::MAX))
            .then(b.peak.cmp(&a.peak))
            .then(b.cells.cmp(&a.cells))
            .then(a.species.cmp(b.species))
            .then(a.bbox.cmp(&b.bbox))
    };
    primary.sort_by(rank);
    rest.sort_by(rank);
    primary.extend(rest);
    primary.truncate(max);
    primary.sort_by(rank);
    primary
}

fn gas_note(species: &str, peak: u16) -> &'static str {
    match species {
        "Miasma" => {
            if peak > 140 {
                "ignitable"
            } else {
                "faint"
            }
        }
        "Brine" => {
            if peak >= 900 {
                "conductive/zappable, choking"
            } else if peak >= 350 {
                "conductive/zappable"
            } else {
                "faint"
            }
        }
        "Ether" => {
            if peak >= 700 {
                "lifting, ignitable"
            } else if peak > 180 {
                "ignitable"
            } else {
                "faint"
            }
        }
        "Steam" => {
            if peak >= 1_100 {
                "pushing, scalding"
            } else if peak >= 650 {
                "pushing"
            } else {
                "warm"
            }
        }
        "Flame" => {
            if peak >= 900 {
                "active combustion"
            } else if peak > 220 {
                "burning"
            } else {
                "embers"
            }
        }
        _ => "active",
    }
}

fn format_gas_line(clouds: &[GasCloudObs]) -> String {
    let parts: Vec<String> = clouds
        .iter()
        .map(|c| {
            let note = gas_note(c.species, c.peak);
            let near = match (c.nearest.as_deref(), c.nearest_dist) {
                (Some(who), Some(d)) => format!(", nearest {who} {d}px"),
                _ => String::new(),
            };
            format!(
                "{} [{},{}..{},{}] ({}c peak {}{near}, {note})",
                c.species, c.bbox[0], c.bbox[1], c.bbox[2], c.bbox[3], c.cells, c.peak
            )
        })
        .collect();
    format!("gas: {}\n", parts.join("; "))
}

/// The observation for `seat`: JSON facts, maps as text grids, then the options block.
pub fn observe_text(live: &Live, seat: SeatId, detail: Detail, file_driver: bool) -> String {
    observe_text_for(live, live.sim(), seat, detail, file_driver)
}

fn observe_text_for(
    live: &Live,
    sim: &sim::Sim,
    seat: SeatId,
    detail: Detail,
    file_driver: bool,
) -> String {
    let i = usize::from(seat.0);
    let cursor = live.meta.cursor.get(i).copied().unwrap_or(0) as usize;
    let events = live.events.since(cursor);
    let obs = agent::obs::observe(sim, &live.info, seat, detail, &events);
    let mut facts = obs.clone();
    let maps: Vec<(&str, Value)> = [
        ("map", facts.map.take()),
        ("map_fine", facts.map_fine.take()),
        ("local", facts.local.take()),
    ]
    .into_iter()
    .filter_map(|(k, m)| Some((k, serde_json::to_value(m?).ok()?)))
    .collect();
    let gas_cap = if detail == Detail::Brief {
        MAX_GAS_CLOUDS_BRIEF
    } else {
        MAX_GAS_CLOUDS
    };
    let gas = gas_clouds(sim, gas_cap);
    let gas_json_suffix = if gas.is_empty() {
        String::new()
    } else {
        let arr = Value::Array(gas.iter().map(GasCloudObs::to_json).collect());
        format!(",\"gas\":{arr}")
    };
    let gas_line = if gas.is_empty() {
        String::new()
    } else {
        format_gas_line(&gas)
    };
    let t = sim.turn();
    let mut s = format!(
        "== seat {} observation, turn {} round {}: {} ==\n",
        seat.0 + 1,
        t.turn + 1,
        t.round,
        if obs.your_turn {
            "YOUR TURN"
        } else {
            "not your turn"
        }
    );
    let opts = options(live, seat, &obs, detail, file_driver);
    if detail == Detail::Brief {
        // The CLI wrapper adds a header and `YOUR OPTIONS` around the JSON; if the combined text
        // exceeds the 800-token brief cap, trim oldest events in the JSON so the whole printout
        // stays within budget.
        let cap_chars = Detail::Brief.token_target() * 4;
        while !facts.events.is_empty()
            && s.chars().count()
                + facts.to_json().chars().count()
                + gas_json_suffix.chars().count()
                + 1
                + gas_line.chars().count()
                + opts.chars().count()
                > cap_chars
        {
            facts.events.remove(0);
        }
    }
    let mut facts_json = facts.to_json();
    if !gas_json_suffix.is_empty() && facts_json.ends_with('}') {
        facts_json.pop();
        facts_json.push_str(&gas_json_suffix);
        facts_json.push('}');
    }
    s.push_str(&facts_json);
    s.push('\n');
    if !gas_line.is_empty() {
        s.push_str(&gas_line);
    }
    for (k, m) in maps {
        let scale = m.get("scale").and_then(Value::as_u64).unwrap_or(1);
        let origin = m.get("origin").map_or("[0,0]".into(), |o| o.to_string());
        let legend: Vec<String> = m
            .get("legend")
            .and_then(Value::as_object)
            .map(|l| {
                l.iter()
                    .map(|(g, n)| format!("{g}={}", n.as_str().unwrap_or("?")))
                    .collect()
            })
            .unwrap_or_default();
        let _ = writeln!(
            s,
            "{k}: 1 char = {scale}x{scale} px, top-left at {origin}, row 0 is the top. Legend: {}",
            legend.join(" ")
        );
        if let Some(rows) = m.get("rows").and_then(Value::as_array) {
            for r in rows {
                let _ = writeln!(s, "  {}", r.as_str().unwrap_or(""));
            }
        }
    }
    s.push_str(&opts);
    s
}

fn options(
    live: &Live,
    seat: SeatId,
    obs: &agent::Observation,
    detail: Detail,
    file_driver: bool,
) -> String {
    let d = live.dir.display();
    let sim = live.sim();
    let Some(me) = wiz(sim, seat) else {
        return "you have no artificer left\n".into();
    };
    let mut s = format!(
        "\nYOUR OPTIONS ({}: hover fuel {}):\n",
        agent::artificer_label(me.id),
        me.hover
    );
    let cd_state = |ready: bool, cd: u8, used: bool| -> String {
        if ready {
            "READY".to_string()
        } else if cd > 0 {
            format!("{cd} turn{} left", if cd == 1 { "" } else { "s" })
        } else if used {
            "used this turn".to_string()
        } else {
            "not ready".to_string()
        }
    };
    if matches!(detail, Detail::Brief) {
        // Brief: full spell details are in the JSON above; pack ready slot numbers onto one line
        // and keep full unambiguous cooldown phrasing for spells on cooldown.
        let ready: Vec<String> = obs
            .spells
            .iter()
            .filter(|w| w.ready)
            .map(|w| {
                if w.ult {
                    format!("{} [ULT]", w.slot)
                } else {
                    format!("{}", w.slot)
                }
            })
            .collect();
        if !ready.is_empty() {
            let _ = writeln!(s, "  ready: {}", ready.join(", "));
        }
        for w in obs.spells.iter().filter(|w| !w.ready) {
            let state = cd_state(w.ready, w.cd, false);
            let ult = if w.ult { " [ULT]" } else { "" };
            let _ = writeln!(
                s,
                "  slot {}{ult}: {}, cooldown {} · {state}",
                w.slot, w.delivery, w.cooldown
            );
        }
    } else {
        for w in &obs.spells {
            let state = cd_state(w.ready, w.cd, false);
            let ult = if w.ult { " [ULT]" } else { "" };
            if let Some(how) = &w.instant {
                let _ = writeln!(
                    s,
                    "  slot {}{ult}: {} ({}), cooldown {} · {state}; instant: {how}",
                    w.slot,
                    w.modules.join(" + "),
                    w.delivery,
                    w.cooldown
                );
                continue;
            }
            let _ = writeln!(
                s,
                "  slot {}{ult}: {} ({}), cooldown {} · {state}; dmg {}{}, speed {} px/tick, gravity {}%, wind {}%",
                w.slot,
                w.modules.join(" + "),
                w.delivery,
                w.cooldown,
                w.damage,
                w.blast_radius
                    .map_or(String::new(), |r| format!(", blast r{r}")),
                w.speed.unwrap_or(0.0),
                w.gravity_pct.unwrap_or(0),
                w.wind_pct.unwrap_or(0)
            );
        }
    }
    if let Some(sw) = &obs.swift {
        let sw_state = cd_state(sw.ready, sw.cd, sim.turn().swift_used);
        if matches!(detail, Detail::Brief) {
            let _ = writeln!(
                s,
                "  swift: {}, cooldown {} · {sw_state}",
                sw.name, sw.cooldown
            );
        } else {
            let _ = writeln!(
                s,
                "  swift (once a turn, does not end it): {}, cooldown {} · {sw_state}",
                sw.name, sw.cooldown
            );
        }
    }
    let seat_arg = if live.file.seats.iter().filter(|x| *x == "llm").count() > 1 {
        format!(" --seat {}", seat.0 + 1)
    } else {
        String::new()
    };
    if detail != Detail::Brief {
        s.push_str(
            "  steps: walk {dir: left|right, px} | hover {dir?: left|right|up, ticks} | \
         move_to {x, y, max_ticks?} | wait {ticks} | swift {aim_deg, power} | \
         cast {slot: 1-7, aim_deg, power: 0-1, retreat?} | end_turn\n  \
         angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. \
         60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{\"to\":[x,y]}\n",
        );
    }
    // A worked example: the first ready spell, 20° above the direct bearing to the nearest foe.
    let foe = obs
        .artificers
        .iter()
        .filter(|w| !w.you && !w.ally && !w.knocked_out)
        .filter_map(|w| w.rel.map(|r| (r.dist, r.bearing_deg, w.id.clone())))
        .min();
    let slot = obs.spells.iter().find(|w| w.ready).map(|w| w.slot);
    match (obs.your_turn, foe, slot) {
        (true, Some((_, bearing, id)), Some(slot)) if detail != Detail::Brief => {
            let aim = example_aim(bearing);
            let plan = format!(
                "{{\"steps\":[{{\"cast\":{{\"slot\":{slot},\"aim_deg\":{aim},\"power\":0.7,\
                 \"retreat\":\"flee\"}}}}]}}"
            );
            if file_driver {
                let _ = writeln!(
                    s,
                    "  example plan (illustrative, not advice: {id} is at bearing {bearing}°):\n    \
                     {plan}"
                );
            } else {
                let _ = writeln!(
                    s,
                    "  example (illustrative, not advice: {id} is at bearing {bearing}°):\n    \
                     artificers-cli match preview {d} --slot {slot} --aim {aim} --power 0.7{seat_arg}\n    \
                     artificers-cli match act {d}{seat_arg} --plan '{plan}'"
                );
            }
        }
        (true, Some(_), Some(_)) => {}
        (true, _, None) => {
            if file_driver {
                s.push_str(
                    "  no spell is ready: move and/or pass with {\"steps\":[\"end_turn\"]}\n",
                );
            } else {
                let _ = writeln!(
                    s,
                    "  no spell is ready: move and/or pass with artificers-cli match act {d}{seat_arg} --plan \
                     '{{\"steps\":[{{\"end_turn\":null}}]}}'"
                );
            }
        }
        _ => s.push_str("  (not your turn: wait for the other seat)\n"),
    }
    s
}

/// The worked example's aim: 20° above the direct bearing, in 0..360.
fn example_aim(bearing: i32) -> i32 {
    let b = bearing.rem_euclid(360);
    let aim = if (90..=270).contains(&b) {
        b - 20
    } else {
        b + 20
    };
    aim.rem_euclid(360)
}

// ------------------------------------------------------------------------------- preview

fn cmd_preview(args: &[String], cache: Option<&mut ServeState>) -> Result<(u8, String), Usage> {
    let (dir, flags) = parse(
        args,
        &[
            "--seat",
            "--slot",
            "--aim",
            "--power",
            "--plan",
            "--plan-file",
            "--ticks",
        ],
    )?;
    let owned;
    let live: &Live = match cache {
        Some(state) => state.get_or_load(&dir)?,
        None => {
            owned = Live::load(&dir)?;
            &owned
        }
    };
    let seat = viewer(live, &flags)?;
    let ticks = match flag(&flags, "--ticks") {
        None => agent::aim::HUD_TICKS,
        Some(t) => t
            .parse::<u16>()
            .ok()
            .filter(|t| (1..=agent::action::LONG_PREVIEW_TICKS).contains(t))
            .ok_or_else(|| {
                Usage(format!(
                    "--ticks is 1..={} (60 per second)",
                    agent::action::LONG_PREVIEW_TICKS
                ))
            })?,
    };
    let plan_text = match (flag(&flags, "--plan"), flag(&flags, "--plan-file")) {
        (Some(p), None) => Some(p.to_string()),
        (None, Some(f)) => {
            Some(std::fs::read_to_string(f).map_err(|e| Usage(format!("--plan-file {f}: {e}")))?)
        }
        (None, None) => None,
        _ => return Err(Usage("pass at most one of --plan and --plan-file".into())),
    };
    let num = |k: &str| -> Result<Option<f64>, Usage> {
        flag(&flags, k)
            .map(|v| {
                v.parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| Usage(format!("{k} needs a number")))
            })
            .transpose()
    };
    let (mut steps, mut shot) = (Vec::new(), None);
    if let Some(text) = plan_text {
        let plan = match TurnPlan::from_json(&text) {
            Ok(p) => p,
            Err(e) => {
                return Ok((1, format!("cannot preview this plan: {e}\n")));
            }
        };
        for st in &plan.steps {
            if let agent::Step::Cast {
                slot,
                aim,
                power,
                retreat,
                ..
            } = *st
            {
                shot = Some((slot, aim, power, Some(retreat)));
            }
        }
        steps = plan.steps;
    }
    let (slot, aim, power) = (num("--slot")?, num("--aim")?, num("--power")?);
    if let (Some(slot), Some(aim), Some(power)) = (slot, aim, power) {
        if !(1.0..=sim::SLOTS as f64).contains(&slot)
            || !(0.0..=1.0).contains(&power)
            || power == 0.0
        {
            return Err(Usage(format!(
                "--slot is 1-{}, --power is in (0, 1]",
                sim::SLOTS
            )));
        }
        if aim.abs() > 720.0 {
            return Err(Usage("--aim is degrees, 0 = right, 90 = up".into()));
        }
        let retreat = shot.and_then(|s| s.3);
        shot = Some((
            slot as u8 - 1,
            (aim * 10.0).round() as i32,
            (power * 100.0).round() as u8,
            retreat,
        ));
    } else if slot.is_some() || aim.is_some() || power.is_some() {
        return Err(Usage("--slot, --aim and --power go together".into()));
    }
    let Some(shot) = shot else {
        return Err(Usage(
            "give --slot/--aim/--power, or a plan with a cast step".into(),
        ));
    };
    let out = preview_text(live, seat, &steps, shot, ticks);
    live.transcript(&format!("## preview\n\n```\n{out}```\n\n"));
    Ok((0, out))
}

fn preview_text(
    live: &Live,
    seat: SeatId,
    steps: &[agent::Step],
    (slot, aim_dd, power, retreat): (u8, i32, u8, Option<agent::Retreat>),
    ticks: u16,
) -> String {
    let Some(me0) = wiz(live.sim(), seat) else {
        return "you have no artificer\n".into();
    };
    let mut s = String::new();
    // With movement steps: preview from where they really end, on a clone of the match.
    let moved;
    let sim = if steps.iter().any(|st| !st.is_final()) {
        match agent::rehearse(live.sim(), &live.info, seat, steps) {
            Some(r) => {
                s.push_str("your moves (rehearsed on a copy; the match is unchanged):\n");
                for r in &r.reports {
                    let _ = writeln!(
                        s,
                        "  {}. {} {}{}{} (ends at [{}, {}])",
                        r.step + 1,
                        r.name,
                        if r.ok {
                            "ok"
                        } else if r.partial {
                            "PARTIAL"
                        } else {
                            "FAILED"
                        },
                        r.note.as_ref().map_or(String::new(), |x| format!(": {x}")),
                        r.reason
                            .as_ref()
                            .map_or(String::new(), |x| format!(": {x}")),
                        r.ended_at[0],
                        r.ended_at[1]
                    );
                }
                moved = r.sim;
                &moved
            }
            None => {
                s.push_str("(not your Action phase: previewing from where you stand)\n");
                live.sim()
            }
        }
    } else {
        live.sim()
    };
    let me = wiz(sim, seat).unwrap_or(me0);
    if !me.grounded {
        let (fall_dmg, ring_out, landed_at) = preview_fall_risk(sim, me.id);
        if ring_out || !agent::control::footing_below(sim, &me) {
            let extra = if fall_dmg > 0 {
                format!(" ({fall_dmg} HP fall damage on landing)")
            } else {
                String::new()
            };
            let _ = writeln!(
                s,
                "  WARNING: you end your moves airborne over a drop of more than {} px (or the \
                 abyss){extra}{}",
                agent::control::SAFE_DROP,
                if retreat == Some(agent::Retreat::Stay) {
                    "; retreat \"stay\" will try to hover to footing, but if fuel runs out you fall"
                } else {
                    "; your retreat will try to reach footing first"
                }
            );
        } else if fall_dmg > 0 {
            let where_land = landed_at.map_or(String::new(), |p| format!(" at [{}, {}]", p.x, p.y));
            let _ = writeln!(
                s,
                "  WARNING: you end your moves airborne at [{}, {}] with damaging fall momentum \
                 (landing{where_land} deals {fall_dmg} HP fall damage unless hover breaks the \
                 fall)",
                me.pos.x, me.pos.y
            );
        }
    }
    let mut p = sim::ShotPreview::default();
    let book = me
        .seat
        .and_then(|s| live.info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let ult = if agent::aim::is_ultimate(sim.tables(), book, slot) {
        " [ULT]"
    } else {
        ""
    };
    let head = format!(
        "preview slot {}{ult} at {:.1}° power {}%",
        slot + 1,
        f64::from(aim_dd) / 10.0,
        power
    );
    if let Err(r) = sim.preview_shot(
        me.id,
        slot,
        agent::angle_from_decideg(aim_dd),
        power.max(1),
        ticks,
        &mut p,
    ) {
        let _ = writeln!(
            s,
            "{head}: cannot preview: {}",
            agent::action::reject_text(r)
        );
        return s;
    }
    let _ = write!(s, "{head} from [{}, {}]", me.pos.x, me.pos.y);
    if p.instant {
        s.push_str(" (instant: the whole ray at once)");
    }
    s.push_str(":\n  path:");
    let step = if p.instant { 8 } else { 6 };
    for (k, pt) in p.path.iter().enumerate() {
        if k % step == step - 1 || k + 1 == p.path.len() {
            let _ = write!(s, " [{}, {}]", pt.x, pt.y);
        }
    }
    s.push('\n');
    match p.impact {
        Some(i) => {
            let what = match i.hit {
                sim::PreviewHit::Terrain(m) => live.mat_name(m),
                sim::PreviewHit::Artificer(w) => {
                    format!("artificer {}", agent::artificer_label(w))
                }
                sim::PreviewHit::OutOfBounds => "nothing: it leaves the map".into(),
            };
            let when = if p.instant {
                String::new()
            } else {
                format!(" after {} ticks", i.tick)
            };
            let _ = writeln!(s, "  impact{when} at [{}, {}] on {what}", i.at.x, i.at.y);
        }
        None if p.instant => s.push_str("  the ray hits nothing within its range\n"),
        None => {
            let root_trig = spell_root_trigger(sim.tables(), book, slot);
            let ended_early = p.path.len() < usize::from(ticks)
                || (root_trig.is_some() && p.path.len() == usize::from(ticks) && {
                    let mut probe = sim::ShotPreview::default();
                    sim.preview_shot(
                        me.id,
                        slot,
                        agent::angle_from_decideg(aim_dd),
                        power.max(1),
                        ticks.saturating_add(1),
                        &mut probe,
                    )
                    .is_ok()
                        && probe.impact.is_none()
                        && probe.path.len() == p.path.len()
                });
            if ended_early && let Some(end) = p.path.last() {
                let n = p.path.len();
                match root_trig {
                    Some((sim::tables::TriggerKind::Apex, payload)) => {
                        let extra = payload
                            .map_or(String::new(), |pl| format!(" (triggers {pl} downward)"));
                        let _ = writeln!(
                            s,
                            "  airburst after {n} ticks at [{}, {}]{extra}",
                            end.x, end.y
                        );
                    }
                    Some((sim::tables::TriggerKind::Timer { .. }, payload)) => {
                        let extra = payload.map_or(String::new(), |pl| format!(" (triggers {pl})"));
                        let _ = writeln!(
                            s,
                            "  timed fuse fires after {n} ticks at [{}, {}]{extra}",
                            end.x, end.y
                        );
                    }
                    _ => {
                        let _ = writeln!(
                            s,
                            "  shot expired after {n} ticks at [{}, {}]",
                            end.x, end.y
                        );
                    }
                }
            } else {
                let _ = writeln!(
                    s,
                    "  no impact within {ticks} ticks ({:.1} s); the shot flies on from the last \
                     point{}",
                    f64::from(ticks) / 60.0,
                    if ticks < agent::action::LONG_PREVIEW_TICKS {
                        " (--ticks up to 180 looks further)"
                    } else {
                        ""
                    }
                );
            }
        }
    }
    if let Some(why) = agent::action::self_blast(sim, &live.info, me.id, slot, aim_dd, power) {
        let _ = writeln!(
            s,
            "  WARNING (self-blast guard, the cast would be refused): {}",
            why.trim_start_matches("not cast: ")
        );
    }
    for w in sim.artificers() {
        if w.id == me.id || w.team == me.team || !w.alive {
            continue;
        }
        if let Some((d, pt)) = p
            .path
            .iter()
            .map(|pt| (agent::world::dist(pt.x - w.pos.x, pt.y - w.pos.y), *pt))
            .min_by_key(|x| x.0)
        {
            let _ = writeln!(
                s,
                "  closest to {} (at [{}, {}]): {d} px, at [{}, {}]",
                agent::artificer_label(w.id),
                w.pos.x,
                w.pos.y,
                pt.x,
                pt.y
            );
        }
    }
    s
}

/// The trigger (and next delivery label, if any) on the root cast of `slot`, for previewing
/// mid-air trigger ends like Airburst and Timed Fuse (Q4-3).
fn spell_root_trigger(
    t: &sim::Tables,
    book: &sim::Spellbook,
    slot: u8,
) -> Option<(sim::tables::TriggerKind, Option<String>)> {
    let slots = &book.slot(slot)?.0.0;
    // Idle links and links on companion shots do not end the previewed path.
    if !agent::ShotParams::of_spell(t, slots)?.has_trigger {
        return None;
    }
    let mut seen_delivery = false;
    let mut trigger = None;
    for r in slots {
        let m = t.modules.get(usize::from(r.module))?;
        match m.kind {
            sim::tables::ModuleKind::Delivery(_) if !seen_delivery => seen_delivery = true,
            sim::tables::ModuleKind::Trigger(k) if seen_delivery && trigger.is_none() => {
                trigger = Some(k);
            }
            sim::tables::ModuleKind::Delivery(_) if trigger.is_some() => {
                let payload = match r.material {
                    Some(mat) => {
                        format!("{}[{}]", m.id, t.mat(mat).map_or("?", |p| p.name.as_str()))
                    }
                    None => m.id.clone(),
                };
                return Some((trigger?, Some(payload)));
            }
            _ => {}
        }
    }
    trigger.map(|k| (k, None))
}

/// Checks what happens if an airborne artificer stops hovering at the end of its moves (QA3 R1):
/// simulates idle ticks on a clone until it lands or rings out (up to 180 ticks) and returns
/// `(fall_damage_hp, ringed_out, landed_pos)`.
fn preview_fall_risk(sim: &sim::Sim, id: sim::ArtificerId) -> (u16, bool, Option<sim::Px>) {
    let mut s = sim.clone();
    let mut ev = Vec::new();
    let mut fall_dmg = 0u16;
    let mut ring_out = false;
    for _ in 0..180 {
        ev.clear();
        s.tick(sim::TickInput::default(), &mut ev);
        for e in &ev {
            match *e {
                sim::SimEvent::Damage {
                    artificer,
                    amount,
                    cause: sim::DamageCause::Fall,
                    ..
                } if artificer == id => {
                    fall_dmg = fall_dmg.saturating_add(amount);
                }
                sim::SimEvent::RingOut { artificer, .. } if artificer == id => {
                    ring_out = true;
                }
                _ => {}
            }
        }
        let Some(w) = s.artificers().into_iter().find(|w| w.id == id) else {
            break;
        };
        if ring_out || !w.alive {
            break;
        }
        if w.grounded {
            return (fall_dmg, false, Some(w.pos));
        }
    }
    (fall_dmg, ring_out, None)
}

// ----------------------------------------------------------------------------------- act

fn cmd_act(args: &[String], mut cache: Option<&mut ServeState>) -> Result<(u8, String), Usage> {
    let (dir, flags) = parse(args, &["--seat", "--plan", "--plan-file"])?;
    let text = match (flag(&flags, "--plan"), flag(&flags, "--plan-file")) {
        (Some(p), None) => p.to_string(),
        (None, Some(f)) => {
            std::fs::read_to_string(f).map_err(|e| Usage(format!("--plan-file {f}: {e}")))?
        }
        _ => {
            return Err(Usage(
                "pass exactly one of --plan JSON or --plan-file F".into(),
            ));
        }
    };
    let mut live = match cache.as_deref_mut() {
        Some(state) => state.take_or_load(&dir)?,
        None => Live::load(&dir)?,
    };
    let claimed = seat_flag(&flags, live.file.seats.len())?;
    let Some(seat) = live.deciding() else {
        let out = format!("REJECTED: nobody can act now. {}\n", next_line(&live));
        if let Some(state) = cache.as_deref_mut() {
            state.insert(dir, live);
        }
        return Ok((1, out));
    };
    let n_llm = live.file.seats.iter().filter(|s| *s == "llm").count();
    let reject = |live: &mut Live, who: SeatId, why: String| -> Result<(u8, String), Usage> {
        let i = usize::from(who.0);
        if let Some(r) = live.meta.rejected.get_mut(i) {
            *r += 1;
        }
        live.save_meta()?;
        let out = format!(
            "REJECTED (nothing was applied; the match is unchanged): {why}\n{}\n",
            next_line(live)
        );
        live.transcript(&format!(
            "## act seat {} REJECTED\n\nplan: `{}`\n\n```\n{out}```\n\n",
            who.0 + 1,
            text.trim()
        ));
        Ok((1, out))
    };
    match claimed {
        Some(c) if c != seat => {
            let why = format!(
                "it is seat {}'s turn, not seat {}'s; wait for your turn (artificers-cli match status {})",
                seat.0 + 1,
                c.0 + 1,
                dir.display()
            );
            let res = reject(&mut live, c, why);
            if let Some(state) = cache.as_deref_mut() {
                state.insert(dir, live);
            }
            return res;
        }
        None if n_llm > 1 => {
            let res = reject(
                &mut live,
                seat,
                format!(
                    "two llm seats play this match: pass --seat N (it is seat {}'s turn)",
                    seat.0 + 1
                ),
            );
            if let Some(state) = cache.as_deref_mut() {
                state.insert(dir, live);
            }
            return res;
        }
        _ => {}
    }
    let Some(me) = wiz(live.sim(), seat) else {
        let res = reject(&mut live, seat, "you have no artificer".into());
        if let Some(state) = cache.as_deref_mut() {
            state.insert(dir, live);
        }
        return res;
    };
    let plan = match TurnPlan::from_json(&text)
        .and_then(|p| p.check(live.sim(), &live.info, me.id).map(|()| p))
    {
        Ok(p) => p,
        Err(e) => {
            let res = reject(&mut live, seat, e.to_string());
            if let Some(state) = cache.as_deref_mut() {
                state.insert(dir, live);
            }
            return res;
        }
    };
    let i = usize::from(seat.0);
    let turn = live.sim().turn().turn;
    let hp_before: Vec<(String, u16)> = live
        .sim()
        .artificers()
        .iter()
        .map(|w| (agent::artificer_label(w.id), w.hp))
        .collect();
    let from = live.events.len();
    live.meta.cursor[i] = from as u32; // < 2^32 lines
    live.meta.plans[i] += 1;
    if live.is_joined() {
        return act_joined(live, &dir, seat, turn, &plan, me.id, hp_before, from);
    }
    let driven = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        live.drive(Some((seat, plan.clone())))
    }))
    .unwrap_or_else(|p| {
        Err(format!(
            "panic: {}",
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default()
        ))
    });
    let stop = match driven {
        Ok(s) => s,
        Err(e) => {
            // Leave the log as it was; record the error only.
            let mut fresh = Live::load(&dir)?;
            fresh
                .meta
                .errors
                .push(format!("turn {} seat {}: {e}", turn + 1, seat.0 + 1));
            fresh.save_meta()?;
            let out = format!(
                "ERROR while running your turn (the match is unchanged; this is a bug, report \
                 it): {e}\n"
            );
            fresh.transcript(&format!(
                "## act seat {} ERROR\n\n```\n{out}```\n\n",
                seat.0 + 1
            ));
            if let Some(state) = cache.as_deref_mut() {
                state.insert(dir, fresh);
            }
            return Ok((1, out));
        }
    };
    live.save()?;
    let steps = step_lines(&live.last_reports);
    let out = act_result(
        &live,
        seat,
        turn,
        &plan,
        me.id,
        &hp_before,
        from,
        &steps,
        stop == Stop::TickCap,
    );
    live.transcript(&format!(
        "## act seat {} turn {}\n\nplan: `{}`\n\n```\n{out}```\n\n",
        seat.0 + 1,
        turn + 1,
        plan.to_json()
    ));
    if let Some(state) = cache {
        state.insert(dir, live);
    }
    Ok((0, out))
}

/// One line per step report (`act`'s "your steps").
pub fn step_lines(reports: &[agent::StepReport]) -> Vec<String> {
    reports
        .iter()
        .map(|r| {
            format!(
                "{}. {} {}{}{} (ended at [{}, {}], moved [{:+}, {:+}])",
                r.step + 1,
                r.name,
                if r.ok {
                    "ok"
                } else if r.partial {
                    "PARTIAL"
                } else {
                    "FAILED"
                },
                r.note.as_ref().map_or(String::new(), |x| format!(": {x}")),
                r.reason
                    .as_ref()
                    .map_or(String::new(), |x| format!(": {x}")),
                r.ended_at[0],
                r.ended_at[1],
                r.moved[0],
                r.moved[1]
            )
        })
        .collect()
}

/// What `act` prints once the turn has run: steps, settled positions, events, HP, what next.
#[allow(clippy::too_many_arguments)]
fn act_result(
    live: &Live,
    seat: SeatId,
    turn: u32,
    plan: &TurnPlan,
    me: sim::ArtificerId,
    hp_before: &[(String, u16)],
    from: usize,
    steps: &[String],
    tick_cap: bool,
) -> String {
    let mut out = format!(
        "== seat {} turn {}: plan accepted ({} steps) ==\nyour steps:\n",
        seat.0 + 1,
        turn + 1,
        plan.steps.len()
    );
    for l in steps {
        let _ = writeln!(out, "  {l}");
    }
    let lines = live.events.since(from);
    // Where everyone really ended up once your turn resolved (retreat and chaos falls included).
    let settled = format!("T{} settled", turn + 1);
    if let Some(l) = lines.iter().find(|l| l.starts_with(&settled)) {
        let _ = writeln!(
            out,
            "after your turn: {}",
            &l[l.find(':').map_or(0, |i| i + 2)..]
        );
        let mine = format!("T{} {} took", turn + 1, agent::artificer_label(me));
        for d in lines.iter().filter(|l| l.starts_with(&mine)) {
            let _ = writeln!(out, "  {}", d.split_once(' ').map_or(d.as_str(), |x| x.1));
        }
    }
    let _ = writeln!(out, "what happened since:");
    for l in lines.iter().take(MAX_ACT_LINES) {
        let _ = writeln!(out, "  {l}");
    }
    if lines.len() > MAX_ACT_LINES {
        let _ = writeln!(out, "  … {} more lines", lines.len() - MAX_ACT_LINES);
    }
    let after = live.sim().artificers();
    let hp: Vec<String> = hp_before
        .iter()
        .zip(&after)
        .map(|((l, b), w)| {
            format!(
                "{l} {b} -> {}{} now at [{}, {}]",
                w.hp,
                if w.alive && w.hp > 0 { "" } else { " (down)" },
                w.pos.x,
                w.pos.y
            )
        })
        .collect();
    let _ = writeln!(out, "hp: {}", hp.join("; "));
    if tick_cap {
        out.push_str("TICK CAP reached: softlock, report it\n");
    }
    if live.meta.violation_total > 0 {
        let _ = writeln!(
            out,
            "invariant violations so far: {} (see meta.json)",
            live.meta.violation_total
        );
    }
    out.push_str(&next_line(live));
    out.push('\n');
    out
}

/// How long `act` waits for the `artificers-cli join` process to play a turn (the room's deadline for an
/// LLM seat is far shorter, so this only trips if the process is stuck).
const JOINED_ACT_TIMEOUT: Duration = Duration::from_secs(300);
/// `join.json` older than this means the `artificers-cli join` process is gone.
const JOIN_STALE_MS: u64 = 10_000;

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64) // fits u64 for 500M years
}

/// The `artificers-cli join` process's state file, if it is fresh.
fn join_state(dir: &Path) -> Result<Value, String> {
    let j = crate::matchdir::read_json(&dir.join("join.json"))?;
    let updated = j.get("updated_ms").and_then(Value::as_u64).unwrap_or(0);
    let state = j.get("state").and_then(Value::as_str).unwrap_or("");
    let finished = matches!(state, "over" | "failed" | "ended");
    if !finished && unix_ms().saturating_sub(updated) > JOIN_STALE_MS {
        return Err(format!(
            "the `artificers-cli join` process for {} is not running (join.json last updated {} s ago); \
             start it again with the same command and token to reconnect",
            dir.display(),
            unix_ms().saturating_sub(updated) / 1000
        ));
    }
    Ok(j)
}

/// `act` on a joined DIR: hand the checked plan to the `artificers-cli join` process through `plan.json`,
/// wait until it has played the turn and the turn has resolved in the room, then report from
/// the mirrored log like a local `act`.
#[allow(clippy::too_many_arguments)]
fn act_joined(
    live: Live,
    dir: &Path,
    seat: SeatId,
    turn: u32,
    plan: &TurnPlan,
    me: sim::ArtificerId,
    hp_before: Vec<(String, u16)>,
    from: usize,
) -> Result<(u8, String), Usage> {
    join_state(dir)?;
    live.save_meta()?;
    let req = serde_json::json!({"turn": turn, "seat": seat.0, "plan": plan.to_json()});
    crate::matchdir::write_atomic(&dir.join("plan.json"), &req.to_string())?;
    let t0 = Instant::now();
    let j = loop {
        std::thread::sleep(Duration::from_millis(50));
        let j = join_state(dir)?;
        let done = j.get("done_turn").and_then(Value::as_u64);
        let state = j.get("state").and_then(Value::as_str).unwrap_or("");
        if done.is_some_and(|d| d >= u64::from(turn))
            || matches!(state, "over" | "failed" | "ended")
        {
            break j;
        }
        if t0.elapsed() > JOINED_ACT_TIMEOUT {
            return Err(Usage(format!(
                "the `artificers-cli join` process did not finish turn {} within {} s",
                turn + 1,
                JOINED_ACT_TIMEOUT.as_secs()
            )));
        }
    };
    let mut live = Live::load(dir)?;
    let steps: Vec<String> = j
        .get("steps")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let mut out = act_result(&live, seat, turn, plan, me, &hp_before, from, &steps, false);
    if let Some(note) = j
        .get("note")
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
    {
        out.insert_str(0, &format!("note from artificers-cli join: {note}\n"));
    }
    live.meta.failed_steps[usize::from(seat.0)] += steps
        .iter()
        .filter(|l| l.contains(" FAILED") || l.contains(" PARTIAL"))
        .count() as u32;
    live.save_meta()?;
    live.transcript(&format!(
        "## act seat {} turn {}\n\nplan: `{}`\n\n```\n{out}```\n\n",
        seat.0 + 1,
        turn + 1,
        plan.to_json()
    ));
    Ok((0, out))
}

// ----------------------------------------------------------------------------- summarize

fn cmd_summarize(args: &[String]) -> Result<(u8, String), Usage> {
    let mut no_replay = false;
    let mut dirs: Vec<&str> = Vec::new();
    for a in args {
        if a == "--no-replay" {
            no_replay = true;
        } else if a.starts_with("--") {
            return Err(Usage(format!("summarize: unknown flag {a:?}")));
        } else {
            dirs.push(a.as_str());
        }
    }
    if dirs.is_empty() {
        return Err(Usage("summarize needs one or more DIRs".into()));
    }
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| match | map seed | seats | result | turns | plans | rejected | failed steps | \
         violations | errors | replay |"
    );
    let _ = writeln!(
        out,
        "| :--- | :--- | :--- | :--- | ---: | :--- | :--- | :--- | ---: | ---: | :--- |"
    );
    let mut bad = 0;
    let mut damage_lines: Vec<String> = Vec::with_capacity(dirs.len());
    for d in dirs {
        let row = match Live::load(Path::new(d)) {
            Err(e) => {
                bad += 1;
                format!("| {d} | | | LOAD FAILED: {e} | | | | | | | |")
            }
            Ok(live) => {
                let t = live.sim().turn();
                let result = match t.outcome {
                    Some(o) => outcome_text(&live, o),
                    None => format!("in progress (turn {})", t.turn + 1),
                };
                let replay = if no_replay {
                    "skipped".to_string()
                } else {
                    match live.replay_check() {
                        Ok(_) => "ok".to_string(),
                        Err(e) => {
                            bad += 1;
                            format!("FAIL: {e}")
                        }
                    }
                };
                let m = &live.meta;
                if m.violation_total > 0 || !m.errors.is_empty() {
                    bad += 1;
                }
                let mut ws: Vec<sim::ArtificerId> = live.damage.iter().map(|x| x.0).collect();
                ws.sort();
                ws.dedup();
                let parts: Vec<String> = ws
                    .iter()
                    .map(|w| {
                        let mut src: Vec<&(sim::ArtificerId, String, u32)> =
                            live.damage.iter().filter(|x| x.0 == *w).collect();
                        src.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1)));
                        let total: u32 = src.iter().map(|x| x.2).sum();
                        let list: Vec<String> =
                            src.iter().map(|x| format!("{} {}", x.2, x.1)).collect();
                        format!(
                            "{} {total} ({})",
                            agent::artificer_label(*w),
                            list.join(", ")
                        )
                    })
                    .collect();
                damage_lines.push(format!(
                    "- {d}: {}",
                    if parts.is_empty() {
                        "none".into()
                    } else {
                        parts.join("; ")
                    }
                ));
                format!(
                    "| {d} | {} {} | {} | {result} | {} | {:?} | {:?} | {:?} | {} | {} | {replay} |",
                    live.file.map,
                    live.file.seed,
                    live.file.seats.join(" v "),
                    t.turn + 1,
                    m.plans,
                    m.rejected,
                    m.failed_steps,
                    m.violation_total,
                    m.errors.len()
                )
            }
        };
        let _ = writeln!(out, "{row}");
    }
    // Who hurt whom (the sim's damage attribution; environment = hazards, chains, falls, DoT).
    out.push_str("\nDamage taken, by source:\n");
    for line in damage_lines {
        let _ = writeln!(out, "{line}");
    }
    Ok((u8::from(bad > 0), out))
}

// --------------------------------------------------------------------------------- serve

/// Maximum number of live matches retained simultaneously in `match serve`'s memory cache.
const MAX_SERVE_CACHE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileSig {
    len: u64,
    modified: Option<SystemTime>,
}

impl FileSig {
    fn of(path: &Path) -> Option<FileSig> {
        let meta = std::fs::metadata(path).ok()?;
        Some(FileSig {
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

/// On-disk fingerprint of a match dir so external edits invalidate the daemon cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DiskSig {
    match_json: Option<FileSig>,
    log_jsonl: Option<FileSig>,
    meta_json: Option<FileSig>,
    trail_jsonl: Option<FileSig>,
}

impl DiskSig {
    fn of(dir: &Path) -> DiskSig {
        DiskSig {
            match_json: FileSig::of(&dir.join("match.json")),
            log_jsonl: FileSig::of(&dir.join("log.jsonl")),
            meta_json: FileSig::of(&dir.join("meta.json")),
            trail_jsonl: FileSig::of(&dir.join("trail.jsonl")),
        }
    }
}

struct CachedMatch {
    live: Live,
    sig: DiskSig,
    last_used: u64,
}

/// Persistent state for `artificers-cli match serve`: holds pre-compiled `Tables` and starter
/// spellbooks in memory across requests plus a bounded LRU cache of live matches.
pub struct ServeState {
    #[allow(dead_code)]
    tables: Arc<sim::Tables>,
    #[allow(dead_code)]
    books: Vec<sim::Spellbook>,
    cache: BTreeMap<PathBuf, CachedMatch>,
    clock: u64,
}

impl ServeState {
    pub fn new() -> Result<ServeState, String> {
        let (tables, books) = crate::play::content()?;
        Ok(ServeState {
            tables,
            books,
            cache: BTreeMap::new(),
            clock: 0,
        })
    }

    fn cache_key(dir: &Path) -> PathBuf {
        std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
    }

    fn touch(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    fn insert(&mut self, dir: PathBuf, live: Live) {
        if live.is_joined() {
            return;
        }
        let key = Self::cache_key(&dir);
        let sig = DiskSig::of(&dir);
        let last_used = self.touch();
        self.cache.insert(
            key,
            CachedMatch {
                live,
                sig,
                last_used,
            },
        );
        while self.cache.len() > MAX_SERVE_CACHE {
            if let Some(evict) = self
                .cache
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(k, _)| k.clone())
            {
                self.cache.remove(&evict);
            } else {
                break;
            }
        }
    }

    fn take_or_load(&mut self, dir: &Path) -> Result<Live, String> {
        let key = Self::cache_key(dir);
        if let Some(entry) = self.cache.remove(&key)
            && !entry.live.is_joined()
            && entry.live.dir == dir
            && entry.sig == DiskSig::of(dir)
        {
            return Ok(entry.live);
        }
        Live::load(dir)
    }

    fn get_or_load(&mut self, dir: &Path) -> Result<&Live, String> {
        let key = Self::cache_key(dir);
        let fresh = self.cache.get(&key).is_some_and(|entry| {
            !entry.live.is_joined() && entry.live.dir == dir && entry.sig == DiskSig::of(dir)
        });
        if !fresh {
            self.cache.remove(&key);
            let live = Live::load(dir)?;
            if !live.is_joined() {
                let sig = DiskSig::of(dir);
                let last_used = self.touch();
                self.cache.insert(
                    key.clone(),
                    CachedMatch {
                        live,
                        sig,
                        last_used,
                    },
                );
            } else {
                return Err(
                    "joined match directories are always read fresh; unexpected cache call".into(),
                );
            }
        } else {
            let last_used = self.touch();
            if let Some(entry) = self.cache.get_mut(&key) {
                entry.last_used = last_used;
            }
        }
        Ok(&self.cache[&key].live)
    }

    fn handle_json(&mut self, req: &Value) -> (Value, bool) {
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let Some(cmd) = req.get("cmd").and_then(Value::as_str) else {
            return (
                serve_reply(id, 2, "", "missing string field \"cmd\""),
                false,
            );
        };
        if cmd == "quit" {
            return (serve_reply(id, 0, "bye\n", ""), true);
        }
        let args = match request_to_args(cmd, req) {
            Ok(a) => a,
            Err(Usage(msg)) => {
                let err = if msg.is_empty() {
                    format!("unknown command {cmd:?}")
                } else {
                    msg
                };
                return (serve_reply(id, 2, "", &err), false);
            }
        };
        let is_joined = |a: &[String]| {
            a.first()
                .is_some_and(|d| Path::new(d).join("join.json").exists())
        };
        let res = match cmd {
            "rules" => Ok((0, format!("{RULES}\n"))),
            "new" => cmd_new(&args, Some(self)),
            "observe" => {
                let cache = (!is_joined(&args)).then_some(&mut *self);
                cmd_observe(&args, cache)
            }
            "preview" => {
                let cache = (!is_joined(&args)).then_some(&mut *self);
                cmd_preview(&args, cache)
            }
            "act" => {
                let cache = (!is_joined(&args)).then_some(&mut *self);
                cmd_act(&args, cache)
            }
            "status" => {
                let cache = (!is_joined(&args)).then_some(&mut *self);
                cmd_status(&args, cache)
            }
            "replay-check" => {
                let cache = (!is_joined(&args)).then_some(&mut *self);
                cmd_replay_check(&args, cache)
            }
            "summarize" => cmd_summarize(&args),
            _ => Err(Usage(format!("unknown command {cmd:?}"))),
        };
        match res {
            Ok((code, stdout)) => (serve_reply(id, code, &stdout, ""), false),
            Err(Usage(err)) => (serve_reply(id, 2, "", &err), false),
        }
    }
}

fn serve_reply(id: Value, exit: u8, stdout: &str, stderr: &str) -> Value {
    serde_json::json!({
        "id": id,
        "ok": exit == 0,
        "exit": exit,
        "stdout": stdout,
        "stderr": stderr,
    })
}

fn json_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn json_csv(v: &Value) -> Option<String> {
    match v {
        Value::Array(arr) => {
            let parts: Vec<String> = arr
                .iter()
                .map(|x| match x {
                    Value::Null => "default".to_string(),
                    other => json_string(other).unwrap_or_else(|| other.to_string()),
                })
                .collect();
            Some(parts.join(","))
        }
        other => json_string(other),
    }
}

/// Converts a JSON-Lines daemon request into the exact CLI argument list used by `cmd_*`.
fn request_to_args(cmd: &str, req: &Value) -> Result<Vec<String>, Usage> {
    if let Some(arr) = req.get("args").and_then(Value::as_array) {
        return arr
            .iter()
            .map(|v| {
                json_string(v).ok_or_else(|| Usage("args entries must be strings/numbers".into()))
            })
            .collect();
    }
    let mut args = Vec::new();
    let push_opt = |args: &mut Vec<String>, flag: &str, key: &str, csv: bool| {
        if let Some(v) = req.get(key).filter(|v| !v.is_null()) {
            let s = if csv {
                json_csv(v)
            } else if key == "plan" && (v.is_object() || v.is_array()) {
                Some(v.to_string())
            } else {
                json_string(v)
            };
            if let Some(s) = s {
                args.push(flag.to_string());
                args.push(s);
            }
        }
    };
    if cmd == "rules" {
        return Ok(args);
    }
    if cmd == "summarize" {
        if let Some(arr) = req.get("dirs").and_then(Value::as_array) {
            for v in arr {
                if let Some(s) = json_string(v) {
                    args.push(s);
                }
            }
            return Ok(args);
        }
        if let Some(d) = req.get("dir").and_then(json_string) {
            args.push(d);
        }
        return Ok(args);
    }
    let dir = req
        .get("dir")
        .and_then(json_string)
        .ok_or_else(|| Usage(format!("{cmd}: missing \"dir\"")))?;
    args.push(dir);
    match cmd {
        "new" => {
            push_opt(&mut args, "--map", "map", false);
            push_opt(&mut args, "--seed", "seed", false);
            push_opt(&mut args, "--seats", "seats", true);
            push_opt(&mut args, "--books", "books", true);
            push_opt(&mut args, "--hp", "hp", false);
            push_opt(&mut args, "--max-ticks", "max_ticks", false);
        }
        "observe" => {
            push_opt(&mut args, "--seat", "seat", false);
            push_opt(&mut args, "--detail", "detail", false);
            push_opt(&mut args, "--driver", "driver", false);
        }
        "preview" => {
            push_opt(&mut args, "--seat", "seat", false);
            push_opt(&mut args, "--slot", "slot", false);
            if req.get("aim").is_some() {
                push_opt(&mut args, "--aim", "aim", false);
            } else {
                push_opt(&mut args, "--aim", "aim_deg", false);
            }
            push_opt(&mut args, "--power", "power", false);
            push_opt(&mut args, "--plan", "plan", false);
            push_opt(&mut args, "--plan-file", "plan_file", false);
            push_opt(&mut args, "--ticks", "ticks", false);
        }
        "act" => {
            push_opt(&mut args, "--seat", "seat", false);
            push_opt(&mut args, "--plan", "plan", false);
            push_opt(&mut args, "--plan-file", "plan_file", false);
        }
        "status" => {
            push_opt(&mut args, "--wait", "wait", false);
        }
        "replay-check" => {}
        _ => return Err(Usage(format!("unknown command {cmd:?}"))),
    }
    Ok(args)
}

/// Runs the JSON-Lines daemon loop over arbitrary reader/writer streams (used by `cmd_serve` and
/// integration tests).
pub fn serve_io<R: BufRead, W: Write>(
    state: &mut ServeState,
    reader: &mut R,
    writer: &mut W,
) -> Result<(), String> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| format!("stdin read: {e}"))?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (reply, should_quit) = match serde_json::from_str::<Value>(trimmed) {
            Ok(req) if req.is_object() => state.handle_json(&req),
            Ok(_) => (
                serve_reply(Value::Null, 2, "", "request must be a JSON object"),
                false,
            ),
            Err(e) => (
                serve_reply(Value::Null, 2, "", &format!("invalid JSON request: {e}")),
                false,
            ),
        };
        serde_json::to_writer(&mut *writer, &reply).map_err(|e| format!("stdout write: {e}"))?;
        writer
            .write_all(b"\n")
            .map_err(|e| format!("stdout write: {e}"))?;
        writer.flush().map_err(|e| format!("stdout flush: {e}"))?;
        if should_quit {
            break;
        }
    }
    Ok(())
}

fn cmd_serve() -> u8 {
    let mut state = match ServeState::new() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("artificers-cli match serve: failed to load content: {e}");
            return 2;
        }
    };
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = std::io::BufReader::new(stdin.lock());
    let mut writer = std::io::BufWriter::new(stdout.lock());
    match serve_io(&mut state, &mut reader, &mut writer) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("artificers-cli match serve: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "artificers-matchcmd-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn normalize_dir(s: &str, dir: &Path) -> String {
        s.replace(&dir.display().to_string(), "<DIR>")
    }

    #[test]
    fn match_serve_matches_cli_bit_exact() {
        let d_cli = temp_dir("cli");
        let d_srv = temp_dir("srv");
        let _ = std::fs::create_dir_all(d_cli.parent().unwrap());

        let new_args = [
            d_cli.display().to_string(),
            "--map".into(),
            "drowned_apothecary".into(),
            "--seed".into(),
            "2".into(),
            "--seats".into(),
            "llm,bot:tactical".into(),
            "--books".into(),
            "ignis,volta".into(),
        ];
        let (c_new, o_new) = cmd_new(&new_args, None).unwrap();
        assert_eq!(c_new, 0);

        let obs_args = [
            d_cli.display().to_string(),
            "--seat".into(),
            "1".into(),
            "--detail".into(),
            "brief".into(),
        ];
        let (c_obs, o_obs) = cmd_observe(&obs_args, None).unwrap();
        assert_eq!(c_obs, 0);

        let plan = r#"{"steps":[{"cast":{"slot":1,"aim_deg":40,"power":0.6,"retreat":"flee","allow_self_blast":true}}]}"#;
        let prev_args = [
            d_cli.display().to_string(),
            "--seat".into(),
            "1".into(),
            "--plan".into(),
            plan.into(),
            "--ticks".into(),
            "30".into(),
        ];
        let (c_prev, o_prev) = cmd_preview(&prev_args, None).unwrap();
        assert_eq!(c_prev, 0);

        let act_args = [
            d_cli.display().to_string(),
            "--seat".into(),
            "1".into(),
            "--plan".into(),
            plan.into(),
        ];
        let (c_act, o_act) = cmd_act(&act_args, None).unwrap();
        assert_eq!(c_act, 0);

        let rc_args = [d_cli.display().to_string()];
        let (c_rc, o_rc) = cmd_replay_check(&rc_args, None).unwrap();
        assert_eq!(c_rc, 0);

        let requests = [
            serde_json::json!({
                "id": 1,
                "cmd": "new",
                "dir": d_srv.display().to_string(),
                "map": "drowned_apothecary",
                "seed": 2,
                "seats": "llm,bot:tactical",
                "books": "ignis,volta",
            }),
            serde_json::json!({
                "id": 2,
                "cmd": "observe",
                "dir": d_srv.display().to_string(),
                "seat": 1,
                "detail": "brief",
            }),
            serde_json::json!({
                "id": 3,
                "cmd": "preview",
                "dir": d_srv.display().to_string(),
                "seat": 1,
                "plan": serde_json::from_str::<Value>(plan).unwrap(),
                "ticks": 30,
            }),
            serde_json::json!({
                "id": 4,
                "cmd": "act",
                "dir": d_srv.display().to_string(),
                "seat": 1,
                "plan": plan,
            }),
            serde_json::json!({
                "id": 5,
                "cmd": "replay-check",
                "dir": d_srv.display().to_string(),
            }),
            serde_json::json!({"id": 6, "cmd": "quit"}),
        ];
        let mut input = String::new();
        input.push_str("{not valid json\n");
        for r in &requests {
            input.push_str(&r.to_string());
            input.push('\n');
        }
        // Trailing request after quit must not execute.
        input.push_str(r#"{"id":7,"cmd":"rules"}"#);
        input.push('\n');

        let mut state = ServeState::new().unwrap();
        let mut reader = Cursor::new(input.into_bytes());
        let mut out_bytes = Vec::new();
        serve_io(&mut state, &mut reader, &mut out_bytes).unwrap();
        let out_str = String::from_utf8(out_bytes).unwrap();
        let replies: Vec<Value> = out_str
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(
            replies.len(),
            7,
            "invalid JSON + 6 requests; stopped at quit"
        );
        assert_eq!(replies[0]["ok"], Value::Bool(false));
        assert_eq!(replies[0]["exit"], 2);

        let pairs = [
            (1, o_new, "new"),
            (2, o_obs, "observe"),
            (3, o_prev, "preview"),
            (4, o_act, "act"),
            (5, o_rc, "replay-check"),
        ];
        for (idx, expected, label) in pairs {
            assert_eq!(replies[idx]["id"], idx, "{label} id");
            assert_eq!(
                replies[idx]["ok"],
                Value::Bool(true),
                "{label} ok: {}",
                replies[idx]
            );
            assert_eq!(replies[idx]["stderr"], "", "{label} stderr");
            let got = replies[idx]["stdout"].as_str().unwrap();
            assert_eq!(
                normalize_dir(got, &d_srv),
                normalize_dir(&expected, &d_cli),
                "{label} stdout mismatch"
            );
        }
        assert_eq!(replies[6]["id"], 6);
        assert_eq!(replies[6]["ok"], Value::Bool(true));

        let _ = std::fs::remove_dir_all(&d_cli);
        let _ = std::fs::remove_dir_all(&d_srv);
    }

    #[test]
    fn match_serve_invalidates_cache_on_external_disk_change() {
        let dir = temp_dir("invalidate");
        let mut state = ServeState::new().unwrap();
        let (code, _) = cmd_new(
            &[
                dir.display().to_string(),
                "--map".into(),
                "drowned_apothecary".into(),
                "--seed".into(),
                "1".into(),
                "--seats".into(),
                "llm,bot:easy".into(),
            ],
            Some(&mut state),
        )
        .unwrap();
        assert_eq!(code, 0);
        // External mutation to meta.json bumps rejected count.
        let meta_path = dir.join("meta.json");
        let mut meta: Value =
            serde_json::from_str(&std::fs::read_to_string(&meta_path).unwrap()).unwrap();
        meta["rejected"] = serde_json::json!([7, 0]);
        let was = std::fs::metadata(&meta_path).unwrap().modified().unwrap();
        std::fs::write(&meta_path, serde_json::to_string_pretty(&meta).unwrap()).unwrap();
        // Some kernels stamp two writes a few milliseconds apart with the same time, and this
        // one has the same length too. A real edit comes later than that.
        let file = std::fs::File::options()
            .write(true)
            .open(&meta_path)
            .unwrap();
        file.set_modified(was + std::time::Duration::from_secs(1))
            .unwrap();

        let (sc, status_out) = cmd_status(&[dir.display().to_string()], Some(&mut state)).unwrap();
        assert_eq!(sc, 0);
        assert!(
            status_out.contains("rejected [7, 0]"),
            "expected reloaded meta.json in status, got: {status_out}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn observe_reports_active_gas_clouds_and_omits_when_idle() {
        let dir = temp_dir("gas-obs");
        let file = MatchFile {
            v: 1,
            sim_version: sim::SIM_VERSION,
            map: "drowned_apothecary".into(),
            seed: 2, // The human goes first: a bot may let out gas on its turn.
            seats: vec!["llm".into(), "bot:easy".into()],
            books: vec![Some("ignis".into()), Some("volta".into())],
            hp: sim::MatchConfig::duel().hp,
            max_ticks: 400_000,
            joined: None,
        };
        let (live, _) = Live::create(&dir, file).expect("create match");
        assert_eq!(live.sim().turn().turn, 0);
        assert!(live.sim().gas_snapshot().is_none());
        assert!(gas_clouds(live.sim(), MAX_GAS_CLOUDS).is_empty());

        let idle_text = observe_text(&live, SeatId(0), Detail::Standard, false);
        assert!(
            !idle_text.contains("\"gas\":"),
            "idle sim must omit gas JSON field: {idle_text}"
        );
        assert!(
            !idle_text.contains("\ngas: "),
            "idle sim must omit gas summary line: {idle_text}"
        );
        let idle_json_line = idle_text.lines().nth(1).expect("json line");
        let idle_val: Value = serde_json::from_str(idle_json_line).expect("valid idle json");
        assert!(idle_val.get("gas").is_none());

        // Populate a live simulation with real gas species via the sim's deterministic gas
        // showcase loop:
        // - tick 55: Miasma/Brine/Ether actively emitting (Ether peak >= 900 -> lifting)
        // - tick 100: Steam plume active (pushing, scalding)
        // - tick 120: Flame wave ignited at tick 114 (active combustion)
        let mut gas_sim = live.sim().clone();
        gas_sim.set_gas_demo(true);
        let mut ev = Vec::new();
        for _ in 0..55 {
            gas_sim.tick(sim::TickInput::default(), &mut ev);
            ev.clear();
        }
        let emit_clouds = gas_clouds(&gas_sim, MAX_GAS_CLOUDS);
        assert!(!emit_clouds.is_empty(), "expected active clouds at tick 55");
        let (ww, wh) = gas_sim.size();
        for c in &emit_clouds {
            assert!(c.cells > 0);
            assert!(c.peak >= MIN_GAS_OBS_DENS);
            assert!(c.bbox[0] >= 0 && c.bbox[0] <= c.bbox[2] && c.bbox[2] < i32::from(ww));
            assert!(c.bbox[1] >= 0 && c.bbox[1] <= c.bbox[3] && c.bbox[3] < i32::from(wh));
            assert!(c.nearest_dist.is_some());
            assert!(c.nearest.is_some());
        }
        for sp in ["Miasma", "Brine", "Ether"] {
            assert!(
                emit_clouds.iter().any(|c| c.species == sp),
                "expected species {sp} at tick 55 in {emit_clouds:?}"
            );
        }
        let emit_text = observe_text_for(&live, &gas_sim, SeatId(0), Detail::Standard, false);
        let emit_json_line = emit_text.lines().nth(1).expect("emit json line");
        let emit_val: Value = serde_json::from_str(emit_json_line).expect("valid emit json");
        let emit_arr = emit_val["gas"].as_array().expect("emit gas array");
        assert_eq!(emit_arr.len(), emit_clouds.len());
        let emit_line = emit_text.lines().nth(2).expect("emit gas text line");
        assert!(emit_line.starts_with("gas: "), "got: {emit_line}");
        assert!(emit_line.contains("ignitable"), "got: {emit_line}");
        assert!(
            emit_line.contains("conductive/zappable"),
            "got: {emit_line}"
        );
        assert!(emit_line.contains("lifting"), "got: {emit_line}");
        eprintln!("SAMPLE OBSERVE GAS LINE (tick 55):\n{emit_line}");
        eprintln!("SAMPLE OBSERVE GAS JSON (tick 55):\n{}", emit_val["gas"]);

        // Advance to tick 100: Steam plume is active.
        for _ in 0..45 {
            gas_sim.tick(sim::TickInput::default(), &mut ev);
            ev.clear();
        }
        let steam_clouds = gas_clouds(&gas_sim, MAX_GAS_CLOUDS);
        assert!(
            steam_clouds.iter().any(|c| c.species == "Steam"),
            "expected Steam at tick 100 in {steam_clouds:?}"
        );
        let steam_text = observe_text_for(&live, &gas_sim, SeatId(0), Detail::Standard, false);
        let steam_line = steam_text.lines().nth(2).expect("steam gas text line");
        assert!(steam_line.contains("pushing"), "got: {steam_line}");
        eprintln!("SAMPLE OBSERVE GAS LINE (tick 100):\n{steam_line}");

        // Advance to tick 120 (after ignition impulse at tick 114): active Flame wave appears.
        for _ in 0..20 {
            gas_sim.tick(sim::TickInput::default(), &mut ev);
            ev.clear();
        }
        let post_clouds = gas_clouds(&gas_sim, MAX_GAS_CLOUDS);
        assert!(
            post_clouds.iter().any(|c| c.species == "Flame"),
            "expected Flame wave at tick 120 in {post_clouds:?}"
        );
        let post_text = observe_text_for(&live, &gas_sim, SeatId(0), Detail::Standard, false);
        let post_line = post_text.lines().nth(2).expect("post gas text line");
        assert!(post_line.contains("active combustion"), "got: {post_line}");
        eprintln!("SAMPLE OBSERVE GAS LINE (tick 120):\n{post_line}");

        // Brief mode keeps valid JSON and stays concise with capped gas entries.
        let brief_text = observe_text_for(&live, &gas_sim, SeatId(0), Detail::Brief, false);
        let brief_json_line = brief_text.lines().nth(1).expect("brief json line");
        let brief_val: Value = serde_json::from_str(brief_json_line).expect("valid brief json");
        let brief_arr = brief_val["gas"].as_array().expect("brief gas array");
        assert!(brief_arr.len() <= MAX_GAS_CLOUDS_BRIEF);
        assert!(brief_text.contains("\ngas: "));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

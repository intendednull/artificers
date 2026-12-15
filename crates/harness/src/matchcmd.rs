//! `artificers-cli match …`: the turn-file match commands over [`crate::matchdir`]. Every command prints its
//! whole answer to stdout (errors to stderr) and exits 0 on success, 1 on a rejected plan or a
//! failed check, 2 on bad usage.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
artificers-cli match summarize DIR...            one table over several matches
Seats are numbered from 1 (seat 1 plays W1).";

/// Runs `artificers-cli match <args>`; returns the process exit code.
pub fn main(args: &[String]) -> u8 {
    let r = match args.first().map(String::as_str) {
        Some("rules") => {
            println!("{RULES}");
            Ok(0)
        }
        Some("new") => cmd_new(&args[1..]),
        Some("observe") => cmd_observe(&args[1..]),
        Some("preview") => cmd_preview(&args[1..]),
        Some("act") => cmd_act(&args[1..]),
        Some("status") => cmd_status(&args[1..]),
        Some("replay-check") => with_dir(&args[1..], |live, _| match live.replay_check() {
            Ok(n) => {
                println!(
                    "replay-check ok: the log ({} entries) replays to the same {n} turn hashes",
                    live_log_len(&live)
                );
                Ok(0)
            }
            Err(e) => {
                println!("replay-check FAILED: {e}");
                Ok(1)
            }
        }),
        Some("summarize") => cmd_summarize(&args[1..]),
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

/// A usage or load error (exit 2).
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

fn with_dir(
    args: &[String],
    f: impl FnOnce(Live, &[(String, String)]) -> Result<u8, Usage>,
) -> Result<u8, Usage> {
    let (dir, flags) = parse(args, &[])?;
    let live = Live::load(&dir)?;
    f(live, &flags)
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
fn cmd_status(args: &[String]) -> Result<u8, Usage> {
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
    let live = Live::load(&dir)?;
    println!("{}", status(&live));
    Ok(0)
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

fn cmd_new(args: &[String]) -> Result<u8, Usage> {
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
    print!("{out}");
    Ok(0)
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

fn cmd_observe(args: &[String]) -> Result<u8, Usage> {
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
    let live = Live::load(&dir)?;
    let seat = viewer(&live, &flags)?;
    let out = if live.sim().turn().outcome.is_some() {
        // After MATCH OVER there is nothing to decide: the result only.
        format!("{}\n", next_line(&live))
    } else {
        observe_text(&live, seat, detail, file_driver)
    };
    live.transcript(&format!(
        "## observe seat {} (turn {})\n\n```\n{out}```\n\n",
        seat.0 + 1,
        live.sim().turn().turn + 1
    ));
    print!("{out}");
    Ok(0)
}

/// The observation for `seat`: JSON facts, maps as text grids, then the options block.
pub fn observe_text(live: &Live, seat: SeatId, detail: Detail, file_driver: bool) -> String {
    let i = usize::from(seat.0);
    let cursor = live.meta.cursor.get(i).copied().unwrap_or(0) as usize;
    let events = live.events.since(cursor);
    let obs = agent::obs::observe(live.sim(), &live.info, seat, detail, &events);
    let mut facts = obs.clone();
    let maps: Vec<(&str, Value)> = [
        ("map", facts.map.take()),
        ("map_fine", facts.map_fine.take()),
        ("local", facts.local.take()),
    ]
    .into_iter()
    .filter_map(|(k, m)| Some((k, serde_json::to_value(m?).ok()?)))
    .collect();
    let t = live.sim().turn();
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
            && s.chars().count() + facts.to_json().chars().count() + 1 + opts.chars().count()
                > cap_chars
        {
            facts.events.remove(0);
        }
    }
    s.push_str(&facts.to_json());
    s.push('\n');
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

fn cmd_preview(args: &[String]) -> Result<u8, Usage> {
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
    let live = Live::load(&dir)?;
    let seat = viewer(&live, &flags)?;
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
                println!("cannot preview this plan: {e}");
                return Ok(1);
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
    let out = preview_text(&live, seat, &steps, shot, ticks);
    live.transcript(&format!("## preview\n\n```\n{out}```\n\n"));
    print!("{out}");
    Ok(0)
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

fn cmd_act(args: &[String]) -> Result<u8, Usage> {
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
    let mut live = Live::load(&dir)?;
    let claimed = seat_flag(&flags, live.file.seats.len())?;
    let Some(seat) = live.deciding() else {
        println!("REJECTED: nobody can act now. {}", next_line(&live));
        return Ok(1);
    };
    let n_llm = live.file.seats.iter().filter(|s| *s == "llm").count();
    let reject = |live: &mut Live, who: SeatId, why: String| -> Result<u8, Usage> {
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
        print!("{out}");
        Ok(1)
    };
    match claimed {
        Some(c) if c != seat => {
            let why = format!(
                "it is seat {}'s turn, not seat {}'s; wait for your turn (artificers-cli match status {})",
                seat.0 + 1,
                c.0 + 1,
                dir.display()
            );
            return reject(&mut live, c, why);
        }
        None if n_llm > 1 => {
            return reject(
                &mut live,
                seat,
                format!(
                    "two llm seats play this match: pass --seat N (it is seat {}'s turn)",
                    seat.0 + 1
                ),
            );
        }
        _ => {}
    }
    let Some(me) = wiz(live.sim(), seat) else {
        return reject(&mut live, seat, "you have no artificer".into());
    };
    let plan = match TurnPlan::from_json(&text)
        .and_then(|p| p.check(live.sim(), &live.info, me.id).map(|()| p))
    {
        Ok(p) => p,
        Err(e) => return reject(&mut live, seat, e.to_string()),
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
            print!("{out}");
            return Ok(1);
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
    print!("{out}");
    Ok(0)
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
) -> Result<u8, Usage> {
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
    print!("{out}");
    Ok(0)
}

// ----------------------------------------------------------------------------- summarize

fn cmd_summarize(args: &[String]) -> Result<u8, Usage> {
    if args.is_empty() {
        return Err(Usage("summarize needs one or more DIRs".into()));
    }
    println!(
        "| match | map seed | seats | result | turns | plans | rejected | failed steps | \
         violations | errors | replay |"
    );
    println!("| :--- | :--- | :--- | :--- | ---: | :--- | :--- | :--- | ---: | ---: | :--- |");
    let mut bad = 0;
    for d in args {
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
                let replay = match live.replay_check() {
                    Ok(_) => "ok".to_string(),
                    Err(e) => {
                        bad += 1;
                        format!("FAIL: {e}")
                    }
                };
                let m = &live.meta;
                if m.violation_total > 0 || !m.errors.is_empty() {
                    bad += 1;
                }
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
        println!("{row}");
    }
    // Who hurt whom (the sim's damage attribution; environment = hazards, chains, falls, DoT).
    println!("\nDamage taken, by source:");
    for d in args {
        if let Ok(live) = Live::load(Path::new(d)) {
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
            println!(
                "- {d}: {}",
                if parts.is_empty() {
                    "none".into()
                } else {
                    parts.join("; ")
                }
            );
        }
    }
    Ok(u8::from(bad > 0))
}

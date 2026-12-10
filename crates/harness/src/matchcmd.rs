//! `sp match …`: the turn-file match commands over [`crate::matchdir`]. Every command prints its
//! whole answer to stdout (errors to stderr) and exits 0 on success, 1 on a rejected plan or a
//! failed check, 2 on bad usage.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use agent::{Detail, TurnPlan};
use serde_json::Value;
use sim::{Outcome, SeatId, WizardView};

use crate::matchdir::{Live, MAX_ACT_LINES, MatchFile, Stop};

/// The rules primer (`sp match rules`).
pub const RULES: &str = include_str!("../../../docs/playtest/rules-primer.md");

pub const USAGE: &str = "\
sp match new DIR [--map M] [--seed N] [--seats llm,bot:easy] [--books ignis,volta] [--hp N]
                                     start a match in DIR (seats: llm, bot:easy, bot:tactical, pass)
sp match rules                       the rules primer: read it first
sp match observe DIR [--seat N] [--detail brief|standard|full]
                                     what your wizard sees, and your options
sp match preview DIR --wand N --aim DEG --power P [--seat N]
                                     where a shot flies in its first 0.6 s (the HUD arc)
sp match act DIR (--plan JSON | --plan-file F) [--seat N]
                                     play your turn; prints what happened
sp match status DIR                  whose turn, HP, result
sp match replay-check DIR            replay the log and compare the hash trail
sp match summarize DIR...            one table over several matches
Seats are numbered from 1 (seat 1 plays W1).";

/// Runs `sp match <args>`; returns the process exit code.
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
        Some("status") => with_dir(&args[1..], |live, _| {
            println!("{}", status(&live));
            Ok(0)
        }),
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
                eprintln!("sp match: {e}");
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

fn wiz(sim: &sim::Sim, seat: SeatId) -> Option<WizardView> {
    let t = sim.turn();
    let ws = sim.wizards();
    if t.active_seat == Some(seat)
        && let Some(id) = t.active_wizard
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
                .wizards()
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
            let w = wiz(live.sim(), s).map_or("?".into(), |w| agent::wizard_label(w.id));
            let seat = if live.file.seats.iter().filter(|x| *x == "llm").count() > 1 {
                format!(" --seat {}", s.0 + 1)
            } else {
                String::new()
            };
            format!(
                "NEXT: seat {} ({w}, llm) to act. Run: sp match observe {d}{seat}",
                s.0 + 1
            )
        }
        None => format!(
            "NEXT: no llm seat is waiting (tick {}); this is a softlock, report it",
            live.sim().tick_count()
        ),
    }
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
    for w in sim.wizards() {
        let seat = w.seat.map_or(0, |s| usize::from(s.0));
        let _ = writeln!(
            s,
            "  {} seat {} ({}) team {}: hp {}/{}{} at [{}, {}]",
            agent::wizard_label(w.id),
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
    };
    let (live, stop) = Live::create(&dir, file)?;
    let mut out = format!("created match in {}\n", dir.display());
    if let Stop::TickCap = stop {
        out.push_str("tick cap reached: softlock\n");
    }
    out.push_str(&status(&live));
    out.push_str("\nNew to the game? Run: sp match rules\n");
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
    let (dir, flags) = parse(args, &["--seat", "--detail"])?;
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
    let out = observe_text(&live, seat, detail);
    live.transcript(&format!(
        "## observe seat {} (turn {})\n\n```\n{out}```\n\n",
        seat.0 + 1,
        live.sim().turn().turn + 1
    ));
    print!("{out}");
    Ok(0)
}

/// The observation for `seat`: JSON facts, maps as text grids, then the options block.
pub fn observe_text(live: &Live, seat: SeatId, detail: Detail) -> String {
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
    s.push_str(&options(live, seat, &obs, detail));
    s
}

fn options(live: &Live, seat: SeatId, obs: &agent::Observation, detail: Detail) -> String {
    let d = live.dir.display();
    let sim = live.sim();
    let Some(me) = wiz(sim, seat) else {
        return "you have no wizard left\n".into();
    };
    let mut s = format!(
        "\nYOUR OPTIONS ({}: mana {}, hover fuel {}):\n",
        agent::wizard_label(me.id),
        me.mana,
        me.hover
    );
    for w in &obs.wands {
        let state = if w.ready {
            "READY".to_string()
        } else if w.overcast_only {
            "only with overcast: true (costs 10 HP + Burning, aim wobbles)".into()
        } else if w.cd > 0 {
            format!("on cooldown {} more turn(s)", w.cd)
        } else {
            "not enough mana".into()
        };
        let _ = writeln!(
            s,
            "  wand {}: {} ({}), {} mana, {state}; dmg {}{}, speed {} px/tick, gravity {}%, wind {}%",
            w.slot,
            w.modules.join(" + "),
            w.delivery,
            w.mana,
            w.damage,
            w.blast_radius
                .map_or(String::new(), |r| format!(", blast r{r}")),
            w.speed,
            w.gravity_pct,
            w.wind_pct
        );
    }
    if let Some(sw) = &obs.swift {
        let _ = writeln!(
            s,
            "  swift (once a turn, does not end it): {}, {} mana, {}",
            sw.name,
            sw.mana,
            if sw.ready {
                "READY".to_string()
            } else {
                format!("cooldown {}", sw.cd)
            }
        );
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
         cast {wand: 1-4, aim_deg, power: 0-1, overcast?, retreat?} | end_turn\n  \
         angles: 0 = right, 90 = up, 180 = left. A cast or end_turn must be last. \
         60 ticks = 1 s. retreat: flee|left|right|hover_left|hover_right|stay|{\"to\":[x,y]}\n",
        );
    }
    // A worked example: the first ready wand, 20° above the direct bearing to the nearest foe.
    let foe = obs
        .wizards
        .iter()
        .filter(|w| !w.you && !w.ally && !w.knocked_out)
        .filter_map(|w| w.rel.map(|r| (r.dist, r.bearing_deg, w.id.clone())))
        .min();
    let wand = obs.wands.iter().find(|w| w.ready).map(|w| w.slot);
    match (obs.your_turn, foe, wand) {
        (true, Some((_, bearing, id)), Some(wand)) => {
            let aim = if (90..=270).contains(&bearing.rem_euclid(360)) {
                bearing - 20
            } else {
                bearing + 20
            };
            let _ = writeln!(
                s,
                "  example (illustrative, not advice: {id} is at bearing {bearing}°):\n    \
                 sp match preview {d} --wand {wand} --aim {aim} --power 0.7{seat_arg}\n    \
                 sp match act {d}{seat_arg} --plan '{{\"steps\":[{{\"cast\":{{\"wand\":{wand},\
                 \"aim_deg\":{aim},\"power\":0.7,\"retreat\":\"flee\"}}}}]}}'"
            );
        }
        (true, _, None) => {
            let _ = writeln!(
                s,
                "  no wand is ready: move and/or pass with sp match act {d}{seat_arg} --plan \
                 '{{\"steps\":[{{\"end_turn\":null}}]}}'"
            );
        }
        _ => s.push_str("  (not your turn: wait for the other seat)\n"),
    }
    s
}

// ------------------------------------------------------------------------------- preview

fn cmd_preview(args: &[String]) -> Result<u8, Usage> {
    let (dir, flags) = parse(args, &["--seat", "--wand", "--aim", "--power"])?;
    let live = Live::load(&dir)?;
    let seat = viewer(&live, &flags)?;
    let num = |k: &str| -> Result<f64, Usage> {
        flag(&flags, k)
            .ok_or_else(|| Usage(format!("{k} is required")))?
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite())
            .ok_or_else(|| Usage(format!("{k} needs a number")))
    };
    let (wand, aim, power) = (num("--wand")?, num("--aim")?, num("--power")?);
    if !(1.0..=4.0).contains(&wand) || !(0.0..=1.0).contains(&power) || power == 0.0 {
        return Err(Usage("--wand is 1-4, --power is in (0, 1]".into()));
    }
    if aim.abs() > 720.0 {
        return Err(Usage("--aim is degrees, 0 = right, 90 = up".into()));
    }
    let out = preview_text(
        &live,
        seat,
        wand as u8 - 1,
        (aim * 10.0).round() as i32,
        (power * 100.0).round() as u8,
    );
    live.transcript(&format!("## preview\n\n```\n{out}```\n\n"));
    print!("{out}");
    Ok(0)
}

fn preview_text(live: &Live, seat: SeatId, wand: u8, aim_dd: i32, power: u8) -> String {
    let sim = live.sim();
    let Some(me) = wiz(sim, seat) else {
        return "you have no wizard\n".into();
    };
    let mut p = sim::ShotPreview::default();
    let head = format!(
        "preview wand {} at {:.1}° power {}%",
        wand + 1,
        f64::from(aim_dd) / 10.0,
        power
    );
    if let Err(r) = agent::aim::hud_arc(
        sim,
        me.id,
        wand,
        agent::angle_from_decideg(aim_dd),
        power.max(1),
        &mut p,
    ) {
        return format!(
            "{head}: cannot preview: {}\n",
            agent::action::reject_text(r)
        );
    }
    let mut s = format!("{head} from [{}, {}]", me.pos.x, me.pos.y);
    if p.instant {
        s.push_str(" (instant ray)");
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
                sim::PreviewHit::Wizard(w) => format!("wizard {}", agent::wizard_label(w)),
                sim::PreviewHit::OutOfBounds => "nothing: it leaves the map".into(),
            };
            let _ = writeln!(
                s,
                "  impact after {} ticks at [{}, {}] on {what}",
                i.tick, i.at.x, i.at.y
            );
        }
        None => s.push_str(
            "  no impact within the first 0.6 s (36 ticks); the shot flies on from the last point\n",
        ),
    }
    if p.overcast {
        s.push_str("  this cast would OVERCAST (aim wobble not shown)\n");
    }
    for w in sim.wizards() {
        if w.id == me.id || w.team == me.team || !w.alive {
            continue;
        }
        if let Some((d, pt)) = p
            .path
            .iter()
            .map(|pt| {
                let (dx, dy) = (i64::from(pt.x - w.pos.x), i64::from(pt.y - w.pos.y));
                (((dx * dx + dy * dy) as f64).sqrt() as i64, *pt)
            })
            .min_by_key(|x| x.0)
        {
            let _ = writeln!(
                s,
                "  closest to {} (at [{}, {}]): {d} px, at [{}, {}]",
                agent::wizard_label(w.id),
                w.pos.x,
                w.pos.y,
                pt.x,
                pt.y
            );
        }
    }
    s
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
                "it is seat {}'s turn, not seat {}'s; wait for your turn (sp match status {})",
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
        return reject(&mut live, seat, "you have no wizard".into());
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
        .wizards()
        .iter()
        .map(|w| (agent::wizard_label(w.id), w.hp))
        .collect();
    let from = live.events.len();
    live.meta.cursor[i] = from as u32; // < 2^32 lines
    live.meta.plans[i] += 1;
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
    let mut out = format!(
        "== seat {} turn {}: plan accepted ({} steps) ==\nyour steps:\n",
        seat.0 + 1,
        turn + 1,
        plan.steps.len()
    );
    for r in &live.last_reports {
        let _ = writeln!(
            out,
            "  {}. {} {}{} (ended at [{}, {}])",
            r.step + 1,
            r.name,
            if r.ok { "ok" } else { "FAILED" },
            r.reason
                .as_ref()
                .map_or(String::new(), |x| format!(": {x}")),
            r.ended_at[0],
            r.ended_at[1]
        );
    }
    let lines = live.events.since(from);
    let _ = writeln!(out, "what happened since:");
    for l in lines.iter().take(MAX_ACT_LINES) {
        let _ = writeln!(out, "  {l}");
    }
    if lines.len() > MAX_ACT_LINES {
        let _ = writeln!(out, "  … {} more lines", lines.len() - MAX_ACT_LINES);
    }
    let after = live.sim().wizards();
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
    if stop == Stop::TickCap {
        out.push_str("TICK CAP reached: softlock, report it\n");
    }
    if live.meta.violation_total > 0 {
        let _ = writeln!(
            out,
            "invariant violations so far: {} (see meta.json)",
            live.meta.violation_total
        );
    }
    out.push_str(&next_line(&live));
    out.push('\n');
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
    Ok(u8::from(bad > 0))
}

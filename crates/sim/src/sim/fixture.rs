//! CA scenario fixtures (tech §5.5): a small glyph grid, tick counts and assertions, run against
//! any [`Tables`]. Fixtures live in `tests/ca/*.txt`.
//!
//! ```text
//! // Comment lines start with `//`. Blank lines are ignored.
//! seed 1
//! wind -40            (optional, -100..=100; default 0)
//! B~~~~B              grid rows: one material glyph per cell, all rows the same width
//! BLLLLB
//! BBBBBB
//! ticks 120           advance; may repeat, with expectations after each
//! explode 16 12 bomb  enqueue a named blast at (x, y) (runs on the next tick)
//! expect count(Stone) >= 4
//! expect count(Lava) + count(Water) <= 2
//! expect count(Oil, 0..2) == 8       in rows 0..2 (end exclusive)
//! expect count(Oil, 0..2, 3..9) > 0   in rows 0..2 and columns 3..9
//! expect burning > 0                 also: charged, explosions (Explosion events so far)
//! expect at(3,1) is Stone
//! expect grid                        exact match of the following rows; `?` matches any cell
//! B????B
//! ```
//!
//! Lines holding a space are directives, so grid rows never contain spaces. The grid is the
//! whole world: the left, right and bottom edges are the abyss, so wall fixtures in with
//! `Bedrock` where that matters. Every tick also checks INV-4; after the last step the runner
//! checks the incremental hash against a fresh one and INV-3 (snapshot round trip, then 30 more
//! ticks in lockstep).

use std::sync::Arc;

use crate::{MatId, ModuleRef, Sim, SimEvent, Tables, TickInput};

/// Compare complete cast trees without exposing the simulation's private
/// node format. Invalid recipes do not count as equivalent. Cooldown is a
/// property of the book, so callers check it separately from the cast.
pub fn same_cast(t: &Tables, left: &[ModuleRef], right: &[ModuleRef]) -> Option<bool> {
    let nodes = |rail| super::spell::compile(t, rail, crate::spellbook::high_damage_cap(t, rail));
    Some(nodes(left)? == nodes(right)?)
}

/// A fixture failure, with the 1-based source line it concerns (0 = the whole file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixtureError {
    pub line: u32,
    pub msg: String,
}

impl core::fmt::Display for FixtureError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}

/// What a passing fixture did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub ticks: u32,
    pub checks: u32,
}

enum Term {
    /// Material, rows `a..b`, columns `a..b`.
    Count(MatId, Option<(u16, u16)>, Option<(u16, u16)>),
    Burning,
    Charged,
    Explosions,
}

#[derive(Clone, Copy)]
enum Op {
    Ge,
    Le,
    Eq,
    Gt,
    Lt,
    Ne,
}

enum Step {
    Ticks(u32),
    Explode(u16, u16, u8),
    Sum(Vec<Term>, Op, i64),
    At(u16, u16, MatId),
    Grid(Vec<Vec<Option<MatId>>>),
}

fn err(line: usize, msg: impl Into<String>) -> FixtureError {
    FixtureError {
        line: u32::try_from(line).unwrap_or(u32::MAX),
        msg: msg.into(),
    }
}

/// Parses and runs a fixture. `Ok` when every expectation and invariant holds.
pub fn run(tables: Arc<Tables>, src: &str) -> Result<Report, FixtureError> {
    let glyph = |g: u8| -> Option<MatId> {
        tables
            .materials
            .iter()
            .position(|m| m.glyph == g)
            .map(|i| MatId(i as u8)) // < MatId::LIMIT
    };
    let named = |line: usize, n: &str| -> Result<MatId, FixtureError> {
        tables
            .materials
            .iter()
            .position(|m| m.name == n)
            .map(|i| MatId(i as u8))
            .ok_or_else(|| err(line, format!("unknown material {n:?}")))
    };
    let row = |line: usize, s: &str, wildcard: bool| -> Result<Vec<Option<MatId>>, FixtureError> {
        s.bytes()
            .map(|b| {
                if wildcard && b == b'?' {
                    Ok(None)
                } else {
                    glyph(b)
                        .map(Some)
                        .ok_or_else(|| err(line, format!("unknown glyph {:?}", b as char)))
                }
            })
            .collect()
    };

    let mut seed = 0u64;
    let mut wind = 0i8;
    let mut grid: Vec<Vec<MatId>> = Vec::new();
    let mut steps: Vec<(usize, Step)> = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let ln = i + 1;
        let l = lines[i].trim_end();
        i += 1;
        if l.is_empty() || l.starts_with("//") {
            continue;
        }
        let Some((kw, rest)) = l.split_once(' ') else {
            if !steps.is_empty() {
                return Err(err(ln, "grid rows must come before the first `ticks`"));
            }
            let r: Vec<MatId> = row(ln, l, false)?.into_iter().flatten().collect();
            if grid.first().is_some_and(|g| g.len() != r.len()) {
                return Err(err(ln, "grid rows differ in width"));
            }
            grid.push(r);
            continue;
        };
        let rest = rest.trim();
        let num = |s: &str| -> Result<i64, FixtureError> {
            s.trim()
                .parse::<i64>()
                .map_err(|_| err(ln, format!("bad number {s:?}")))
        };
        match kw {
            "seed" => seed = num(rest)? as u64,
            "wind" => wind = num(rest)?.clamp(-100, 100) as i8,
            "ticks" => steps.push((ln, Step::Ticks(num(rest)?.clamp(0, 100_000) as u32))),
            "explode" => {
                let mut parts = rest.split_whitespace();
                let x = parts
                    .next()
                    .ok_or_else(|| err(ln, "expected `explode x y blast`"))?;
                let y = parts
                    .next()
                    .ok_or_else(|| err(ln, "expected `explode x y blast`"))?;
                let name = parts
                    .next()
                    .ok_or_else(|| err(ln, "expected `explode x y blast`"))?;
                let blast = tables
                    .blasts
                    .iter()
                    .position(|b| b.name == name)
                    .map(|i| i as u8)
                    .ok_or_else(|| err(ln, format!("unknown blast {name:?}")))?;
                steps.push((ln, Step::Explode(num(x)? as u16, num(y)? as u16, blast)));
            }
            "expect" if rest == "grid" => {
                let mut rows = Vec::new();
                while i < lines.len() {
                    let l = lines[i].trim_end();
                    if l.is_empty() || l.contains(' ') || l.starts_with("//") {
                        break;
                    }
                    rows.push(row(i + 1, l, true)?);
                    i += 1;
                }
                steps.push((ln, Step::Grid(rows)));
            }
            "expect" if rest.starts_with("at(") => {
                let (pos, name) = rest
                    .strip_prefix("at(")
                    .and_then(|r| r.split_once(") is "))
                    .ok_or_else(|| err(ln, "expected `at(x,y) is Name`"))?;
                let (x, y) = pos
                    .split_once(',')
                    .ok_or_else(|| err(ln, "expected `at(x,y)`"))?;
                steps.push((
                    ln,
                    Step::At(num(x)? as u16, num(y)? as u16, named(ln, name.trim())?),
                ));
            }
            "expect" => {
                let ops = [
                    (">=", Op::Ge),
                    ("<=", Op::Le),
                    ("==", Op::Eq),
                    ("!=", Op::Ne),
                    (">", Op::Gt),
                    ("<", Op::Lt),
                ];
                let (lhs, op, rhs) = ops
                    .iter()
                    .find_map(|(s, op)| rest.split_once(s).map(|(l, r)| (l, *op, r)))
                    .ok_or_else(|| err(ln, "expected `<terms> <op> <number>`"))?;
                let mut terms = Vec::new();
                for t in lhs.split('+') {
                    let t = t.trim();
                    terms.push(match t {
                        "burning" => Term::Burning,
                        "charged" => Term::Charged,
                        "explosions" => Term::Explosions,
                        _ => {
                            let inner = t
                                .strip_prefix("count(")
                                .and_then(|r| r.strip_suffix(')'))
                                .ok_or_else(|| err(ln, format!("unknown term {t:?}")))?;
                            let mut parts = inner.split(',');
                            let m = named(ln, parts.next().unwrap_or("").trim())?;
                            let range = |part: Option<&str>| -> Result<_, FixtureError> {
                                let Some(r) = part else { return Ok(None) };
                                let (a, b) = r
                                    .split_once("..")
                                    .ok_or_else(|| err(ln, "expected a range `a..b`"))?;
                                Ok(Some((num(a)? as u16, num(b)? as u16)))
                            };
                            let rows = range(parts.next())?;
                            let cols = range(parts.next())?;
                            Term::Count(m, rows, cols)
                        }
                    });
                }
                steps.push((ln, Step::Sum(terms, op, num(rhs)?)));
            }
            _ => return Err(err(ln, format!("unknown directive {kw:?}"))),
        }
    }
    let h = u16::try_from(grid.len()).unwrap_or(u16::MAX);
    let w = u16::try_from(grid.first().map_or(0, Vec::len)).unwrap_or(u16::MAX);
    if w == 0 || h == 0 || w > super::MAX_W || h > super::MAX_H {
        return Err(err(0, "missing or oversized grid"));
    }
    let flat: Vec<MatId> = grid.into_iter().flatten().collect();
    let mut sim = Sim::from_grid(tables.clone(), seed, w, h, &flat, 1);
    sim.state.wind = wind;

    let mut report = Report {
        ticks: 0,
        checks: 0,
    };
    let mut explosions = 0i64;
    let mut events = Vec::new();
    for (ln, step) in &steps {
        let ln = *ln;
        match step {
            Step::Explode(x, y, blast) => {
                sim.enqueue(super::ca::Effect::Explode {
                    x: *x,
                    y: *y,
                    blast: *blast,
                    impulse_pct: 100,
                    power_pct: 100,
                    crater_pct: 100,
                    share: (0, 1),
                    by: super::actors::NO_SEAT,
                    source: crate::sim::ca::BlastSource::Shot,
                });
            }
            Step::Ticks(n) => {
                for _ in 0..*n {
                    sim.tick(TickInput::default(), &mut events);
                    explosions += events
                        .iter()
                        .filter(|e| matches!(e, SimEvent::Explosion { .. }))
                        .count() as i64;
                    events.clear();
                    report.ticks += 1;
                    if let Err(v) = sim.check_cells() {
                        return Err(err(
                            ln,
                            format!(
                                "INV-4 after tick {}: {v:?}\n{}",
                                sim.tick_count(),
                                dump(&sim)
                            ),
                        ));
                    }
                }
            }
            Step::Sum(terms, op, rhs) => {
                report.checks += 1;
                let mut total = 0i64;
                for t in terms {
                    total += match t {
                        Term::Count(m, rows, cols) => count(&sim, |c| c.mat == *m, *rows, *cols),
                        Term::Burning => count(
                            &sim,
                            |c| c.flags.contains(crate::CellFlags::BURNING),
                            None,
                            None,
                        ),
                        Term::Charged => count(
                            &sim,
                            |c| c.flags.contains(crate::CellFlags::CHARGED),
                            None,
                            None,
                        ),
                        Term::Explosions => explosions,
                    };
                }
                let ok = match op {
                    Op::Ge => total >= *rhs,
                    Op::Le => total <= *rhs,
                    Op::Eq => total == *rhs,
                    Op::Ne => total != *rhs,
                    Op::Gt => total > *rhs,
                    Op::Lt => total < *rhs,
                };
                if !ok {
                    return Err(err(
                        ln,
                        format!(
                            "expectation failed at tick {}: value {total}\n{}",
                            sim.tick_count(),
                            dump(&sim)
                        ),
                    ));
                }
            }
            Step::At(x, y, m) => {
                report.checks += 1;
                let got = (*x < w && *y < h).then(|| {
                    sim.state.cells[usize::from(*y) * usize::from(w) + usize::from(*x)].mat
                });
                if got != Some(*m) {
                    return Err(err(
                        ln,
                        format!(
                            "at({x},{y}) is {got:?}, tick {}\n{}",
                            sim.tick_count(),
                            dump(&sim)
                        ),
                    ));
                }
            }
            Step::Grid(rows) => {
                report.checks += 1;
                let same_shape =
                    rows.len() == usize::from(h) && rows.iter().all(|r| r.len() == usize::from(w));
                let matches = same_shape
                    && rows.iter().enumerate().all(|(y, r)| {
                        r.iter().enumerate().all(|(x, want)| {
                            want.is_none_or(|m| sim.state.cells[y * usize::from(w) + x].mat == m)
                        })
                    });
                if !matches {
                    return Err(err(
                        ln,
                        format!("grid differs at tick {}:\n{}", sim.tick_count(), dump(&sim)),
                    ));
                }
            }
        }
    }

    // Hash and snapshot invariants on the final state.
    let mut fresh = Sim::from_state(tables.clone(), sim.state.clone());
    if fresh.state_hash() != sim.state_hash() {
        return Err(err(0, "incremental hash differs from a fresh hash"));
    }
    let mut restored = Sim::restore(tables, &sim.snapshot())
        .map_err(|e| err(0, format!("INV-3: restore failed: {e:?}")))?;
    for _ in 0..30 {
        sim.tick(TickInput::default(), &mut events);
        restored.tick(TickInput::default(), &mut events);
    }
    if restored.state_hash() != sim.state_hash() {
        return Err(err(0, "INV-3: restored sim diverged"));
    }
    Ok(report)
}

fn count(
    sim: &Sim,
    pred: impl Fn(&crate::Cell) -> bool,
    rows: Option<(u16, u16)>,
    cols: Option<(u16, u16)>,
) -> i64 {
    let (w, h) = (sim.state.w, sim.state.h);
    let (y0, y1) = rows.unwrap_or((0, h));
    let (x0, x1) = cols.unwrap_or((0, w));
    let mut n = 0;
    for y in y0..y1.min(h) {
        for x in x0..x1.min(w) {
            if pred(&sim.state.cells[usize::from(y) * usize::from(w) + usize::from(x)]) {
                n += 1;
            }
        }
    }
    n
}

/// The grid as glyph rows, for failure messages.
pub fn dump(sim: &Sim) -> String {
    let w = usize::from(sim.state.w);
    let mut s = String::new();
    for row in sim.state.cells.chunks(w.max(1)) {
        for c in row {
            let g = sim.tables.mat(c.mat).map_or(b'?', |m| m.glyph);
            s.push(g as char);
        }
        s.push('\n');
    }
    s
}

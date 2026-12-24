//! Casts that are not shots (`guided-3`): somewhere better to be, a wall, a trap.
//!
//! The entrant says which shortcut does which job and when ([`super::Job`], [`super::When`]). This module
//! finds an aim for it. It plays each promising one forward and keeps the first that did its job, for no
//! more health than the entrant's [`super::Risk`] allows. If none does, the turn goes on without it.
//!
//! Bounded: at most [`TRIES`] casts are played forward per shortcut.

use sim::{ArtificerId, ArtificerView, Needs, Px, ShotPreview, Sim, Spellbook, TickInput, buttons};

use super::guided::{self, HORIZON};
use super::{Job, LeagueStrategy, When};
use crate::action::{Step, check_cast};
use crate::world::{self, dist, line_of_sight};
use crate::{MatchInfo, angle_from_decideg};

/// Aims of one shortcut that are played forward.
const TRIES: usize = 12;
const POWERS: [u8; 4] = [35, 60, 80, 100];
/// Closer than this is not somewhere else.
const ELSEWHERE: i32 = 24;
/// A wall belongs about this far from its builder.
const ARM: i32 = 40;
/// A trap this near its owner is no trap for anyone else.
const CLEAR: i32 = 48;
/// How long a rival walks about to see whether a trap catches them, and what it has to cost them more
/// than standing still.
const STROLL: u32 = 90;
const BITE: i32 = 10;

struct Aim {
    aim: i32,
    power: u8,
    end: Px,
}

fn rivals(sim: &Sim, me: &ArtificerView) -> Vec<ArtificerView> {
    let mut all = sim.artificers();
    all.retain(|a| a.team != me.team && a.alive && a.hp > 0);
    all
}

fn gap(a: Px, b: Px) -> i32 {
    dist(a.x - b.x, a.y - b.y)
}

/// Rivals with nothing between them and `at`.
fn open_lines(sim: &Sim, foes: &[ArtificerView], at: Px) -> usize {
    foes.iter()
        .filter(|f| line_of_sight(sim, f.pos, at).is_none())
        .count()
}

/// Where the shortcut's first ray would end, all round the compass.
fn aims(sim: &Sim, me: &ArtificerView, slot: u8) -> Vec<Aim> {
    let Some(look) = sim.lead_previewer(me.id, slot, HORIZON) else {
        return Vec::new();
    };
    let mut line = ShotPreview::default();
    let mut out: Vec<Aim> = Vec::new();
    for aim in (0..3600).step_by(100) {
        for power in POWERS {
            look(angle_from_decideg(aim), power, &mut line);
            let end = line.impact.map(|i| i.at).or(line.path.last().copied());
            if let Some(end) = end
                && !out.iter().any(|a| gap(a.end, end) < 6)
            {
                out.push(Aim { aim, power, end });
            }
            if line.instant {
                break; // Power does not change an instant ray.
            }
        }
    }
    out
}

/// How far `at` is from the distances the entrant asked to keep from the nearest rival. Without any,
/// further away is better.
fn outside(script: &LeagueStrategy, foes: &[ArtificerView], at: Px) -> i32 {
    let near = foes.iter().map(|f| gap(f.pos, at)).min().unwrap_or(0);
    match script.stand {
        Some((min, max)) => (i32::from(min) - near).max(near - i32::from(max)).max(0),
        None => (400 - near).max(0),
    }
}

/// The most promising aims first. Lower is better, `None` is hopeless.
fn wish(
    sim: &Sim,
    script: &LeagueStrategy,
    me: &ArtificerView,
    foes: &[ArtificerView],
    job: Job,
    end: Px,
) -> Option<i32> {
    let away = gap(me.pos, end);
    match job {
        Job::Move => (away >= ELSEWHERE)
            .then(|| 200 * open_lines(sim, foes, end) as i32 + outside(script, foes, end)),
        Job::Wall => {
            // Towards the nearest rival who can see me, an arm's length away.
            let threat = foes
                .iter()
                .filter(|f| line_of_sight(sim, f.pos, me.pos).is_none())
                .min_by_key(|f| (gap(f.pos, me.pos), f.id))?;
            let far = gap(threat.pos, me.pos).max(1);
            let at = Px {
                x: me.pos.x + (threat.pos.x - me.pos.x) * ARM / far,
                y: me.pos.y + (threat.pos.y - me.pos.y) * ARM / far,
            };
            Some(gap(end, at))
        }
        Job::Trap => {
            let near = foes.iter().map(|f| gap(f.pos, end)).min()?;
            (away >= CLEAR).then_some(near)
        }
    }
}

/// Whether the cast that led from `before` to `after` did its job.
fn worked(
    before: &Sim,
    after: &Sim,
    script: &LeagueStrategy,
    me: &ArtificerView,
    job: Job,
) -> bool {
    let Some(now) = after.artificers().into_iter().find(|a| a.id == me.id) else {
        return false;
    };
    if !now.alive || now.hp <= 0 {
        return false;
    }
    let (was, foes) = (rivals(before, me), rivals(after, me));
    match job {
        Job::Move => {
            let lines = |s: &Sim, f: &[ArtificerView], at: Px| open_lines(s, f, at);
            gap(me.pos, now.pos) >= ELSEWHERE
                && world::danger(after, &now).is_none()
                && (lines(after, &foes, now.pos) < lines(before, &was, me.pos)
                    || outside(script, &foes, now.pos) + 8 < outside(script, &was, me.pos)
                    || world::danger(before, me).is_some())
        }
        // The line is cut now, and the ground as it was before would not have cut it.
        Job::Wall => foes.iter().any(|f| {
            line_of_sight(after, f.pos, now.pos).is_some()
                && line_of_sight(before, f.pos, now.pos).is_none()
        }),
        Job::Trap => catches(after, me.id),
    }
}

/// Whether the next rival to move loses clearly more by walking about than by standing still.
fn catches(after: &Sim, owner: ArtificerId) -> bool {
    let mut sim = after.clone();
    let mut events = Vec::new();
    let mut wait = 0;
    let walker = loop {
        match sim.needs() {
            Needs::Input(_) => match sim.turn().active_artificer {
                Some(id) if id != owner => break id,
                _ => return false,
            },
            Needs::Nothing if wait < 900 => {
                sim.tick(TickInput::default(), &mut events);
                events.clear();
                wait += 1;
            }
            _ => return false,
        }
    };
    let health = |s: &Sim| {
        let all = s.artificers();
        let it = all.iter().find(|a| a.id == walker);
        it.map_or(0, |a| i32::from(a.hp))
    };
    let left = |keys: u8| {
        let mut s = sim.clone();
        let mut events = Vec::new();
        for _ in 0..STROLL {
            if matches!(s.needs(), Needs::Finished(_)) {
                break;
            }
            let input = TickInput {
                buttons: keys,
                ..TickInput::default()
            };
            s.tick(input, &mut events);
            events.clear();
        }
        health(&s)
    };
    let still = left(0);
    [buttons::LEFT, buttons::RIGHT]
        .into_iter()
        .any(|keys| still - left(keys) >= BITE)
}

/// The first shortcut in the entrant's order whose job is wanted `now` and works, with the entrant's own
/// word on when.
pub(super) fn find(
    sim: &Sim,
    info: &MatchInfo,
    script: &LeagueStrategy,
    book: &Spellbook,
    me: &ArtificerView,
    now: impl Fn(Job, When) -> bool,
) -> Option<(When, Step)> {
    let foes = rivals(sim, me);
    let nearest = foes.iter().min_by_key(|f| (gap(f.pos, me.pos), f.id))?;
    for (slot, job, when) in script.jobs_in_order(me, nearest, now) {
        if book.slot(slot).is_none() || check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let mut all: Vec<(i32, Aim)> = aims(sim, me, slot)
            .into_iter()
            .filter_map(|a| Some((wish(sim, script, me, &foes, job, a.end)?, a)))
            .collect();
        all.sort_by_key(|(w, a)| (*w, a.aim, a.power));
        all.truncate(TRIES);
        for (_, a) in all {
            let step = guided::job_cast(script, slot, a.aim, a.power);
            let (after, lost, dealt) = guided::play(sim, info, me, step);
            let fine = script.risk.is_none_or(|r| r.takes(lost, dealt));
            if fine && worked(sim, &after, script, me, job) {
                return Some((when, step));
            }
        }
    }
    None
}

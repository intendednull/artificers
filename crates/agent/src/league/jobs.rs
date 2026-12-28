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

/// Why a cast didn't do its job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobMiss {
    /// The spell can't be cast now.
    NotReady,
    /// No aim ends where this job could be done.
    NoPlace,
    /// It cost the caster more than the entrant's risk allows.
    TooCostly { lost: i32, dealt: i32 },
    /// The caster fell.
    Fell,
    /// A move that ended this near where it began.
    StillHere(i32),
    /// A move into something harmful.
    IntoDanger,
    /// A move to a place no better: as many rivals see it, and it is no closer to the distances asked for.
    NoBetter,
    /// The rival's line to the caster is as open as before.
    StillSeen,
    /// Health a rival loses by walking about, and by standing still.
    Harmless { walking: i32, standing: i32 },
}

/// One cast played forward for a job.
#[derive(Clone, Copy, Debug)]
pub struct JobTrial {
    pub aim: i32,
    pub power: u8,
    /// Where the first ray ends, and how far that is from the nearest rival.
    pub end: Px,
    pub from_rival: i32,
    /// `None` if it did its job.
    pub miss: Option<JobMiss>,
}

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

/// What was wrong with the cast that led from `before` to `after`, if it didn't do its job.
fn miss(
    before: &Sim,
    after: &Sim,
    script: &LeagueStrategy,
    me: &ArtificerView,
    job: Job,
) -> Option<JobMiss> {
    let now = after.artificers().into_iter().find(|a| a.id == me.id);
    let Some(now) = now.filter(|a| a.alive && a.hp > 0) else {
        return Some(JobMiss::Fell);
    };
    let (was, foes) = (rivals(before, me), rivals(after, me));
    match job {
        Job::Move => {
            let lines = |s: &Sim, f: &[ArtificerView], at: Px| open_lines(s, f, at);
            let far = gap(me.pos, now.pos);
            if far < ELSEWHERE {
                return Some(JobMiss::StillHere(far));
            }
            if world::danger(after, &now).is_some() {
                return Some(JobMiss::IntoDanger);
            }
            let better = lines(after, &foes, now.pos) < lines(before, &was, me.pos)
                || outside(script, &foes, now.pos) + 8 < outside(script, &was, me.pos)
                || world::danger(before, me).is_some();
            (!better).then_some(JobMiss::NoBetter)
        }
        // The line is cut now, and the ground as it was before would not have cut it.
        Job::Wall => (!foes.iter().any(|f| {
            line_of_sight(after, f.pos, now.pos).is_some()
                && line_of_sight(before, f.pos, now.pos).is_none()
        }))
        .then_some(JobMiss::StillSeen),
        Job::Trap => {
            let (walking, standing) = bite(after, me.id);
            (walking - standing < BITE).then_some(JobMiss::Harmless { walking, standing })
        }
    }
}

/// Health the next rival to move loses by walking about, the costlier way, and by standing still.
fn bite(after: &Sim, owner: ArtificerId) -> (i32, i32) {
    let mut sim = after.clone();
    let mut events = Vec::new();
    let mut wait = 0;
    let walker = loop {
        match sim.needs() {
            Needs::Input(_) => match sim.turn().active_artificer {
                Some(id) if id != owner => break id,
                _ => return (0, 0),
            },
            Needs::Nothing if wait < 900 => {
                sim.tick(TickInput::default(), &mut events);
                events.clear();
                wait += 1;
            }
            _ => return (0, 0),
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
    let from = health(&sim);
    let walking = left(buttons::LEFT).min(left(buttons::RIGHT));
    (from - walking, from - left(0))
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
        for a in best(sim, script, me, &foes, slot, job) {
            let step = guided::job_cast(script, slot, a.aim, a.power);
            if attempt(sim, info, script, me, job, step).is_none() {
                return Some((when, step));
            }
        }
    }
    None
}

/// The aims of one shortcut worth playing forward, best first.
fn best(
    sim: &Sim,
    script: &LeagueStrategy,
    me: &ArtificerView,
    foes: &[ArtificerView],
    slot: u8,
    job: Job,
) -> Vec<Aim> {
    let mut all: Vec<(i32, Aim)> = aims(sim, me, slot)
        .into_iter()
        .filter_map(|a| Some((wish(sim, script, me, foes, job, a.end)?, a)))
        .collect();
    all.sort_by_key(|(w, a)| (*w, a.aim, a.power));
    all.truncate(TRIES);
    all.into_iter().map(|(_, a)| a).collect()
}

/// Plays one cast forward. What was wrong with it, or `None` if it did its job for a price the entrant pays.
fn attempt(
    sim: &Sim,
    info: &MatchInfo,
    script: &LeagueStrategy,
    me: &ArtificerView,
    job: Job,
    step: Step,
) -> Option<JobMiss> {
    let (after, lost, dealt) = guided::play(sim, info, me, step);
    if !script.risk.is_none_or(|r| r.takes(lost, dealt)) {
        return Some(JobMiss::TooCostly { lost, dealt });
    }
    miss(sim, &after, script, me, job)
}

/// Every cast the script would consider for the job of `slot`, for whoever wants to know why it does none.
pub(super) fn trials(
    sim: &Sim,
    info: &MatchInfo,
    script: &LeagueStrategy,
    book: &Spellbook,
    me: &ArtificerView,
    slot: u8,
) -> Result<Vec<JobTrial>, JobMiss> {
    let Some(&assignment) = script.jobs.get(usize::from(slot)) else {
        return Err(JobMiss::NotReady);
    };
    let Some((job, _)) = assignment else {
        return Ok(Vec::new());
    };
    if book.slot(slot).is_none() || check_cast(sim, info, me.id, slot).is_err() {
        return Err(JobMiss::NotReady);
    }
    let foes = rivals(sim, me);
    let all = best(sim, script, me, &foes, slot, job);
    if all.is_empty() {
        return Err(JobMiss::NoPlace);
    }
    Ok(all
        .into_iter()
        .map(|a| JobTrial {
            aim: a.aim,
            power: a.power,
            end: a.end,
            from_rival: foes.iter().map(|f| gap(f.pos, a.end)).min().unwrap_or(0),
            miss: attempt(
                sim,
                info,
                script,
                me,
                job,
                guided::job_cast(script, slot, a.aim, a.power),
            ),
        })
        .collect())
}

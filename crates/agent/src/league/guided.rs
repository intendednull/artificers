//! What a sensible player adds to a league script: the aim guide, a check for shots that would hit
//! them, and their feet.
//!
//! The entrant's script still decides. Its priority list picks the spell, its distances say when
//! a spell may fire and where to stand, and its lift and power are the shot tried first. This
//! module only looks for a nearby aim that reaches the opponent from here, declines a cast the
//! guide warns about, steps off hot ground and retreats after casting. It reads the same frozen
//! world the guide draws and never plays a cast forward to see how it turns out.
//!
//! `guided-2` does play it forward, for [`FORESIGHT`] ticks: a cast that costs more than the
//! entrant's [`Risk`] allows gives way to the next in their order. Afterwards it keeps looking
//! where it stands ([`crate::footwork`]) instead of settling on one retreat.
//!
//! Integer-only and bounded: at most [`MAX_SPOTS`] walks are rehearsed per turn, each position
//! tries at most seven spells, and each spell at most [`SHOTS_PER_SPELL`] single-ray previews
//! and [`VOLLEYS`] plus 45 whole-volley ones.

use sim::tables::DeliveryKind;
use sim::{
    ArtificerView, CastExtent, Needs, PreviewHit, Px, SLOTS, SeatId, ShotPreview, Sim, SimEvent,
    Spellbook, TickInput,
};

use super::{Job, LeagueStrategy, Risk, Thought, When, bearing, jobs};
use crate::action::{Dir, Retreat, Step, TurnPlan, check_cast};
use crate::aim::ShotParams;
use crate::bot::choose_retreat;
use crate::control::RETREAT_MAX_PX;
use crate::footwork::Care;
use crate::terrain::{MaterialRoles, dense_gas_hazard_at};
use crate::world::{self, Danger, dist};
use crate::{MatchInfo, angle_from_decideg};

/// Whole flights: the longest the sim will preview.
pub(super) const HORIZON: u16 = 600;
/// Lifts tried around the line to the opponent, in tenths of a degree.
const LIFTS: std::ops::RangeInclusive<i32> = -4..=17;
const LIFT_STEP: i32 = 50;
const POWERS: [u8; 6] = [35, 50, 65, 80, 90, 100];
/// The entrant's own shot, the grid, and a finer pass around the best of it.
const FINE_LIFTS: [i32; 4] = [-30, -15, 15, 30];
const FINE_POWERS: [i32; 5] = [-8, -4, 0, 4, 8];
/// Aims per spell whose whole volley is checked for warnings, best first.
const VOLLEYS: usize = 12;
pub const SHOTS_PER_SPELL: usize = 1 + 22 * POWERS.len() + FINE_LIFTS.len() * FINE_POWERS.len();
/// Tilts tried so that an outer ray of a volley does the hitting, in degrees: a level Fan buries
/// its lower rays beside the caster.
const TILTS: [i32; 15] = [
    -40, -30, -20, -10, 5, 10, 15, 20, 25, 30, 35, 40, 50, 60, 70,
];
const TILT_POWERS: [u8; 3] = [60, 80, 100];
/// Places tried per turn when there is no good shot from here.
const MAX_SPOTS: usize = 6;
/// Follow-up stages are not drawn by the guide. Keep their release this much farther away.
const FOLLOW_UP_MARGIN: i32 = 14;
/// Spells without a blast, field or sensor must land this close to count as aimed at someone.
const TOUCH: i32 = 12;
/// A miss this wide, in hundredths of what would still hit, has little chance to do anything.
const HOPELESS: i32 = 300;
/// How far `guided-2` thinks a cast through: a throw across the map, and the three seconds a cloud
/// or a pool takes to do its worst.
const FORESIGHT: u32 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shot {
    slot: u8,
    aim: i32,
    power: u8,
}

/// The nearest standing opponent, lowest id first on a tie.
fn nearest(sim: &Sim, me: &ArtificerView) -> Option<ArtificerView> {
    sim.artificers()
        .into_iter()
        .filter(|a| a.team != me.team && a.alive && a.hp > 0)
        .min_by_key(|a| (dist(a.pos.x - me.pos.x, a.pos.y - me.pos.y), a.id))
}

fn active(sim: &Sim) -> Option<ArtificerView> {
    let id = sim.turn().active_artificer?;
    sim.artificers()
        .into_iter()
        .find(|a| a.id == id && a.alive && a.hp > 0)
}

fn hot(sim: &Sim, me: &ArtificerView) -> bool {
    matches!(world::danger(sim, me), Some(Danger::Hot { .. })) || dense_gas_hazard_at(sim, me)
}

/// How near a spell has to land, and how near its caster it may.
struct Reach {
    /// Within this of the opponent the spell does something to them.
    hit: i32,
    /// Its follow-up must be released at least this far from the caster.
    clear: i32,
}

impl Reach {
    fn of(sim: &Sim, book: &Spellbook, slot: u8, shot: &ShotParams) -> Option<Reach> {
        let stats = sim::cast_stats(sim.tables(), &book.slot(slot)?.0.0)?;
        let area = match stats.extent {
            CastExtent::Blast(n) | CastExtent::Field(n) | CastExtent::Sensor(n) => i32::from(n),
            _ => 0,
        };
        Some(Reach {
            // Blast damage falls off to nothing at the edge, so ask for the inner half.
            hit: (area / 2).max(TOUCH),
            clear: if shot.has_trigger {
                area.max(TOUCH) + FOLLOW_UP_MARGIN
            } else {
                0
            },
        })
    }
}

/// Distance from the opponent to where the shot takes effect. `None` when it leaves the map,
/// comes back to its caster or is still flying at the horizon.
fn miss(
    shot: &ShotParams,
    p: &ShotPreview,
    me: &ArtificerView,
    foe: &ArtificerView,
) -> Option<i32> {
    let from = |at: Px| dist(at.x - foe.pos.x, at.y - foe.pos.y);
    match p.impact {
        Some(i) => match i.hit {
            PreviewHit::Artificer(id) if id == foe.id => Some(0),
            PreviewHit::Artificer(id) if id == me.id => None,
            PreviewHit::OutOfBounds => None,
            _ => Some(from(i.at)),
        },
        // A digging Line passes through what it reaches. Other rays act at their end.
        None if p.instant && shot.kind == DeliveryKind::Drill => {
            p.path.iter().copied().map(from).min()
        }
        None if p.instant || (shot.has_trigger && p.path.len() < usize::from(HORIZON)) => {
            p.path.last().copied().map(from)
        }
        None => None,
    }
}

/// The whole opening volley is clear of the caster: no ray carries a self-hit warning, and no
/// follow-up is released next to them.
fn clean(sim: &Sim, me: &ArtificerView, shot: Shot, clear: i32, out: &mut ShotPreview) -> bool {
    let aim = angle_from_decideg(shot.aim);
    let Ok(warned) = sim.guide_warnings(me.id, shot.slot, aim, shot.power, HORIZON, out) else {
        return false;
    };
    warned.is_empty()
        && std::iter::once(&out.path)
            .chain(&out.extra_paths)
            .filter_map(|ray| ray.last())
            .all(|at| dist(at.x - me.pos.x, at.y - me.pos.y) >= clear)
}

/// The aim nearest the entrant's own that reaches the opponent without a warning, with how far
/// off it lands relative to a good shot (100 = the edge of one).
fn aim_spell(
    sim: &Sim,
    script: &LeagueStrategy,
    book: &Spellbook,
    me: &ArtificerView,
    foe: &ArtificerView,
    slot: u8,
    // `guided-2` weighs the harm itself, unless the entrant is careful.
    warned: bool,
) -> Option<(i32, Shot)> {
    let params = ShotParams::of_spell(sim.tables(), &book.slot(slot)?.0.0)?;
    let reach = Reach::of(sim, book, slot, &params)?;
    let look = sim.lead_previewer(me.id, slot, HORIZON)?;
    let (dx, up) = (foe.pos.x - me.pos.x, me.pos.y - foe.pos.y);
    let side = if dx < 0 { -1 } else { 1 };
    let base = bearing(dx, up);
    let (lift, power) = script.launch(sim, book, slot);
    let lift = i32::from(lift) * 10;
    let mut p = ShotPreview::default();
    let mut found: Vec<(i32, i32, i32, u8)> = Vec::new();
    let mut instant = false;
    let mut try_aim = |l: i32, pw: u8, found: &mut Vec<(i32, i32, i32, u8)>| {
        look(angle_from_decideg(base + side * l), pw, &mut p);
        instant = p.instant;
        if let Some(m) = miss(&params, &p, me, foe) {
            // A pixel closer is worth eight degrees or a quarter of the power away from the
            // entrant's own aim. Anything on target counts as equally close.
            let cost = 8 * (m - reach.hit / 4).max(0)
                + (l - lift).abs() / 10
                + i32::from(pw.abs_diff(power)) / 3;
            found.push((cost, m, l, pw));
        }
        instant
    };
    try_aim(lift, power, &mut found);
    for step in LIFTS {
        for pw in POWERS {
            if try_aim(step * LIFT_STEP, pw, &mut found) {
                break; // Power does not change an instant ray.
            }
        }
    }
    if let Some(&(_, _, l, pw)) = found.iter().min() {
        for dl in FINE_LIFTS {
            for dp in FINE_POWERS {
                let near = (i32::from(pw) + dp).clamp(1, 100) as u8;
                try_aim(l + dl, near, &mut found);
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    let lead = found
        .into_iter()
        .take(VOLLEYS)
        .find_map(|(_, m, l, power)| {
            let aim = base + side * l;
            let shot = Shot { slot, aim, power };
            (!warned || clean(sim, me, shot, reach.clear, &mut p))
                .then_some((m * 100 / reach.hit, shot))
        });
    if params.copies < 2 || lead.is_some_and(|(off, _)| off <= 100) {
        return lead;
    }
    // The centre ray cannot be put on target safely. Let another ray of the volley do it.
    let mut best: Option<(i32, i32, Shot)> = None;
    for tilt in TILTS {
        for power in TILT_POWERS {
            let aim = base + side * tilt * 10;
            let shot = Shot { slot, aim, power };
            if warned && !clean(sim, me, shot, reach.clear, &mut p) {
                continue;
            }
            let rays = std::iter::once(&p.path).chain(&p.extra_paths);
            let Some(m) = rays
                .filter_map(|ray| ray.last())
                .map(|at| dist(at.x - foe.pos.x, at.y - foe.pos.y))
                .min()
            else {
                continue;
            };
            let off = m * 100 / reach.hit;
            let cost = 8 * (m - reach.hit / 4).max(0) + (tilt - lift / 10).abs();
            if best.is_none_or(|(c, ..)| cost < c) {
                best = Some((cost, off, shot));
            }
            if p.instant {
                break;
            }
        }
    }
    let tilted = best.map(|(_, off, shot)| (off, shot));
    [lead, tilted]
        .into_iter()
        .flatten()
        .min_by_key(|(off, _)| *off)
}

/// The first spell in the entrant's order with a good clean shot (at most 100 off), else the
/// closest clean miss: behind a wall that opens the way for the next one. With `think`, only casts
/// the entrant's risk allows.
fn pick(
    sim: &Sim,
    info: &MatchInfo,
    script: &LeagueStrategy,
    book: &Spellbook,
    me: &ArtificerView,
    foe: &ArtificerView,
    think: bool,
) -> Option<(i32, Shot)> {
    let warned = script.risk.is_none_or(|r| r == Risk::Careful);
    let risk = script.risk.filter(|_| think);
    let fine = |shot: Shot| {
        risk.is_none_or(|risk| {
            let (lost, dealt) = trial(sim, info, me, cast(sim, info, me, script, shot));
            risk.takes(lost, dealt)
        })
    };
    let mut near: Option<(i32, Shot)> = None;
    for slot in script.order(me, foe) {
        if check_cast(sim, info, me.id, slot).is_err() {
            continue;
        }
        let Some((off, shot)) = aim_spell(sim, script, book, me, foe, slot, warned) else {
            continue;
        };
        if off <= 100 {
            if fine(shot) {
                return Some((off, shot));
            }
        } else if near.is_none_or(|(best, _)| off < best) {
            near = Some((off, shot));
        }
    }
    near.filter(|(_, shot)| fine(*shot))
}

/// Health the caster and the rivals would lose to `step` in the next [`FORESIGHT`] ticks, the
/// caster minding its feet and everyone else standing still.
fn trial(sim: &Sim, info: &MatchInfo, me: &ArtificerView, step: Step) -> (i32, i32) {
    let (_, lost, dealt) = play(sim, info, me, step);
    (lost, dealt)
}

/// [`trial`], with the world it ends in.
pub(super) fn play(sim: &Sim, info: &MatchInfo, me: &ArtificerView, step: Step) -> (Sim, i32, i32) {
    let mut s = sim.clone();
    let Some(seat) = me.seat else {
        return (s, 0, 0);
    };
    let mut feet = crate::Controller::new(seat);
    feet.set_plan(&s, &TurnPlan { steps: vec![step] });
    let (turn, mut lost, mut dealt) = (s.turn().turn, 0, 0);
    let mut ev = Vec::new();
    for _ in 0..FORESIGHT {
        let input = match s.needs() {
            Needs::Input(x) if x == seat => feet.input(&s, info),
            Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        s.tick(input, &mut ev);
        feet.observe(&ev);
        for e in ev.drain(..) {
            if let SimEvent::Damage {
                artificer, amount, ..
            } = e
            {
                if artificer == me.id {
                    lost += i32::from(amount);
                } else {
                    dealt += i32::from(amount);
                }
            }
        }
        if s.turn().turn != turn {
            break;
        }
    }
    (s, lost, dealt)
}

/// A cast that is not a shot, and afterwards a place out of sight.
pub(super) fn job_cast(script: &LeagueStrategy, slot: u8, aim: i32, power: u8) -> Step {
    Step::Cast {
        slot,
        aim,
        power,
        retreat: Retreat::Dodge(Care {
            delay: script.risk.unwrap_or_default().reaction(),
            cover: true,
        }),
        only_if_arrived: true,
        allow_self_blast: true,
    }
}

/// Walks and hops to try, the preferred direction first.
fn moves(sim: &Sim, me: &ArtificerView, toward: i32, hot: bool) -> Vec<Step> {
    let mut out = Vec::new();
    for dir in [toward, -toward] {
        let room = world::walk_room(sim, me, dir, 48);
        // Already in the fire, every step starts on a hot cell. Walk out of it anyway.
        let px = if room >= 12 { room as u16 } else { 36 };
        if room >= 12 || hot {
            out.push(Step::Walk {
                dir: if dir > 0 { Dir::Right } else { Dir::Left },
                px,
            });
        }
    }
    for dx in [48, 88, -56, 128] {
        let x = me.pos.x + toward * dx;
        if let Some(y) = world::stand_below(sim, x, (me.pos.y - 48).max(16)) {
            out.push(Step::MoveTo {
                x,
                y,
                max_ticks: 240,
            });
        }
    }
    out.truncate(MAX_SPOTS);
    out
}

fn cast(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    script: &LeagueStrategy,
    shot: Shot,
) -> Step {
    Step::Cast {
        slot: shot.slot,
        aim: shot.aim,
        power: shot.power,
        retreat: match script.risk {
            None => retreat(sim, info, me, shot),
            Some(risk) => Retreat::Dodge(Care {
                delay: risk.reaction(),
                cover: risk == Risk::Careful,
            }),
        },
        only_if_arrived: true,
        allow_self_blast: true,
    }
}

/// The bots' retreat, unless it walks under a ray of the caster's own volley. The guide draws
/// where each one comes down, so step the other way or stand still instead.
fn retreat(sim: &Sim, info: &MatchInfo, me: &ArtificerView, shot: Shot) -> Retreat {
    let roles = MaterialRoles::from_tables(sim.tables());
    let usual = choose_retreat(sim, info, &roles, me, shot.aim, shot.power);
    let away = if sim::trig::cos(angle_from_decideg(shot.aim)) >= 0 {
        -1
    } else {
        1
    };
    let dir = match usual {
        Retreat::Flee => away,
        Retreat::Left | Retreat::HoverLeft => -1,
        Retreat::Right | Retreat::HoverRight => 1,
        Retreat::Stay | Retreat::To(_) | Retreat::Dodge(_) => return usual,
    };
    let mut p = ShotPreview::default();
    let aim = angle_from_decideg(shot.aim);
    if sim
        .guide_warnings(me.id, shot.slot, aim, shot.power, HORIZON, &mut p)
        .is_err()
    {
        return usual;
    }
    let blast = info
        .book(me.seat.unwrap_or(SeatId(0)))
        .and_then(|book| sim::cast_stats(sim.tables(), &book.slot(shot.slot)?.0.0))
        .map_or(0, |stats| match stats.extent {
            CastExtent::Blast(n) | CastExtent::Field(n) => i32::from(n),
            _ => TOUCH,
        });
    let under = |dir: i32| {
        std::iter::once(&p.path)
            .chain(&p.extra_paths)
            .filter_map(|ray| ray.last())
            .any(|at| {
                let ahead = (at.x - me.pos.x) * dir;
                (0..=RETREAT_MAX_PX + blast).contains(&ahead)
            })
    };
    if !under(dir) {
        usual
    } else if !under(-dir) && world::walk_room(sim, me, -dir, 32) >= 20 {
        if dir > 0 {
            Retreat::Left
        } else {
            Retreat::Right
        }
    } else {
        Retreat::Stay
    }
}

/// The whole turn, decided once when the seat may first act.
pub(super) fn plan(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    script: &LeagueStrategy,
) -> (TurnPlan, Thought) {
    let (why, steps) =
        turn(sim, info, seat, script).unwrap_or_else(|| ("nothing", vec![Step::EndTurn]));
    let moves = steps
        .iter()
        .any(|s| !matches!(s, Step::Cast { .. } | Step::EndTurn));
    (TurnPlan { steps }, Thought { why, moves })
}

/// The steps, and which rule led to them (see [`Thought::why`]).
fn turn(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    script: &LeagueStrategy,
) -> Option<(&'static str, Vec<Step>)> {
    let book = info.book(seat)?;
    let me = active(sim)?;
    let foe = nearest(sim, &me)?;
    let burning = hot(sim, &me);
    let gap = |a: &ArtificerView| dist(foe.pos.x - a.pos.x, foe.pos.y - a.pos.y);
    // How far outside the band the entrant asked to stand in.
    let outside = |a: &ArtificerView| {
        script.stand.map_or(0, |(near, far)| {
            (i32::from(near) - gap(a))
                .max(gap(a) - i32::from(far))
                .max(0)
        })
    };
    // Jobs the entrant wants before any shot: when hurt, or on the first turn.
    let early = |_: Job, when: When| match when {
        When::Hurt(below) => i32::from(me.hp) < i32::from(below),
        When::Opening => sim.turn().round <= 1,
        When::NoShot | When::Never => false,
    };
    if !burning && let Some((when, step)) = jobs::find(sim, info, script, book, &me, early) {
        let why = if when == When::Opening {
            "opening"
        } else {
            "hurt"
        };
        return Some((why, vec![step]));
    }
    let here = pick(sim, info, script, book, &me, &foe, true);
    let good = |shot: &Option<(i32, Shot)>| shot.is_some_and(|(off, _)| off <= 100);
    let off = |shot: &Option<(i32, Shot)>| shot.map_or(i32::MAX, |(off, _)| off.max(100));
    if !burning && good(&here) && outside(&me) == 0 {
        return here.map(|(_, shot)| ("shot", vec![cast(sim, info, &me, script, shot)]));
    }
    let closer = script
        .stand
        .is_none_or(|(near, _)| gap(&me) >= i32::from(near));
    let toward = if (foe.pos.x >= me.pos.x) == closer {
        1
    } else {
        -1
    };
    // Lower is better: the closest shot, then the asked distance, then getting nearer.
    let rank = |shot: &Option<(i32, Shot)>, a: &ArtificerView| (off(shot), outside(a), gap(a));
    let stay = vec![match here {
        Some((_, shot)) => cast(sim, info, &me, script, shot),
        None => Step::EndTurn,
    }];
    let mut best = (!burning).then(|| (rank(&here, &me), stay.clone()));
    for step in moves(sim, &me, toward, burning) {
        let Some(r) = crate::control::rehearse(sim, info, seat, &[step]) else {
            continue;
        };
        let Some(there) = active(&r.sim) else {
            continue;
        };
        let moved = dist(there.pos.x - me.pos.x, there.pos.y - me.pos.y);
        // Leaving a fire may cost a little; an ordinary walk may not.
        let allowed = if burning { 12 } else { 0 };
        if r.reports.iter().any(|x| !x.ok)
            || moved < 8
            || !there.grounded
            || there.hp + allowed < me.hp
            || hot(&r.sim, &there)
        {
            continue;
        }
        // Aim first. Only a place that beats the others is worth thinking the cast through.
        let beaten = |shot: &Option<(i32, Shot)>| {
            let rank = rank(shot, &there);
            best.as_ref().is_some_and(|(b, _)| *b <= rank)
        };
        let mut shot = pick(&r.sim, info, script, book, &there, &foe, false);
        if beaten(&shot) {
            continue;
        }
        if script.risk.is_some() {
            shot = pick(&r.sim, info, script, book, &there, &foe, true);
            if beaten(&shot) {
                continue;
            }
        }
        let rank = rank(&shot, &there);
        let last = shot.map_or(Step::EndTurn, |(_, shot)| {
            cast(&r.sim, info, &there, script, shot)
        });
        best = Some((rank, vec![step, last]));
    }
    // Nowhere in reach has a good shot. Stuck in a fire, any way out will do. And with a miss that will not
    // come anywhere near, a job meant for another moment beats throwing a spell away.
    let miss = best.as_ref().map_or(i32::MAX, |((off, ..), _)| *off);
    if miss > 100 {
        let late = |job: Job, when: When| {
            when == When::NoShot
                || miss > HOPELESS && when != When::Never
                || burning && best.is_none() && job == Job::Move
        };
        if let Some((_, step)) = jobs::find(sim, info, script, book, &me, late) {
            let why = if burning { "burning" } else { "no_shot" };
            return Some((why, vec![step]));
        }
    }
    let (good, steps) = best.map_or((false, stay), |((off, ..), steps)| (off <= 100, steps));
    let fires = matches!(steps.last(), Some(Step::Cast { .. }));
    let why = match (burning, fires, good) {
        (true, ..) => "burning",
        (_, true, true) => "shot",
        (_, true, false) => "nearest",
        _ => "nothing",
    };
    Some((why, steps))
}

const _: () = assert!(SLOTS == 7 && SHOTS_PER_SPELL == 153);

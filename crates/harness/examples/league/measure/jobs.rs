//! What a shortcut does at its job, on the same range: the answers to the entrant's own questions.
//!
//! The script takes one turn with only this shortcut and its job. A null `cast` means it found no place where
//! the job would have worked.
use super::{CLOSE, TARGETS, WALL, actor, info, only, rest, stage, take_turn};
use serde_json::{Value, json};
use sim::{
    Act, GravityPreset, Needs, Phase, Px, Sim, SpellRef, Spellbook, Tables, TickInput, buttons,
};
use std::sync::Arc;

/// Turns a wall or a trap is watched for.
const WATCH: u32 = 8;
/// How long somebody walks about to see what a trap does.
const STROLL: u32 = 120;
/// Walking has to cost this much more than standing still.
const BITE: i32 = 10;

pub fn measure(t: &Arc<Tables>, spell: &SpellRef, mut trial: Value, job: &str) -> Value {
    trial["jobs"] = json!({"1": {"job": job}});
    let Some(script) = agent::LeagueStrategy::from_json(&trial) else {
        return Value::Null;
    };
    let turn = |gap: u16, wall: Option<u16>| {
        let books = [only(t, spell), rival(t)];
        let before = stage(t, books.clone(), GravityPreset::Normal, 640, gap, wall);
        let mut after = before.clone();
        let cast = take_turn(&mut after, &info(t, books), &script, &mut Vec::new());
        ready(&mut after);
        (before, after, cast)
    };
    let places: Vec<(&str, u16, Option<u16>)> = match job {
        "move" => vec![
            ("open ground", CLOSE, None),
            ("open ground", TARGETS[1], None),
            ("a wall between you", TARGETS[1], Some(WALL)),
        ],
        _ => TARGETS
            .iter()
            .map(|&gap| ("open ground", gap, None))
            .collect(),
    };
    let rows: Vec<Value> = places
        .into_iter()
        .map(|(place, gap, wall)| {
            let (before, after, cast) = turn(gap, wall);
            let mut row = json!({"where": place, "gap_px": gap, "cast": cast});
            if cast.is_null() {
                return row;
            }
            row["own_health_lost"] = json!(health(&before, 0) - health(&after, 0));
            let more = match job {
                "move" => moved(&before, &after),
                "wall" => stands(t, &before, &after),
                _ => bites(&after),
            };
            for (key, value) in more.as_object().into_iter().flatten() {
                row[key] = value.clone();
            }
            row
        })
        .collect();
    json!({"job": job, "on_the_range": rows})
}

/// Somebody who shoots back: a plain Ball and an exploding one, both straight.
fn rival(t: &Tables) -> Spellbook {
    let recipe = |slot, text| content::starter::recipe(t, slot, text).expect("a workshop recipe");
    let mut book = only(t, &recipe(0, "ball straight"));
    book.spells[1] = recipe(1, "ball straight explosive");
    book
}

fn health(sim: &Sim, seat: usize) -> i32 {
    i32::from(actor(sim, seat).hp)
}

/// Until somebody may act.
fn ready(sim: &mut Sim) {
    while matches!(sim.needs(), Needs::Nothing) {
        sim.tick(TickInput::default(), &mut Vec::new());
    }
}

fn gap(a: Px, b: Px) -> i32 {
    agent::world::dist(a.x - b.x, a.y - b.y)
}

fn sees(sim: &Sim) -> bool {
    agent::world::line_of_sight(sim, actor(sim, 1).pos, actor(sim, 0).pos).is_none()
}

fn moved(before: &Sim, after: &Sim) -> Value {
    let (from, to) = (actor(before, 0).pos, actor(after, 0).pos);
    json!({"moved_px": {"sideways": (to.x - from.x).abs(), "up": from.y - to.y},
        "gap_after_px": gap(to, actor(after, 1).pos),
        "they_see_you": {"before": sees(before), "after": sees(after)}})
}

/// The ground that is firm now and was not before.
fn built(t: &Tables, before: &Sim, after: &Sim) -> Vec<usize> {
    let firm = |s: &Sim, i: usize| {
        t.mat(s.cells()[i].mat)
            .is_some_and(|m| matches!(m.phase, Phase::Solid | Phase::Powder))
    };
    (0..after.cells().len())
        .filter(|&i| firm(after, i) && !firm(before, i))
        .collect()
}

fn stands(t: &Tables, before: &Sim, after: &Sim) -> Value {
    let w = usize::from(after.size().0);
    let cells = built(t, before, after);
    let span = |of: &dyn Fn(usize) -> usize| {
        let (lo, hi) = cells.iter().fold((usize::MAX, 0), |(lo, hi), &i| {
            (lo.min(of(i)), hi.max(of(i)))
        });
        (hi + 1).saturating_sub(lo)
    };
    // The same shot at the same player, without the wall.
    let mut open = before.clone();
    rest(&mut open, 1, &mut Vec::new());
    ready(&mut open);
    let stops = |slot| {
        let (bare, walled) = (shot_at(&open, slot), shot_at(after, slot));
        (bare > 0).then_some(walled <= 0)
    };
    let mut later = after.clone();
    let mut turns = 0;
    while turns < WATCH && !matches!(later.needs(), Needs::Finished(_)) {
        rest(&mut later, 1, &mut Vec::new());
        ready(&mut later);
        let left = built(t, before, &later);
        if 2 * cells
            .iter()
            .filter(|i| left.binary_search(i).is_ok())
            .count()
            < cells.len()
        {
            break;
        }
        turns += 1;
    }
    json!({"width_px": span(&|i| i % w), "height_px": span(&|i| i / w),
        "they_see_you": {"before": sees(before), "after": sees(after)},
        "stops_a_straight_ball": stops(0), "stops_a_straight_exploding_ball": stops(1),
        "turns_it_stood": turns, "turns_watched": WATCH})
}

/// Health the script loses when its rival, whose turn it is, fires straight at it.
fn shot_at(sim: &Sim, slot: u8) -> i32 {
    let mut sim = sim.clone();
    let (me, foe) = (actor(&sim, 0), actor(&sim, 1));
    let aim = agent::obs::bearing(me.pos.x - foe.pos.x, foe.pos.y - me.pos.y);
    let act = Some(Act::Cast { slot, power: 100 });
    let input = TickInput {
        aim,
        act,
        ..TickInput::default()
    };
    sim.tick(input, &mut Vec::new());
    rest(&mut sim, 1, &mut Vec::new());
    i32::from(me.hp) - health(&sim, 0)
}

/// What walking about costs `seat`, whose turn it is, and how far from `spot` they were when it first hurt.
fn stroll(sim: &Sim, seat: usize, keys: u8, spot: Option<Px>) -> (i32, Option<i32>) {
    let mut sim = sim.clone();
    let from = health(&sim, seat);
    let mut near = None;
    for _ in 0..STROLL {
        let at = actor(&sim, seat).pos;
        let input = TickInput {
            buttons: keys,
            ..TickInput::default()
        };
        sim.tick(input, &mut Vec::new());
        if near.is_none() && health(&sim, seat) < from {
            near = spot.map(|spot| gap(at, spot));
        }
    }
    (from - health(&sim, seat), near)
}

/// The costlier way to walk, against standing still.
fn walks(sim: &Sim, seat: usize, spot: Option<Px>) -> (i32, i32, Option<i32>) {
    let (still, _) = stroll(sim, seat, 0, None);
    let ways = [buttons::LEFT, buttons::RIGHT].map(|keys| stroll(sim, seat, keys, spot));
    let (lost, near) = ways
        .into_iter()
        .max_by_key(|(lost, _)| *lost)
        .unwrap_or((0, None));
    (lost, still, near)
}

fn bites(after: &Sim) -> Value {
    let foe = actor(after, 1).pos;
    // Whatever still flies or waits nearest to the rival. A pool or a cloud without a trigger has no spot.
    let bodies = after.bodies();
    let owner = actor(after, 0).id;
    let spot = bodies
        .iter()
        .filter(|b| b.owner == owner)
        .map(|b| b.pos)
        .chain(after.pending_triggers().map(|w| w.at))
        .min_by_key(|at| gap(*at, foe));
    let (walking, standing, near) = walks(after, 1, spot);
    let mut later = after.clone();
    let mut lasts = None;
    let mut own = 0;
    for passed in 0..WATCH {
        let Needs::Input(seat) = later.needs() else {
            break;
        };
        let (lost, still, _) = walks(&later, usize::from(seat.0), None);
        if seat.0 == 0 {
            own = own.max(lost);
        } else if lost - still >= BITE {
            lasts = Some(passed);
        }
        rest(&mut later, 1, &mut Vec::new());
        ready(&mut later);
    }
    json!({"from_them_px": spot.map(|at| gap(at, foe)), "goes_off_px": near,
        "damage_if_they_walk": walking, "damage_if_they_stand": standing,
        "still_bites_after_turns": lasts, "turns_watched": WATCH,
        "own_health_lost_if_you_walk": own})
}

//! Firing-range measurements for the entrants' packet and the checker.
//!
//! Every number is read off the simulator: the aim guide's own preview for flights, and real
//! casts at a standing target for damage. Nothing here is copied from a table by hand.
use serde_json::{Value, json};
use sim::{
    ArtificerId, ArtificerView, GravityPreset, Level, MatId, MatchInit, PreviewHit, Px, SeatId,
    ShotPreview, Sim, SimEvent, SpellRef, Spellbook, Tables, TickInput, TurnPhase, WindPreset,
};
use std::sync::Arc;

mod jobs;
pub(super) mod walk;

const GRAVITIES: [(&str, GravityPreset); 3] = [
    ("normal", GravityPreset::Normal),
    ("low", GravityPreset::Low),
    ("heavy", GravityPreset::Heavy),
];
const LIFTS: [i32; 6] = [0, 15, 30, 45, 60, 75];
const POWERS: [u8; 5] = [40, 55, 70, 85, 100];
/// Longest flight the guide will follow.
const FLIGHT: u16 = 600;
/// Target distances for the test casts. Duels start about 200 to 440 px apart.
const TARGETS: [u16; 2] = [100, 220];
/// A shot at arm's length, and the height of the wall in the way of another.
const CLOSE: u16 = 40;
const WALL: u16 = 60;
/// Enough health to outlast any one spell, so a knockout never cuts a measurement short.
const TARGET_HP: u16 = 5_000;

/// Open, level stone with no wind. The caster stands left, the opponent `gap` to the right.
fn field(t: &Arc<Tables>, spell: &SpellRef, gravity: GravityPreset, w: u16, gap: u16) -> Sim {
    let books = [only(t, spell), only(t, spell)];
    stage(t, books, gravity, w, gap, None)
}

/// The same with a book for each, and maybe a wall of stone this high halfway between them.
fn layout(
    t: &Arc<Tables>,
    books: [Spellbook; 2],
    gravity: GravityPreset,
    w: u16,
    gap: u16,
    wall: Option<u16>,
) -> MatchInit {
    let (h, floor) = (320u16, 256u16);
    // The seed decides who acts first. With this one it is the caster.
    let mut init = MatchInit::duel(2, t);
    init.config.gravity = gravity;
    init.config.wind = WindPreset::Calm;
    init.config.phase_ticks.intro = 1;
    init.config.hp = TARGET_HP;
    init.level = Level::flat(w, h);
    let stone = t
        .materials
        .iter()
        .position(|m| m.name == "Stone")
        .expect("Stone");
    let (top, bottom) = (
        usize::from(floor) * usize::from(w),
        usize::from(h - 1) * usize::from(w),
    );
    init.level.cells[top..bottom].fill(MatId(stone as u8));
    for y in floor - wall.unwrap_or(0)..floor {
        let from = usize::from(y) * usize::from(w) + usize::from(120 + gap / 2 - 3);
        init.level.cells[from..from + 6].fill(MatId(stone as u8));
    }
    init.level.spawns = vec![(120, floor - 1), (120 + gap, floor - 1)];
    for (seat, book) in init.seats.iter_mut().zip(books) {
        seat.spellbook = book;
    }
    init
}

fn stage(
    t: &Arc<Tables>,
    books: [Spellbook; 2],
    gravity: GravityPreset,
    w: u16,
    gap: u16,
    wall: Option<u16>,
) -> Sim {
    let init = layout(t, books, gravity, w, gap, wall);
    let mut sim = Sim::new(t.clone(), &init).expect("valid range");
    while sim.turn().phase == TurnPhase::TurnIntro {
        sim.tick(TickInput::default(), &mut Vec::new());
    }
    assert_eq!(
        sim.turn().active_seat,
        Some(SeatId(0)),
        "the caster acts first"
    );
    sim
}

/// What a script knows of a match with these books on the range.
fn info(t: &Tables, books: [Spellbook; 2]) -> agent::MatchInfo {
    let mut init = MatchInit::duel(1, t);
    init.config.hp = TARGET_HP;
    for (seat, book) in init.seats.iter_mut().zip(books) {
        seat.spellbook = book;
    }
    agent::MatchInfo::from_init(&init)
}

/// The range with one spell for both, for tests.
#[cfg(test)]
pub fn range_of(t: &Arc<Tables>, spell: &SpellRef, gap: u16) -> (Sim, agent::MatchInfo) {
    let sim = field(t, spell, GravityPreset::Normal, 640, gap);
    (sim, info(t, [only(t, spell), only(t, spell)]))
}

/// One spell in the first shortcut. The rest are free Balls. An empty recipe is a Ball too, but
/// a book needs at least one written down.
fn only(t: &Tables, spell: &SpellRef) -> Spellbook {
    let mut book = t.default_spellbook.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = if spell.0.is_empty() {
        content::starter::recipe(t, 0, "ball").expect("a plain Ball")
    } else {
        spell.clone()
    };
    book
}

fn actor(sim: &Sim, seat: usize) -> ArtificerView {
    sim.artificers()[seat]
}

/// Distance along the ground at which each ray of the volley ends, lead ray first. `None` for a
/// ray that leaves the map or is still flying.
fn flight(sim: &Sim, lift: i32, power: u8, out: &mut ShotPreview) -> Option<i32> {
    let aim = agent::angle_from_decideg(lift * 10);
    let me = actor(sim, 0);
    sim.preview_volley(me.id, 0, aim, power, FLIGHT, out).ok()?;
    let at = match out.impact {
        Some(i) if i.hit == PreviewHit::OutOfBounds => return None,
        Some(i) => i.at,
        // Rays end at their reach, and a follow-up trigger ends its carrier in the air.
        None if out.instant || out.path.len() < usize::from(FLIGHT) => *out.path.last()?,
        None => return None,
    };
    Some(at.x - me.pos.x)
}

/// Landing distance by lift, one row per power.
fn table(sim: &Sim) -> Value {
    let mut p = ShotPreview::default();
    POWERS
        .iter()
        .map(|&power| json!({"power": power, "px": LIFTS.map(|lift| flight(sim, lift, power, &mut p))}))
        .collect()
}

fn recipe(t: &Tables, text: &str) -> SpellRef {
    content::starter::recipe(t, 0, text).expect("a workshop recipe")
}

/// Facts that hold for every book: health, what lift means, flights, fan widths, own blasts.
pub fn packet(t: &Arc<Tables>) -> Value {
    let flights = [
        "ball",
        "ball straight",
        "ball lob",
        "ball weightless",
        "ball homing_drift",
        "ball boomerang",
        "line",
        "liquid:Water",
        "gas",
    ];
    let flights: Vec<Value> = flights
        .iter()
        .map(|text| {
            let spell = recipe(t, text);
            let rows: serde_json::Map<String, Value> = GRAVITIES
                .iter()
                .map(|(name, g)| ((*name).to_owned(), table(&field(t, &spell, *g, 1024, 890))))
                .collect();
            json!({"recipe": text, "landing_px": rows})
        })
        .collect();
    let fans: Vec<Value> = ["split", "split_ring"]
        .iter()
        .flat_map(|rune| (1..=4).map(move |n| (*rune, n)))
        .map(|(rune, n)| {
            let text = format!("ball straight{}", format!(" {rune}").repeat(n));
            // Straight ignores gravity, so each ray is a line and its angle can be read off.
            let sim = field(t, &recipe(t, &text), GravityPreset::Normal, 1024, 890);
            let mut p = ShotPreview::default();
            let me = actor(&sim, 0);
            sim.preview_volley(me.id, 0, agent::angle_from_decideg(450), 100, 30, &mut p)
                .expect("a legal cast");
            let angles: Vec<i32> = std::iter::once(&p.path)
                .chain(&p.extra_paths)
                .filter_map(|ray| ray.last())
                .map(|at| (degrees(me.pos, *at) - 45 + 180).rem_euclid(360) - 180)
                .collect();
            let mut sorted = angles.clone();
            sorted.sort_unstable();
            json!({"rune": rune, "copies": n, "rays": angles.len(), "degrees_from_aim": sorted})
        })
        .collect();
    let feet = field(
        t,
        &recipe(t, "ball straight explosive"),
        GravityPreset::Normal,
        640,
        220,
    );
    let blast = |name: &str| t.blasts.iter().find(|b| b.name == name).map(|b| b.damage);
    let tide = t.calamities.iter().find_map(|c| match *c {
        sim::tables::CalamityProps::AlchemicalStorm(_) => None,
        sim::tables::CalamityProps::LavaTide { per_tick, .. } => Some(per_tick),
    });
    json!({
        "health": sim::MatchConfig::duel().hp,
        "damage_clock": {
            "damage_tick_world_ticks": sim::DAMAGE_TICK,
            "damage_ticks_per_second": sim::TICKS_PER_SECOND / sim::DAMAGE_TICK,
            "world_ticks_per_turn": sim::WORLD_TICKS_PER_TURN,
            "world_after_landing": sim::WORLD_AFTER_LANDING,
            "damage_ticks_per_turn": u32::from(sim::WORLD_TICKS_PER_TURN) / sim::DAMAGE_TICK,
            "ticked_types": ["Blast", "Burn", "Corrode", "Shock", "Choke"],
            "reaction_blasts": {
                "gunpowder_cell": blast("gunpowder_cell"),
                "gas_flash": blast("gas_flash"),
                "slime_flux": blast("slime_flux"),
            },
            "lava_tide_per_tick": tide,
        },
        "lift": "Degrees above the straight line from you to your opponent, on whichever side they stand. On level ground that is the angle above horizontal. Negative aims below the line.",
        "range": "Level stone, no wind. Distances are where the lead ray ends, in px from the caster. null leaves the map or never lands. A homing Ball had its opponent 890 px away.",
        "lifts": LIFTS,
        "flights": flights,
        "fans": fans,
        "own_blast": {
            "recipe": "ball straight explosive", "aim": "at your own feet",
            "own_health_lost": cast(&feet, -900, 100, 1).0[0],
        }
    })
}

fn degrees(from: Px, to: Px) -> i32 {
    let a = agent::obs::bearing(to.x - from.x, from.y - to.y);
    (agent::decideg_from_angle(a) + 5) / 10
}

/// Cast once, then both sides pass until `turns` turns are over. Health lost by each seat, and
/// what the opponent lost it to.
fn cast(sim: &Sim, aim_decideg: i32, power: u8, turns: u32) -> ([i32; 2], [i32; 2]) {
    let mut sim = sim.clone();
    let first = TickInput {
        aim: agent::angle_from_decideg(aim_decideg),
        act: Some(sim::Act::Cast { slot: 0, power }),
        ..TickInput::default()
    };
    let from = [actor(&sim, 0), actor(&sim, 1)];
    sim.tick(first, &mut Vec::new());
    rest(&mut sim, turns, &mut Vec::new());
    let to = [actor(&sim, 0), actor(&sim, 1)];
    (
        [0, 1].map(|i| i32::from(from[i].hp) - i32::from(to[i].hp)),
        [0, 1].map(|i| to[i].pos.x - from[i].pos.x),
    )
}

/// Pass every turn from here until `turns` turns have ended.
fn rest(sim: &mut Sim, turns: u32, events: &mut Vec<SimEvent>) {
    let end = sim.turn().turn + turns;
    while sim.turn().turn < end && !matches!(sim.needs(), sim::Needs::Finished(_)) {
        let act = (sim.turn().phase == TurnPhase::Action).then_some(sim::Act::EndTurn);
        sim.tick(
            TickInput {
                act,
                ..TickInput::default()
            },
            events,
        );
    }
}

/// Damage if every ray of every stage hit directly with its blast centred on one opponent.
/// Released once per incoming ray, so Trail and Pulse can exceed it.
fn every_ray(t: &Tables, spell: &SpellRef) -> u32 {
    let counts = sim::spell_shot_counts(t, &spell.0);
    let (mut total, mut incoming, mut rays) = (0, 1, 0);
    for (i, r) in spell.0.iter().enumerate() {
        match t.modules.get(usize::from(r.module)).map(|m| &m.kind) {
            Some(sim::tables::ModuleKind::Trigger(_)) if rays > 0 => {
                incoming *= rays;
                rays = 0;
            }
            Some(sim::tables::ModuleKind::Delivery(_)) => {
                let n = u32::from(counts[i]);
                // Split shares the spell: the total is for all its rays together, over every
                // stage so far. An emitter that has only some of them deals its part.
                if let Some((hit, blast)) = sim::power_shares(t, &spell.0, i) {
                    let whole = u32::from(hit.total) + u32::from(blast.total);
                    total += whole * incoming * n / u32::from(hit.rays).max(1);
                }
                rays += n;
            }
            _ => {}
        }
    }
    total
}

/// One shortcut of a submitted book, fired on the range.
pub fn spell(t: &Arc<Tables>, spell: &SpellRef, script: &Value, slot: usize) -> Value {
    let book = only(t, spell);
    let spell = &book.spells[0];
    // The entrant's own aim for this shortcut, and nothing else to fall back on.
    let own = &script["aim"][(slot + 1).to_string()];
    let mut aim = json!({"1": {}});
    for key in ["lift", "power"] {
        if let Some(v) = own.get(key) {
            aim["1"][key] = v.clone();
        }
    }
    for other in 2..=sim::SLOTS {
        // Never in range, so a trial shows this spell or nothing.
        aim[other.to_string()] = json!({"min_distance": 2048});
    }
    let order: Vec<usize> = (1..=sim::SLOTS).collect();
    let mut trial = json!({"pilot": "guided", "near": 0, "close": order, "far": order,
        "lift": script["lift"], "power": script["power"], "aim": aim});
    if script["pilot"] == "guided-2" || script["pilot"] == "guided-3" {
        trial["pilot"] = script["pilot"].clone();
        if let Some(risk) = script.get("risk") {
            trial["risk"] = risk.clone();
        }
    }
    let job = script["jobs"][(slot + 1).to_string()]["job"].as_str();
    if let Some(job) = job.filter(|job| *job != "shot") {
        if let Some(stand) = script.get("stand") {
            trial["stand"] = stand.clone();
        }
        return jobs::measure(t, spell, trial, job);
    }
    let Some(trial) = agent::LeagueStrategy::from_json(&trial) else {
        return Value::Null;
    };
    let mut p = ShotPreview::default();
    let mut lands = serde_json::Map::new();
    let mut farthest = json!(null);
    let mut rays = 1;
    for (name, g) in GRAVITIES {
        let sim = field(t, spell, g, 1024, 890);
        let (lift, power) = trial.launch(&sim, &book, 0);
        lands.insert(
            name.into(),
            json!(flight(&sim, i32::from(lift), power, &mut p)),
        );
        rays = 1 + p.extra_paths.len();
        if g == GravityPreset::Normal {
            farthest = LIFTS
                .iter()
                .flat_map(|&lift| POWERS.map(|power| (lift, power)))
                .filter_map(|(lift, power)| Some((flight(&sim, lift, power, &mut p)?, lift, power)))
                .max_by_key(|&(px, lift, power)| (px, -lift, std::cmp::Reverse(power)))
                .map_or(
                    Value::Null,
                    |(px, lift, power)| json!({"px": px, "lift": lift, "power": power}),
                );
        }
    }
    let trials: Vec<Value> = TARGETS
        .iter()
        .map(|&gap| target(t, spell, &trial, gap, None))
        .collect();
    let feet = field(t, spell, GravityPreset::Normal, 640, 300);
    json!({
        "opening_rays": rays, "damage_if_every_ray_lands": every_ray(t, spell),
        "lands_px_at_your_aim": lands, "farthest_px": farthest,
        "own_health_lost_at_your_feet": cast(&feet, -900, 100, 1).0[0],
        "against_a_standing_target": trials,
        "against_a_target_at_arms_length": target(t, spell, &trial, CLOSE, None),
        "against_a_target_behind_a_wall": target(t, spell, &trial, TARGETS[1], Some(WALL))
    })
}

/// Let the entrant's script fire once at an opponent `gap` px away who only passes.
fn target(
    t: &Arc<Tables>,
    spell: &SpellRef,
    script: &agent::LeagueStrategy,
    gap: u16,
    wall: Option<u16>,
) -> Value {
    let books = [only(t, spell), only(t, spell)];
    let mut sim = stage(t, books.clone(), GravityPreset::Normal, 640, gap, wall);
    let info = info(t, books);
    let start = sim.clone();
    let from = [actor(&sim, 0), actor(&sim, 1)];
    let lost = |s: &Sim| [0, 1].map(|i| i32::from(from[i].hp) - i32::from(actor(s, i).hp));
    let mut events = Vec::new();
    let fired = take_turn(&mut sim, &info, script, &mut events);
    let first = lost(&sim);
    // The opponent's turn, yours and theirs again: fields, pools and gas show up here.
    rest(&mut sim, 3, &mut events);
    let later = lost(&sim);
    let mut sources: std::collections::BTreeMap<String, u32> = Default::default();
    let mut by_type: std::collections::BTreeMap<String, u32> = Default::default();
    for ev in &events {
        if let SimEvent::Damage {
            artificer: ArtificerId(1),
            amount,
            kind,
            cause,
            ..
        } = ev
        {
            *sources.entry(super::cause_name(t, cause)).or_default() += u32::from(*amount);
            *by_type.entry(format!("{kind:?}")).or_default() += u32::from(*amount);
        }
    }
    let mut row = json!({"gap_px": gap, "cast": fired, "damage_that_turn": first[1],
        "damage_if_they_stay_3_turns": later[1], "from": sources, "by_type": by_type,
        "own_health_lost": first[0], "pushed_px": actor(&sim, 1).pos.x - from[1].pos.x});
    if fired.is_null() {
        row["no_cast_because"] = json!(why_not(&start));
    }
    row
}

/// The script takes seat 0's turn. Its cast, or null.
fn take_turn(
    sim: &mut Sim,
    info: &agent::MatchInfo,
    script: &agent::LeagueStrategy,
    events: &mut Vec<SimEvent>,
) -> Value {
    let mut pilot = agent::LeaguePilot::new(SeatId(0));
    let mut fired = Value::Null;
    let (turn, from) = (sim.turn().turn, actor(sim, 0).pos.x);
    while sim.turn().turn == turn {
        let input = match sim.needs() {
            sim::Needs::Input(_) => pilot.input(sim, info, script),
            sim::Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        if let Some(sim::Act::Cast { power, .. }) = input.act {
            // Lift is measured from the line between the two, which is level here.
            let lift = (agent::decideg_from_angle(input.aim) + 1800).rem_euclid(3600) - 1800;
            fired = json!({"lift": f64::from(lift) / 10.0, "power": power,
                "walked_px": actor(sim, 0).pos.x - from});
        }
        sim.tick(input, events);
    }
    fired
}

/// A guided script fires its nearest miss when it has nothing better, so it only holds back when no aim
/// ends anywhere or every one it liked was too dear.
fn why_not(sim: &Sim) -> String {
    let (me, foe) = (actor(sim, 0), actor(sim, 1));
    let mut line = ShotPreview::default();
    let mut nearest: Option<i32> = None;
    for aim in (0..3600).step_by(50) {
        for power in POWERS {
            let aim = agent::angle_from_decideg(aim);
            if sim
                .preview_volley(me.id, 0, aim, power, FLIGHT, &mut line)
                .is_err()
            {
                return "it cannot be cast".into();
            }
            let end = match line.impact {
                Some(i) if i.hit == PreviewHit::OutOfBounds => None,
                Some(i) => Some(i.at),
                None if line.instant || line.path.len() < usize::from(FLIGHT) => {
                    line.path.last().copied()
                }
                None => None,
            };
            if let Some(end) = end {
                let off = agent::world::dist(end.x - foe.pos.x, end.y - foe.pos.y);
                nearest = Some(nearest.map_or(off, |n| n.min(off)));
            }
        }
    }
    nearest.map_or("no aim ends anywhere on the map".into(), |px| {
        format!("an aim ends {px} px from them, but played forward it cost you more than your risk allows")
    })
}

/// One recipe on level stone (`--range FILE`, one recipe a line): what a normal `guided-2` script's
/// cast does to an opponent `gap` px away, and what the very same cast does to one who has moved
/// `moved` px either way since. Health lost in the turn of the cast.
pub fn range(t: &Arc<Tables>, text: &str, gaps: &[u16], moved: u16) -> Result<Value, String> {
    let spell = content::starter::recipe(t, 0, text)?;
    let order: Vec<usize> = (1..=sim::SLOTS).collect();
    let script = agent::LeagueStrategy::from_json(&json!({"pilot": "guided-2", "near": 0,
        "close": order, "far": order, "lift": 10, "power": 80}))
    .ok_or("script")?;
    let mut init = MatchInit::duel(1, t);
    init.config.hp = TARGET_HP;
    for seat in &mut init.seats {
        seat.spellbook = only(t, &spell);
    }
    let info = agent::MatchInfo::from_init(&init);
    let rows: Vec<Value> = gaps
        .iter()
        .map(|&gap| {
            let mut pilot = agent::LeaguePilot::new(SeatId(0));
            let mut inputs = Vec::new();
            let turn_at = |gap: u16, give: &mut dyn FnMut(&Sim, usize) -> TickInput| {
                let mut sim = field(t, &spell, GravityPreset::Normal, 640, gap);
                let from = [actor(&sim, 0).hp, actor(&sim, 1).hp];
                let (turn, mut n) = (sim.turn().turn, 0);
                while sim.turn().turn == turn && !matches!(sim.needs(), sim::Needs::Finished(_)) {
                    let input = give(&sim, n);
                    sim.tick(input, &mut Vec::new());
                    n += 1;
                }
                [0, 1].map(|i| i32::from(from[i]) - i32::from(actor(&sim, i).hp))
            };
            let still = turn_at(gap, &mut |sim, _| {
                let input = match sim.needs() {
                    sim::Needs::Input(_) => pilot.input(sim, &info, &script),
                    _ => TickInput::default(),
                };
                inputs.push(input);
                input
            });
            let cast = inputs
                .iter()
                .any(|i| matches!(i.act, Some(sim::Act::Cast { .. })));
            let shifted = [gap - moved, gap + moved].map(|gap| {
                let mut replay = |_: &Sim, n: usize| inputs.get(n).copied().unwrap_or_default();
                turn_at(gap, &mut replay)
            });
            json!({"gap": gap, "cast": cast, "still": still[1], "own": still[0],
                "moved": shifted.map(|d| d[1]), "own_moved": shifted.map(|d| d[0])})
        })
        .collect();
    Ok(json!({"recipe": text, "points": sim::spell_points(t, &spell.0), "rows": rows}))
}

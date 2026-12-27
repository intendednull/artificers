//! Damage measurements for the Simulations workflow. Arguments: SUITE PART PARTS [SEED].
//! Each process prints tab-separated rows. The caller supplies zero-based, disjoint shares.
use agent::{Bot, BotKind, Controller, MatchInfo};
use harness::play::{MatchSpec, SeatKind};
use sim::{
    Act, ArtificerId, DamageCause, DamageKind, Level, MatId, MatchInit, MatchMode, Needs, SeatId,
    Sim, SimEvent, Tables, TickInput, WindPreset,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Clouds one after the other from the same Ball: price, and the recipe with the elements left open. Every
/// element costs the same, so one filled with a single element and one with several differ in nothing else. Fixed, so that two
/// versions of the rules can be compared.
const SETS: &[(u16, &str)] = &[
    (
        42,
        "ball on_impact gas element:1 on_expire gas element:2 size_up on_expire gas element:3 size_up",
    ),
    (
        64,
        "ball on_impact gas element:1 size_up on_expire gas element:2 size_up size_up on_expire gas element:3 size_up size_up on_expire gas element:1 size_up size_up",
    ),
    (
        100,
        "ball split split on_impact gas element:1 size_up size_up on_expire gas element:2 size_up size_up size_up on_expire gas element:3 size_up size_up size_up on_expire gas element:1 size_up size_up size_up on_expire gas element:2 size_up size_up",
    ),
];
/// The elements, and in which order they are mixed.
const FILLS: &[(&str, [&str; 3])] = &[
    ("fire only", ["Fire"; 3]),
    ("lightning only", ["Electricity"; 3]),
    ("acid only", ["Acid"; 3]),
    ("mixed", ["Fire", "Electricity", "Acid"]),
    ("mixed, other order", ["Acid", "Fire", "Electricity"]),
];

fn fill(set: &str, with: &[&str; 3]) -> String {
    (1..=3).fold(set.to_owned(), |s, k| {
        s.replace(&format!("element:{k}"), &format!("element:{}", with[k - 1]))
    })
}

/// Event kinds. Blast and Shock include direct detonations and bolts because
/// their event causes are shared with reactions.
#[derive(Clone, Default, Debug)]
struct Dealt {
    by_type: BTreeMap<&'static str, u32>,
    direct: u32,
    world: BTreeMap<&'static str, u32>,
    tick: u8,
    peak: u32,
}

impl Dealt {
    fn all(&self) -> u32 {
        self.direct + self.by_type.values().sum::<u32>()
    }

    /// Types that matter: at least 8 health.
    fn types(&self) -> usize {
        self.by_type.values().filter(|d| **d >= 8).count()
    }

    fn add(&mut self, amount: u16, kind: DamageKind, cause: DamageCause, ticked: bool) {
        let name = match (kind, cause) {
            // A spell's own hit, a fall and a wall are no ticks of the world.
            (_, DamageCause::Hit | DamageCause::Fall | DamageCause::Slam) => {
                self.direct += u32::from(amount);
                return;
            }
            (DamageKind::Impact, _) => "Impact",
            (DamageKind::Blast, _) => "Blast",
            (DamageKind::Burn, _) => "Burn",
            (DamageKind::Corrode, _) => "Corrode",
            (DamageKind::Shock, _) => "Shock",
            (DamageKind::Choke, _) => "Choke",
        };
        if ticked {
            *self.world.entry(name).or_default() += u32::from(amount);
            self.tick |= 1 << kind as u8;
            self.peak = self.peak.max(self.tick.count_ones());
        }
        *self.by_type.entry(name).or_default() += u32::from(amount);
    }
}
fn world(t: &Arc<Tables>, recipe: &str, gap: u16, turns: bool, seed: u64) -> Option<Sim> {
    let mut init = MatchInit::duel(seed, t);
    if !turns {
        init.config.mode = MatchMode::Live;
    }
    init.config.wind = WindPreset::Calm;
    init.config.hp = 5_000;
    init.config.sudden_death.calamity = None;
    init.level = Level::flat(512, 256);
    init.level.spawns = vec![(100, 199), (100 + gap, 199)];
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone")? as u8);
    for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
        row.fill(if y >= 200 { stone } else { MatId::AIR });
    }
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = content::starter::recipe(t, 0, recipe).ok()?;
    if recipe == "gas element:Electricity" {
        book.spells[1] = content::starter::recipe(t, 1, "line element:Electricity").ok()?;
    }
    sim::validate_spellbook(t, book).ok()?;
    let mut sim = Sim::new(t.clone(), &init).ok()?;
    // On to the caster's own turn.
    while turns && sim.needs() != Needs::Input(SeatId(0)) && sim.tick_count() < 10_000 {
        let input = pass(&sim);
        sim.tick(input, &mut vec![]);
    }
    Some(sim)
}

fn pass(sim: &Sim) -> TickInput {
    TickInput {
        act: matches!(sim.needs(), Needs::Input(_)).then_some(Act::EndTurn),
        ..TickInput::default()
    }
}

/// Damage to the target within one turn, and within three.
fn cast(base: &Sim, degrees: i32, power: u8, turns: bool, long: bool) -> (Dealt, Dealt) {
    let mut sim = base.clone();
    let aim = (degrees.rem_euclid(360) * 65536 / 360) as u16;
    let (mut one, mut three) = (Dealt::default(), Dealt::default());
    let (start, turn) = (sim.tick_count(), sim.turn().turn);
    let mut events = vec![];
    let act = Act::Cast { slot: 0, power };
    for tick in 0.. {
        let first = if turns {
            sim.turn().turn == turn
        } else {
            tick < 300
        };
        let on = if turns {
            sim.turn().turn < turn + if long { 3 } else { 1 } && sim.tick_count() < start + 20_000
        } else {
            tick < if long { 900 } else { 300 }
        };
        if !on || matches!(sim.needs(), Needs::Finished(_)) {
            break;
        }
        events.clear();
        let mut input = if turns {
            pass(&sim)
        } else {
            TickInput::default()
        };
        if tick == 0 {
            input = TickInput {
                aim,
                act: Some(act),
                ..TickInput::default()
            };
        }
        if turns {
            sim.tick(input, &mut events);
        } else {
            sim.tick_multi(&[input, TickInput::default()], &mut events);
        }
        if sim.stats().damage_tick {
            one.tick = 0;
            three.tick = 0;
        }
        for e in &events {
            if let SimEvent::Damage {
                artificer: ArtificerId(1),
                amount,
                kind,
                cause,
                ticked,
                ..
            } = e
            {
                three.add(*amount, *kind, *cause, *ticked);
                if first {
                    one.add(*amount, *kind, *cause, *ticked);
                }
            }
        }
    }
    (one, three)
}

const POWDER: &str = "ball element:Gunpowder on_impact ball explosive";

fn books(t: &Tables) -> Vec<sim::Spellbook> {
    let starters = content::starter::books(t).unwrap();
    (0..10)
        .map(|i| {
            let mut b = starters[i % 5].0.clone();
            if i < 8 {
                // Two versions of each lesson, with different backup slots.
                b.spells[0] = content::starter::recipe(t, 0, POWDER).unwrap();
                for slot in if i < 5 { [1, 2, 3] } else { [4, 5, 6] } {
                    b.slot_mut(slot).unwrap().0.0.clear();
                }
            }
            sim::validate_spellbook(t, &b).unwrap();
            b
        })
        .collect()
}

// Every ordered pair once in a block. Use ordinary Tactical plans and actual
// match events only. Count a mutual knockout or self-knockout as one lost opener.
fn duel(t: &Arc<Tables>, books: &[sim::Spellbook], index: usize) {
    let a = index / 9 % 10;
    let b = (a + 1 + index % 9) % 10;
    let map = content::builtin::LEVELS[(index * 7 + index / 90) % content::builtin::LEVELS.len()].0;
    let bot = SeatKind::Bot(BotKind::Tactical);
    let spec = MatchSpec::duel(map, 43000 + index as u64, bot, bot);
    let (_, mut init, _) = harness::play::start(&spec).unwrap();
    init.seats[0].spellbook = books[a].clone();
    init.seats[1].spellbook = books[b].clone();
    let info = MatchInfo::from_init(&init);
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let seat = sim.turn().active_seat.unwrap();
    let mut ctl = Controller::new(seat);
    let mut events = vec![];
    let mut powder = false;
    let mut ko = false;
    let mut damage = 0u32;
    let opener = [a, b][usize::from(seat.0)];
    while sim.turn().turn == 0 && !matches!(sim.needs(), Needs::Finished(_)) {
        assert!(sim.tick_count() < 5000);
        let input = if let Needs::Input(s) = sim.needs() {
            assert_eq!(s, seat);
            if ctl.wants_plan(&sim) {
                ctl.set_plan(&sim, &Bot::new(BotKind::Tactical, s).plan(&sim, &info));
            }
            ctl.input(&sim, &info)
        } else {
            TickInput::default()
        };
        events.clear();
        sim.tick(input, &mut events);
        ctl.observe(&events);
        for event in &events {
            match event {
                SimEvent::Cast { slot: 0, .. } if opener < 8 => powder = true,
                SimEvent::Knockout { .. } => ko = true,
                SimEvent::Damage { amount, .. } => damage += u32::from(*amount),
                _ => {}
            }
        }
    }
    println!("duel\t{index}\t{map}\t{opener}\t{powder}\t{ko}\t{damage}");
}

fn shot(
    t: &Arc<Tables>,
    recipe: &str,
    label: &str,
    turns: bool,
    seed: u64,
    gap: u16,
    coarse: bool,
) {
    let Some(base) = world(t, recipe, gap, turns, seed) else {
        panic!("invalid: {recipe}")
    };
    let rail = content::starter::recipe(t, 0, recipe).unwrap().0;
    let points = sim::spell_points(t, &rail);
    let (step, powers): (usize, &[u8]) = if coarse {
        (15, &[50, 75, 100])
    } else {
        (5, &[35, 48, 61, 74, 87, 100])
    };
    let mut best = (0, -30, powers[0]);
    for degrees in (-30..=85).step_by(step) {
        for &power in powers {
            let (one, _) = cast(&base, degrees, power, turns, false);
            if one.all() > best.0 {
                best = (one.all(), degrees, power);
            }
        }
    }
    let (one, three) = cast(&base, best.1, best.2, turns, true);
    let mode = if turns { "turns" } else { "live" };
    let world = ["Blast", "Burn", "Corrode", "Shock", "Choke"]
        .map(|k| one.world.get(k).copied().unwrap_or(0));
    let peak = one.peak;
    let kinds = ["Blast", "Burn", "Corrode", "Shock", "Choke"]
        .map(|k| one.by_type.get(k).copied().unwrap_or(0));
    println!(
        "shot\t{label}\t{seed}\t{mode}\t{gap}\t{points}\t{}\t{}\t{}\t{}\t{:?}\t{}\t{}\t{recipe}\t{world:?}\t{peak}",
        one.all(),
        three.all(),
        one.types(),
        one.direct,
        kinds,
        best.1,
        best.2
    );
}

// Simultaneous clouds from the same point. Two of each element at 64,
// three at 100. Extra levels alternate between clouds.
fn overlap(points: u16) -> String {
    let count = match points {
        42 => 3,
        64 => 4,
        100 => 6,
        _ => unreachable!(),
    };
    let levels = (points - 4 - count * 10) / 2;
    let mut s = String::from("ball on_impact");
    for i in 0..count {
        s.push_str(&format!(" gas element:{}", 1 + i % 2));
        for _ in (i..levels).step_by(usize::from(count)) {
            s.push_str(" size_up");
        }
    }
    s
}

const PAIRS: &[(&str, [&str; 3])] = &[
    ("fire", ["Fire"; 3]),
    ("acid", ["Acid"; 3]),
    ("shock", ["Electricity"; 3]),
    ("choke", ["Slime"; 3]),
    ("fire-acid", ["Fire", "Acid", "Fire"]),
    ("fire-shock", ["Fire", "Electricity", "Fire"]),
    ("acid-shock", ["Acid", "Electricity", "Acid"]),
];

/// All emitter-first pairs and triples of workshop cards including every
/// material binding. Idle cards reduce to a shorter recipe. Also include
/// single emitters so that even these equivalent casts get measured.
fn search(t: &Arc<Tables>, part: usize, parts: usize, seed: u64) {
    let mut runes = vec![];
    let mut heads = vec![];
    for m in t.modules.iter().filter(|m| sim::workshop_rune(m)) {
        let start = runes.len();
        if m.materials.is_empty() {
            runes.push(m.id.clone());
        }
        for mat in &m.materials {
            runes.push(format!("{}:{}", m.id, t.mat(*mat).unwrap().name));
        }
        if matches!(m.id.as_str(), "ball" | "line" | "gas" | "liquid" | "brush") {
            heads.extend_from_slice(&runes[start..]);
        }
    }
    let mut i = 0;
    let mut probe = |recipe: &str| {
        i += 1;
        if (i - 1) % parts != part {
            return;
        }
        let rail = content::starter::recipe(t, 0, recipe).unwrap().0;
        if !sim::rune_activity(t, &rail)[..rail.len()]
            .iter()
            .all(|a| *a)
        {
            return;
        }
        let points = sim::spell_points(t, &rail);
        if points > 30 {
            return;
        }
        let base = world(t, recipe, 100, false, seed).unwrap();
        let mut types = 0;
        let mut any = 0;
        let mut peak = 0;
        let mut world_types = 0;
        let mut damage = 0;
        for (angle, power) in [(0, 100), (15, 75)] {
            let (one, _) = cast(&base, angle, power, false, false);
            types = types.max(one.types());
            peak = peak.max(one.peak);
            world_types = world_types.max(one.world.values().filter(|a| **a >= 8).count());
            any = any.max(one.by_type.len());
            damage = damage.max(one.all());
        }
        println!("short\t{points}\t{types}\t{any}\t{damage}\t{recipe}\t{peak}\t{world_types}");
    };
    for head in &heads {
        probe(head);
        for a in &runes {
            let pair = format!("{head} {a}");
            probe(&pair);
            for b in &runes {
                probe(&format!("{pair} {b}"));
            }
        }
    }
}

// The same payload can lay down a pool and a mist together. Unlike two
// heavy mists, the two substances need not compete for one vapor channel.
fn layers(points: u16, dual: bool, a: &str, b: &str) -> String {
    let count = match points {
        42 => 1,
        64 => 2,
        100 => 3,
        _ => unreachable!(),
    };
    let cost = if dual { 16 } else { 18 };
    let levels = (points - 4 - count * cost) / 2;
    let mut s = String::from("ball on_impact");
    for i in 0..count * 2 {
        if i % 2 == 0 {
            s.push_str(&format!(" liquid:{a}"));
        } else if dual {
            s.push_str(&format!(" liquid:{b}"));
        } else {
            s.push_str(&format!(" gas element:{b}"));
        }
        for _ in (i..levels).step_by(usize::from(count * 2)) {
            s.push_str(" size_up");
        }
    }
    s
}
const LAYERS: &[(&str, &str)] = &[
    ("Lava", "Lava"),
    ("Acid", "Acid"),
    ("Lava", "Acid"),
    ("Acid", "Lava"),
];

// Pair the two seat assignments on the same map, wind and spawn order.
// Only one slot, with identical prices, cooldown and Swift on both sides.
fn match_pair(t: &Arc<Tables>, map: &str, seed: u64, points: u16, turns: bool) {
    let bot = SeatKind::Bot(BotKind::Tactical);
    let mut spec = MatchSpec::duel(map, seed, bot, bot);
    if !turns {
        spec.config.mode = MatchMode::Live;
    }
    let (_, mut init, _) = harness::play::start(&spec).unwrap();
    for mixed in 0..2 {
        for (i, seat) in init.seats.iter_mut().enumerate() {
            let a = if i == mixed { "Acid" } else { "Lava" };
            let recipe = layers(points, true, a, "Lava");
            let book = &mut seat.spellbook;
            for s in book.spells.iter_mut().chain(&mut book.ultimates) {
                s.0.clear();
            }
            book.spells[0] = content::starter::recipe(t, 0, &recipe).unwrap();
            assert_eq!(sim::book_points(t, book), points);
            sim::validate_spellbook(t, book).unwrap();
        }
        let info = MatchInfo::from_init(&init);
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let seats = [SeatId(0), SeatId(1)];
        let mut live = seats.map(|s| agent::LiveBot::new(BotKind::Tactical, s));
        let mut controllers = seats.map(Controller::new);
        let mut events = vec![];
        let mut taken = [[0u32; 6]; 2];
        let mut casts = [0u32; 2];
        let result = loop {
            if let Needs::Finished(outcome) = sim.needs() {
                break match outcome {
                    sim::Outcome::Win(team) if team == init.seats[mixed].team => "mixed",
                    sim::Outcome::Win(_) => "single",
                    sim::Outcome::Draw => "draw",
                };
            }
            if sim.tick_count() >= spec.max_ticks {
                break "timeout";
            }
            events.clear();
            if turns {
                if let Needs::Input(s) = sim.needs() {
                    let ctl = &mut controllers[usize::from(s.0)];
                    if ctl.wants_plan(&sim) {
                        ctl.set_plan(&sim, &Bot::new(BotKind::Tactical, s).plan(&sim, &info));
                    }
                    let input = ctl.input(&sim, &info);
                    sim.tick(input, &mut events);
                    ctl.observe(&events);
                } else {
                    sim.tick(TickInput::default(), &mut events);
                }
            } else {
                let inputs = live.each_mut().map(|b| b.input(&sim, &info));
                sim.tick_multi(&inputs, &mut events);
            }
            for e in &events {
                match *e {
                    SimEvent::Damage {
                        artificer,
                        kind,
                        amount,
                        ..
                    } => taken[usize::from(artificer.0)][kind as usize] += u32::from(amount),
                    SimEvent::Cast { artificer, .. } => casts[usize::from(artificer.0)] += 1,
                    _ => {}
                }
            }
        };
        let mode = if turns { "turns" } else { "live" };
        println!(
            "match\t{seed}\t{map}\t{mode}\t{points}\t{mixed}\t{result}\t{}\t{}\t{}\t{:?}\t{:?}",
            sim.tick_count(),
            casts[mixed],
            casts[1 - mixed],
            taken[mixed],
            taken[1 - mixed]
        );
    }
}

fn matches(t: &Arc<Tables>, part: usize, parts: usize, seed: u64) {
    let mut index = 0;
    for (i, (map, _)) in content::builtin::LEVELS.iter().enumerate() {
        for &(points, _) in SETS {
            for turns in [false, true] {
                if index % parts == part {
                    match_pair(t, map, seed + i as u64, points, turns);
                }
                index += 1;
            }
        }
    }
}

// At the same aim as the stand-alone five-point cloud, wait just
// over a second and fire a separate Line through it. Include misses
// of the direct bolt, which can still discharge a conducting fog.
fn discharge(t: &Arc<Tables>, seed: u64, line: Option<i32>) -> [u32; 4] {
    let mut sim = world(t, "gas element:Electricity", 100, false, seed).unwrap();
    let mut out = vec![];
    let mut shock = 0;
    let mut direct = 0;
    let mut bucket = 0;
    let mut peak = 0;
    let mut arc = 0;
    let mut fired = false;
    for tick in 0..300 {
        let mut input = TickInput::default();
        if tick == 0 {
            input.aim = (345 * 65536u32 / 360) as u16;
            input.act = Some(Act::Cast { slot: 0, power: 50 });
        } else if tick == 65
            && let Some(deg) = line
        {
            input.aim = (deg.rem_euclid(360) * 65536 / 360) as u16;
            input.act = Some(Act::Cast {
                slot: 1,
                power: 100,
            });
        }
        out.clear();
        sim.tick_multi(&[input, TickInput::default()], &mut out);
        if sim.stats().damage_tick {
            bucket = 0;
        }
        for event in &out {
            match *event {
                SimEvent::Cast { slot: 1, .. } => fired = true,
                SimEvent::Damage {
                    artificer: ArtificerId(1),
                    kind: DamageKind::Shock,
                    amount,
                    ticked,
                    cause,
                    ..
                } => {
                    let hit = u32::from(amount);
                    if ticked {
                        if tick == 65 && cause == DamageCause::Arc {
                            arc += hit;
                        }
                        shock += hit;
                        bucket += hit;
                        peak = peak.max(bucket);
                    } else {
                        direct += hit;
                    }
                }
                _ => {}
            }
        }
    }
    assert_eq!(fired, line.is_some());
    [shock, peak, arc, direct]
}

// Short combinations first. Repeat the payload when the budget allows,
// then spread the remaining Size levels across the copies.
const MIXES: &[(&str, &str, &str)] = &[
    ("storm", "ball", "liquid:Acid gas element:Electricity"),
    ("fog", "ball", "liquid:Acid gas element:Slime"),
    ("scald", "ball", "liquid:Lava gas element:Acid"),
    ("charged", "ball", "liquid:Lava gas element:Electricity"),
    ("fumes", "ball", "liquid:Lava gas element:Slime"),
    ("steam", "ball", "liquid:Acid gas element:Water"),
    (
        "thunder",
        "ball element:Gunpowder",
        "ball explosive gas element:Electricity",
    ),
    (
        "fire",
        "ball element:Gunpowder",
        "ball explosive gas element:Fire",
    ),
    (
        "slag",
        "ball element:Gunpowder",
        "ball explosive liquid:Lava",
    ),
    (
        "etch",
        "ball element:Gunpowder",
        "ball explosive liquid:Acid",
    ),
    (
        "smoke",
        "ball element:Gunpowder",
        "ball explosive gas element:Slime",
    ),
    ("arc", "ball", "liquid:Acid line element:Electricity"),
    ("flare", "ball", "liquid:Lava line element:Electricity"),
    (
        "flash",
        "ball",
        "liquid:Acid gas element:Slime line element:Electricity",
    ),
    (
        "spark",
        "ball element:Gunpowder",
        "gas element:Electricity line element:Electricity",
    ),
    ("pool", "ball", "liquid:Acid liquid:Lava"),
    (
        "boil",
        "ball",
        "liquid:Lava liquid:Acid gas element:Electricity",
    ),
    (
        "vent",
        "ball create_terrain:Gunpowder",
        "ball volcano gas element:Acid",
    ),
];

fn mix(t: &Tables, points: u16, head: &str, payload: &str) -> String {
    let price = |text: &str| sim::spell_points(t, &content::starter::recipe(t, 0, text).unwrap().0);
    let make = |n: usize| format!("{head} on_impact{}", format!(" {payload}").repeat(n));
    let n = (1..=3).rev().find(|&n| price(&make(n)) <= points).unwrap();
    let left = points - price(&make(n));
    let range = if left % 2 == 1 { " range_up" } else { "" };
    let mut recipe = format!("{head}{range} on_impact");
    for i in 0..n {
        recipe.push(' ');
        recipe.push_str(payload);
        for _ in (i..usize::from(left / 2)).step_by(n) {
            recipe.push_str(" size_up");
        }
    }
    assert_eq!(price(&recipe), points, "{recipe}");
    recipe
}

fn main() {
    let (t, _) = harness::play::content().unwrap();
    let args: Vec<_> = std::env::args().collect();
    let part: usize = args[2].parse().unwrap();
    let parts: usize = args[3].parse().unwrap();
    let seed: u64 = args.get(4).map_or(11, |a| a.parse().unwrap());
    let suite = args[1].as_str();
    if matches!(suite, "verify" | "rates" | "shock") {
        for i in (part..8).step_by(parts) {
            let trial = seed + i as u64;
            for line in [None, Some(-15), Some(0), Some(15)] {
                let amounts = discharge(&t, trial, line);
                println!("shock\t{trial}\t{line:?}\t{amounts:?}");
            }
        }
        if suite == "shock" {
            return;
        }
    }
    let suite = if suite == "verify" {
        search(&t, part, parts, seed);
        "final"
    } else {
        suite
    };
    if suite == "mixes" {
        let mut i = 0;
        for &(points, _) in SETS {
            for &(label, head, payload) in MIXES {
                let recipe = mix(&t, points, head, payload);
                for turns in [false, true] {
                    if i % parts == part {
                        shot(&t, &recipe, label, turns, seed, 100, false);
                    }
                    i += 1;
                }
            }
        }
        return;
    }
    if suite == "matches" {
        return matches(&t, part, parts, seed);
    }
    assert!(part < parts);
    assert!(matches!(
        suite,
        "panel"
            | "duels"
            | "final"
            | "search"
            | "layers"
            | "pairs"
            | "holdout"
            | "rates"
            | "blast"
            | "stack"
    ));
    if suite == "search" {
        return search(&t, part, parts, seed);
    }
    if matches!(suite, "panel" | "duels" | "final" | "rates" | "blast") {
        let books = books(&t);
        for i in (part..270).step_by(parts) {
            duel(&t, &books, i);
        }
    }
    if suite == "duels" {
        return;
    }
    let mut index = 0;
    // Held-out batches sample the same small aim grid for each recipe and seed.
    if suite == "holdout" {
        for trial in seed..seed + 8 {
            for &(points, _) in SETS {
                for dual in [true, false] {
                    let family = if dual { "pool" } else { "mist" };
                    for &(a, b) in LAYERS {
                        let recipe = layers(points, dual, a, b);
                        let label = format!("{family}-{a}-{b}");
                        for turns in [false, true] {
                            for gap in [100, 220] {
                                if index % parts == part {
                                    shot(&t, &recipe, &label, turns, trial, gap, true);
                                }
                                index += 1;
                            }
                        }
                    }
                }
            }
        }
        return;
    }
    let mut run = |recipe: &str, label: &str, coarse: bool| {
        for turns in [false, true] {
            for gap in [100, 220] {
                if coarse && gap == 220 {
                    continue;
                }
                if index % parts == part {
                    shot(&t, recipe, label, turns, seed, gap, coarse);
                }
                index += 1;
            }
        }
    };
    if suite == "stack" {
        for &(points, _) in SETS {
            let n = match points {
                42 => 1,
                64 => 2,
                _ => 3,
            };
            let levels = (points - 4 - n * 26) / 2;
            for (a, b, c) in [
                ("Lava", "Lava", "Lava"),
                ("Acid", "Acid", "Acid"),
                ("Acid", "Lava", "Electricity"),
                ("Lava", "Acid", "Electricity"),
                ("Acid", "Lava", "Slime"),
                ("Acid", "Lava", "Acid"),
            ] {
                let mut recipe = String::from("ball on_impact");
                for i in 0..n {
                    for (j, delivery) in [
                        format!("liquid:{a}"),
                        format!("liquid:{b}"),
                        format!("gas element:{c}"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        recipe.push(' ');
                        recipe.push_str(delivery);
                        for _ in (usize::from(i) * 3 + j..usize::from(levels))
                            .step_by(usize::from(n) * 3)
                        {
                            recipe.push_str(" size_up");
                        }
                    }
                }
                let rail = content::starter::recipe(&t, 0, &recipe).unwrap().0;
                assert_eq!(sim::spell_points(&t, &rail), points);
                run(&recipe, &format!("stack-{a}-{b}-{c}"), false);
            }
        }
        return;
    }
    if suite == "blast" {
        for recipe in [
            POWDER,
            "ball create_terrain:Gunpowder volcano",
            "ball create_terrain:Slime element:ArcaneFlux",
            "brush:Gunpowder trail",
        ] {
            run(recipe, "simple", true);
        }
        for &(points, set) in SETS {
            // One large ignition and one cloud chain. Compare each with
            // the same investments in other substances.
            for element in ["Gunpowder", "Lava", "Acid", "Electricity"] {
                let mut recipe = format!("ball element:{element} on_impact ball explosive");
                let rail = content::starter::recipe(&t, 0, &recipe).unwrap().0;
                let mut left = points - sim::spell_points(&t, &rail);
                if left % 2 == 1 {
                    recipe.push_str(" range_up");
                    left -= 1;
                }
                recipe.push_str(&" size_up".repeat(usize::from(left / 2)));
                assert_eq!(
                    sim::spell_points(&t, &content::starter::recipe(&t, 0, &recipe).unwrap().0),
                    points
                );
                run(&recipe, &format!("ignition-{element}"), false);
                run(
                    &fill(set, &[element; 3]),
                    &format!("serial-{element}"),
                    false,
                );
            }
        }
        return;
    }
    for recipe in [
        "ball element:Lava on_impact gas element:Acid",
        "ball element:Acid on_impact gas element:Electricity",
        "ball element:Gunpowder on_impact gas element:Electricity",
        "ball element:Gunpowder on_impact ball explosive gas element:Electricity",
        "ball element:Fire explosive",
        "ball element:Acid explosive",
        "ball element:Acid when_near gas element:Electricity",
        "ball on_impact liquid:Lava gas element:Acid",
        "ball on_impact liquid:Acid gas element:Electricity",
        "ball on_impact liquid:Lava liquid:Acid",
        "ball on_impact liquid:Acid liquid:Acid",
        "ball on_impact liquid:Lava liquid:Lava",
    ] {
        run(recipe, "simple", true);
    }
    if matches!(suite, "layers" | "final" | "rates") {
        for &(points, _) in SETS {
            for dual in [true, false] {
                for &(a, b) in LAYERS {
                    let recipe = layers(points, dual, a, b);
                    let rail = content::starter::recipe(&t, 0, &recipe).unwrap().0;
                    assert_eq!(sim::spell_points(&t, &rail), points, "{recipe}");
                    let family = if dual { "pool" } else { "mist" };
                    run(&recipe, &format!("{family}-{a}-{b}"), false);
                }
            }
        }
        if suite == "layers" {
            return;
        }
    }
    if suite == "pairs" {
        for &(points, _) in SETS {
            let set = overlap(points);
            for (name, with) in PAIRS {
                let recipe = fill(&set, with);
                assert_eq!(
                    sim::spell_points(&t, &content::starter::recipe(&t, 0, &recipe).unwrap().0),
                    points
                );
                run(&recipe, name, false);
            }
        }
        return;
    }
    for recipe in [POWDER, "ball create_terrain:Gunpowder volcano"] {
        run(recipe, "powder", true);
    }
    for e in [
        "Electricity",
        "Acid",
        "Fire",
        "Lava",
        "Slime",
        "HexOoze",
        "Water",
        "Oil",
        "ArcaneFlux",
        "Snow",
        "Gunpowder",
        "Ice",
        "Brimstone",
    ] {
        for prefix in [
            "gas element",
            "ball on_impact gas element",
            "ball on_impact liquid",
            "ball element",
        ] {
            let recipe = format!("{prefix}:{e}");
            if content::starter::recipe(&t, 0, &recipe).is_ok() {
                run(&recipe, "alone", true);
            }
        }
    }
    if suite == "rates" {
        return;
    }
    for (_, set) in SETS {
        for (name, with) in FILLS {
            let recipe = fill(set, with);
            run(&recipe, &format!("serial {name}"), false);
            run(
                &recipe.replace("on_expire", "when_near"),
                &format!("near {name}"),
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_openers_and_equal_cost_controls_are_playable() {
        let (t, _) = harness::play::content().unwrap();
        let books = books(&t);
        let powder = content::starter::recipe(&t, 0, POWDER).unwrap();
        assert_eq!(books.len(), 10);
        assert_eq!(books.iter().filter(|b| b.spells[0] == powder).count(), 8);
        for &(points, serial) in SETS {
            let check = |s: String| {
                let rail = content::starter::recipe(&t, 0, &s).unwrap().0;
                assert_eq!(sim::spell_points(&t, &rail), points, "{s}");
                assert!(
                    sim::rune_activity(&t, &rail)[..rail.len()]
                        .iter()
                        .all(|on| *on),
                    "{s}"
                );
            };
            for &(_, head, payload) in MIXES {
                check(mix(&t, points, head, payload));
            }
            for (_, with) in FILLS {
                check(fill(serial, with));
                check(fill(&serial.replace("on_expire", "when_near"), with));
            }
            for (_, with) in PAIRS {
                check(fill(&overlap(points), with));
            }
            for &(a, b) in LAYERS {
                for dual in [false, true] {
                    check(layers(points, dual, a, b));
                }
            }
        }
    }

    #[test]
    fn direct_shock_does_not_count_as_a_world_type() {
        let mut d = Dealt::default();
        d.add(20, DamageKind::Shock, DamageCause::Arc, false);
        d.add(4, DamageKind::Shock, DamageCause::Arc, true);
        d.add(6, DamageKind::Shock, DamageCause::Arc, true);
        assert_eq!((d.all(), d.world["Shock"], d.peak), (30, 10, 1));
        d.add(8, DamageKind::Blast, DamageCause::Blast, true);
        assert_eq!((d.types(), d.peak), (2, 2));
    }

    #[test]
    fn two_liquids_reward_mixing_on_both_clocks() {
        let (t, _) = harness::play::content().unwrap();
        for turns in [false, true] {
            for &(points, _) in SETS {
                let best = |a, b| {
                    let recipe = layers(points, true, a, b);
                    let base = world(&t, &recipe, 100, turns, 11).unwrap();
                    [(5, 100), (10, 87), (10, 100), (15, 74), (70, 61)]
                        .into_iter()
                        .map(|(angle, power)| cast(&base, angle, power, turns, false).0)
                        .max_by_key(Dealt::all)
                        .unwrap()
                };
                let single = best("Lava", "Lava").all().max(best("Acid", "Acid").all());
                let mix = best("Acid", "Lava");
                assert!(
                    mix.peak >= 2 && mix.all() * 4 >= single * 5,
                    "turns={turns}, {points} points: {mix:?} against {single}"
                );
            }
        }
    }

    #[test]
    fn even_wet_discharges_leave_time_to_escape() {
        let ticks = u32::from(sim::WORLD_TICKS_PER_TURN) / sim::DAMAGE_TICK;
        assert!(ticks * 2 * u32::from(sim::FOG_LIGHTNING.max(sim::CHARGED_MIST)) <= 100);
        let (t, _) = harness::play::content().unwrap();
        let alone = discharge(&t, 11, None);
        assert!(alone[0] > 0 && alone[1] <= 4, "{alone:?}");
        let mut strongest = 0;
        for angle in [-15, 0, 15] {
            let follow = discharge(&t, 11, Some(angle));
            assert!(follow[1] <= 10, "{follow:?}");
            if follow[2] > 0 {
                strongest = strongest.max(follow[1]);
            }
        }
        assert_eq!(strongest, 10);
        for turns in [false, true] {
            let base = world(&t, "gas element:Electricity", 100, turns, 11).unwrap();
            let mut worst = 0;
            for aim in (-30..=85).step_by(15) {
                let (one, _) = cast(&base, aim, 100, turns, false);
                worst = worst.max(one.all());
            }
            assert!((1..=100).contains(&worst), "turns={turns} lost {worst}");
        }
    }
}

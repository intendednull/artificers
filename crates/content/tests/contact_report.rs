//! `TickStats::contacts`: each reaction with a sound class reports its verbs, materials and
//! position.
use std::sync::Arc;

use sim::tables::{ReactionVerb, ReactionVerbs};
use sim::{
    ContactStat, Level, MatId, MatchInit, MatchMode, Sim, Tables, TickInput, TickStats, WindPreset,
};

const WIDTH: u16 = 256;
const FLOOR: u16 = 116;
const LEFT: u16 = 96;
const SPAN: u16 = 64;

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).unwrap();
    Arc::new(content::compile(&set).unwrap())
}

fn material(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).expect(name) as u8)
}

/// A layer of `above` on a layer of `below`, on bedrock.
fn layers(t: &Arc<Tables>, above: &str, below: &str) -> Sim {
    let mut init = MatchInit::duel(51, t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.seats.truncate(1);
    let mut level = Level::flat(WIDTH, 144);
    level.spawns = vec![(24, FLOOR - 1)];
    level.cells[usize::from(FLOOR * WIDTH)..].fill(material(t, "Bedrock"));
    for (y, name) in [(FLOOR - 2, above), (FLOOR - 1, below)] {
        let start = usize::from(y * WIDTH + LEFT);
        level.cells[start..start + usize::from(SPAN)].fill(material(t, name));
    }
    init.level = level;
    Sim::new(t.clone(), &init).unwrap()
}

/// The contact entries of the first `ticks` ticks.
fn run(sim: &mut Sim, ticks: u32) -> Vec<ContactStat> {
    let mut all = Vec::new();
    for _ in 0..ticks {
        sim.tick(TickInput::default(), &mut Vec::new());
        all.extend_from_slice(sim.stats().contacts());
    }
    all
}

#[test]
fn water_on_lava_reports_verbs_materials_and_position() {
    let t = tables();
    let mut sim = layers(&t, "Water", "Lava");
    let contacts = run(&mut sim, 6);
    let (water, lava) = (material(&t, "Water"), material(&t, "Lava"));
    let pair: Vec<_> = contacts
        .iter()
        .filter(|c| (c.a, c.b) == (water, lava) || (c.a, c.b) == (lava, water))
        .collect();
    assert!(!pair.is_empty(), "no contact between water and lava");
    for c in pair {
        assert!(c.verbs.contains(ReactionVerb::Heat) && c.verbs.contains(ReactionVerb::Chill));
        assert_eq!(t.sfx_classes[usize::from(c.class)], "quench");
        let (x, y) = (c.x_sum / u64::from(c.count), c.y_sum / u64::from(c.count));
        assert!(
            (u64::from(LEFT) - 8..u64::from(LEFT + SPAN) + 8).contains(&x),
            "x {x}"
        );
        assert!(
            (u64::from(FLOOR) - 8..u64::from(FLOOR)).contains(&y),
            "y {y}"
        );
    }
}

#[test]
fn burning_wood_reports_the_fire_stand_in() {
    let t = tables();
    let mut sim = layers(&t, "Wood", "Lava");
    let (fire, wood) = (material(&t, "Fire"), material(&t, "Wood"));
    let fire_cells = |sim: &Sim| sim.cells().iter().filter(|c| c.mat == fire).count();
    let mut found = false;
    for _ in 0..10 {
        let before = fire_cells(&sim);
        let reported: u32 = run(&mut sim, 1)
            .iter()
            .filter(|c| (c.a, c.b) == (fire, wood))
            .map(|c| c.count)
            .sum();
        // More contacts than `Fire` cells: some of them come from wood that burns.
        found |= reported as usize > before + fire_cells(&sim);
    }
    assert!(found, "a burning wood cell must report `Fire`");
}

#[test]
fn contact_counts_agree_with_the_class_counters() {
    let t = tables();
    let mut sim = layers(&t, "Water", "Lava");
    for _ in 0..30 {
        sim.tick(TickInput::default(), &mut Vec::new());
        let s = sim.stats();
        assert_eq!(s.contacts_dropped, 0);
        for (class, stat) in s.classes.iter().enumerate() {
            let sum: u32 = s
                .contacts()
                .iter()
                .filter(|c| usize::from(c.class) == class)
                .map(|c| c.count)
                .sum();
            assert_eq!(sum, stat.count, "class {}", t.sfx_classes[class.min(11)]);
        }
    }
}

#[test]
fn a_full_list_counts_the_dropped_contacts() {
    let mut s = TickStats::default();
    let verbs = ReactionVerbs::from(ReactionVerb::Douse);
    for i in 0..30u8 {
        s.record_contact(2, verbs, (MatId(i), MatId(0)), (10, 20));
    }
    assert_eq!(s.contacts().len(), TickStats::CONTACTS);
    assert_eq!(s.contacts_dropped, 6);
    // An entry in the list still accepts contacts.
    s.record_contact(2, verbs, (MatId(0), MatId(0)), (30, 40));
    let first = s.contacts()[0];
    assert_eq!((first.count, first.x_sum, first.y_sum), (2, 40, 60));
    assert_eq!(s.contacts_dropped, 6);
}

/// A pool between two walls. Each entry has the rows and the material.
fn pool(t: &Arc<Tables>, floor: &str, rows: &[(std::ops::Range<u16>, &str)]) -> Sim {
    let mut init = MatchInit::duel(51, t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.seats.truncate(1);
    let mut level = Level::flat(WIDTH, 144);
    level.spawns = vec![(24, FLOOR - 1)];
    level.cells[usize::from(FLOOR * WIDTH)..].fill(material(t, floor));
    for y in 40..FLOOR {
        let start = usize::from(y * WIDTH + LEFT);
        level.cells[start - 2..start + usize::from(SPAN) + 2].fill(material(t, "Bedrock"));
        let row = rows.iter().find(|r| r.0.contains(&y));
        let fill = material(t, row.map_or("Air", |r| r.1));
        level.cells[start..start + usize::from(SPAN)].fill(fill);
    }
    init.level = level;
    Sim::new(t.clone(), &init).unwrap()
}

#[test]
fn water_does_not_douse_burning_oil_and_reports_no_contact() {
    let t = tables();
    let mut sim = pool(&t, "Bedrock", &[(110..FLOOR, "Water"), (108..110, "Oil")]);
    let [oil, fire, ember, water] = ["Oil", "Fire", "Ember", "Water"].map(|n| material(&t, n));
    // A flame that touches water is doused, and that is a contact of its own.
    let flames = |sim: &Sim| {
        let (cells, w) = (sim.cells(), usize::from(WIDTH));
        let wet = |i: usize| cells.get(i).is_some_and(|c| c.mat == water);
        cells.iter().enumerate().any(|(i, c)| {
            (c.mat == fire || c.mat == ember)
                && [i + 1, i.wrapping_sub(1), i + w, i.wrapping_sub(w)]
                    .into_iter()
                    .any(wet)
        })
    };
    let mut checked = 0;
    for n in 0..900 {
        let paint = sim::SandboxOp::Paint {
            x: LEFT + 30,
            y: 107,
            mat: ember,
            radius: 2,
        };
        let input = TickInput {
            act: (n == 0).then_some(sim::Act::Sandbox(paint)),
            ..Default::default()
        };
        let before = flames(&sim);
        sim.tick(input, &mut Vec::new());
        let burns = |c: &sim::Cell| c.mat == oil && c.flags.contains(sim::CellFlags::BURNING);
        if n > 0 && !before && !flames(&sim) && sim.cells().iter().any(burns) {
            checked += 1;
            let contacts = sim.stats().contacts();
            assert!(!contacts.iter().any(|c| c.a == water || c.b == water));
        }
    }
    assert!(
        checked > 0,
        "no tick with burning oil and no flame on the water"
    );
}

/// Water that spread sideways pushed burning oil aside before its turn, tick after tick, so the oil
/// never burned out (noted in PR #40).
#[test]
fn oil_burns_out_between_moving_water_as_it_does_on_stone() {
    let t = tables();
    let [oil, fire, water] = ["Oil", "Fire", "Water"].map(|n| material(&t, n));
    // Ticks that a lit cell burns on average, with `wet` of ten cells of the surface row water.
    let burn = |wet: u16, below: &str| {
        let (mut lit, mut ticks) = (0, 0);
        for seed in 0..6u16 {
            let mut s = pool(&t, "Bedrock", &[(110..FLOOR, below)]);
            for x in 0..SPAN {
                let mat = if (x * 7 + seed) % 10 < wet {
                    water
                } else {
                    oil
                };
                s.paint_cell(LEFT + x, 109, mat);
                if x % 4 == 0 {
                    s.paint_cell(LEFT + x, 108, fire);
                }
            }
            let mut most = 0;
            for tick in 0.. {
                s.tick(TickInput::default(), &mut Vec::new());
                let burning =
                    |c: &&sim::Cell| c.mat == oil && c.flags.contains(sim::CellFlags::BURNING);
                let n = s.cells().iter().filter(burning).count();
                (most, ticks) = (most.max(n), ticks + n);
                if tick > 60 && n == 0 {
                    break;
                }
                assert!(
                    tick < 900,
                    "{wet} tenths of water, seed {seed}: it still burns"
                );
            }
            lit += most;
        }
        ticks / lit.max(1)
    };
    let stone = burn(0, "Bedrock");
    for wet in [0, 1, 3, 5] {
        let n = burn(wet, "Water");
        assert!(
            n.abs_diff(stone) <= stone / 5,
            "{wet}: {n} ticks, {stone} on stone"
        );
    }
}

/// The cells that land in `ticks` ticks.
fn landed(sim: &mut Sim, ticks: u32) -> u32 {
    let mut n = 0;
    for _ in 0..ticks {
        sim.tick(TickInput::default(), &mut Vec::new());
        n += sim.stats().liquids().iter().map(|l| l.landed).sum::<u32>();
    }
    n
}

#[test]
fn a_liquid_lands_after_its_fall_and_not_during_it() {
    let t = tables();
    let mut sim = pool(&t, "Bedrock", &[(50..60, "Water")]);
    assert_eq!(landed(&mut sim, 50), 0);
    let falling: u32 = sim.stats().liquids().iter().map(|l| l.falling).sum();
    assert!(falling >= u32::from(SPAN) * 5, "{falling} cells fall");
    let cells = u32::from(SPAN) * 10;
    assert!(landed(&mut sim, 120) >= cells / 2);
    assert_eq!(landed(&mut sim, 60), 0);
}

#[test]
fn a_column_that_drains_into_a_pool_lands_one_time() {
    let t = tables();
    // The start of Practice: a thin column of water stands on a pool.
    let mut init = MatchInit::duel(51, &t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.seats.truncate(1);
    let mut level = Level::flat(WIDTH, 144);
    level.spawns = vec![(24, FLOOR - 1)];
    level.cells[usize::from(FLOOR * WIDTH)..].fill(material(&t, "Bedrock"));
    for y in 20..FLOOR {
        let start = usize::from(y * WIDTH + LEFT);
        level.cells[start - 2..start + usize::from(SPAN) + 2].fill(material(&t, "Bedrock"));
        let row = &mut level.cells[start..start + usize::from(SPAN)];
        if y < 100 {
            row.fill(material(&t, "Air"));
            row[30..35].fill(material(&t, "Water"));
        } else {
            row.fill(material(&t, "Water"));
        }
    }
    init.level = level;
    let mut sim = Sim::new(t, &init).unwrap();
    let n = landed(&mut sim, 240);
    let cells = 5 * 80;
    assert!(
        (cells / 2..cells * 2).contains(&n),
        "{n} landings for {cells} cells"
    );
}

#[test]
fn a_surface_that_sinks_has_few_landings() {
    let t = tables();
    // Acid removes the floor. All the liquid above it moves down one cell at a time.
    let mut sim = pool(&t, "Stone", &[(106..FLOOR, "Acid"), (96..106, "Water")]);
    let n = landed(&mut sim, 240);
    let cells = u32::from(SPAN) * 20;
    assert!(n < 2 * cells, "{n} landings for {cells} cells");
}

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

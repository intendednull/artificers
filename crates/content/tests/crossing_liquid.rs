//! SIM 41 (#6b0d8879): a Ball acts on the liquid it flies through as its element does on touch.
use sim::{Act, CellFlags, Level, MatId, MatchInit, Needs, Px, Sim, Tables, TickInput, WindPreset};
use std::sync::{Arc, OnceLock};

const W: usize = 640;
/// A pit in a floor that nothing eats, full of liquid to one row below its edge.
const FLOOR: usize = 256;
const PIT: std::ops::Range<usize> = 140..360;
const BOTTOM: usize = 296;

fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}

fn mat(name: &str) -> MatId {
    MatId(
        tables()
            .materials
            .iter()
            .position(|m| m.name == name)
            .unwrap() as u8,
    )
}

/// What a flight leaves behind until the first ray ends, so without any payload.
#[derive(Debug, Default)]
struct Left {
    path: Vec<Px>,
    /// Cells of each material in the pit, before and after.
    before: Vec<u32>,
    after: Vec<u32>,
    burning: usize,
    charged: usize,
    steam: u32,
}

impl Left {
    fn gained(&self, name: &str) -> i64 {
        let m = usize::from(mat(name).0);
        i64::from(self.after[m]) - i64::from(self.before[m])
    }
}

fn start(recipe: &str, liquid: &str) -> Sim {
    // Eight degrees down: into the pit past its edge, and along it for 180 px.
    cast(recipe, level(liquid), (65_536 * 352 / 360) as u16)
}

fn level(liquid: &str) -> Level {
    let mut level = Level::flat(W as u16, 320);
    for (i, cell) in level.cells.iter_mut().enumerate() {
        let (x, y) = (i % W, i / W);
        if PIT.contains(&x) && (FLOOR..BOTTOM).contains(&y) {
            *cell = if y > FLOOR { mat(liquid) } else { MatId::AIR };
        } else if (FLOOR..319).contains(&y) {
            *cell = mat("Bedrock");
        }
    }
    level
}

fn cast(recipe: &str, level: Level, aim: u16) -> Sim {
    let t = tables();
    let mut init = MatchInit::duel(2, &t);
    init.config.wind = WindPreset::Calm;
    init.level = level;
    init.level.spawns = vec![(130, FLOOR as u16), (500, FLOOR as u16)];
    for seat in &mut init.seats {
        let book = &mut seat.spellbook;
        let all = book.spells.iter_mut().chain(&mut book.ultimates);
        all.for_each(|s| s.0.clear());
        book.spells[0] = content::starter::recipe(&t, 0, recipe).unwrap();
    }
    let mut sim = Sim::new(t, &init).unwrap();
    while !matches!(sim.needs(), Needs::Input(_)) {
        sim.tick(TickInput::default(), &mut vec![]);
    }
    let cast = TickInput {
        aim,
        act: Some(Act::Cast {
            slot: 0,
            power: 100,
        }),
        ..TickInput::default()
    };
    sim.tick(cast, &mut vec![]);
    sim
}

fn pit(sim: &Sim) -> (Vec<u32>, usize, usize) {
    let mut count = vec![0; 64];
    let (mut burning, mut charged) = (0, 0);
    for y in FLOOR..BOTTOM {
        for c in &sim.cells()[y * W + PIT.start..y * W + PIT.end] {
            count[usize::from(c.mat.0)] += 1;
            burning += usize::from(c.flags.contains(CellFlags::BURNING));
            charged += usize::from(c.flags.contains(CellFlags::CHARGED));
        }
    }
    (count, burning, charged)
}

fn fly(recipe: &str, liquid: &str) -> Left {
    let mut sim = start(recipe, liquid);
    let mut left = Left {
        before: pit(&sim).0,
        ..Left::default()
    };
    let rays = sim.bodies().len();
    while sim.bodies().len() == rays {
        left.path.push(sim.bodies()[0].pos);
        let burning;
        let charged;
        (left.after, burning, charged) = pit(&sim);
        left.burning = left.burning.max(burning);
        left.charged = left.charged.max(charged);
        left.steam = sim
            .gas_snapshot()
            .map_or(0, |g| g.steam.iter().map(|&d| u32::from(d)).sum());
        assert!(left.path.len() < 400, "it never ends");
        sim.tick(TickInput::default(), &mut vec![]);
    }
    assert!(left.path.len() > 5, "{recipe} in {liquid}");
    left
}

#[test]
fn fire_hisses_through_water_and_flies_on() {
    let left = fly("ball straight trail", "Water");
    assert!(left.steam > 0, "{left:?}");
    assert_eq!(left.gained("Water"), 0, "a hiss, not a dry pit");
    assert_eq!(left.path, fly("ball straight trail", "Air").path);
    assert!(fly("ball straight element:Fire", "Water").steam > 0);
}

/// From the bottom of a pool 80 px deep. Gas has no room in water: the steam comes out above it.
#[test]
fn a_deep_shot_hisses_at_the_surface() {
    const TOP: usize = FLOOR - 80;
    let steam = |recipe: &str, lid: bool| {
        let mut level = level("Bedrock");
        for (i, cell) in level.cells.iter_mut().enumerate() {
            match i / W {
                y if y + 1 == TOP && lid => *cell = mat("Bedrock"),
                TOP..FLOOR => *cell = mat("Water"),
                FLOOR => *cell = mat("Bedrock"),
                _ => {}
            }
        }
        let mut sim = cast(recipe, level, 0);
        let mut peak = 0;
        for _ in 0..40 {
            sim.tick(TickInput::default(), &mut vec![]);
            // Between the spawns, whose surroundings the match clears.
            let gas = sim.gas_snapshot().map_or(vec![], |g| g.steam);
            let between = gas
                .iter()
                .enumerate()
                .filter(|(i, _)| (22..42).contains(&(i % 64)));
            let most = between.map(|(_, d)| *d).max().unwrap_or(0);
            peak = peak.max(most);
        }
        peak
    };
    let hiss = steam("ball straight trail", false);
    assert!(
        (300..1_100).contains(&hiss),
        "seen, and too thin to scald: {hiss}"
    );
    assert_eq!(steam("ball straight", false), 0);
    assert_eq!(
        steam("ball straight trail", true),
        0,
        "a lid of stone holds it"
    );
}

#[test]
fn a_plain_ball_leaves_liquid_alone() {
    for liquid in ["Water", "Oil", "Acid", "Lava"] {
        let left = fly("ball straight", liquid);
        assert_eq!(left.after, left.before, "{liquid}");
        assert_eq!(
            (left.burning, left.charged, left.steam),
            (0, 0, 0),
            "{liquid}"
        );
    }
}

#[test]
fn each_element_does_what_its_table_entry_says() {
    assert!(fly("ball straight trail", "Oil").burning > 0);
    assert!(fly("ball straight element:Fire", "Oil").burning > 0);
    assert!(fly("ball straight element:Electricity", "Water").charged > 0);
    assert_eq!(fly("ball straight element:Electricity", "Oil").charged, 0);

    let lava = fly("ball straight element:Lava", "Water");
    assert!(lava.steam > 0 && lava.gained("Water") < 0, "{lava:?}");
    let quench = fly("ball straight element:Water", "Lava");
    assert!(quench.gained("Stone") > 0, "{quench:?}");

    // No entry, no effect.
    for (element, liquid) in [("Acid", "Water"), ("Oil", "Water"), ("Water", "Oil")] {
        let left = fly(&format!("ball straight element:{element}"), liquid);
        assert_eq!(left.after, left.before, "{element} in {liquid}");
        assert_eq!((left.burning, left.charged, left.steam), (0, 0, 0));
    }
}

/// One cell wide, and all rays together as long as the track of one Ball.
#[test]
fn cold_freezes_a_thin_track_and_split_rays_share_it() {
    for element in ["Ice", "Snow"] {
        let one = fly(&format!("ball straight element:{element}"), "Water").gained("Ice");
        assert!((60..=96).contains(&one), "{element}: {one}");
        let three = fly(
            &format!("ball straight element:{element} split split"),
            "Water",
        );
        let three = three.gained("Ice");
        assert!((1..=one).contains(&three), "{element}: {three}");
    }
}

#[test]
fn a_save_in_mid_crossing_goes_on_the_same() {
    let mut sim = start("ball straight element:Ice", "Water");
    for _ in 0..6 {
        sim.tick(TickInput::default(), &mut vec![]);
    }
    assert_eq!(sim.bodies().len(), 1);
    let mut again = Sim::restore(tables(), &sim.snapshot()).expect("a good save");
    for _ in 0..120 {
        sim.tick(TickInput::default(), &mut vec![]);
        again.tick(TickInput::default(), &mut vec![]);
    }
    assert_eq!(sim.state_hash(), again.state_hash());
}

/// Zephyr's duel card promises something that works before the rival gets a turn.
#[test]
fn zephyr_charges_a_pool_with_storm_dart_on_turn_one() {
    let t = tables();
    let (book, names) = content::starter::books(&t)
        .unwrap()
        .into_iter()
        .find(|(b, _)| b.name == "Zephyr")
        .unwrap();
    assert_eq!(names[3], "Storm Dart");
    let mut init = MatchInit::duel(2, &t);
    init.config.wind = WindPreset::Calm;
    init.level = level("Water");
    init.level.spawns = vec![(130, FLOOR as u16), (500, FLOOR as u16)];
    init.seats[0].spellbook = book;
    let mut sim = Sim::new(t, &init).unwrap();
    let mut events = Vec::new();
    while !matches!(sim.needs(), Needs::Input(_)) {
        sim.tick(TickInput::default(), &mut events);
    }
    assert_eq!(sim.needs(), Needs::Input(sim::SeatId(0)));
    for tick in 0..40 {
        let input = TickInput {
            aim: (65_536 * 352 / 360) as u16,
            act: (tick == 0).then_some(Act::Cast {
                slot: 3,
                power: 100,
            }),
            ..TickInput::default()
        };
        events.clear();
        sim.tick(input, &mut events);
        if pit(&sim).2 > 0 {
            assert_eq!(sim.turn().turn, 0);
            return;
        }
    }
    panic!("Storm Dart left the pool uncharged");
}

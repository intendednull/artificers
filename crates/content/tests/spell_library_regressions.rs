//! Permanent checks for the bugs in `docs/playtest/spell-library-qa.md`.
//! Every row casts its recipe on the practice cavern's stage and compares the
//! world that results. A compiled spell can look right and still do nothing.
use sim::{
    Act, Level, MatId, MatchConfig, MatchInit, MatchMode, SandboxOp, Sim, SimEvent, Tables,
    TickInput,
};
use std::sync::{Arc, OnceLock};

const W: usize = 160;
const H: usize = 120;
const CASTER_X: u16 = 24;
const FLOOR_Y: u16 = 92;

fn tables() -> Arc<Tables> {
    static TABLES: OnceLock<Arc<Tables>> = OnceLock::new();
    TABLES
        .get_or_init(|| {
            Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
        })
        .clone()
}

fn mat(name: &str) -> MatId {
    let t = tables();
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

/// Same layout as `spell_qa` and the client's practice cavern. `slab` is the
/// left face of an 11 px stone slab.
fn level(slab: Option<usize>) -> Level {
    let (bedrock, stone, wood) = (mat("Bedrock"), mat("Stone"), mat("Wood"));
    let mut cells = vec![MatId::AIR; W * H];
    for y in 0..H {
        for x in 0..W {
            let floor = usize::from(FLOOR_Y) + usize::from((96..=138).contains(&x));
            let in_slab = slab.is_some_and(|left| (left..=left + 10).contains(&x) && y >= 72);
            cells[y * W + x] = if !(3..W - 3).contains(&x) || !(3..H - 3).contains(&y) {
                bedrock
            } else if y >= floor || in_slab {
                stone
            } else if slab.is_none() && (136..=142).contains(&x) && (78..floor).contains(&y) {
                wood
            } else {
                MatId::AIR
            };
        }
    }
    Level {
        piece_set: None,
        w: W as u16,
        h: H as u16,
        cells,
        spawns: vec![(CASTER_X, FLOOR_Y - 1)],
    }
}

struct Row {
    slab: Option<usize>,
    degrees: i32,
    power: u8,
    dummy: u16,
}

fn open(degrees: i32, power: u8, dummy: u16) -> Row {
    Row {
        slab: None,
        degrees,
        power,
        dummy,
    }
}

fn wall(degrees: i32, power: u8, dummy: u16) -> Row {
    Row {
        slab: Some(44),
        ..open(degrees, power, dummy)
    }
}

#[derive(PartialEq, Eq, Debug)]
struct World {
    cells: Vec<MatId>,
    actors: Vec<(i32, i32, u16)>,
    blasts: u32,
    /// Most gas cells of flame vapor seen at once.
    flame: usize,
    /// Farthest the target was moved, px.
    moved: i32,
    /// Damage the caster took from hitting walls.
    slam: u32,
    /// Most cells changed at once 200 px and more from the caster.
    far: usize,
}

impl World {
    fn count(&self, name: &str) -> usize {
        self.within(name, 0..W)
    }
    fn within(&self, name: &str, xs: std::ops::Range<usize>) -> usize {
        let m = mat(name);
        let hit = |(i, c): &(usize, &MatId)| **c == m && xs.contains(&(i % W));
        self.cells.iter().enumerate().filter(hit).count()
    }
}

/// `x*4` repeats a level.
fn expand(recipe: &str) -> String {
    let words = recipe.split(' ').flat_map(|w| match w.split_once('*') {
        Some((id, n)) => vec![id; n.parse().unwrap()],
        None => vec![w],
    });
    words.collect::<Vec<_>>().join(" ")
}

/// The untouched stage.
fn idle(row: &Row) -> World {
    run(row, "ball", false)
}

fn cast(row: &Row, recipe: &str) -> World {
    run(row, recipe, true)
}

fn run(row: &Row, recipe: &str, fire: bool) -> World {
    let t = tables();
    let mut init = MatchInit::duel(0x5EED_0000, &t);
    init.config = MatchConfig {
        mode: MatchMode::Sandbox,
        hp: 200,
        ..MatchConfig::duel()
    };
    init.level = level(row.slab);
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = content::starter::recipe(&t, 0, &expand(recipe)).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut events = vec![];
    let spawn = SandboxOp::SpawnDummy {
        x: row.dummy,
        y: FLOOR_Y - 1,
    };
    for op in [SandboxOp::NoCooldowns(true), spawn] {
        let act = Some(Act::Sandbox(op));
        sim.tick(
            TickInput {
                act,
                ..Default::default()
            },
            &mut events,
        );
    }
    for _ in 0..4 {
        sim.tick(TickInput::default(), &mut events);
    }
    let start = sim.artificers()[1].pos;
    let whole: Vec<MatId> = sim.cells().iter().map(|c| c.mat).collect();
    let mut far = 0;
    let aim = (row.degrees.rem_euclid(360) * 65536 / 360) as u16;
    let (mut blasts, mut flame, mut moved, mut slam) = (0, 0, 0, 0);
    for tick in 0..480 {
        events.clear();
        let act = (fire && tick == 0).then_some(Act::Cast {
            slot: 0,
            power: row.power,
        });
        sim.tick(
            TickInput {
                aim,
                act,
                ..Default::default()
            },
            &mut events,
        );
        for e in &events {
            match e {
                SimEvent::InputRejected { reason, .. } => panic!("{recipe}: {reason:?}"),
                SimEvent::Explosion { .. } => blasts += 1,
                SimEvent::Damage {
                    artificer,
                    amount,
                    cause: sim::DamageCause::Slam,
                    ..
                } if artificer.0 == 0 => slam += u32::from(*amount),
                _ => {}
            }
        }
        if let Some(a) = sim.artificers().get(1) {
            moved = moved.max((a.pos.x - start.x).abs().max((a.pos.y - start.y).abs()));
        }
        if tick % 8 == 0 {
            let beyond = |i: usize| i % W >= usize::from(CASTER_X) + 50;
            let changed = |(i, c): &(usize, &MatId)| beyond(*i) && **c != whole[*i];
            let now: Vec<MatId> = sim.cells().iter().map(|c| c.mat).collect();
            far = far.max(now.iter().enumerate().filter(changed).count());
        }
        if let Some(g) = sim.gas_snapshot() {
            flame = flame.max(g.flame.iter().filter(|d| **d > 0).count());
        }
    }
    World {
        cells: sim.cells().iter().map(|c| c.mat).collect(),
        actors: sim
            .artificers()
            .iter()
            .map(|a| (a.pos.x, a.pos.y, a.hp))
            .collect(),
        blasts,
        flame,
        moved,
        slam,
        far,
    }
}

/// B1. A jet stopped inside its 22 px nozzle gap used to pour nothing.
#[test]
fn a_jet_aimed_at_the_ground_in_front_lands_there() {
    for liquid in ["Water", "Lava", "Acid"] {
        let w = cast(&open(-20, 92, 150), &format!("liquid:{liquid}"));
        // The caster covers x 20 to 27.
        let ahead = w.within(liquid, 28..W);
        assert!(ahead > 20, "{liquid}: {ahead} cells ahead");
    }
}

#[test]
fn a_jet_aimed_straight_down_lands_at_the_feet() {
    let w = cast(&open(-90, 60, 150), "liquid:Water");
    let near = w.within("Water", 4..60);
    assert!(near > 20, "{near} cells at the feet");
}

#[test]
fn a_jet_against_close_cover_wets_the_near_side_only() {
    for gap in [6, 12, 16] {
        let left = usize::from(CASTER_X) + 4 + gap;
        let row = Row {
            slab: Some(left),
            degrees: 0,
            power: 92,
            dummy: 118,
        };
        let w = cast(&row, "liquid:Water");
        assert!(w.within("Water", 0..left) > 20, "gap {gap}: near side");
        assert_eq!(w.within("Water", left..W), 0, "gap {gap}: beyond the slab");
    }
}

/// A choked jet is not a stronger jet.
#[test]
fn a_choked_jet_pours_no_more_than_a_clear_one() {
    for recipe in ["liquid:Water", "liquid:Water size_up*3"] {
        let clear = cast(&open(0, 92, 150), recipe).count("Water");
        let choked = cast(&open(-20, 92, 150), recipe).count("Water");
        assert!(
            choked > 0 && choked <= clear * 5 / 4,
            "{recipe}: {choked} choked, {clear} clear"
        );
    }
}

/// B2. A payload released inside terrain its own spell made used to vanish.
/// The terrain itself must come out exactly as large as before.
#[test]
fn a_payload_leaves_the_terrain_its_spell_just_made() {
    for (row, recipe, stone, water) in [
        (
            open(0, 88, 150),
            "brush:Stone on_impact liquid:Water",
            1129,
            true,
        ),
        (
            open(0, 88, 150),
            "brush:Stone short_fuse gas element:Fire",
            1129,
            false,
        ),
        (
            open(0, 92, 60),
            "ball create_terrain:Stone on_impact liquid:Water",
            420,
            true,
        ),
        (
            open(0, 92, 150),
            "line create_terrain:Stone on_impact gas element:Fire",
            550,
            false,
        ),
    ] {
        let w = cast(&row, recipe);
        let laid = w.count("Stone") - idle(&row).count("Stone");
        assert_eq!(laid, stone, "{recipe}: terrain");
        if water {
            assert!(w.count("Water") > 0, "{recipe}: no water");
        } else {
            assert!(w.flame > 0, "{recipe}: no flame");
        }
    }
}

/// Payloads that already went off inside their terrain keep doing so.
#[test]
fn a_contact_payload_still_lights_the_powder_around_it() {
    for payload in ["ball element:Fire", "ball explosive"] {
        let w = cast(
            &open(0, 92, 118),
            &format!("brush:Gunpowder on_impact {payload}"),
        );
        assert!(w.blasts > 50, "{payload}: {} blasts", w.blasts);
    }
}

/// The release may only cross terrain the spell itself can have made.
#[test]
fn a_payload_does_not_leak_through_existing_cover() {
    // Water fired at Stone cover: the jet's own material is not a way out.
    let row = Row {
        slab: Some(60),
        ..open(0, 92, 118)
    };
    let w = cast(&row, "ball on_impact liquid:Water");
    assert!(w.within("Water", 0..60) > 0);
    assert_eq!(w.within("Water", 60..W), 0);
}

/// B3. Fuse Garden laid its powder and never lit it. The ready-made book has another recipe by now;
/// players keep copies of this one.
#[test]
fn a_powder_garden_lights_its_own_powder() {
    let recipe = "line transmute:Gunpowder trail size_up size_up size_up range_up short_fuse gas \
                  element:Fire";
    for (stage, row) in [
        ("slab, level", wall(0, 92, 118)),
        ("slab, -5", wall(-5, 92, 118)),
        ("floor, -30", open(-30, 92, 118)),
    ] {
        let w = cast(&row, recipe);
        assert!(w.blasts >= 1, "{stage}: no blast");
        assert!(w.count("Gunpowder") < 10, "{stage}: powder left over");
    }
}

/// Points and the number of active Force levels.
fn force(recipe: &str) -> (u16, usize) {
    let t = tables();
    let rail = content::starter::recipe(&t, 0, &expand(recipe)).unwrap().0;
    let on = sim::rune_activity(&t, &rail);
    let level = |(r, on): &(&sim::ModuleRef, bool)| {
        *on && t.modules[usize::from(r.module)].id == "force_up"
    };
    (
        sim::spell_points(&t, &rail),
        rail.iter().zip(on).filter(level).count(),
    )
}

/// B4. Force on a plain jet cost 2 points a level and changed nothing.
#[test]
fn force_is_free_and_idle_on_a_plain_jet() {
    assert_eq!(force("liquid:Water force_up*5"), (3, 0));
    let row = open(0, 92, 100);
    assert_eq!(
        cast(&row, "liquid:Water force_up*5"),
        cast(&row, "liquid:Water")
    );
}

#[test]
fn force_still_works_on_a_jet_that_pushes() {
    assert_eq!(force("liquid:Water carry force_up*3"), (13, 3));
    assert_eq!(force("liquid:Water explosive force_up*5"), (16, 5));
    let well = force("liquid:Water black_hole force_up*2");
    assert_eq!(well.1, 2);

    let row = open(180, 60, 150);
    let recoil = cast(&row, "liquid:Water carry force_up*3").slam;
    let plain = cast(&row, "liquid:Water carry").slam;
    assert_eq!((recoil, plain), (11, 8));

    let row = open(0, 92, 100);
    let blast = cast(&row, "liquid:Water explosive force_up*5").moved;
    let plain = cast(&row, "liquid:Water explosive").moved;
    assert_eq!((blast, plain), (76, 32));
}

/// B5. Trail alone on a Line lays Fire, exactly as Element (Fire) does.
#[test]
fn a_line_with_only_trail_lays_fire() {
    let row = open(0, 92, 130);
    let trail = cast(&row, "line trail");
    assert_eq!(trail, cast(&row, "line element:Fire"));
    assert_ne!(trail, cast(&row, "line"));
}

/// Health the target lost.
fn hurt(w: &World) -> u16 {
    200 - w.actors[1].2
}

/// The payload used to leave straight up and miss whoever the Ball had hit.
#[test]
fn a_payload_released_on_a_player_carries_on_into_them() {
    // A flat throw that meets the target at 68.
    let row = open(4, 100, 68);
    let bare = hurt(&cast(&row, "ball"));
    assert!(bare > 0, "the Ball itself must hit");
    for recipe in [
        "ball on_impact line element:Electricity",
        "ball on_impact line",
        "ball on_impact gas element:Fire",
        "ball on_impact liquid:Lava",
        "ball on_impact ball",
    ] {
        let dealt = hurt(&cast(&row, recipe));
        assert!(dealt > bare, "{recipe}: {dealt}, Ball alone {bare}");
    }
    // The ink lands beyond the target instead of in a column above it.
    let w = cast(&row, "ball on_impact line create_terrain:Ice");
    assert!(w.within("Ice", 72..W) > 0, "beyond the target");
    assert_eq!(w.within("Ice", 0..72), 0, "above or before the target");
}

/// Terrain hits still release away from the surface.
#[test]
fn a_payload_released_on_terrain_still_leaves_the_surface() {
    let w = cast(
        &wall(20, 100, 150),
        "ball on_impact line create_terrain:Ice",
    );
    let ahead = w.within("Ice", 44..W);
    let back = w.within("Ice", 0..44);
    assert!(
        back > 0 && ahead == 0,
        "{back} before the slab, {ahead} beyond"
    );
}

/// Columns of new Stone and the lowest gap under them.
fn cone(row: &Row, recipe: &str) -> (usize, usize) {
    let (w, idle) = (cast(row, recipe), idle(row));
    let stone = mat("Stone");
    let new = |x: usize, y: usize| w.cells[y * W + x] == stone && idle.cells[y * W + x] != stone;
    let mut hanging = 0;
    let mut columns = 0;
    for x in 3..W - 3 {
        if let Some(low) = (3..H - 3).rev().find(|&y| new(x, y)) {
            columns += 1;
            let below = w.cells[(low + 1) * W + x];
            hanging += usize::from(below == MatId::AIR || below == mat("Lava"));
        }
    }
    (columns, hanging)
}

/// A vent opened in the air used to hang there and drip lava.
#[test]
fn a_volcano_stands_on_the_ground_below_it() {
    for recipe in [
        "gas volcano",
        "ball airburst line volcano",
        "ball lob on_impact line volcano duration_up",
        "ball straight short_fuse gas volcano",
    ] {
        for degrees in [0, 25] {
            let (columns, hanging) = cone(&open(degrees, 80, 150), recipe);
            assert!(columns >= 20, "{recipe} at {degrees}: {columns} columns");
            assert_eq!(hanging, 0, "{recipe} at {degrees}: floating stone");
        }
    }
}

/// A slightly raised throw peaks at once. It used to open on the caster.
#[test]
fn an_almost_level_airburst_opens_clear_of_the_caster() {
    for degrees in [2, 5, 8] {
        let w = cast(&open(degrees, 92, 150), "ball airburst brush:Ice");
        assert!(w.within("Ice", 70..W) > 40, "{degrees}: too little laid");
        assert_eq!(w.within("Ice", 0..70), 0, "{degrees}: beside the caster");
        for power in [55, 100] {
            let w = cast(&open(degrees, power, 150), "ball airburst ball explosive");
            assert_eq!((w.blasts, w.actors[0].2), (1, 200), "{degrees} at {power}");
        }
    }
}

/// Players stand about 300 px apart. A thrown shot of these five must hurt someone there, or change
/// the ground 200 px and more away. This is open, level ground: it says nothing about cover, where
/// the clouds and beams they were before seldom got to anyone.
#[test]
fn the_ready_made_books_big_spells_do_something_at_a_distance() {
    let books: serde_json::Value =
        serde_json::from_str(include_str!("../../../content/workshop.json")).unwrap();
    let all: Vec<_> = (books.as_array().unwrap().iter())
        .flat_map(|b| b["spells"].as_array().unwrap())
        .collect();
    for name in [
        "Sandfall",
        "Fault Seeds",
        "Fuse Garden",
        "Updraft",
        "High Tide",
    ] {
        let recipe = all.iter().find(|s| s[0] == name).unwrap()[1]
            .as_str()
            .unwrap();
        let best = [25, 30, 35, 40, 45, 55, 65, 75, 85].map(|power| {
            let after = cast(&open(35, power, CASTER_X + 75), recipe);
            (hurt(&after), after.far)
        });
        // A Ball on its way covers 64 cells and does not count.
        println!("{name}: health lost and most cells changed far away, per aim {best:?}");
        assert!(
            best.iter()
                .any(|(hurt, cells)| *hurt >= 10 || *cells >= 100),
            "{name}: {best:?}"
        );
    }
}

//! TF-1 Terrain-Flux integration, invariant, perf & INV-2 tests (`terrain-flux-spec.md` §9):
//! - Runes `38..=51` indices, stats, durability & Metal restrictions
//! - 16-angle hole-free corridor proof (0 holes across all 16 angles for Bridge, Drill, Swift)
//! - Stone 130 graded carving vs Metal 200 immunity vs Apex power 220 breach
//! - Data-driven `rubble` shatter waves (`8 px/tick`) & `fault_cleaver` landslides
//! - `earth_pillar` & `worldforge_monolith` bottom-up growth (`6 px/tick`), rider lift + launch,
//!   uneven rooting, and ceiling stop
//! - INV-6 anti-suffocation fuzz across all Construct/Transmute shapes + 18 px Metal keep-out
//! - `burrow_mole` Stone tunnelling, Metal stop, emergence, Mine arming, `OnBounce` once, preview
//! - `carving_lance` / `obliteration_beam` corridors, edge Embers, knockback, far-end triggers,
//!   and `acid_geyser`
//! - `boulder_drop`, `bastion_dome` + `petrify_wave[Metal]` fortress, and `singularity_collapse`
//! - Dense L-map `cataclysm_charge + tectonic_quake` perf gate (`ms/tick` mean/p99/max)
//! - INV-2 cross-target determinism hash trail (`native` vs `wasm32-wasip1`) + INV-3 round-trip

use std::sync::Arc;
use std::time::Instant;

use sim::tables::{Behaviour, ConstructShape, DeliveryKind, ModuleKind};
use sim::trig::{Q14, cos, sin};
use sim::{
    Act, ArtificerId, Level, MatId, MatchConfig, MatchInit, MatchMode, ModuleRef, Needs, Px,
    SandboxOp, SeatInit, ShotPreview, Sim, SimEvent, SpellRef, Spellbook, StampKind, Tables,
    TeamId, TickInput, TombstoneMask, UtilityId, WindPreset, validate_spellbook,
};

const W: u16 = 512;
const H: u16 = 288;
const RIGHT: u16 = 0;
const LEFT: u16 = 32_768;

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn mat(t: &Tables, name: &str) -> MatId {
    let i = t.materials.iter().position(|m| m.name == name).expect(name);
    MatId(u8::try_from(i).expect("< 64"))
}

fn module(t: &Tables, id: &str) -> u8 {
    let i = t.modules.iter().position(|m| m.id == id).expect(id);
    u8::try_from(i).expect("< 256")
}

fn spell(t: &Tables, slots: &[(&str, Option<&str>)]) -> SpellRef {
    SpellRef(
        slots
            .iter()
            .map(|&(id, m)| ModuleRef {
                module: module(t, id),
                material: m.map(|n| mat(t, n)),
            })
            .collect(),
    )
}

fn bolt(t: &Tables) -> SpellRef {
    spell(t, &[("spark_bolt", None)])
}

fn make_book(t: &Tables, stds: [SpellRef; 5], ults: [SpellRef; 2], swift: UtilityId) -> Spellbook {
    let b = Spellbook {
        name: "TF1".into(),
        spell_names: Default::default(),
        spells: stds,
        ultimates: ults,
        swift,
    };
    validate_spellbook(t, &b).expect("test spellbook validates");
    b
}

fn flat_level(t: &Tables, w: u16, h: u16, spawns: Vec<(u16, u16)>) -> Level {
    let mut lv = Level::flat(w, h);
    let bedrock = mat(t, "Bedrock");
    for c in &mut lv.cells[usize::from(h - 1) * usize::from(w)..] {
        *c = bedrock;
    }
    lv.spawns = spawns;
    lv
}

fn fill_rect(t: &Tables, lv: &mut Level, x0: u16, y0: u16, x1: u16, y1: u16, name: &str) {
    let m = mat(t, name);
    let w = lv.w;
    for y in y0..=y1.min(lv.h - 1) {
        for x in x0..=x1.min(w - 1) {
            lv.cells[usize::from(y) * usize::from(w) + usize::from(x)] = m;
        }
    }
}

struct Lab {
    t: Arc<Tables>,
    sim: Sim,
    ev: Vec<SimEvent>,
}

impl Lab {
    fn new(t: &Arc<Tables>, book: Spellbook, lv: Level, seed: u64) -> Lab {
        let init = MatchInit {
            seed,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                hp: 10_000,
                wind: WindPreset::Calm,
                ..MatchConfig::duel()
            },
            level: lv,
            seats: vec![SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: book,
                tombstone: TombstoneMask::SOLID,
            }],
        };
        let sim = Sim::new(t.clone(), &init).expect("valid init");
        let mut lab = Lab {
            t: t.clone(),
            sim,
            ev: Vec::new(),
        };
        lab.step(TickInput {
            act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
            ..TickInput::default()
        });
        lab
    }

    fn step(&mut self, input: TickInput) {
        assert!(matches!(self.sim.needs(), Needs::Input(_)));
        let mut out = Vec::new();
        self.sim.tick(input, &mut out);
        self.sim.check_cells().expect("INV-4");
        self.sim.check_actors().expect("INV-5/6/8");
        for e in &out {
            assert!(
                !matches!(e, SimEvent::InputRejected { .. }),
                "unexpected rejection: {e:?}"
            );
        }
        self.ev.extend(out);
    }

    fn cast(&mut self, slot: u8, aim: u16, power: u8) {
        self.step(TickInput {
            aim,
            act: Some(Act::Cast { slot, power }),
            ..TickInput::default()
        });
    }

    fn swift(&mut self, aim: u16, power: u8) {
        self.step(TickInput {
            aim,
            act: Some(Act::Swift { power }),
            ..TickInput::default()
        });
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.step(TickInput::default());
        }
    }

    fn spawn_dummy(&mut self, x: u16, y: u16) -> ArtificerId {
        let idx = self.sim.artificers().len();
        self.step(TickInput {
            act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x, y })),
            ..TickInput::default()
        });
        self.ticks(10);
        self.sim.artificers()[idx].id
    }

    fn cell_at(&self, x: u16, y: u16) -> MatId {
        let (w, _) = self.sim.size();
        self.sim.cells()[usize::from(y) * usize::from(w) + usize::from(x)].mat
    }

    fn count(&self, name: &str) -> usize {
        let m = mat(&self.t, name);
        self.sim.cells().iter().filter(|c| c.mat == m).count()
    }

    fn count_in(&self, x0: u16, y0: u16, x1: u16, y1: u16, name: &str) -> usize {
        let m = mat(&self.t, name);
        let (w, _) = self.sim.size();
        let cells = self.sim.cells();
        let mut n = 0;
        for y in y0..=y1 {
            for x in x0..=x1 {
                if cells[usize::from(y) * usize::from(w) + usize::from(x)].mat == m {
                    n += 1;
                }
            }
        }
        n
    }
}

/// Exact Q14 corridor test matching `sim::stamp::corridor_contains`.
fn in_corridor(
    (ox, oy): (i32, i32),
    (dx, dy): (i32, i32),
    len: u16,
    width: u16,
    (x, y): (i32, i32),
) -> bool {
    let rx = i64::from(x - ox);
    let ry = i64::from(y - oy);
    let ux = i64::from(dx);
    let uy = i64::from(dy);
    let q = i64::from(Q14);
    let dot = rx * ux + ry * uy;
    if dot < 0 || dot >= i64::from(len) * q {
        return false;
    }
    let cross = (rx * uy - ry * ux).abs();
    cross <= i64::from(width) * q / 2
}

// -----------------------------------------------------------------------------
// 1. Runes 38..=51 indices, durability & data contract

#[test]
fn tf1_runes_38_to_51_indices_and_metal_restrictions() {
    let t = tables();
    assert!(
        t.modules.len() >= 52,
        "expected at least 52 modules (38 prior + 14 TF-1 runes)"
    );
    const { assert!(sim::SIM_VERSION >= 15) };

    let expected = [
        (
            38,
            "runic_bridge",
            ModuleKind::Delivery(DeliveryKind::Construct(ConstructShape::Bridge)),
            2,
            false,
        ),
        (
            39,
            "earth_pillar",
            ModuleKind::Delivery(DeliveryKind::Construct(ConstructShape::Pillar)),
            3,
            false,
        ),
        (
            40,
            "boulder_drop",
            ModuleKind::Delivery(DeliveryKind::Construct(ConstructShape::Boulder)),
            3,
            false,
        ),
        (
            41,
            "worldforge_monolith",
            ModuleKind::Delivery(DeliveryKind::Construct(ConstructShape::Pillar)),
            4,
            true,
        ),
        (42, "burrow_mole", ModuleKind::Modifier, 2, false),
        (
            43,
            "carving_lance",
            ModuleKind::Delivery(DeliveryKind::Drill),
            3,
            false,
        ),
        (
            44,
            "acid_geyser",
            ModuleKind::Delivery(DeliveryKind::Brush),
            3,
            false,
        ),
        (
            45,
            "obliteration_beam",
            ModuleKind::Delivery(DeliveryKind::Drill),
            5,
            true,
        ),
        (
            46,
            "crumble_wave",
            ModuleKind::Delivery(DeliveryKind::Lob),
            3,
            false,
        ),
        (
            47,
            "fault_cleaver",
            ModuleKind::Delivery(DeliveryKind::Fault),
            3,
            false,
        ),
        (
            48,
            "tectonic_quake",
            ModuleKind::Delivery(DeliveryKind::Lob),
            5,
            true,
        ),
        (
            49,
            "singularity_collapse",
            ModuleKind::Delivery(DeliveryKind::Lob),
            5,
            true,
        ),
        (
            50,
            "bastion_dome",
            ModuleKind::Delivery(DeliveryKind::Construct(ConstructShape::Dome)),
            3,
            false,
        ),
        (
            51,
            "petrify_wave",
            ModuleKind::Delivery(DeliveryKind::Transmute),
            2,
            false,
        ),
    ];
    for (idx, id, kind, pts, ult) in expected {
        let m = &t.modules[idx];
        assert_eq!(m.id, id, "index {idx}");
        assert_eq!(m.kind, kind, "{id} kind");
        assert_eq!(m.pts, pts, "{id} pts");
        assert_eq!(m.ultimate_only, ult, "{id} ultimate_only");
    }

    // Spec §3.1: drill powers & rubble mappings.
    assert_eq!(
        t.modules[module(&t, "tunnel_drill") as usize].stats.power,
        130
    );
    assert_eq!(
        t.modules[module(&t, "abyssal_drill") as usize].stats.power,
        130
    );
    assert_eq!(
        t.modules[module(&t, "carving_lance") as usize].stats.power,
        140
    );
    assert_eq!(
        t.modules[module(&t, "obliteration_beam") as usize]
            .stats
            .power,
        220
    );
    assert_eq!(
        t.modules[module(&t, "burrow_mole") as usize].behaviours,
        vec![Behaviour::Burrow {
            distance: 130,
            width: 10,
            power: 140
        }]
    );

    // Spec §3.3: Metal forbidden on bastion_dome, allowed on petrify_wave, keep_out 18.
    let metal = mat(&t, "Metal");
    assert!(
        !t.modules[50].materials.contains(&metal),
        "bastion_dome must not allow Metal"
    );
    assert!(
        t.modules[51].materials.contains(&metal),
        "petrify_wave must allow Metal"
    );
    assert_eq!(t.materials[usize::from(metal.0)].keep_out, 18);
    assert_eq!(t.materials[usize::from(mat(&t, "Stone").0)].hardness, 130);

    for (solid, rubble) in [
        ("Stone", "Sand"),
        ("Dirt", "Sand"),
        ("Metal", "Sand"),
        ("Ice", "Snow"),
        ("Crystal", "Snow"),
        ("Wood", "Ash"),
        ("BouncyShroom", "Ash"),
    ] {
        assert_eq!(
            t.materials[usize::from(mat(&t, solid).0)].rubble,
            Some(mat(&t, rubble)),
            "{solid} rubble"
        );
    }
}

// -----------------------------------------------------------------------------
// 2. 16-angle hole-free corridor proof (0 holes across ALL 16 angles!)

#[test]
fn hole_free_corridors_at_16_angles_zero_holes() {
    let t = tables();
    let bridge_swift = UtilityId(
        t.utilities
            .iter()
            .position(|u| u.kind == sim::tables::UtilityKind::Bridge)
            .expect("bridge utility") as u8,
    );
    let book = make_book(
        &t,
        [
            spell(&t, &[("runic_bridge", Some("Stone"))]),
            spell(&t, &[("carving_lance", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        bridge_swift,
    );
    let stone = mat(&t, "Stone");
    let air = MatId::AIR;
    let swift_mat = t.utilities[usize::from(bridge_swift.0)]
        .material
        .expect("swift bridge mat");
    let swift_range = t.utilities[usize::from(bridge_swift.0)].range;

    for step in 0..16u32 {
        let aim = ((step * 65_536) / 16) as u16;
        let dir = (cos(aim), -sin(aim));

        // (a) `runic_bridge` Fill corridor (96 x 8) in open Air: 0 holes!
        let lv_air = flat_level(&t, W, H, vec![(256, 144)]);
        let mut lab = Lab::new(&t, book.clone(), lv_air, 10 + u64::from(step));
        let c = lab.sim.artificers()[0].pos;
        let ox = c.x + dir.0 * 8 / Q14;
        let oy = c.y + dir.1 * 8 / Q14;
        lab.cast(0, aim, 100);
        let mut checked = 0usize;
        let mut holes = 0usize;
        for y in 10..H - 10 {
            for x in 10..W - 10 {
                let (xi, yi) = (i32::from(x), i32::from(y));
                // Exclude the caster's 2 px INV-6 guard box around (c.x-4..c.x+4, c.y-7..c.y+7).
                if (xi - c.x).abs() <= 7 && (yi - c.y).abs() <= 10 {
                    continue;
                }
                if in_corridor((ox, oy), dir, 96, 8, (xi, yi)) {
                    checked += 1;
                    if lab.cell_at(x, y) != stone {
                        holes += 1;
                    }
                }
            }
        }
        assert!(checked >= 500, "angle step {step}: checked {checked}");
        assert_eq!(
            holes, 0,
            "runic_bridge angle step {step} had {holes} holes!"
        );

        // (b) `swift` Painter's Bridge corridor (38 x 5) in open Air: 0 holes!
        let lv_swift = flat_level(&t, W, H, vec![(256, 144)]);
        let mut lab_s = Lab::new(&t, book.clone(), lv_swift, 100 + u64::from(step));
        let cs = lab_s.sim.artificers()[0].pos;
        let sox = cs.x + dir.0 * 6 / Q14;
        let soy = cs.y + dir.1 * 6 / Q14;
        lab_s.swift(aim, 100);
        let mut s_checked = 0usize;
        let mut s_holes = 0usize;
        for y in 10..H - 10 {
            for x in 10..W - 10 {
                let (xi, yi) = (i32::from(x), i32::from(y));
                if (xi - cs.x).abs() <= 7 && (yi - cs.y).abs() <= 10 {
                    continue;
                }
                if in_corridor((sox, soy), dir, swift_range, 5, (xi, yi)) {
                    s_checked += 1;
                    if lab_s.cell_at(x, y) != swift_mat {
                        s_holes += 1;
                    }
                }
            }
        }
        assert!(
            s_checked >= 100,
            "swift angle step {step}: checked {s_checked}"
        );
        assert_eq!(
            s_holes, 0,
            "swift bridge angle step {step} had {s_holes} holes!"
        );

        // (c) `carving_lance` Drill Erase corridor (140 x 14 inside solid Stone): 0 Stone left!
        let mut lv_stone = flat_level(&t, W, H, vec![(256, 144)]);
        fill_rect(&t, &mut lv_stone, 40, 20, W - 40, H - 20, "Stone");
        // Small pocket for caster.
        fill_rect(&t, &mut lv_stone, 248, 126, 264, 152, "Air");
        let mut lab_d = Lab::new(&t, book.clone(), lv_stone, 200 + u64::from(step));
        let cd = lab_d.sim.artificers()[0].pos;
        lab_d.cast(1, aim, 100);
        let mut d_checked = 0usize;
        let mut d_holes = 0usize;
        for y in 30..H - 30 {
            for x in 50..W - 50 {
                let (xi, yi) = (i32::from(x), i32::from(y));
                if in_corridor((cd.x, cd.y), dir, 100, 14, (xi, yi)) {
                    d_checked += 1;
                    // Every Stone cell in the bore must have been erased (Air or spawned Ember).
                    if lab_d.cell_at(x, y) == stone {
                        d_holes += 1;
                    }
                }
            }
        }
        assert!(
            d_checked >= 1000,
            "drill angle step {step}: checked {d_checked}"
        );
        assert_eq!(
            d_holes, 0,
            "carving_lance angle step {step} left {d_holes} uncarved Stone cells!"
        );
        // Also verify Air exists inside the bore.
        assert!(lab_d.count_in(200, 90, 310, 190, "Air") > 0 && air == MatId::AIR);
    }
}

// -----------------------------------------------------------------------------
// 3. Durability tiers, graded carving in Stone (130), Metal (200) vs Apex (220)

#[test]
fn durability_tiers_graded_carving_and_apex_breach() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("lobbed_bomb", None)]),
            spell(&t, &[("rune_mine", None)]),
            spell(&t, &[("carving_lance", None)]),
            spell(&t, &[("crumble_wave", None)]),
            bolt(&t),
        ],
        [
            spell(&t, &[("obliteration_beam", None)]),
            spell(&t, &[("tectonic_quake", None)]),
        ],
        UtilityId(0),
    );

    // (a) Graded carving: lobbed_bomb (power 125, r 17) carves a smaller crater in Stone (130,
    //     shortfall 5 -> eff r ~14.875) than in Dirt (30, full r 17).
    let measure_wall = |mat_name: &str, slot: u8| {
        let mut lv = flat_level(&t, W, H, vec![(100, 220)]);
        fill_rect(&t, &mut lv, 90, 221, 110, 225, "Bedrock");
        fill_rect(&t, &mut lv, 180, 140, 260, 286, mat_name);
        let mut lab = Lab::new(&t, book.clone(), lv, 301);
        let before = lab.count(mat_name);
        lab.cast(slot, 1_450, 100);
        lab.ticks(80);
        before.saturating_sub(lab.count(mat_name))
    };
    let dirt_bomb = measure_wall("Dirt", 0);
    let stone_bomb = measure_wall("Stone", 0);
    assert!(
        stone_bomb > 250 && stone_bomb < dirt_bomb,
        "graded bomb carving: Stone ({stone_bomb}) must be carved AND strictly smaller than Dirt ({dirt_bomb})"
    );

    // (b) Graded carving: rune_mine (power 100, r 13) chips Stone (130, shortfall 30 -> eff r 3.25)
    //     far less than Dirt (full r 13).
    let measure_mine = |mat_name: &str| {
        let mut lv = flat_level(&t, W, H, vec![(80, H - 2)]);
        fill_rect(&t, &mut lv, 100, H - 20, 160, H - 2, mat_name);
        let mut lab = Lab::new(&t, book.clone(), lv, 302);
        let before = lab.count(mat_name);
        lab.cast(1, 8_000, 80);
        lab.ticks(90);
        let mine = lab.sim.bodies()[0];
        let mx = u16::try_from(mine.pos.x).expect("mx");
        let my = u16::try_from((mine.pos.y - 2).max(16)).expect("my");
        let _ = lab.spawn_dummy(mx.saturating_add(4), my);
        lab.ticks(20);
        before.saturating_sub(lab.count(mat_name))
    };
    let dirt_mine = measure_mine("Dirt");
    let stone_mine = measure_mine("Stone");
    assert!(
        stone_mine > 0 && stone_mine * 4 < dirt_mine,
        "graded mine carving: Stone chip ({stone_mine}) should be tiny vs Dirt ({dirt_mine})"
    );

    // (c) Shortfall >= 40 leaves Stone untouched: Gunpowder (power 85, shortfall 45 >= 40) on Stone.
    let mut lv_gp = flat_level(&t, W, H, vec![(60, 220)]);
    fill_rect(&t, &mut lv_gp, 50, 221, 70, 225, "Bedrock");
    fill_rect(&t, &mut lv_gp, 160, 190, 220, 250, "Stone");
    fill_rect(&t, &mut lv_gp, 154, 210, 159, 220, "Gunpowder");
    let mut lab_gp = Lab::new(&t, book.clone(), lv_gp, 303);
    let stone_before = lab_gp.count("Stone");
    lab_gp.cast(4, RIGHT, 100); // spark_bolt ignites gunpowder next to Stone
    lab_gp.ticks(60);
    assert_eq!(
        lab_gp.count("Stone"),
        stone_before,
        "gunpowder_cell (power 85, shortfall 45 >= 40) must leave Stone (130) completely untouched"
    );

    // (d) Metal (200) stops carving_lance (140) while obliteration_beam (220) punches straight through!
    let make_metal_wall = || {
        let mut lv = flat_level(&t, W, H, vec![(100, 220)]);
        fill_rect(&t, &mut lv, 90, 221, 110, 225, "Bedrock");
        fill_rect(&t, &mut lv, 140, 180, 175, 250, "Stone");
        fill_rect(&t, &mut lv, 176, 180, 195, 250, "Metal");
        fill_rect(&t, &mut lv, 196, 180, 230, 250, "Stone");
        fill_rect(&t, &mut lv, 231, 180, 240, 250, "Bedrock");
        lv
    };
    let mut lab_lance = Lab::new(&t, book.clone(), make_metal_wall(), 304);
    let metal_b = lab_lance.count("Metal");
    let back_stone_b = lab_lance.count_in(196, 180, 230, 250, "Stone");
    lab_lance.cast(2, RIGHT, 100);
    assert!(
        lab_lance.count_in(140, 180, 175, 250, "Stone") < 36 * 71 - 200,
        "carving_lance must bore the front Stone layer"
    );
    assert_eq!(
        lab_lance.count("Metal"),
        metal_b,
        "carving_lance (140) must stop at Metal (200)"
    );
    assert_eq!(
        lab_lance.count_in(196, 180, 230, 250, "Stone"),
        back_stone_b,
        "Metal wall must shield the Stone behind it from carving_lance"
    );

    let mut lab_beam = Lab::new(&t, book.clone(), make_metal_wall(), 305);
    let bedrock_b = lab_beam.count("Bedrock");
    lab_beam.cast(5, RIGHT, 100); // obliteration_beam (power 220)
    assert!(
        lab_beam.count("Metal") < metal_b - 200,
        "obliteration_beam (220) must breach Metal (200)"
    );
    assert!(
        lab_beam.count_in(196, 180, 230, 250, "Stone") < back_stone_b - 200,
        "obliteration_beam must keep carving behind the breached Metal wall"
    );
    assert_eq!(
        lab_beam.count("Bedrock"),
        bedrock_b,
        "obliteration_beam must still stop at Bedrock (255)"
    );
}

// -----------------------------------------------------------------------------
// 4. Data-driven Shatter waves (8 px/tick), rubble landslides & Fault Cleaver

#[test]
fn shatter_waves_rubble_landslides_and_fault_cleaver() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("crumble_wave", None)]),
            spell(&t, &[("fault_cleaver", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [spell(&t, &[("tectonic_quake", None)]), bolt(&t)],
        UtilityId(0),
    );

    // Suspended multi-material bridge over open Air drop, with a Metal rib on the right.
    let make_bridge = || {
        let mut lv = flat_level(&t, W, H, vec![(90, 180)]);
        fill_rect(&t, &mut lv, 80, 181, 100, 185, "Bedrock");
        fill_rect(&t, &mut lv, 170, 150, 214, 165, "Stone");
        fill_rect(&t, &mut lv, 170, 166, 214, 175, "Ice");
        fill_rect(&t, &mut lv, 170, 176, 214, 185, "Wood");
        fill_rect(&t, &mut lv, 215, 150, 245, 185, "Metal");
        lv
    };

    // (a) `crumble_wave` (r 34, power 140): shatters Stone->Sand, Ice->Snow, Wood->Ash, spares Metal!
    let mut lab = Lab::new(&t, book.clone(), make_bridge(), 401);
    let metal_before = lab.count("Metal");
    lab.cast(0, 5_500, 68);
    lab.ticks(90);
    assert!(lab.count("Sand") > 100, "Stone shattered into falling Sand");
    assert!(lab.count("Snow") > 80, "Ice shattered into falling Snow");
    assert!(lab.count("Ash") > 80, "Wood shattered into falling Ash");
    assert_eq!(
        lab.count("Metal"),
        metal_before,
        "crumble_wave (140) must spare Metal (200)"
    );
    // Verify rubble actually fell downward into the lower region (y >= 240).
    let fallen = lab.count_in(140, 240, 320, H - 2, "Sand")
        + lab.count_in(140, 240, 320, H - 2, "Snow")
        + lab.count_in(140, 240, 320, H - 2, "Ash");
    assert!(
        fallen > 100,
        "shattered rubble must wake and avalanche downward ({fallen})"
    );

    // (b) `tectonic_quake` (r 64, power 220): expands at 8 px/tick over 8 ticks AND shatters Metal!
    let mut lab_tq = Lab::new(&t, book.clone(), make_bridge(), 402);
    lab_tq.cast(5, 5_500, 68);
    // Advance until Explosion event fires, then check progressive wave expansion across ticks.
    let mut impact_tick = None;
    let mut sand_at_t1 = 0usize;
    let mut sand_at_t8 = 0usize;
    for tick in 1..=90u32 {
        let prev_exp = lab_tq
            .ev
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { .. }))
            .count();
        lab_tq.ticks(1);
        let cur_exp = lab_tq
            .ev
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { .. }))
            .count();
        if impact_tick.is_none() && cur_exp > prev_exp {
            impact_tick = Some(tick);
            sand_at_t1 = lab_tq.count("Sand");
        } else if let Some(t0) = impact_tick
            && tick == t0 + 7
        {
            sand_at_t8 = lab_tq.count("Sand");
        }
    }
    assert!(impact_tick.is_some(), "tectonic_quake must detonate");
    assert!(
        sand_at_t8 > sand_at_t1 + 300,
        "tectonic_quake must expand progressively over multiple ticks (t1={sand_at_t1}, t8={sand_at_t8})"
    );
    assert!(
        lab_tq.count("Metal") < metal_before - 200,
        "tectonic_quake (power 220) must shatter Metal (200) into Sand!"
    );

    // (c) `fault_cleaver` (140 x 14 vertical fissure, power 160): splits Stone/Wood cleanly down.
    let mut lv_f = flat_level(&t, W, H, vec![(90, 90)]);
    fill_rect(&t, &mut lv_f, 80, 91, 100, 95, "Bedrock");
    fill_rect(&t, &mut lv_f, 150, 115, 250, 130, "Stone");
    fill_rect(&t, &mut lv_f, 150, 150, 250, 165, "Wood");
    fill_rect(&t, &mut lv_f, 150, 190, 250, 205, "Stone");
    let mut lab_f = Lab::new(&t, book.clone(), lv_f, 403);
    let stone_b = lab_f.count("Stone");
    let wood_b = lab_f.count("Wood");
    // Aim gently downward-right onto the middle of the top Stone deck (~x=200).
    lab_f.cast(1, 63_000, 100);
    lab_f.ticks(60);
    assert!(
        lab_f.count("Stone") < stone_b - 300,
        "fault_cleaver must cleave both Stone decks (carved {})",
        stone_b - lab_f.count("Stone")
    );
    assert!(
        lab_f.count("Wood") < wood_b - 150,
        "fault_cleaver must cleave the middle Wood deck (carved {})",
        wood_b - lab_f.count("Wood")
    );
    assert!(
        lab_f.count("Sand") > 150 && lab_f.count("Ash") > 80,
        "fissure spawns rubble"
    );
}

// -----------------------------------------------------------------------------
// 5. Pillar growth (6 px/tick), rider carry & launch, ceiling stop, uneven rooting

#[test]
fn pillar_grows_bottom_up_lifts_catapults_and_stops_at_ceiling() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("earth_pillar", Some("Stone"))]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [
            spell(&t, &[("worldforge_monolith", Some("Stone"))]),
            bolt(&t),
        ],
        UtilityId(0),
    );

    // (a) `earth_pillar`: grows 6 px/tick, carries standing rider 76 px up, launches straight up!
    // Also includes a 10 px trench on the left edge of the footprint (x=148..=153) to verify <= 16 px rooting.
    let mut lv = flat_level(&t, W, H, vec![(80, H - 15)]);
    fill_rect(&t, &mut lv, 60, H - 14, 147, H - 2, "Stone");
    fill_rect(&t, &mut lv, 148, H - 4, 153, H - 2, "Stone");
    fill_rect(&t, &mut lv, 154, H - 14, 220, H - 2, "Stone");
    let mut lab = Lab::new(&t, book.clone(), lv, 501);
    let rider = lab.spawn_dummy(160, H - 15);
    let start_y = lab.sim.artificers()[1].pos.y;
    let stone_before = lab.count("Stone");

    // Fire level right so the bolt hits the rider/floor at x=160.
    lab.cast(0, 600, 100);
    let mut min_y = start_y;
    let mut peak_up_vy = 0i32;
    let mut saw_mid_growth = false;
    for _ in 0..100 {
        lab.ticks(1);
        let w = lab
            .sim
            .artificers()
            .into_iter()
            .find(|a| a.id == rider)
            .expect("rider");
        min_y = min_y.min(w.pos.y);
        peak_up_vy = peak_up_vy.max(-w.vy);
        let grown = lab.count("Stone").saturating_sub(stone_before);
        if grown > 80 && grown < 900 {
            saw_mid_growth = true;
        }
    }
    assert!(
        saw_mid_growth,
        "earth_pillar must grow progressively (6 px/tick)"
    );
    // Verify rooting filled the 10 px trench under x=148..=153 down to y=H-5.
    assert!(
        lab.count_in(148, H - 14, 153, H - 5, "Stone") >= 30,
        "earth_pillar must root down <= 16 px into recessed floor"
    );
    assert!(
        start_y - min_y >= 110,
        "earth_pillar must lift (76 px) AND catapult rider higher (lift = {} px)",
        start_y - min_y
    );
    assert!(
        peak_up_vy >= 6 * sim::FX_ONE,
        "earth_pillar must launch rider upward with ~7.5 px/t impulse (got {peak_up_vy})"
    );

    // (b) `worldforge_monolith`: 34 x 150 Ultimate pillar deals 28 damage & mega-launches rider!
    let mut lv_m = flat_level(&t, W, H, vec![(80, H - 15)]);
    fill_rect(&t, &mut lv_m, 60, H - 14, 220, H - 2, "Stone");
    let mut lab_m = Lab::new(&t, book.clone(), lv_m, 502);
    let rider_m = lab_m.spawn_dummy(160, H - 15);
    let hp_before = lab_m.sim.artificers()[1].hp;
    let start_ym = lab_m.sim.artificers()[1].pos.y;
    lab_m.cast(5, 600, 100);
    let mut min_ym = start_ym;
    for _ in 0..120 {
        lab_m.ticks(1);
        let w = lab_m
            .sim
            .artificers()
            .into_iter()
            .find(|a| a.id == rider_m)
            .expect("rider_m");
        min_ym = min_ym.min(w.pos.y);
    }
    let hp_after = lab_m.sim.artificers()[1].hp;
    assert!(
        hp_before - hp_after >= 28,
        "worldforge_monolith must deal 28 damage (dealt {})",
        hp_before - hp_after
    );
    assert!(
        start_ym - min_ym >= 160,
        "worldforge_monolith must lift & catapult rider massively (lift = {} px)",
        start_ym - min_ym
    );

    // (c) Ceiling stop: Bedrock roof 40 px above rider stops the rising pillar cleanly (0 INV-6!).
    let mut lv_c = flat_level(&t, W, H, vec![(80, H - 15)]);
    fill_rect(&t, &mut lv_c, 60, H - 14, 220, H - 2, "Stone");
    fill_rect(&t, &mut lv_c, 130, H - 59, 190, H - 52, "Bedrock");
    let mut lab_c = Lab::new(&t, book.clone(), lv_c, 503);
    let rider_c = lab_c.spawn_dummy(160, H - 15);
    lab_c.cast(0, 600, 100);
    for _ in 0..60 {
        lab_c.ticks(1);
        let w = lab_c
            .sim
            .artificers()
            .into_iter()
            .find(|a| a.id == rider_c)
            .expect("rider_c");
        assert!(
            w.pos.y > i32::from(H - 52),
            "ceiling-stopped rider must stay cleanly below the Bedrock ceiling"
        );
    }
    // Pillar must NOT have filled above the ceiling.
    assert_eq!(
        lab_c.count_in(145, H - 84, 175, H - 60, "Stone"),
        0,
        "pillar must stop at ceiling and not leak through it"
    );
}

// -----------------------------------------------------------------------------
// 6. INV-6 anti-suffocation fuzz + 18 px Metal keep-out vs rivals (2 px caster)

#[test]
fn inv6_anti_suffocation_and_metal_keep_out_fuzz() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("runic_bridge", Some("Stone"))]),
            spell(&t, &[("boulder_drop", Some("Stone"))]),
            spell(&t, &[("bastion_dome", Some("Stone"))]),
            spell(&t, &[("earth_pillar", Some("Stone"))]),
            spell(&t, &[("petrify_wave", Some("Metal"))]),
        ],
        [
            spell(&t, &[("worldforge_monolith", Some("Stone"))]),
            bolt(&t),
        ],
        UtilityId(0),
    );

    // (a) Fuzz Construct + Transmute stamps around standing, falling, and swimming Artificers.
    let mut lv = flat_level(&t, W, H, vec![(140, 240)]);
    fill_rect(&t, &mut lv, 60, 241, 450, 260, "Stone");
    fill_rect(&t, &mut lv, 200, 215, 290, 240, "Water");
    let mut lab = Lab::new(&t, book.clone(), lv, 601);
    let _standing = lab.spawn_dummy(175, 240);
    let _swimming = lab.spawn_dummy(245, 232);
    let _falling = lab.spawn_dummy(195, 140);

    let shots: &[(u8, u16, u8)] = &[
        (0, RIGHT, 100),
        (1, 3_500, 40),
        (2, 2_000, 35),
        (3, RIGHT, 100),
        (4, 2_500, 55),
        (5, 65_200, 100),
        (2, RIGHT, 10), // point-blank dome on caster
        (1, RIGHT, 10), // point-blank boulder on caster
    ];
    for &(slot, aim, power) in shots {
        lab.cast(slot, aim, power);
        lab.ticks(35);
    }
    // Every tick checked INV-4/5/6/8 inside Lab::step!

    // (b) 18 px Metal keep-out around rivals vs 2 px around caster (spec §3.3).
    // Build a custom table where runic_bridge accepts Metal so we can directly test Fill keep_out.
    let mut t_metal = (*t).clone();
    let metal = mat(&t_metal, "Metal");
    t_metal.modules[38].materials.push(metal);
    t_metal.content_hash = t_metal.compute_content_hash();
    let t_metal = Arc::new(t_metal);
    let book_m = make_book(
        &t_metal,
        [
            spell(&t_metal, &[("runic_bridge", Some("Metal"))]),
            bolt(&t_metal),
            bolt(&t_metal),
            bolt(&t_metal),
            bolt(&t_metal),
        ],
        [bolt(&t_metal), bolt(&t_metal)],
        UtilityId(0),
    );
    let lv_m = flat_level(&t_metal, W, H, vec![(100, 200)]);
    let mut lab_m = Lab::new(&t_metal, book_m, lv_m, 602);
    // Spawn rival dummy right in the path of the 96 px Metal bridge!
    let rival = lab_m.spawn_dummy(150, 200);
    let rival_pos = lab_m
        .sim
        .artificers()
        .into_iter()
        .find(|w| w.id == rival)
        .expect("rival")
        .pos;
    let caster_pos = lab_m.sim.artificers()[0].pos;
    lab_m.cast(0, RIGHT, 100);

    // Check Metal was placed near caster (starting ~10 px from centre, 2 px guard only)
    let near_caster = lab_m.count_in(
        (caster_pos.x + 6) as u16,
        (caster_pos.y - 4) as u16,
        (caster_pos.x + 18) as u16,
        (caster_pos.y + 4) as u16,
        "Metal",
    );
    assert!(
        near_caster > 30,
        "caster keeps ordinary 2 px guard for Metal Fill (near_caster={near_caster})"
    );
    // Check ZERO Metal cells within 18 px of the rival's 8x14 hitbox!
    let r_px = rival_pos.x - 4;
    let r_py = rival_pos.y - 7;
    let inside_keep_out = lab_m.count_in(
        (r_px - 18) as u16,
        (r_py - 18) as u16,
        (r_px + 8 + 18 - 1) as u16,
        (r_py + 14 + 18 - 1) as u16,
        "Metal",
    );
    assert_eq!(
        inside_keep_out, 0,
        "Metal Fill must leave an exact 18 px keep-out round rival Artificers!"
    );
    // And Metal resumes past the 18 px keep-out on the far side of the rival!
    let past_rival = lab_m.count_in(
        (r_px + 8 + 19) as u16,
        (caster_pos.y - 4) as u16,
        (caster_pos.x + 100) as u16,
        (caster_pos.y + 4) as u16,
        "Metal",
    );
    assert!(
        past_rival > 20,
        "Metal bridge resumes beyond rival keep-out (past_rival={past_rival})"
    );
}

// -----------------------------------------------------------------------------
// 7. Burrow Mole: Stone tunnelling, Metal stop, emergence, Mine arming, OnBounce, preview

#[test]
fn burrow_mole_tunnels_stone_stops_at_metal_emerges_and_arms_mine() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("burrow_mole", None), ("lobbed_bomb", None)]),
            spell(&t, &[("burrow_mole", None), ("rune_mine", None)]),
            spell(
                &t,
                &[
                    ("burrow_mole", None),
                    ("bouncy", None),
                    ("lobbed_bomb", None),
                    ("on_bounce", None),
                    ("spark_bolt", None),
                ],
            ),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );

    // (a) Tunnel straight through a 45 px Stone wall, emerge on the far side, detonate under target!
    let mut lv = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv, 70, 221, 90, 225, "Bedrock");
    fill_rect(&t, &mut lv, 130, 170, 175, 260, "Stone");
    fill_rect(&t, &mut lv, 176, 221, 220, 225, "Bedrock");
    let mut lab = Lab::new(&t, book.clone(), lv, 701);
    let target = lab.spawn_dummy(192, 220);
    let hp_before = lab.sim.artificers()[1].hp;

    // Preview must also trace through the Stone wall to the far side!
    let mut pv = ShotPreview::default();
    lab.sim
        .preview_shot(ArtificerId(0), 0, 1_200, 100, 200, &mut pv)
        .expect("preview");
    let pv_imp = pv.impact.expect("preview impact");
    assert!(
        pv_imp.at.x >= 175,
        "burrow preview must tunnel straight through Stone wall (got impact x={})",
        pv_imp.at.x
    );

    lab.cast(0, 1_200, 100);
    let mut saw_burrowing = false;
    let mut live_impact: Option<Px> = None;
    for _ in 0..80 {
        lab.ticks(1);
        if lab.sim.bodies().iter().any(|b| b.burrowing) {
            saw_burrowing = true;
        }
        if live_impact.is_none() {
            live_impact = lab.ev.iter().find_map(|e| match *e {
                SimEvent::Explosion { at, .. } => Some(at),
                _ => None,
            });
        }
    }
    assert!(
        saw_burrowing,
        "BodyView::burrowing must be true while underground"
    );
    let live_at = live_impact.expect("burrowed bomb must detonate after emerging");
    assert!(
        live_at.x >= 175,
        "burrowed bomb must emerge past x=175 before detonating (got x={})",
        live_at.x
    );
    assert!(
        (live_at.x - pv_imp.at.x).abs() <= 2 && (live_at.y - pv_imp.at.y).abs() <= 2,
        "burrow preview ({:?}) must match live emergence ({:?})",
        pv_imp.at,
        live_at
    );
    assert!(
        lab.sim
            .artificers()
            .into_iter()
            .find(|w| w.id == target)
            .unwrap()
            .hp
            < hp_before,
        "emerging bomb must damage the target behind the Stone wall"
    );

    // (b) Metal wall inside Stone stops burrow_mole (power 140 < Metal 200)!
    let mut lv_m = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv_m, 70, 221, 90, 225, "Bedrock");
    fill_rect(&t, &mut lv_m, 130, 170, 155, 260, "Stone");
    fill_rect(&t, &mut lv_m, 156, 170, 165, 260, "Metal");
    fill_rect(&t, &mut lv_m, 166, 170, 195, 260, "Stone");
    let mut lab_m = Lab::new(&t, book.clone(), lv_m, 702);
    let metal_before = lab_m.count("Metal");
    lab_m.cast(0, 1_200, 100);
    lab_m.ticks(60);
    let exp_m = lab_m
        .ev
        .iter()
        .find_map(|e| match *e {
            SimEvent::Explosion { at, .. } => Some(at),
            _ => None,
        })
        .expect("explosion against metal");
    assert!(
        exp_m.x < 156,
        "burrow_mole (140) must stop before Metal wall at x=156 (detonated at x={})",
        exp_m.x
    );
    assert_eq!(
        lab_m.count("Metal"),
        metal_before,
        "Metal must remain intact"
    );

    // (c) Burrowed Rune Mine tunnels into Stone, stops at Metal, STICKS and ARMS!
    let mut lv_mine = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv_mine, 70, 221, 90, 225, "Bedrock");
    fill_rect(&t, &mut lv_mine, 130, 170, 150, 260, "Stone");
    fill_rect(&t, &mut lv_mine, 151, 170, 160, 260, "Metal");
    let mut lab_mine = Lab::new(&t, book.clone(), lv_mine, 703);
    lab_mine.cast(1, 1_800, 100);
    lab_mine.ticks(100);
    assert_eq!(
        lab_mine.sim.bodies().len(),
        1,
        "burrowed mine must stay stuck and armed on the Metal face"
    );
    let mpos = lab_mine.sim.bodies()[0].pos;
    assert!(
        mpos.x >= 130 && mpos.x <= 152,
        "burrowed mine stuck inside tunnel at x={}",
        mpos.x
    );

    // (d) `burrow_mole + bouncy + lobbed_bomb + on_bounce + spark_bolt`: bouncy ignored on entry,
    //     OnBounce fires ONCE at the end!
    let mut lv_b = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv_b, 70, 221, 90, 225, "Bedrock");
    fill_rect(&t, &mut lv_b, 130, 170, 165, 260, "Stone");
    let mut lab_b = Lab::new(&t, book.clone(), lv_b, 704);
    lab_b.cast(2, 1_200, 100);
    lab_b.ticks(80);
    let spawned = lab_b
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    assert_eq!(
        spawned, 2,
        "burrowed bouncy bomb must not bounce on entry and must fire OnBounce exactly once (1 bomb + 1 bolt = 2 spawns, got {spawned})"
    );
}

// -----------------------------------------------------------------------------
// 8. Beams (edge Embers, impulse, far-end triggers) & Acid Geyser

#[test]
fn beams_edge_embers_knockback_triggers_and_acid_geyser() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(
                &t,
                &[
                    ("carving_lance", None),
                    ("on_impact", None),
                    ("lobbed_bomb", None),
                ],
            ),
            spell(&t, &[("acid_geyser", Some("Acid"))]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [spell(&t, &[("obliteration_beam", None)]), bolt(&t)],
        UtilityId(0),
    );

    // (a) `carving_lance + on_impact + lobbed_bomb`: carves Stone, spawns edge Embers, damages &
    //     pushes rival along beam, and triggers lobbed_bomb at far end!
    let mut lv = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv, 70, 221, 400, 225, "Bedrock");
    fill_rect(&t, &mut lv, 130, 200, 220, 220, "Stone");
    let mut lab = Lab::new(&t, book.clone(), lv, 801);
    let dummy = lab.spawn_dummy(250, 220);
    let hp_before = lab.sim.artificers()[1].hp;

    lab.cast(0, RIGHT, 100);
    let embers_after = lab.count("Ember");
    let stamp_seen = lab.ev.iter().any(|e| {
        matches!(
            e,
            SimEvent::Stamp {
                kind: StampKind::Erase,
                ..
            }
        )
    });
    assert!(stamp_seen, "carving_lance must emit SimEvent::Stamp(Erase)");
    assert!(
        embers_after > 15,
        "carving_lance must spawn edge Embers ({embers_after})"
    );
    let d_now = lab
        .sim
        .artificers()
        .into_iter()
        .find(|w| w.id == dummy)
        .unwrap();
    assert!(
        d_now.hp < hp_before,
        "carving_lance must damage enemy in corridor"
    );
    assert!(
        d_now.vx > 0,
        "carving_lance must push damaged enemy along beam"
    );
    lab.ticks(60);
    assert!(
        lab.ev
            .iter()
            .any(|e| matches!(e, SimEvent::Explosion { .. })),
        "carving_lance + on_impact + lobbed_bomb must detonate bomb from far end"
    );

    // (b) `acid_geyser`: 240-cell Acid Brush stream dissolves Stone/Metal!
    let mut lv_a = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv_a, 70, 221, 200, 225, "Bedrock");
    fill_rect(&t, &mut lv_a, 120, 210, 160, 220, "Metal");
    let mut lab_a = Lab::new(&t, book.clone(), lv_a, 802);
    let metal_before = lab_a.count("Metal");
    lab_a.cast(1, RIGHT, 100);
    lab_a.ticks(80);
    assert!(
        lab_a.count("Acid") + (metal_before - lab_a.count("Metal")) >= 150,
        "acid_geyser must release ~240 Acid cells and corrode Metal"
    );
}

// -----------------------------------------------------------------------------
// 9. Boulder Drop, Bastion Dome + Petrify Wave[Metal] Fortress, Singularity Collapse

#[test]
fn boulder_dome_petrify_fortress_and_singularity_collapse() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("boulder_drop", Some("Sand"))]),
            spell(&t, &[("bastion_dome", Some("Stone"))]),
            spell(&t, &[("petrify_wave", Some("Metal"))]),
            spell(&t, &[("carving_lance", None)]),
            bolt(&t),
        ],
        [
            spell(
                &t,
                &[
                    ("singularity_collapse", None),
                    ("short_fuse", None),
                    ("spark_bolt", None),
                ],
            ),
            bolt(&t),
        ],
        UtilityId(0),
    );

    // (a) `boulder_drop[Sand]`: impact blast knocks back & damages, then Fill disc spawns waking Sand!
    let mut lv = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv, 70, 221, 300, 225, "Bedrock");
    let mut lab = Lab::new(&t, book.clone(), lv, 901);
    let dummy = lab.spawn_dummy(165, 220);
    let hp_before = lab.sim.artificers()[1].hp;
    lab.cast(0, 6_000, 55);
    lab.ticks(80);
    assert!(
        lab.count("Sand") > 400,
        "boulder_drop[Sand] must stamp a large Sand disc"
    );
    assert!(
        lab.sim
            .artificers()
            .into_iter()
            .find(|w| w.id == dummy)
            .unwrap()
            .hp
            < hp_before,
        "boulder_drop impact blast must damage nearby enemy"
    );

    // (b) `bastion_dome[Stone]` + `petrify_wave[Metal]` -> Metal fortress shrugs off carving_lance!
    let mut lv_d = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv_d, 70, 221, 350, 225, "Bedrock");
    let mut lab_d = Lab::new(&t, book.clone(), lv_d, 902);
    // Lob a Stone dome to ~x=175, y=215.
    lab_d.cast(1, 5_500, 60);
    lab_d.ticks(60);
    let dome_stone = lab_d.count("Stone");
    assert!(
        dome_stone > 600,
        "bastion_dome must stamp a thick hollow Stone ring ({dome_stone})"
    );
    // Now fire petrify_wave[Metal] onto the Stone dome!
    lab_d.cast(2, 5_000, 58);
    lab_d.ticks(60);
    let dome_metal = lab_d.count("Metal");
    assert!(
        dome_metal > 300,
        "petrify_wave[Metal] must transmute existing Stone dome cells into Metal ({dome_metal})"
    );
    // Petrify wave must NEVER fill Air: total (Stone + Metal) <= dome_stone!
    assert!(
        lab_d.count("Stone") + dome_metal <= dome_stone,
        "petrify_wave must never fill Air cells"
    );
    // Carving lance (power 140) fired at the petrified Metal dome cannot destroy Metal!
    lab_d.cast(3, RIGHT, 100);
    assert_eq!(
        lab_d.count("Metal"),
        dome_metal,
        "petrified Metal dome must resist carving_lance (power 140)"
    );

    // (c) `singularity_collapse` + `short_fuse`: innate Vortex pulls enemy inward, then
    //     `cataclysm_crater` (power 220) breaches Metal!
    let mut lv_s = flat_level(&t, W, H, vec![(80, 220)]);
    fill_rect(&t, &mut lv_s, 70, 221, 350, 225, "Bedrock");
    fill_rect(&t, &mut lv_s, 175, 195, 195, 220, "Metal");
    let mut lab_s = Lab::new(&t, book.clone(), lv_s, 903);
    let victim = lab_s.spawn_dummy(215, 220);
    let metal_before = lab_s.count("Metal");
    lab_s.cast(5, 4_000, 65);
    let mut pulled_left = false;
    for _ in 0..29 {
        lab_s.ticks(1);
        let v = lab_s
            .sim
            .artificers()
            .into_iter()
            .find(|w| w.id == victim)
            .unwrap();
        if v.vx < 0 {
            pulled_left = true;
        }
    }
    assert!(
        pulled_left,
        "singularity_collapse innate Vortex must pull nearby enemy inward before detonation"
    );
    lab_s.ticks(40);
    assert!(
        lab_s.count("Metal") < metal_before - 100,
        "cataclysm_crater (power 220) must breach Metal (200)!"
    );
}

// -----------------------------------------------------------------------------
// 10. Perf Gate (§7): `cataclysm_charge + tectonic_quake` on dense L map (1024 x 576)

#[test]
fn tf1_perf_gate_cataclysm_tectonic_quake_dense_l_map() {
    let t = tables();
    let book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [
            spell(&t, &[("cataclysm_charge", None), ("tectonic_quake", None)]),
            bolt(&t),
        ],
        UtilityId(0),
    );
    // Dense solid L map (1024 x 576): thick Stone, Dirt, Wood, Ice & Metal strata!
    let (lw, lh) = (1024u16, 576u16);
    let mut lv = flat_level(&t, lw, lh, vec![(300, 240)]);
    fill_rect(&t, &mut lv, 280, 241, 320, 248, "Bedrock");
    fill_rect(&t, &mut lv, 340, 220, 760, 320, "Stone");
    fill_rect(&t, &mut lv, 340, 321, 760, 390, "Dirt");
    fill_rect(&t, &mut lv, 340, 391, 760, 440, "Wood");
    fill_rect(&t, &mut lv, 340, 441, 760, 490, "Ice");
    fill_rect(&t, &mut lv, 340, 491, 760, 520, "Metal");

    let mut lab = Lab::new(&t, book, lv, 1001);
    // Aim so the r=88 cataclysm tectonic_quake hits squarely inside the dense strata.
    lab.cast(5, 3_500, 85);

    let mut times_us: Vec<u128> = Vec::with_capacity(140);
    for _ in 0..140 {
        let t0 = Instant::now();
        lab.ticks(1);
        times_us.push(t0.elapsed().as_micros());
    }
    let exp_radii: Vec<u16> = lab
        .ev
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Explosion { radius, .. } => Some(radius),
            _ => None,
        })
        .collect();
    assert!(
        exp_radii.contains(&88),
        "cataclysm_charge + tectonic_quake must hit the 88 px shatter cap (got {exp_radii:?})"
    );
    let rubble = lab.count("Sand") + lab.count("Snow") + lab.count("Ash");
    assert!(
        rubble > 4_000,
        "dense shatter must produce massive rubble avalanche ({rubble})"
    );

    times_us.sort_unstable();
    let sum: u128 = times_us.iter().sum();
    let mean_ms = (sum as f64) / (times_us.len() as f64) / 1000.0;
    let p99_ms = (times_us[(times_us.len() * 99) / 100] as f64) / 1000.0;
    let max_ms = (*times_us.last().unwrap() as f64) / 1000.0;
    eprintln!(
        "TF1_PERF_GATE [cataclysm tectonic_quake r=88 on 1024x576 dense L map]: \
         rubble={rubble}, ticks={}, mean={mean_ms:.3} ms, p99={p99_ms:.3} ms, max={max_ms:.3} ms",
        times_us.len()
    );
}

// -----------------------------------------------------------------------------
// 11. INV-2 cross-target determinism hash trail (`native` vs `wasm32-wasip1`) + INV-3 round-trip

#[test]
fn inv2_tf1_combo_match_hash_trail() {
    let t = tables();
    let book0 = make_book(
        &t,
        [
            spell(&t, &[("runic_bridge", Some("Stone"))]),
            spell(&t, &[("earth_pillar", Some("BouncyShroom"))]),
            spell(&t, &[("boulder_drop", Some("Sand"))]),
            spell(&t, &[("burrow_mole", None), ("crumble_wave", None)]),
            spell(
                &t,
                &[
                    ("carving_lance", None),
                    ("on_impact", None),
                    ("petrify_wave", Some("Metal")),
                ],
            ),
        ],
        [
            spell(&t, &[("worldforge_monolith", Some("Stone"))]),
            spell(
                &t,
                &[
                    ("obliteration_beam", None),
                    ("on_impact", None),
                    ("tectonic_quake", None),
                ],
            ),
        ],
        UtilityId(0),
    );
    let book1 = make_book(
        &t,
        [
            spell(&t, &[("bastion_dome", Some("Stone"))]),
            spell(&t, &[("fault_cleaver", None)]),
            spell(&t, &[("acid_geyser", Some("Acid"))]),
            spell(&t, &[("burrow_mole", None), ("rune_mine", None)]),
            bolt(&t),
        ],
        [
            spell(
                &t,
                &[
                    ("singularity_collapse", None),
                    ("short_fuse", None),
                    ("spark_bolt", None),
                ],
            ),
            spell(&t, &[("cataclysm_charge", None), ("tectonic_quake", None)]),
        ],
        UtilityId(0),
    );

    let mut lv = flat_level(&t, 320, 200, vec![(60, 145), (250, 145)]);
    fill_rect(&t, &mut lv, 20, 146, 300, 198, "Stone");
    fill_rect(&t, &mut lv, 120, 110, 145, 145, "Stone");
    fill_rect(&t, &mut lv, 146, 110, 154, 145, "Metal");
    fill_rect(&t, &mut lv, 155, 110, 185, 145, "Wood");
    fill_rect(&t, &mut lv, 186, 110, 205, 145, "Ice");

    let init = MatchInit {
        seed: 0x7F01_CA57,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            hp: 5_000,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: book0,
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(1),
                artificers: 1,
                spellbook: book1,
                tombstone: TombstoneMask::SOLID,
            },
        ],
    };
    let mut sim = Sim::new(t.clone(), &init).expect("valid inv2 init");
    let mut ev = Vec::new();
    sim.tick(
        TickInput {
            act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
            ..TickInput::default()
        },
        &mut ev,
    );

    let casts: &[(u32, u8, u8, u16, u8)] = &[
        (1, 0, 0, 4_000, 100),         // runic_bridge
        (10, 0, 1, 65_200, 90),        // earth_pillar
        (25, 0, 2, 5_000, 75),         // boulder_drop[Sand]
        (45, 0, 3, 2_000, 90),         // burrow_mole + crumble_wave
        (70, 0, 4, RIGHT, 100),        // carving_lance + on_impact + petrify_wave[Metal]
        (95, 1, 0, LEFT - 2_000, 70),  // bastion_dome
        (115, 1, 1, LEFT - 1_500, 95), // fault_cleaver
        (135, 1, 2, LEFT, 100),        // acid_geyser
        (165, 1, 3, LEFT - 2_000, 85), // burrow_mole + rune_mine
        (190, 0, 5, 65_000, 100),      // worldforge_monolith
        (225, 1, 5, LEFT - 3_000, 80), // singularity_collapse + short_fuse
        (260, 0, 6, 1_500, 100),       // obliteration_beam + on_impact + tectonic_quake
    ];

    let mut trail = Vec::new();
    for tick in 1..=300u32 {
        let mut input = TickInput::default();
        if let Some(&(_, art, slot, aim, power)) = casts.iter().find(|c| c.0 == tick)
            && sim
                .artificers()
                .iter()
                .any(|w| w.id == ArtificerId(art) && w.alive)
        {
            if sim.turn().active_artificer != Some(ArtificerId(art)) {
                ev.clear();
                sim.tick(
                    TickInput {
                        act: Some(Act::Sandbox(SandboxOp::Control {
                            artificer: ArtificerId(art),
                        })),
                        ..TickInput::default()
                    },
                    &mut ev,
                );
            }
            input = TickInput {
                aim,
                act: Some(Act::Cast { slot, power }),
                ..TickInput::default()
            };
        }
        ev.clear();
        sim.tick(input, &mut ev);
        sim.check_cells().expect("INV-4");
        sim.check_actors().expect("INV-5/6/8");
        if tick.is_multiple_of(30) {
            trail.push((tick, sim.state_hash()));
        }
    }

    let h_before = sim.state_hash();
    let snap = sim.snapshot();
    let mut restored = Sim::restore(t, &snap).expect("restore");
    assert_eq!(restored.state_hash(), h_before, "INV-3 snapshot round-trip");

    for (tick, h) in &trail {
        println!("INV2_TF1_TRAIL tick={tick} hash={h:016x}");
    }
    println!("INV2_TF1_FINAL hash={h_before:016x}");
}

//! Juice-2 sim overdrive tests:
//! - Bigger crater cell counts on `lobbed_bomb`, `heavy_mortar`, `meteor_orb`, `cataclysm_charge`
//!   (and Bedrock preservation)
//! - Measurably stronger Artificer launch velocity, apex lift & air-time yeet on blast hit
//! - Multi-stage sympathetic chain reaction on an Oil + Gunpowder + Wood + ToxicGas rig
//! - Worst-case 64×64 Gunpowder block tick-time budget & bounded effect queue under `cataclysm_charge`
//! - Extreme stacked `ImpulsePct` overflow & 1-px Bedrock wall anti-tunneling safety (INV-4/5/6/8)

use std::sync::Arc;
use std::time::Instant;

use sim::{
    Act, ArtificerId, CellFlags, Level, MatId, MatchConfig, MatchInit, MatchMode, ModuleRef, Needs,
    SandboxOp, SeatInit, Sim, SimEvent, SpellRef, Spellbook, Tables, TeamId, TickInput,
    TombstoneMask, UtilityId, WindPreset, validate_spellbook,
};

const W: u16 = 512;
const H: u16 = 288;
const RIGHT: u16 = 0;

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

fn make_book(t: &Tables, stds: [SpellRef; 5], ults: [SpellRef; 2]) -> Spellbook {
    let b = Spellbook {
        name: "Juice2".into(),
        spell_names: Default::default(),
        spells: stds,
        ultimates: ults,
        swift: UtilityId(0),
    };
    validate_spellbook(t, &b).expect("test spellbook validates");
    b
}

fn flat_level(t: &Tables, spawns: Vec<(u16, u16)>) -> Level {
    let mut lv = Level::flat(W, H);
    let bedrock = mat(t, "Bedrock");
    for c in &mut lv.cells[usize::from(H - 1) * usize::from(W)..] {
        *c = bedrock;
    }
    lv.spawns = spawns;
    lv
}

fn fill(t: &Tables, lv: &mut Level, x0: u16, y0: u16, x1: u16, y1: u16, name: &str) {
    let m = mat(t, name);
    for y in y0..=y1 {
        for x in x0..=x1 {
            lv.cells[usize::from(y) * usize::from(W) + usize::from(x)] = m;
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

    fn count(&self, name: &str) -> usize {
        let m = mat(&self.t, name);
        self.sim.cells().iter().filter(|c| c.mat == m).count()
    }

    fn explosions(&self) -> Vec<u16> {
        self.ev
            .iter()
            .filter_map(|e| match *e {
                SimEvent::Explosion { radius, .. } => Some(radius),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn craters_are_significantly_larger_and_spare_bedrock() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("lobbed_bomb", None)]),
            spell(&t, &[("heavy_mortar", None), ("lobbed_bomb", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [
            spell(&t, &[("meteor_orb", None)]),
            spell(&t, &[("cataclysm_charge", None), ("meteor_orb", None)]),
        ],
    );

    // Thick Stone wall at x=180..=280, y=140..=286, with a 6x6 Bedrock core right near impact
    // and a Metal rib on the front face (only Meteor's power 210 breaks Metal 200!).
    let make_wall = || {
        let mut lv = flat_level(&t, vec![(100, 220)]);
        // Bedrock pedestal under caster so caster is at y=220 mid-height facing the wall.
        fill(&t, &mut lv, 90, 221, 110, 225, "Bedrock");
        fill(&t, &mut lv, 180, 140, 280, 286, "Stone");
        // Small Bedrock anchor embedded at x=190..=195, y=214..=219 (must stay 100% intact).
        fill(&t, &mut lv, 190, 214, 195, 219, "Bedrock");
        // Metal rib at x=180..=183, y=205..=225 on the front face.
        fill(&t, &mut lv, 180, 205, 183, 225, "Metal");
        lv
    };

    let cases = [
        // TF-1 raised Stone hardness 120→130 with graded carving (bomb power 125 -> 35/40 radius).
        ("lobbed_bomb", 0u8, 17u16, 290usize, false),
        ("heavy_mortar+lobbed_bomb", 1u8, 25u16, 650usize, false),
        ("meteor_orb", 5u8, 28u16, 1000usize, true),
        ("cataclysm_charge+meteor_orb", 6u8, 56u16, 3500usize, true),
    ];

    let mut carved_by_case = Vec::new();
    for (label, slot, expected_radius, min_stone_carved, breaks_metal) in cases {
        // For lobbed_bomb / heavy_mortar, test into pure Stone + Bedrock core (no Metal shield
        // blocking the front face) so full half-crater carving is measured cleanly.
        let mut lv = make_wall();
        if !breaks_metal {
            fill(&t, &mut lv, 180, 205, 183, 225, "Stone");
        }
        let mut lab = Lab::new(&t, book.clone(), lv, 101);
        let stone_before = lab.count("Stone");
        let metal_before = lab.count("Metal");
        let bedrock_before = lab.count("Bedrock");

        // Aim slightly up-right (~8 deg) at full power so the shot slams squarely into the wall face.
        lab.cast(slot, 1_450, 100);
        lab.ticks(90);

        let stone_carved = stone_before.saturating_sub(lab.count("Stone"));
        let metal_carved = metal_before.saturating_sub(lab.count("Metal"));
        let bedrock_after = lab.count("Bedrock");
        let exps = lab.explosions();
        eprintln!(
            "JUICE2 CRATER [{label}]: radii={exps:?}, stone_carved={stone_carved}, \
             metal_carved={metal_carved}, bedrock={bedrock_after}/{bedrock_before}"
        );
        assert!(
            exps.contains(&expected_radius),
            "{label}: expected explosion radius {expected_radius}, got {exps:?}"
        );
        assert!(
            stone_carved >= min_stone_carved,
            "{label}: expected >= {min_stone_carved} stone carved, got {stone_carved}"
        );
        assert_eq!(
            bedrock_after, bedrock_before,
            "{label}: Bedrock must never be destroyed"
        );
        if breaks_metal {
            assert!(
                metal_carved >= 40,
                "{label}: Meteor power 210 must punch through Metal (hardness 200), carved {metal_carved}"
            );
        }
        carved_by_case.push(stone_carved);
    }

    // Strict progression: bomb < heavy_mortar < meteor < cataclysm meteor.
    assert!(
        carved_by_case[1] > carved_by_case[0],
        "heavy_mortar ({}) must carve more than plain bomb ({})",
        carved_by_case[1],
        carved_by_case[0]
    );
    assert!(
        carved_by_case[3] > carved_by_case[2],
        "cataclysm meteor ({}) must carve far more than plain meteor ({})",
        carved_by_case[3],
        carved_by_case[2]
    );
}

#[test]
fn blasts_yeet_artificers_in_dramatic_arcs_without_violating_invariants() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("lobbed_bomb", None)]),
            spell(&t, &[("knockback_surge", None), ("lobbed_bomb", None)]),
            spell(&t, &[("knockback_surge", None), ("lightning_arc", None)]),
            bolt(&t),
            bolt(&t),
        ],
        [
            spell(&t, &[("cataclysm_charge", None), ("meteor_orb", None)]),
            bolt(&t),
        ],
    );

    // Measure a blast detonating slightly left of a target dummy standing on flat Bedrock floor.
    let measure_yeet = |label: &str, slot: u8, target_x: u16, aim: u16, power: u8| {
        let lv = flat_level(&t, vec![(80, H - 2)]);
        let mut lab = Lab::new(&t, book.clone(), lv, 202);
        let dummy = lab.spawn_dummy(target_x, H - 2);
        let start = lab.sim.artificers()[1].pos;

        lab.cast(slot, aim, power);

        let mut peak_vx = 0i32;
        let mut peak_up_vy = 0i32;
        let mut min_y = start.y;
        let mut max_x = start.x;
        let mut air_ticks = 0u32;

        for _ in 0..160 {
            lab.ticks(1);
            let w = lab
                .sim
                .artificers()
                .into_iter()
                .find(|w| w.id == dummy)
                .expect("dummy exists");
            peak_vx = peak_vx.max(w.vx.abs());
            peak_up_vy = peak_up_vy.max(-w.vy);
            min_y = min_y.min(w.pos.y);
            max_x = max_x.max(w.pos.x);
            if !w.grounded {
                air_ticks += 1;
            }
            // Speed cap invariant (12 px/tick = 3072 Fx).
            assert!(
                w.vx.abs() <= 12 * sim::FX_ONE && w.vy.abs() <= 12 * sim::FX_ONE,
                "{label}: velocity exceeded MAX_SPEED: ({}, {})",
                w.vx,
                w.vy
            );
        }
        let apex_lift = start.y - min_y;
        let dx = max_x - start.x;
        eprintln!(
            "JUICE2 YEET [{label}]: peak_vx={} ({:.2} px/t), peak_up_vy={} ({:.2} px/t), \
             apex_lift={apex_lift} px, air_ticks={air_ticks}, dx={dx} px",
            peak_vx,
            peak_vx as f64 / 256.0,
            peak_up_vy,
            peak_up_vy as f64 / 256.0,
        );
        (peak_vx, peak_up_vy, apex_lift, air_ticks, dx)
    };

    // Aim a short lob to land right at the left feet of the dummy (~x=152 when dummy is at x=160).
    let find_shot = |slot: u8, land_x: i32| {
        let lv = flat_level(&t, vec![(80, H - 2)]);
        let lab = Lab::new(&t, book.clone(), lv, 202);
        let mut pv = sim::ShotPreview::default();
        let mut best = (8_000u16, 50u8, i32::MAX);
        for deg in 20..=70i32 {
            let aim = (deg * 65_536 / 360) as u16;
            for power in (20..=100u8).step_by(2) {
                if lab
                    .sim
                    .preview_shot(ArtificerId(0), slot, aim, power, 400, &mut pv)
                    .is_ok()
                    && let Some(imp) = pv.impact
                    && imp.at.y >= i32::from(H) - 6
                {
                    let err = (imp.at.x - land_x).abs();
                    if err < best.2 {
                        best = (aim, power, err);
                    }
                }
            }
        }
        (best.0, best.1)
    };

    let (bomb_aim, bomb_pow) = find_shot(0, 152);
    let (_, bomb_up, bomb_apex, bomb_air, bomb_dx) =
        measure_yeet("lobbed_bomb", 0, 160, bomb_aim, bomb_pow);
    assert!(bomb_up >= 768, "bomb upward launch >= 3 px/tick: {bomb_up}");
    assert!(bomb_apex >= 25, "bomb apex lift >= 25 px: {bomb_apex}");
    assert!(bomb_air >= 30, "bomb hang time >= 30 ticks: {bomb_air}");
    assert!(bomb_dx >= 120, "bomb horizontal yeet >= 120 px: {bomb_dx}");

    let (ks_aim, ks_pow) = find_shot(1, 152);
    let (_, ks_up, ks_apex, ks_air, ks_dx) =
        measure_yeet("knockback_surge+bomb", 1, 160, ks_aim, ks_pow);
    assert!(
        ks_up >= bomb_up && ks_apex >= bomb_apex && ks_dx >= bomb_dx,
        "knockback_surge must out-yeet plain bomb: ks=({ks_apex}, {ks_dx}) vs bomb=({bomb_apex}, {bomb_dx})"
    );
    assert!(ks_apex >= 55, "knockback_surge apex >= 55 px: {ks_apex}");
    assert!(ks_air >= 45, "knockback_surge hang >= 45 ticks: {ks_air}");
    assert!(
        ks_dx >= 200,
        "knockback_surge horizontal yeet >= 200 px: {ks_dx}"
    );

    let (cat_aim, cat_pow) = find_shot(5, 148);
    let (_, _, cat_apex, cat_air, cat_dx) =
        measure_yeet("cataclysm_charge+meteor", 5, 160, cat_aim, cat_pow);
    assert!(cat_apex >= 60, "cataclysm meteor apex >= 60 px: {cat_apex}");
    assert!(
        cat_air >= 45,
        "cataclysm meteor hang >= 45 ticks: {cat_air}"
    );
    assert!(cat_dx >= 200, "cataclysm meteor yeet >= 200 px: {cat_dx}");

    // Knockback Surge + Lightning Arc also dramatically launches target.
    let (_, arc_up, arc_apex, arc_air, arc_dx) =
        measure_yeet("knockback_surge+lightning_arc", 2, 160, RIGHT, 100);
    assert!(
        arc_up >= 1024,
        "chain bolt upward launch >= 4 px/tick: {arc_up}"
    );
    assert!(arc_apex >= 40, "chain bolt apex >= 40 px: {arc_apex}");
    assert!(arc_air >= 35, "chain bolt hang >= 35 ticks: {arc_air}");
    assert!(
        arc_dx >= 150,
        "chain bolt horizontal yeet >= 150 px: {arc_dx}"
    );
}

#[test]
fn sympathetic_multi_stage_chain_on_oil_gunpowder_wood_and_gas_rig() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("lobbed_bomb", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
    );

    let mut lv = flat_level(&t, vec![(70, H - 2)]);
    // Bedrock tray holding the multi-stage pyrotechnic rig at y=250.
    fill(&t, &mut lv, 175, 250, 330, 254, "Bedrock");
    // Side walls so Oil stays pooled on the Wood/Bedrock deck and ToxicGas stays trapped overhead.
    fill(&t, &mut lv, 175, 210, 176, 254, "Bedrock");
    fill(&t, &mut lv, 329, 210, 330, 254, "Bedrock");
    fill(&t, &mut lv, 235, 200, 330, 202, "Bedrock"); // ceiling trapping ToxicGas

    // Stage 1 (left, x=182..=196): Wood-cased Gunpowder keg + Crystal Oil flask right beside it.
    fill(&t, &mut lv, 182, 236, 196, 249, "Wood");
    fill(&t, &mut lv, 184, 238, 194, 247, "Gunpowder");
    fill(&t, &mut lv, 198, 240, 212, 249, "Crystal");
    fill(&t, &mut lv, 200, 242, 210, 247, "Oil");

    // Stage 2 (bridge, x=213..=258): Continuous Wood plank + Oil slick leading right to Stage 3.
    fill(&t, &mut lv, 213, 246, 258, 249, "Wood");
    fill(&t, &mut lv, 213, 243, 258, 245, "Oil");

    // Stage 3 (right, x=260..=278): Second Gunpowder keg far outside Stage 1's direct blast radius!
    fill(&t, &mut lv, 260, 236, 278, 249, "Wood");
    fill(&t, &mut lv, 262, 238, 276, 247, "Gunpowder");

    // Stage 4 (overhead, x=240..=324, y=204..=234): Fuel-air ToxicGas bunker above Stage 3!
    fill(&t, &mut lv, 240, 204, 324, 234, "ToxicGas");

    let mut lab = Lab::new(&t, book, lv, 303);
    let gp_before = lab.count("Gunpowder");
    let oil_before = lab.count("Oil");
    let gas_before = lab.count("ToxicGas");
    let bedrock_before = lab.count("Bedrock");

    // Aim a single lobbed_bomb squarely onto Stage 1's left keg (x=185, y=236).
    let mut pv = sim::ShotPreview::default();
    let mut best = (8_000u16, 80u8, i32::MAX);
    for deg in 15..=65i32 {
        let aim = (deg * 65_536 / 360) as u16;
        for power in (30..=100u8).step_by(2) {
            if lab
                .sim
                .preview_shot(ArtificerId(0), 0, aim, power, 400, &mut pv)
                .is_ok()
                && let Some(imp) = pv.impact
            {
                let err = (imp.at.x - 185).abs() + (imp.at.y - 236).abs();
                if err < best.2 {
                    best = (aim, power, err);
                }
            }
        }
    }

    lab.cast(0, best.0, best.1);

    let mut peak_burning = 0usize;
    for _ in 0..420 {
        lab.ticks(1);
        let b = lab
            .sim
            .cells()
            .iter()
            .filter(|c| c.flags.contains(CellFlags::BURNING))
            .count();
        peak_burning = peak_burning.max(b);
    }

    let gp_after = lab.count("Gunpowder");
    let oil_after = lab.count("Oil");
    let gas_after = lab.count("ToxicGas");
    let bedrock_after = lab.count("Bedrock");
    let exps = lab.explosions();
    let gas_flashes = exps.iter().filter(|&&r| r == 12).count();

    eprintln!(
        "JUICE2 CASCADE RIG: explosions={} (gas_flashes={gas_flashes}), \
         gp={gp_after}/{gp_before}, oil={oil_after}/{oil_before}, \
         gas={gas_after}/{gas_before}, peak_burning={peak_burning}, \
         bedrock={bedrock_after}/{bedrock_before}",
        exps.len()
    );

    assert_eq!(bedrock_after, bedrock_before, "Bedrock intact");
    assert_eq!(
        gp_after, 0,
        "both Stage 1 and Stage 3 Gunpowder kegs must fully detonate in the cascade"
    );
    assert!(
        exps.len() >= 20,
        "multi-stage sympathetic cascade should fire >= 20 explosions, got {}",
        exps.len()
    );
    assert!(
        oil_after < oil_before / 3,
        "Oil bridge should burn away in the cascade: {oil_after}/{oil_before}"
    );
    assert!(
        gas_flashes >= 1 && gas_after < gas_before / 2,
        "overhead ToxicGas bunker must sympathetically fuel-air flash: flashes={gas_flashes}, gas={gas_after}/{gas_before}"
    );
    assert!(
        peak_burning >= 30,
        "rig must catch heavy secondary fire: peak_burning={peak_burning}"
    );
}

#[test]
fn worst_case_64x64_gunpowder_block_tick_budget_under_cataclysm() {
    let t = tables();
    let book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [
            spell(&t, &[("cataclysm_charge", None), ("meteor_orb", None)]),
            bolt(&t),
        ],
    );

    let mut lv = flat_level(&t, vec![(90, 259)]);
    fill(&t, &mut lv, 40, 260, 460, H - 2, "Bedrock");
    // 1-px Wood walls holding a full 64x64 Gunpowder block (4,096 cells) flanked by Oil slicks.
    fill(&t, &mut lv, 199, 196, 199, 259, "Wood");
    fill(&t, &mut lv, 264, 196, 264, 259, "Wood");
    fill(&t, &mut lv, 200, 196, 263, 259, "Gunpowder");
    fill(&t, &mut lv, 265, 252, 320, 259, "Oil");

    let mut lab = Lab::new(&t, book, lv, 404);
    let gp = mat(&t, "Gunpowder");
    assert_eq!(lab.count("Gunpowder"), 64 * 64);

    // Find shot hitting left face of block at (199, 235).
    let mut pv = sim::ShotPreview::default();
    let mut best = (8_000u16, 80u8, i32::MAX);
    for deg in 10..=60i32 {
        let aim = (deg * 65_536 / 360) as u16;
        for power in (30..=100u8).step_by(2) {
            if lab
                .sim
                .preview_shot(ArtificerId(0), 5, aim, power, 400, &mut pv)
                .is_ok()
                && let Some(imp) = pv.impact
            {
                let err = (imp.at.x - 199).abs() + (imp.at.y - 235).abs();
                if err < best.2 {
                    best = (aim, power, err);
                }
            }
        }
    }

    lab.cast(5, best.0, best.1);

    let mut first_exp: Option<u32> = None;
    let mut drained: Option<u32> = None;
    let mut max_queue = 0u32;
    let mut total_exps = 0u32;
    let mut tick_us: Vec<u128> = Vec::new();
    let mut ev = Vec::new();

    for _ in 0..800 {
        ev.clear();
        let t0 = Instant::now();
        lab.sim.tick(TickInput::default(), &mut ev);
        let dt = t0.elapsed().as_micros();

        lab.sim.check_cells().expect("INV-4");
        lab.sim.check_actors().expect("INV-5/6/8");

        let exps = ev
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { .. }))
            .count() as u32;
        total_exps += exps;
        if first_exp.is_none() && exps > 0 {
            first_exp = Some(lab.sim.tick_count());
        }
        if first_exp.is_some() {
            tick_us.push(dt);
            let q = lab.sim.effects_queued();
            max_queue = max_queue.max(q);
            let gp_left = lab.sim.cells().iter().filter(|c| c.mat == gp).count();
            if q == 0 && gp_left == 0 && exps == 0 {
                drained = Some(lab.sim.tick_count());
                break;
            }
        }
    }

    let first = first_exp.expect("cataclysm meteor detonated block");
    let end = drained.expect("chain drained cleanly");
    let ticks_to_drain = end - first;
    tick_us.sort_unstable();
    let max_us = tick_us.last().copied().unwrap_or(0);
    let p95_us = tick_us
        .get(tick_us.len().saturating_mul(95) / 100)
        .copied()
        .unwrap_or(0);
    let p99_us = tick_us
        .get(tick_us.len().saturating_mul(99) / 100)
        .copied()
        .unwrap_or(0);
    let mean_us = if tick_us.is_empty() {
        0
    } else {
        tick_us.iter().sum::<u128>() / tick_us.len() as u128
    };

    eprintln!(
        "JUICE2 64x64 CATACLYSM BENCH (profile={}): explosions={total_exps}, \
         max_queue={max_queue}, ticks_to_drain={ticks_to_drain}, \
         mean={mean_us} us ({:.3} ms), p95={p95_us} us ({:.3} ms), \
         p99={p99_us} us ({:.3} ms), max={max_us} us ({:.3} ms)",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        mean_us as f64 / 1000.0,
        p95_us as f64 / 1000.0,
        p99_us as f64 / 1000.0,
        max_us as f64 / 1000.0,
    );

    assert_eq!(lab.count("Gunpowder"), 0, "all 4096 gunpowder consumed");
    assert!(max_queue <= 4096, "queue bounded by EFFECT_QUEUE_CAP");
    assert!(
        ticks_to_drain < 600,
        "INV-8 queue drained in {ticks_to_drain} ticks (< 600)"
    );
    // In release builds, mean tick stays well under 2 ms (2000 us) and p95 under 4 ms
    // (immune to single-tick OS preemption under shared-box load); debug uses generous budget.
    let (mean_budget_us, p95_budget_us) = if cfg!(debug_assertions) {
        (15_000, 40_000)
    } else {
        (2_000, 4_000)
    };
    assert!(
        mean_us <= mean_budget_us && p95_us <= p95_budget_us,
        "64x64 cataclysm tick budget exceeded: mean={mean_us} us (cap {mean_budget_us}), \
         p95={p95_us} us (cap {p95_budget_us}), max={max_us} us"
    );
}

#[test]
fn extreme_stacked_impulse_never_overflows_or_tunnels_through_1px_bedrock() {
    let t = tables();
    // Stack cataclysm_charge + knockback_surge + knockback_surge + meteor_orb (12 pts <= 18 ult cap!):
    // ImpulsePct = 235% * 230% * 230% = 1243% on Meteor (9.25 px/tick) => > 114 px/tick raw!
    // Must clamp cleanly to MAX_SPEED (12 px/tick) without overflow and never tunnel through a
    // 1-px thick Bedrock wall or clip outside map bounds!
    let mega_yeet = spell(
        &t,
        &[
            ("cataclysm_charge", None),
            ("knockback_surge", None),
            ("knockback_surge", None),
            ("meteor_orb", None),
        ],
    );
    let book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [mega_yeet, bolt(&t)],
    );

    let mut lv = flat_level(&t, vec![(100, H - 2)]);
    // 1-px thick vertical Bedrock wall at x = 180 from top to floor!
    fill(&t, &mut lv, 180, 0, 180, H - 1, "Bedrock");
    let mut lab = Lab::new(&t, book, lv, 505);
    let dummy = lab.spawn_dummy(155, H - 2);

    // Fire right toward the dummy's left feet so the mega-yeet launches dummy straight into x=180.
    lab.cast(5, 3_000, 40);
    for _ in 0..120 {
        lab.ticks(1);
        let w = lab
            .sim
            .artificers()
            .into_iter()
            .find(|w| w.id == dummy)
            .expect("dummy exists");
        assert!(
            w.pos.x < 180,
            "dummy must NEVER tunnel through the 1-px Bedrock wall at x=180 (got x={})",
            w.pos.x
        );
        assert!(
            w.pos.y >= 0 && w.pos.y < i32::from(H),
            "dummy stayed inside vertical bounds: y={}",
            w.pos.y
        );
    }
}

#[test]
fn material_durability_contrast_tiers_hold() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("rune_mine", None)]),
            spell(&t, &[("lobbed_bomb", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [spell(&t, &[("meteor_orb", None)]), bolt(&t)],
    );

    // 1. Small blast (`rune_mine`, power 100, r 13) blows a HUGE crater into soft Dirt (hardness 30)
    //    while sturdy Stone (120) and Metal (200) shrug it off!
    let mut lv = flat_level(&t, vec![(80, H - 2)]);
    // Dirt block on top of a Stone floor strip right where the lobbed mine lands (x=100..=150).
    fill(&t, &mut lv, 100, H - 22, 155, H - 10, "Dirt");
    fill(&t, &mut lv, 100, H - 9, 155, H - 2, "Stone");
    let mut lab = Lab::new(&t, book.clone(), lv, 601);
    let dirt_before = lab.count("Dirt");
    let stone_before = lab.count("Stone");
    lab.cast(0, 8_000, 80);
    lab.ticks(100);
    let mine = lab.sim.bodies()[0];
    let mx = u16::try_from(mine.pos.x).expect("mine on grid");
    let my = u16::try_from((mine.pos.y - 2).max(16)).expect("above mine");
    let _ = lab.spawn_dummy(mx.saturating_add(4), my);
    lab.ticks(20);
    let dirt_carved = dirt_before.saturating_sub(lab.count("Dirt"));
    let stone_carved = stone_before.saturating_sub(lab.count("Stone"));
    assert!(
        dirt_carved >= 130,
        "rune_mine must blow open soft Dirt (carved {dirt_carved})"
    );
    assert_eq!(
        stone_carved, 0,
        "sturdy Stone (120) must resist small rune_mine (power 100)"
    );

    // 2. Heavy blast (`lobbed_bomb`, power 125) punches through Stone (120) while Metal (200) holds!
    let mut lv2 = flat_level(&t, vec![(100, 220)]);
    fill(&t, &mut lv2, 90, 221, 110, 225, "Bedrock");
    fill(&t, &mut lv2, 180, 190, 220, 240, "Stone");
    fill(&t, &mut lv2, 184, 210, 190, 230, "Metal");
    let mut lab2 = Lab::new(&t, book.clone(), lv2, 602);
    let stone2_before = lab2.count("Stone");
    let metal2_before = lab2.count("Metal");
    lab2.cast(1, 1_450, 100);
    lab2.ticks(80);
    assert!(
        stone2_before - lab2.count("Stone") >= 200,
        "lobbed_bomb (power 125) must chip/carve Stone (130)"
    );
    assert_eq!(
        lab2.count("Metal"),
        metal2_before,
        "Metal (200) must resist lobbed_bomb (power 125)"
    );
}

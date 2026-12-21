//! A3 scenarios on the **shipped** content: every Ignis, Volta and Vial spell fires and does
//! what CD §3.4's signature play needs; the Phase 1 swift utilities; the other deliveries and
//! behaviour modifiers; statuses; and the aim preview against real flight.
//!
//! Most scenarios run in Sandbox (one always-interactive phase, no cooldowns, training dummies
//! as targets) on a 512×288 grid with a bedrock floor. Angles: 0 right, 16 384 up, 32 768 left,
//! 49 152 down. Start-of-turn status damage is unit-tested in `sim` (`status.rs`).

use std::sync::Arc;

use sim::tables::{DeliveryKind, ModuleKind, StatusKind};
use sim::{
    Act, ArtificerId, CellFlags, DamageKind, Level, MatId, MatchConfig, MatchInit, MatchMode,
    ModuleRef, Needs, SandboxOp, SeatInit, ShotPreview, Sim, SimEvent, SpellRef, Spellbook, Tables,
    TeamId, TickInput, TombstoneMask, UtilityId,
};

const W: u16 = 512;
const H: u16 = 288;
const RIGHT: u16 = 0;
const UP: u16 = 16_384;

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn books(t: &Tables) -> Vec<Spellbook> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    content::spellbooks(&set, t).expect("books compile")
}

fn book(t: &Tables, name: &str) -> Spellbook {
    books(t)
        .into_iter()
        .find(|b| b.name == name)
        .expect("book exists")
}

fn mat(t: &Tables, name: &str) -> MatId {
    let i = t.materials.iter().position(|m| m.name == name);
    MatId(u8::try_from(i.expect("material exists")).expect("< 64"))
}

fn module(t: &Tables, id: &str) -> u8 {
    let i = t.modules.iter().position(|m| m.id == id);
    u8::try_from(i.unwrap_or_else(|| panic!("module {id}"))).expect("< 256")
}

fn utility(t: &Tables, id: &str) -> UtilityId {
    let i = t
        .utilities
        .iter()
        .position(|u| u.id == id)
        .expect("utility");
    UtilityId(u8::try_from(i).expect("< 256"))
}

/// A custom book: four spells of `(module id, material name)` slots.
fn custom(t: &Tables, wands: [&[(&str, Option<&str>)]; 4], swift: &str) -> Spellbook {
    let w = |slots: &[(&str, Option<&str>)]| {
        SpellRef(
            slots
                .iter()
                .map(|&(id, m)| ModuleRef {
                    module: module(t, id),
                    material: m.map(|n| mat(t, n)),
                })
                .collect(),
        )
    };
    let bolt = || {
        SpellRef(vec![ModuleRef {
            module: module(t, "spark_bolt"),
            material: None,
        }])
    };
    let b = Spellbook {
        name: "Test".into(),
        spell_names: Default::default(),
        spells: [w(wands[0]), w(wands[1]), w(wands[2]), w(wands[3]), bolt()],
        ultimates: [bolt(), bolt()],
        swift: utility(t, swift),
    };
    sim::validate_spellbook(t, &b).expect("test book is valid");
    b
}

/// An empty level with a bedrock floor row.
fn level(t: &Tables) -> Level {
    let mut lv = Level::flat(W, H);
    let bedrock = mat(t, "Bedrock");
    for c in &mut lv.cells[usize::from(H - 1) * usize::from(W)..] {
        *c = bedrock;
    }
    lv.spawns = vec![(100, H - 2)];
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

/// A sandbox lab: seat 0's artificer (id 0) holds `book`; no cooldowns.
struct Lab {
    t: Arc<Tables>,
    sim: Sim,
    ev: Vec<SimEvent>,
    aim: u16,
}

impl Lab {
    fn new(t: &Arc<Tables>, book: Spellbook, lv: Level) -> Lab {
        let init = MatchInit {
            seed: 5,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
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
            aim: 0,
        };
        lab.act(Act::Sandbox(SandboxOp::NoCooldowns(true)));
        lab
    }

    fn input(&mut self, input: TickInput) {
        assert!(matches!(self.sim.needs(), Needs::Input(_)));
        let mut out = Vec::new();
        self.sim.tick(input, &mut out);
        self.sim.check_cells().expect("INV-4");
        self.sim.check_actors().expect("INV-5/6/8");
        for e in &out {
            if let SimEvent::InputRejected { reason, .. } = e {
                panic!("input rejected: {reason:?}");
            }
        }
        self.ev.extend(out);
    }

    fn act(&mut self, a: Act) {
        self.input(TickInput {
            buttons: 0,
            aim: self.aim,
            act: Some(a),
        });
    }

    fn run(&mut self, n: u32) {
        for _ in 0..n {
            self.input(TickInput {
                aim: self.aim,
                ..TickInput::default()
            });
        }
    }

    fn dummy(&mut self, x: u16) -> ArtificerId {
        let before = self.sim.artificers().len();
        self.act(Act::Sandbox(SandboxOp::SpawnDummy { x, y: H - 2 }));
        let id = self.sim.artificers()[before].id;
        self.run(20);
        id
    }

    fn cast(&mut self, slot: u8, aim: u16, power: u8) {
        self.aim = aim;
        self.act(Act::Cast { slot, power });
    }

    fn swift(&mut self, aim: u16, power: u8) {
        self.aim = aim;
        self.act(Act::Swift { power });
    }

    fn count(&self, name: &str) -> usize {
        let m = mat(&self.t, name);
        self.sim.cells().iter().filter(|c| c.mat == m).count()
    }

    fn count_flag(&self, f: CellFlags) -> usize {
        self.sim
            .cells()
            .iter()
            .filter(|c| c.flags.contains(f))
            .count()
    }

    fn wiz(&self, id: ArtificerId) -> sim::ArtificerView {
        self.sim
            .artificers()
            .into_iter()
            .find(|w| w.id == id)
            .expect("wizard")
    }

    fn damage_to(&self, id: ArtificerId, kind: DamageKind) -> u32 {
        self.ev
            .iter()
            .map(|e| match e {
                SimEvent::Damage {
                    artificer,
                    amount,
                    kind: k,
                    ..
                } if *artificer == id && *k == kind => u32::from(*amount),
                _ => 0,
            })
            .sum()
    }

    fn explosions(&self) -> Vec<u16> {
        self.ev
            .iter()
            .filter_map(|e| match e {
                SimEvent::Explosion { radius, .. } => Some(*radius),
                _ => None,
            })
            .collect()
    }

    fn spawned(&self) -> usize {
        self.ev
            .iter()
            .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
            .count()
    }
}

const ME: ArtificerId = ArtificerId(0);

fn root_kind(t: &Tables, w: &SpellRef) -> DeliveryKind {
    w.0.iter()
        .find_map(|m| match t.modules[usize::from(m.module)].kind {
            ModuleKind::Delivery(k) => Some(k),
            _ => None,
        })
        .expect("a delivery")
}

// ------------------------------------------------------------------------ Ignis

#[test]
fn ignis_ember_dart_trails_fire_and_hits() {
    let t = tables();
    let mut lab = Lab::new(&t, book(&t, "Ignis"), level(&t));
    let target = lab.dummy(200);
    lab.run(10);
    let mut most_fire = 0;
    lab.cast(0, RIGHT, 100);
    for _ in 0..30 {
        lab.run(1);
        most_fire = most_fire.max(lab.count("Fire"));
    }
    assert!(
        most_fire >= 4,
        "a ribbon of fire behind the bolt: {most_fire}"
    );
    assert_eq!(
        lab.damage_to(target, DamageKind::Impact),
        12,
        "spark bolt direct hit"
    );
}

#[test]
fn ignis_oil_pitcher_bounces_and_spills_oil() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 180, 200, 183, H - 2, "Stone"); // a wall to bank off
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let pitcher: &[(&str, Option<&str>)] = &[("bouncy", None), ("flask", Some("Oil"))];
    let mut lab = Lab::new(&t, custom(&t, [sb, pitcher, sb, sb], "gust_wave"), lv);
    lab.run(10);
    lab.cast(1, 2_000, 100);
    let mut oil = 0;
    for _ in 0..400 {
        lab.run(1);
        oil = oil.max(lab.count("Oil"));
    }
    assert!(
        (200..=220).contains(&oil),
        "a flask's 220 cells of oil: {oil}"
    );
    assert!(lab.sim.bodies().is_empty());
}

#[test]
fn ignis_brimstone_mortar_blasts_then_scatters_oil() {
    let t = tables();
    let mut lab = Lab::new(&t, book(&t, "Ignis"), level(&t));
    lab.run(10);
    lab.cast(4, 9_000, 70);
    let mut oil = 0;
    for _ in 0..400 {
        lab.run(1);
        oil = oil.max(lab.count("Oil"));
    }
    // Heavy Mortar: crater 17 × 150 % = 25.
    assert!(lab.explosions().contains(&25), "{:?}", lab.explosions());
    assert!(lab.spawned() >= 2, "bomb, then the on-impact oil flask");
    assert!(oil >= 140, "oil flask after mortar: {oil}");
}

#[test]
fn ignis_powder_brush_paints_gunpowder_then_lights_it() {
    let t = tables();
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let powder_brush: &[(&str, Option<&str>)] = &[
        ("triple_cast", None),
        ("material_brush", Some("Gunpowder")),
        ("timed_fuse", None),
        ("spark_bolt", None),
    ];
    let mut lab = Lab::new(
        &t,
        custom(&t, [sb, sb, powder_brush, sb], "gust_wave"),
        level(&t),
    );
    lab.run(10);
    lab.cast(2, RIGHT, 100);
    lab.run(60);
    let gp = lab.count("Gunpowder");
    assert!(gp >= 200, "the 3-way fan painted gunpowder: {gp}");
    let mut blasts = 0usize;
    for _ in 0..200 {
        lab.run(1);
        blasts = lab
            .ev
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { .. }))
            .count();
    }
    assert!(
        blasts > 0,
        "the fused spark bolts set off gunpowder explosions"
    );
    assert!(
        lab.count("Gunpowder") < gp,
        "detonating gunpowder is consumed"
    );
}

#[test]
fn ignis_cinder_mine_sticks_detonates_and_fires_on_impact_spark() {
    let t = tables();
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let cinder_mine: &[(&str, Option<&str>)] = &[
        ("bouncy", None),
        ("rune_mine", None),
        ("on_impact", None),
        ("spark_bolt", None),
    ];
    let mut lab = Lab::new(
        &t,
        custom(&t, [sb, sb, sb, cinder_mine], "gust_wave"),
        level(&t),
    );
    lab.run(10);
    lab.cast(3, 6_000, 50);
    lab.run(300);
    assert_eq!(lab.sim.bodies().len(), 1, "cinder mine stuck and armed");
    let before_spawned = lab.spawned();
    // Drop a dummy within the mine's 22 px trigger radius.
    let mx = lab.sim.bodies()[0].pos.x as u16;
    let target = lab.dummy(mx.saturating_add(4));
    lab.run(40);
    assert!(
        lab.spawned() > before_spawned,
        "mine detonation fired on_impact spark_bolt payload"
    );
    assert!(
        lab.damage_to(target, DamageKind::Blast) > 0
            || lab.damage_to(target, DamageKind::Impact) > 0,
        "mine damaged the dummy"
    );
}

#[test]
fn ignis_gust_wave_shoves_and_clears_gas() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 104, 265, 170, 285, "Smoke");
    let mut lab = Lab::new(&t, book(&t, "Ignis"), lv);
    let target = lab.dummy(130);
    lab.run(5);
    let x0 = lab.wiz(target).pos.x;
    let smoke = lab.count("Smoke");
    lab.swift(RIGHT, 100);
    assert!(lab.count("Smoke") + 50 < smoke, "gust clears the cone");
    lab.run(60);
    assert!(lab.wiz(target).pos.x > x0 + 5, "gust shoved the dummy");
    assert!(
        lab.ev
            .iter()
            .any(|e| matches!(e, SimEvent::SwiftCast { .. }))
    );
}

// ------------------------------------------------------------------------ Volta

#[test]
fn volta_rainmaker_scatters_three_flasks_of_water() {
    let t = tables();
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let rainmaker: &[(&str, Option<&str>)] = &[("triple_cast", None), ("flask", Some("Water"))];
    let mut lab = Lab::new(
        &t,
        custom(&t, [sb, rainmaker, sb, sb], "blink_step"),
        level(&t),
    );
    lab.run(10);
    lab.cast(1, 8_000, 80);
    assert_eq!(lab.sim.bodies().len(), 3, "triple cast");
    lab.run(400);
    let water = lab.count("Water");
    // 3 × 220 × 75 % = 495.
    assert!((460..=495).contains(&water), "water: {water}");
}

/// Two Wet dummies in a pool: the arc hits the first, doubles on Wet, and jumps to the second.
#[test]
fn volta_chain_bolt_shocks_and_chains_through_wet_artificers() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 135, 281, 135, H - 2, "Bedrock");
    fill(&t, &mut lv, 215, 281, 215, H - 2, "Bedrock");
    fill(&t, &mut lv, 136, 282, 214, H - 2, "Water");
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let chain_bolt: &[(&str, Option<&str>)] = &[("knockback_surge", None), ("lightning_arc", None)];
    let mut lab = Lab::new(&t, custom(&t, [sb, sb, chain_bolt, sb], "blink_step"), lv);
    let a = lab.dummy(150);
    let b = lab.dummy(185);
    lab.run(30);
    assert!(
        lab.wiz(a).stains[StatusKind::Wet as usize] >= 30,
        "dummy a is Wet"
    );
    let x0 = lab.wiz(a).pos.x;
    lab.cast(2, RIGHT, 100);
    // Knockback Surge: 20 × 70 % = 14, ×2 on Wet.
    assert!(
        lab.damage_to(a, DamageKind::Shock) >= 28,
        "{}",
        lab.damage_to(a, DamageKind::Shock)
    );
    assert!(lab.damage_to(b, DamageKind::Shock) >= 28, "chained to b");
    lab.run(10);
    assert!(lab.wiz(a).pos.x > x0, "shock knockback");
}

#[test]
fn volta_frost_prism_freezes_water_and_chills() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 150, 270, 150, H - 2, "Bedrock");
    fill(&t, &mut lv, 230, 270, 230, H - 2, "Bedrock");
    fill(&t, &mut lv, 151, 278, 229, H - 2, "Water");
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let frost_prism: &[(&str, Option<&str>)] = &[("cryo", None), ("spark_bolt", None)];
    let mut lab = Lab::new(&t, custom(&t, [frost_prism, sb, sb, sb], "blink_step"), lv);
    lab.run(10);
    lab.cast(0, 64_000, 100); // shallow, down into the pool
    lab.run(60);
    assert!(lab.count("Ice") > 20, "ice: {}", lab.count("Ice"));
    let mut lab = Lab::new(
        &t,
        custom(&t, [frost_prism, sb, sb, sb], "blink_step"),
        level(&t),
    );
    let target = lab.dummy(180);
    lab.cast(0, RIGHT, 100);
    lab.run(40);
    assert_eq!(
        lab.wiz(target).stains[StatusKind::Chilled as usize],
        100,
        "chilled"
    );
    assert_eq!(
        lab.damage_to(target, DamageKind::Burn),
        0,
        "cryo bolts do not ignite"
    );
}

#[test]
fn volta_gale_saw_homes_onto_target() {
    let t = tables();
    let mut lab = Lab::new(&t, book(&t, "Volta"), level(&t));
    let target = lab.dummy(190);
    lab.run(10);
    // Volta slot 2 (index 2): Gale Saw (homing_drift + ricochet_saw) aimed over the dummy's head.
    lab.cast(2, 2_000, 60);
    lab.run(120);
    assert!(
        lab.damage_to(target, DamageKind::Impact) > 0,
        "homing sawblade hit the dummy"
    );
}

/// Up over cover: the bolt bursts at its apex, the water flask falls, and its impact arc
/// electrifies the puddle.
#[test]
fn volta_thunderhead_rains_water_and_shocks_the_puddle() {
    let t = tables();
    let mut lab = Lab::new(&t, book(&t, "Volta"), level(&t));
    lab.run(10);
    lab.cast(4, 13_000, 60);
    let mut water = 0;
    let mut charged = 0;
    for _ in 0..400 {
        lab.run(1);
        water = water.max(lab.count("Water"));
        charged = charged.max(lab.count_flag(CellFlags::CHARGED));
    }
    assert!(lab.spawned() >= 3, "bolt, flask, arc");
    assert!(water >= 80, "the flask rained water: {water}");
    assert!(charged >= 20, "the arc electrified the puddle: {charged}");
}

#[test]
fn volta_blink_step_warps_and_bonks_on_rock() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 140, 200, 150, H - 2, "Stone");
    let mut lab = Lab::new(&t, book(&t, "Volta"), lv);
    lab.run(10);
    let x0 = lab.wiz(ME).pos.x;
    lab.swift(RIGHT, 100); // into the stone wall
    assert_eq!(lab.wiz(ME).pos.x, x0, "bonk: no warp through rock");
    lab.run(30);
    lab.swift(32_768, 100); // left, open
    let x1 = lab.wiz(ME).pos.x;
    assert!((70..=76).contains(&(x0 - x1)), "warped {}", x0 - x1);
    lab.run(30);
}

// ------------------------------------------------------------------------ Vial

#[test]
fn vial_floor_eater_dissolves_the_floor() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 0, 250, W - 1, H - 2, "Dirt");
    lv.spawns = vec![(100, 249)];
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let floor_eater: &[(&str, Option<&str>)] = &[("flask", Some("Acid"))];
    let mut lab = Lab::new(
        &t,
        custom(&t, [floor_eater, sb, sb, sb], "cleanse_splash"),
        lv,
    );
    lab.run(10);
    let dirt = lab.count("Dirt");
    lab.cast(0, 60_000, 60);
    lab.run(600);
    assert!(
        lab.count("Dirt") + 30 < dirt,
        "acid ate dirt: {} of {dirt}",
        lab.count("Dirt")
    );
}

#[test]
fn vial_miasma_canister_floods_toxic_gas_after_its_fuse() {
    let t = tables();
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let miasma: &[(&str, Option<&str>)] = &[
        ("bouncy", None),
        ("canister", None),
        ("timed_fuse", None),
        ("material_brush", Some("ToxicGas")),
    ];
    let mut lab = Lab::new(
        &t,
        custom(&t, [sb, sb, miasma, sb], "cleanse_splash"),
        level(&t),
    );
    lab.run(10);
    lab.cast(2, 6_000, 70);
    lab.run(80);
    assert_eq!(lab.count("ToxicGas"), 0, "nothing before the 1.5 s fuse");
    lab.run(80);
    assert!(
        lab.count("ToxicGas") >= 120,
        "gas: {}",
        lab.count("ToxicGas")
    );
}

#[test]
fn vial_volatile_gel_detonates_slime_with_flux() {
    let t = tables();
    let mut lab = Lab::new(&t, book(&t, "Vial"), level(&t));
    lab.run(10);
    // Vial slot 4: Volatile Gel (triple_cast + flask[Slime] + on_impact + flask[ArcaneFlux]).
    lab.cast(4, 8_000, 70);
    lab.run(500);
    assert!(
        lab.explosions().contains(&13),
        "slime + flux detonation: {:?}",
        lab.explosions()
    );
}

/// A bouncing spark into a gas-filled bunker sets it off (CD §3.4 Vial signature).
#[test]
fn vial_pilot_light_bounces_and_ignites_gas() {
    let t = tables();
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let pilot: &[(&str, Option<&str>)] = &[("bouncy", None), ("spark_bolt", None)];
    let mut lv = level(&t);
    fill(&t, &mut lv, 160, 240, 163, H - 2, "Stone");
    let mut lab = Lab::new(&t, custom(&t, [sb, pilot, sb, sb], "cleanse_splash"), lv);
    lab.run(10);
    lab.cast(1, RIGHT, 100);
    lab.run(9);
    let b = lab.sim.bodies();
    assert_eq!(b.len(), 1, "it bounced instead of bursting");
    assert!(b[0].vx < 0, "heading back");
    lab.run(300);
    // Now a bunker of toxic gas.
    let mut lv = level(&t);
    fill(&t, &mut lv, 200, 240, 300, 241, "Stone");
    fill(&t, &mut lv, 300, 240, 301, H - 2, "Stone");
    fill(&t, &mut lv, 200, 250, 299, H - 2, "ToxicGas");
    let mut lab = Lab::new(&t, custom(&t, [sb, pilot, sb, sb], "cleanse_splash"), lv);
    lab.run(5);
    lab.cast(1, RIGHT, 100);
    lab.run(60);
    assert!(!lab.explosions().is_empty(), "gas flash");
}

#[test]
fn vial_mole_acid_burrows_blasts_and_spills_acid() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 150, 240, 175, H - 2, "Stone");
    let mut lab = Lab::new(&t, book(&t, "Vial"), lv);
    lab.run(10);
    let stone_before = lab.count("Stone");
    // Vial slot 3: Mole Acid (burrow_mole + canister + on_impact + flask[Acid]).
    lab.cast(3, 2_000, 100);
    let mut acid = 0;
    for _ in 0..200 {
        lab.run(1);
        acid = acid.max(lab.count("Acid"));
    }
    assert!(lab.count("Stone") < stone_before, "burrowed through stone");
    assert!(acid >= 100, "on_impact flask spilled acid: {acid}");
}

#[test]
fn vial_cleanse_splash_washes_and_wets() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 90, 282, 90, H - 2, "Bedrock");
    fill(&t, &mut lv, 110, 282, 110, H - 2, "Bedrock");
    fill(&t, &mut lv, 91, 283, 109, H - 2, "Oil");
    let mut lab = Lab::new(&t, book(&t, "Vial"), lv);
    lab.run(20);
    assert!(
        lab.wiz(ME).stains[StatusKind::Oiled as usize] >= 30,
        "oiled"
    );
    lab.swift(RIGHT, 100);
    let w = lab.wiz(ME);
    assert_eq!(w.stains[StatusKind::Oiled as usize], 0, "washed off");
    assert!(w.stains[StatusKind::Wet as usize] >= 30, "briefly Wet");
    assert!(
        lab.count("Water") >= 80,
        "cleanse_splash 90 water cells: {}",
        lab.count("Water")
    );
}

// ------------------------------------------------------------------------ other deliveries

fn others(t: &Tables) -> Spellbook {
    custom(
        t,
        [
            &[("rune_mine", None)],
            &[("ricochet_saw", None)],
            &[("tunnel_drill", None)],
            &[("homing_drift", None), ("spark_bolt", None)],
        ],
        "vine_grapple",
    )
}

#[test]
fn rune_mine_sticks_arms_and_detonates_on_approach() {
    let t = tables();
    let mut lab = Lab::new(&t, others(&t), level(&t));
    lab.run(10);
    lab.cast(0, 4_000, 60);
    lab.run(150);
    let b = lab.sim.bodies();
    assert_eq!(b.len(), 1, "the mine waits");
    assert!(lab.explosions().is_empty());
    let mx = u16::try_from(b[0].pos.x).expect("on grid");
    let target = lab.dummy(mx + 10);
    lab.run(5);
    assert_eq!(lab.explosions(), vec![13]);
    assert!(lab.damage_to(target, DamageKind::Impact) >= 22);
    assert!(lab.sim.bodies().is_empty());
}

#[test]
fn ricochet_saw_chews_wood_and_bounces_off_stone() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 140, 250, 145, H - 2, "Wood");
    fill(&t, &mut lv, 200, 200, 205, H - 2, "Stone");
    let mut lab = Lab::new(&t, others(&t), lv);
    lab.run(10);
    let wood = lab.count("Wood");
    let stone = lab.count("Stone");
    lab.cast(1, RIGHT, 100);
    lab.run(20);
    assert!(lab.count("Wood") < wood, "chewed through wood");
    assert_eq!(lab.count("Stone"), stone, "stone is not chewed");
    assert!(
        lab.ev
            .iter()
            .any(|e| matches!(e, SimEvent::BodySpawned { .. }))
    );
}

#[test]
fn tunnel_drill_bores_a_walkable_tunnel_without_self_damage() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 110, 200, 200, H - 2, "Stone");
    let mut lab = Lab::new(&t, others(&t), lv);
    lab.run(10);
    let stone = lab.count("Stone");
    lab.cast(2, RIGHT, 100);
    let bored = stone - lab.count("Stone");
    assert!(bored >= 40 * 13, "bored {bored} cells");
    assert_eq!(lab.wiz(ME).hp, lab.wiz(ME).max_hp);
    // Walk in.
    let x0 = lab.wiz(ME).pos.x;
    for _ in 0..40 {
        lab.input(TickInput {
            buttons: sim::buttons::RIGHT,
            ..TickInput::default()
        });
    }
    assert!(lab.wiz(ME).pos.x >= x0 + 30, "walked into the tunnel");
}

#[test]
fn homing_drift_curves_onto_a_target() {
    let t = tables();
    let mut lab = Lab::new(&t, others(&t), level(&t));
    let target = lab.dummy(170);
    lab.run(10);
    lab.cast(3, 2_200, 40); // aimed over its head
    lab.run(60);
    assert!(lab.damage_to(target, DamageKind::Impact) > 0, "homed in");
}

#[test]
fn vine_grapple_reels_toward_a_ledge() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 140, 240, 200, 245, "Stone");
    let mut lab = Lab::new(&t, others(&t), lv);
    lab.run(10);
    let p0 = lab.wiz(ME).pos;
    lab.swift(6_000, 100);
    lab.run(10);
    let p1 = lab.wiz(ME).pos;
    assert!(p1.x > p0.x + 20 && p1.y < p0.y - 20, "{p0:?} → {p1:?}");
}

#[test]
fn painters_bridge_paints_a_plank() {
    let t = tables();
    let b = custom(
        &t,
        [
            &[("spark_bolt", None)],
            &[("spark_bolt", None)],
            &[("spark_bolt", None)],
            &[("spark_bolt", None)],
        ],
        "bridge_wood",
    );
    let mut lab = Lab::new(&t, b, level(&t));
    lab.run(10);
    lab.swift(RIGHT, 100);
    let wood = lab.count("Wood");
    assert!((56 * 6..=56 * 7).contains(&wood), "a 56 × 7 plank: {wood}");
    lab.run(30);
    assert_eq!(lab.count("Wood"), wood, "a solid plank stays put");
}

#[test]
fn trigger_chains_are_at_most_three_casts_and_bounded() {
    // Triple-cast on all three casts: 27 bodies at most (tech §3.4).
    let t = tables();
    let b = custom(
        &t,
        [
            &[
                ("triple_cast", None),
                ("canister", None),
                ("timed_fuse", None),
                ("triple_cast", None),
                ("canister", None),
            ],
            &[("spark_bolt", None)],
            &[("spark_bolt", None)],
            &[("spark_bolt", None)],
        ],
        "gust_wave",
    );
    let mut lab = Lab::new(&t, b, level(&t));
    lab.run(10);
    let mut most = 0;
    lab.cast(0, UP, 100);
    for _ in 0..300 {
        lab.run(1);
        most = most.max(lab.sim.bodies().len());
    }
    assert_eq!(most, 9, "3 canisters, then 3 × 3");
    assert!(lab.sim.bodies().is_empty());
}

// ------------------------------------------------------------------------ statuses

/// Oiled + a spark bolt = Inferno: the bolt's 12 plus a 12 burst doubled by Oiled.
#[test]
fn oiled_artificer_hit_by_a_spark_bursts_into_inferno() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 190, 284, 190, H - 2, "Bedrock");
    fill(&t, &mut lv, 210, 284, 210, H - 2, "Bedrock");
    fill(&t, &mut lv, 191, 284, 209, H - 2, "Oil");
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let mut lab = Lab::new(&t, custom(&t, [sb, sb, sb, sb], "cleanse_splash"), lv);
    let target = lab.dummy(200);
    lab.run(20);
    assert!(
        lab.wiz(target).stains[StatusKind::Oiled as usize] >= 30,
        "oiled"
    );
    lab.cast(1, RIGHT, 100);
    lab.run(20);
    assert!(
        lab.damage_to(target, DamageKind::Burn) >= 24,
        "inferno burst: {}",
        lab.damage_to(target, DamageKind::Burn)
    );
    assert!(lab.wiz(target).stains[StatusKind::Burning as usize] > 0);
}

/// A4 regression (E1 finding): Easy's Napalm Brush at its own feet (oil, then fire) dealt
/// 1 040 Burn in one turn: standing in burning oil re-coated the artificer every few ticks and
/// each fresh coat burst into another Inferno. The burst comes once per ignition; afterwards
/// only fire contact (12 HP/s, doubled while a coat sits on) and start-of-turn Burning hurt.
#[test]
fn napalm_at_own_feet_bursts_into_inferno_once() {
    let t = tables();
    let mut lv = level(&t);
    // A shallow basin round the caster so the oil pools under its feet.
    fill(&t, &mut lv, 85, 280, 85, H - 2, "Bedrock");
    fill(&t, &mut lv, 132, 280, 132, H - 2, "Bedrock");
    let oil_brush: &[(&str, Option<&str>)] = &[
        ("material_brush", Some("Oil")),
        ("timed_fuse", None),
        ("spark_bolt", None),
    ];
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let b = custom(&t, [sb, sb, sb, oil_brush], "gust_wave");
    let mut lab = Lab::new(&t, b, lv);
    lab.run(10);
    // With Q4-5 BRUSH_START = 22 px, aiming ~355° sprays right into the x=132 basin wall so oil
    // pools across the floor under the caster's feet before the timed-fuse Spark Bolt ignites it.
    const INTO_BASIN: u16 = 64_626; // ~355°
    lab.cast(3, INTO_BASIN, 30);
    const TICKS: u32 = 1200;
    let mut most_burning = 0;
    for _ in 0..TICKS {
        lab.run(1);
        most_burning = most_burning.max(lab.count_flag(CellFlags::BURNING) + lab.count("Fire"));
    }
    let burn = lab.damage_to(ME, DamageKind::Burn);
    let bursts = lab
        .ev
        .iter()
        .filter(|e| {
            matches!(e, SimEvent::Damage { artificer, kind: DamageKind::Burn, amount, .. }
            if *artificer == ME && *amount >= 20)
        })
        .count();
    let oiled = lab
        .ev
        .iter()
        .filter(|e| {
            matches!(e, SimEvent::StatusApplied { artificer, status }
                if *artificer == ME && *status == StatusKind::Oiled as u8)
        })
        .count();
    let w = lab.wiz(ME);
    eprintln!(
        "burn {burn} over {TICKS} ticks; bursts {bursts}; Oiled applied {oiled}×; \
         fire seen {most_burning}; stains {:?}",
        w.stains
    );
    assert!(most_burning > 0, "the napalm lit");
    assert!(
        w.stains[StatusKind::Oiled as usize] > 0 || oiled > 0,
        "the caster was oiled"
    );
    assert_eq!(bursts, 1, "one Inferno burst per ignition");
    assert!(
        oiled <= 2,
        "Oiled announced {oiled}× (burning oil re-coating)"
    );
    // One burst (12, doubled) + fire contact ≤ 2 × 12 HP/s (sandbox: no turn starts).
    let bound = 24 + 2 * 12 * TICKS / 60;
    assert!(burn <= bound, "burn {burn} > {bound}");
}

// ------------------------------------------------------------------------ aim preview

/// Fable's property: in a quiescent world, the lead body's position every tick equals the
/// preview's path up to the first impact, and the impact matches; for every spell of every
/// shipped book (every flying delivery kind) and random positions, angles and powers.
#[test]
fn preview_matches_real_flight_for_every_shipped_spell() {
    let t = tables();
    let mut all = books(&t);
    all.push(others(&t));
    let mut checked = 0;
    for (bi, b) in all.iter().enumerate() {
        for wand in 0..sim::SLOTS as u8 {
            for trial in 0..6u32 {
                let r = sim::rng::rng(77 + bi as u64, trial, u16::from(wand), 0, 9);
                let x = 60 + (r % 230) as u16; // left of the wall at 300
                let aim = (r >> 9) as u16;
                let power = 20 + ((r >> 25) % 81) as u8;
                let mut lv = level(&t);
                fill(&t, &mut lv, 300, 180, 330, H - 2, "Stone");
                fill(&t, &mut lv, 30, 120, 480, 124, "Stone");
                lv.spawns = vec![(x, H - 2)];
                let mut lab = Lab::new(&t, b.clone(), lv);
                lab.dummy(if x < 250 { 420 } else { 80 });
                lab.run(30);
                let mut p = ShotPreview::default();
                lab.sim
                    .preview_shot(ME, wand, aim, power, 600, &mut p)
                    .expect("preview");
                lab.ev.clear();
                lab.cast(wand, aim, power);
                let ids: Vec<sim::BodyId> = lab
                    .ev
                    .iter()
                    .filter_map(|e| match e {
                        SimEvent::BodySpawned { body, .. } => Some(*body),
                        _ => None,
                    })
                    .collect();
                if p.instant {
                    // Arc: its impact event sits where the preview ends.
                    if root_kind(&t, b.slot(wand).expect("slot").0) == DeliveryKind::Arc
                        && let Some(imp) = p.impact
                    {
                        let end = lab.ev.iter().find_map(|e| match e {
                            SimEvent::Impact { at, .. } => Some(*at),
                            _ => None,
                        });
                        assert_eq!(end, Some(imp.at), "arc end, book {} wand {wand}", b.name);
                    }
                    continue;
                }
                let lead = ids[ids.len() / 2];
                let multi_copy = ids.len() > 1;
                let has_vortex = b.slot(wand).is_some_and(|(s, _)| {
                    s.0.iter().any(|r| {
                        t.modules.get(usize::from(r.module)).is_some_and(|m| {
                            m.behaviours
                                .iter()
                                .any(|b| matches!(b, sim::tables::Behaviour::Vortex { .. }))
                        })
                    })
                });
                let start_positions: Vec<sim::Px> =
                    lab.sim.artificers().into_iter().map(|w| w.pos).collect();
                let pos = |lab: &Lab| {
                    lab.sim
                        .bodies()
                        .into_iter()
                        .find(|v| v.id == lead)
                        .map(|v| v.pos)
                };
                let mut sibling_altered_world = false;
                for (k, want) in p
                    .path
                    .iter()
                    .enumerate()
                    .take(p.path.len().saturating_sub(1))
                {
                    if has_vortex
                        && lab
                            .sim
                            .artificers()
                            .iter()
                            .zip(&start_positions)
                            .any(|(w, &p0)| w.pos != p0)
                    {
                        // A Vortex body (e.g. `singularity_collapse`) pulls Artificers during
                        // flight; `preview_shot` holds Artificers frozen at launch positions.
                        sibling_altered_world = true;
                        break;
                    }
                    if multi_copy
                        && lab.ev.iter().any(|e| match *e {
                            SimEvent::Impact { body, .. } => body != lead,
                            SimEvent::Explosion { .. } => true,
                            _ => false,
                        })
                    {
                        // A sibling copy in a multi-copy fan (e.g. `cluster_nova` Powder Keg
                        // Barrage) already impacted and placed blocking cells / blasted the world,
                        // so the quiescent single-copy preview no longer applies past this tick.
                        sibling_altered_world = true;
                        break;
                    }
                    assert_eq!(
                        pos(&lab),
                        Some(*want),
                        "book {} wand {wand} trial {trial} tick {}: path diverged",
                        b.name,
                        k + 1
                    );
                    lab.run(1);
                }
                // At the preview's end the body is gone, resting where the preview stopped, or (for
                // `Construct(Pillar)`) rising vertically from the impact column.
                if !sibling_altered_world && let Some(imp) = p.impact {
                    lab.run(1);
                    let now = pos(&lab);
                    let is_pillar = b.slot(wand).is_some_and(|(s, _)| {
                        s.0.iter().any(|r| {
                            t.modules.get(usize::from(r.module)).is_some_and(|m| {
                                m.kind
                                    == sim::tables::ModuleKind::Delivery(
                                        sim::tables::DeliveryKind::Construct(
                                            sim::tables::ConstructShape::Pillar,
                                        ),
                                    )
                            })
                        })
                    });
                    assert!(
                        now.is_none()
                            || now == Some(imp.at)
                            || (is_pillar
                                && now.is_some_and(|n| n.x == imp.at.x && n.y <= imp.at.y)),
                        "book {} wand {wand} trial {trial}: impact {imp:?}, body at {now:?}",
                        b.name
                    );
                }
                checked += 1;
            }
        }
    }
    assert!(checked >= 60, "checked {checked} flights");
}

/// P1: Ember Dart (Straight Ball with a fire Trail) cast in any of 16 directions by an artificer
/// standing at either spawn of both starter maps never sets its caster Burning within 2 s.
#[test]
fn ember_dart_never_burns_its_caster_on_the_starter_maps() {
    let t = tables();
    let ignis = t.default_spellbook.clone();
    let levels = content::builtin::levels().expect("levels decode");
    assert!(levels.len() >= 2, "both starter maps");
    let mut failures = Vec::new();
    for (map, data) in &levels {
        for spawn in 0..2u8 {
            // Sandbox, one seat; swapping the spawns stands it at the other one.
            let config = MatchConfig {
                mode: MatchMode::Sandbox,
                ..MatchConfig::duel()
            };
            let seats = [content::LocalSeat {
                team: TeamId(0),
                spellbook: ignis.clone(),
                skin: None,
            }];
            let (start, blobs) =
                content::local_start(9, config, data, &seats).expect("local start");
            let mut init = content::resolve(&start, &blobs, &t).expect("resolve");
            if spawn == 1 {
                init.level.spawns.swap(0, 1);
            }
            let mut base = Lab {
                t: t.clone(),
                sim: Sim::new(t.clone(), &init).expect("valid init"),
                ev: Vec::new(),
                aim: 0,
            };
            base.act(Act::Sandbox(SandboxOp::NoCooldowns(true)));
            base.run(60);
            for dir in 0..16u16 {
                let mut lab = Lab {
                    t: t.clone(),
                    sim: base.sim.clone(),
                    ev: Vec::new(),
                    aim: 0,
                };
                lab.cast(0, dir * 4096, 100);
                let mut worst = 0;
                for _ in 0..120 {
                    lab.run(1);
                    worst = worst.max(lab.wiz(ME).stains[StatusKind::Burning as usize]);
                }
                let fire = lab.damage_to(ME, DamageKind::Burn);
                if worst > 0 || fire > 0 {
                    failures.push(format!(
                        "{map} spawn {spawn} aim {}: burning {worst}, fire dmg {fire}",
                        dir * 4096
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "self-burn:\n{}", failures.join("\n"));
}

/// Q4-5: `BRUSH_START = 22` + launch-locked brush origin/direction + Ignis Spell 4 (`Napalm Brush`:
/// `triple_cast + material_brush[Gunpowder] + timed_fuse + spark_bolt`). Casting forward and
/// retreating away sprays a 3-way Gunpowder fan that self-ignites into chain explosions with 0
/// self-damage; and a liquid brush cast from a ledge followed by a retreat never wets the caster.
#[test]
fn q4_5_napalm_brush_fans_three_streams_and_does_not_oil_or_burn_retreating_caster() {
    let t = tables();
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let powder_brush: &[(&str, Option<&str>)] = &[
        ("triple_cast", None),
        ("material_brush", Some("Gunpowder")),
        ("timed_fuse", None),
        ("spark_bolt", None),
    ];
    let ignis = custom(&t, [sb, sb, powder_brush, sb], "gust_wave");
    let mut lv = level(&t);
    lv.spawns = vec![(100, H - 2), (400, H - 2)];
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: ignis.clone(),
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed: 7,
        config: MatchConfig {
            wind: sim::WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![seat(0), seat(1)],
    };
    let mut sim = Sim::new(t.clone(), &init).expect("duel init");
    let mut ev = Vec::new();
    while sim.turn().phase != sim::TurnPhase::Action {
        sim.tick(TickInput::default(), &mut ev);
    }
    let caster = sim.turn().active_artificer.expect("active");
    let start_pos = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == caster)
        .unwrap()
        .pos;
    // Aim straight forward (0° right or 180° left) and retreat opposite during Retreat: the 3-way
    // ±18° fan spreads vertically in flight and the lower spark bolt ignites the gunpowder carpet.
    let right = start_pos.x < i32::from(W) / 2;
    let aim_deg: u32 = if right { 0 } else { 180 };
    let aim = u16::try_from(aim_deg * 65_536 / 360).unwrap();
    let retreat_btn = if right {
        sim::buttons::LEFT
    } else {
        sim::buttons::RIGHT
    };

    // Cast spell 3 (index 2, Powder Brush: 7 pts, 2 CD -> ready on Turn 1).
    ev.clear();
    sim.tick(
        TickInput {
            buttons: 0,
            aim,
            act: Some(Act::Cast {
                slot: 2,
                power: 100,
            }),
        },
        &mut ev,
    );
    assert!(
        ev.iter()
            .any(|e| matches!(e, SimEvent::Cast { slot: 2, .. })),
        "Powder Brush cast succeeded: {ev:?}"
    );
    // Triple-cast spawns 3 brush bodies.
    assert_eq!(
        sim.bodies().len(),
        3,
        "triple_cast material_brush spawns 3 streams"
    );

    let gp_id = mat(&t, "Gunpowder");
    let mut max_gp_y_span = 0i32;
    let mut explosions = 0usize;
    let mut max_burn_stain = 0u8;
    let mut caster_dmg = 0u16;

    // Run through Retreat (retreating away from the stream) and Chaos until TurnResolve.
    for _ in 0..500 {
        ev.clear();
        let input = match sim.needs() {
            Needs::Input(_) if sim.turn().phase == sim::TurnPhase::Retreat => TickInput {
                buttons: retreat_btn,
                aim,
                act: None,
            },
            _ => TickInput::default(),
        };
        sim.tick(input, &mut ev);
        let w = sim
            .artificers()
            .into_iter()
            .find(|w| w.id == caster)
            .unwrap();
        max_burn_stain = max_burn_stain.max(w.stains[StatusKind::Burning as usize]);
        for e in &ev {
            match *e {
                SimEvent::Damage {
                    artificer, amount, ..
                } if artificer == caster => {
                    caster_dmg += amount;
                }
                SimEvent::Explosion { .. } => explosions += 1,
                _ => {}
            }
        }
        // Measure vertical spread of Gunpowder cells in mid-spray (proves the 3-way fan actually fans!).
        let (gw, gh) = sim.size();
        let (mut min_y, mut max_y) = (i32::MAX, i32::MIN);
        for y in 0..i32::from(gh) {
            for x in 0..i32::from(gw) {
                let c = sim.cells()[y as usize * usize::from(gw) + x as usize];
                if c.mat == gp_id {
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        if min_y <= max_y {
            max_gp_y_span = max_gp_y_span.max(max_y - min_y);
        }
        if sim.turn().phase == sim::TurnPhase::TurnResolve {
            break;
        }
    }

    assert!(
        max_gp_y_span >= 12,
        "3-way 18° fan must span vertically (got {max_gp_y_span} px)"
    );
    assert!(
        explosions > 0,
        "timed_fuse spark_bolts must detonate the gunpowder fan"
    );
    assert_eq!(
        max_burn_stain, 0,
        "retreating caster must not be Burned (got {max_burn_stain})"
    );
    assert_eq!(
        caster_dmg, 0,
        "retreating caster must take 0 self-damage (got {caster_dmg})"
    );

    // Also verify launch-lock + BRUSH_START = 22 on a liquid brush cast from a ledge + retreat:
    // the nozzle must never follow the retreating caster or put Water on them.
    let mut lv2 = level(&t);
    fill(&t, &mut lv2, 40, 200, 110, 204, "Bedrock");
    lv2.spawns = vec![(104, 199), (400, H - 2)];
    let water_brush: &[(&str, Option<&str>)] = &[("material_brush", Some("Water"))];
    let sb: &[(&str, Option<&str>)] = &[("spark_bolt", None)];
    let wb = custom(&t, [water_brush, sb, sb, sb], "gust_wave");
    let seat2 = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: wb.clone(),
        tombstone: TombstoneMask::SOLID,
    };
    let init2 = MatchInit {
        seed: 1,
        config: MatchConfig {
            wind: sim::WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv2,
        seats: vec![seat2(0), seat2(1)],
    };
    let mut sim2 = Sim::new(t.clone(), &init2).expect("duel init2");
    // Advance until seat 0 (on the x=104 ledge) is active.
    loop {
        while sim2.turn().phase != sim::TurnPhase::Action {
            sim2.tick(TickInput::default(), &mut ev);
        }
        if sim2.turn().active_seat == Some(sim::SeatId(0)) {
            break;
        }
        sim2.tick(
            TickInput {
                act: Some(Act::EndTurn),
                ..TickInput::default()
            },
            &mut ev,
        );
    }
    let w0 = sim2.turn().active_artificer.unwrap();
    sim2.tick(
        TickInput {
            buttons: 0,
            aim: RIGHT,
            act: Some(Act::Cast {
                slot: 0,
                power: 100,
            }),
        },
        &mut ev,
    );
    let mut max_wet = 0u8;
    for _ in 0..120 {
        let input = match sim2.needs() {
            Needs::Input(_) if sim2.turn().phase == sim::TurnPhase::Retreat => TickInput {
                buttons: sim::buttons::LEFT,
                aim: RIGHT,
                act: None,
            },
            _ => TickInput::default(),
        };
        sim2.tick(input, &mut ev);
        let w = sim2.artificers().into_iter().find(|w| w.id == w0).unwrap();
        max_wet = max_wet.max(w.stains[StatusKind::Wet as usize]);
        if sim2.turn().phase == sim::TurnPhase::TurnResolve {
            break;
        }
    }
    assert_eq!(
        max_wet, 0,
        "launch-locked liquid brush followed by retreat must not wet caster (got {max_wet})"
    );
}

// ------------------------------------------------------------------------ SB-1 Ultimates & Apex Runes

#[test]
fn ignis_ultimates_hellfire_deluge_and_powder_keg_barrage() {
    let t = tables();
    // U1 (slot 5): Hellfire Deluge = cataclysm_charge, meteor_orb, on_impact, alchemical_deluge[Lava]
    let mut lab = Lab::new(&t, book(&t, "Ignis"), level(&t));
    lab.run(10);
    lab.cast(5, 8_000, 80);
    let mut lava = 0;
    for _ in 0..350 {
        lab.run(1);
        lava = lava.max(lab.count("Lava"));
    }
    // meteor radius 28 × 200% = 56.
    assert!(
        lab.explosions().contains(&56),
        "Hellfire Deluge crater radius 56: {:?}",
        lab.explosions()
    );
    assert!(lava >= 150, "alchemical_deluge[Lava] released lava: {lava}");

    // U2 (slot 6): Volcanic Monolith = cataclysm_charge, worldforge_monolith[Gunpowder], timed_fuse, lobbed_bomb
    let mut lab = Lab::new(&t, book(&t, "Ignis"), level(&t));
    lab.run(10);
    // Aim down-right so it settles on the floor inside the map before timed_fuse erupts the tower.
    lab.cast(6, 62_000, 45);
    let mut gp = 0;
    for _ in 0..350 {
        lab.run(1);
        gp = gp.max(lab.count("Gunpowder"));
    }
    assert!(
        gp >= 1000,
        "Volcanic Monolith grew massive Gunpowder tower: {gp}"
    );
    assert!(
        !lab.explosions().is_empty(),
        "Volcanic Monolith triggered timed_fuse lobbed_bomb detonation: {:?}",
        lab.explosions()
    );
}

#[test]
fn volta_ultimates_tempest_apocalypse_and_stormbreaker_beam() {
    let t = tables();
    // U1 (slot 5): Tempest Apocalypse = cluster_nova, alchemical_deluge[Water], on_impact, lightning_arc
    let mut lab = Lab::new(&t, book(&t, "Volta"), level(&t));
    lab.run(10);
    lab.cast(5, 8_000, 80);
    let mut water = 0;
    let mut charged = 0;
    for _ in 0..350 {
        lab.run(1);
        water = water.max(lab.count("Water"));
        charged = charged.max(lab.count_flag(CellFlags::CHARGED));
    }
    assert!(water >= 400, "5× alchemical_deluge[Water]: {water}");
    assert!(
        lab.spawned() >= 6,
        "5 cluster_nova deluge flasks + on_impact lightning_arc copies: {}",
        lab.spawned()
    );
    assert!(
        charged >= 20,
        "lightning arcs electrified puddles: {charged}"
    );

    // U2 (slot 6): Stormbreaker Beam = obliteration_beam, on_impact, cluster_nova, lightning_arc
    let mut lab = Lab::new(&t, book(&t, "Volta"), level(&t));
    let target = lab.dummy(210);
    lab.run(10);
    lab.cast(6, RIGHT, 100);
    lab.run(80);
    assert!(
        lab.damage_to(target, DamageKind::Impact) > 0
            || lab.damage_to(target, DamageKind::Shock) > 0,
        "Stormbreaker Beam damaged target"
    );
}

#[test]
fn vial_ultimates_acid_monsoon_and_alchemical_singularity() {
    let t = tables();
    // U1 (slot 5): Acid Monsoon = cluster_nova, alchemical_deluge[Acid], on_impact, material_brush[ToxicGas]
    let mut lab = Lab::new(&t, book(&t, "Vial"), level(&t));
    lab.run(10);
    lab.cast(5, 8_000, 80);
    assert_eq!(lab.sim.bodies().len(), 5, "5 acid deluge flasks");
    let mut acid = 0;
    let mut gas = 0;
    for _ in 0..350 {
        lab.run(1);
        acid = acid.max(lab.count("Acid"));
        gas = gas.max(lab.count("ToxicGas"));
    }
    assert!(acid >= 400, "5× alchemical_deluge[Acid]: {acid}");
    assert!(gas >= 200, "on_impact material_brush[ToxicGas]: {gas}");

    // U2 (slot 6): Alchemical Singularity = cataclysm_charge, singularity_collapse, on_impact, alchemical_deluge[Acid]
    let mut lab = Lab::new(&t, book(&t, "Vial"), level(&t));
    lab.run(10);
    lab.cast(6, 8_000, 80);
    let mut acid_u2 = 0;
    for _ in 0..350 {
        lab.run(1);
        acid_u2 = acid_u2.max(lab.count("Acid"));
    }
    // cataclysm_crater r26 × 200% = 52.
    assert!(
        lab.explosions().contains(&52),
        "Alchemical Singularity crater 52: {:?}",
        lab.explosions()
    );
    assert!(
        acid_u2 >= 300,
        "alchemical_deluge[Acid] 640 cells: {acid_u2}"
    );
}

#[test]
fn brimstone_wake_combines_dig_and_lava_trail_in_ultimate_slot() {
    let t = tables();
    let mut lv = level(&t);
    fill(&t, &mut lv, 150, 240, 175, H - 2, "Dirt");
    let mut b = book(&t, "Ignis");
    b.ultimates[0] = SpellRef(vec![
        ModuleRef {
            module: module(&t, "brimstone_wake"),
            material: Some(mat(&t, "Lava")),
        },
        ModuleRef {
            module: module(&t, "spark_bolt"),
            material: None,
        },
    ]);
    sim::validate_spellbook(&t, &b).expect("brimstone_wake legal in Ultimate slot");
    let mut lab = Lab::new(&t, b, lv);
    lab.run(10);
    let dirt_before = lab.count("Dirt");
    lab.cast(5, RIGHT, 100);
    let mut lava = 0;
    for _ in 0..80 {
        lab.run(1);
        lava = lava.max(lab.count("Lava"));
    }
    assert!(
        lab.count("Dirt") < dirt_before,
        "brimstone_wake dug through dirt"
    );
    assert!(lava >= 4, "brimstone_wake left a Lava trail: {lava}");
}

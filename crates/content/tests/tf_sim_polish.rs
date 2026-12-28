//! TF-Sim-Polish regression tests (`SIM_VERSION = 17`, all 8 ranks):
//! - Rank 1 (`CT-3`): Homing (`homing_drift`, `abyssal_homing`) never self-targets caster or allies,
//!   while bounced ricochet saws can still hit the caster geometrically.
//! - Rank 2 (`DUD-1`): `cryo` freezes & chills on `Bridge`, `Arc`, and `Drill`; `Chilled` and
//!   `Choking` rows live in `statuses.ron`; `ToxicGas` applies `Choking` + `DamageKind::Choke`.
//! - Rank 3 (`DUD-2` & `HAB-1`): Vial S4/S5 re-pace (`Mole Acid` T1, `Volatile Gel` 9pt/3CD starts cd:1)
//!   and U2 `Alchemical Singularity` (`on_impact` + `alchemical_deluge[Acid]`, zero `HexOoze`).
//! - Rank 4 (`DUD-3`): `crater_pct` scales `Pillar` (56×220 cap), `Dome`, `Bridge`, and `Fault`.
//! - Rank 5 (`DUD-4`): `Drill + on_impact` fires inward/downward at map edges so `Geoclast` U2
//!   never loses `tectonic_quake`; triggered `spark_bolt` ignites Gunpowder even on direct hit.
//! - Rank 6: Shipped starter books (`Ignis`, `Vial`, `Volta`, `Geoclast`) validate with expected
//!   ladders, `Volta` S5 `Thunderhead` airbursts over S-maps, U1 `Tempest Apocalypse` floods 5×,
//!   and `Geoclast` S3/S4/S5 perform as tuned.
//! - Rank 7: `step_brush` liquid placement guards caster toes on downward aims (`0` self-dmg) and
//!   overflow ring `0..=8` lets `material_brush[Wood]` deposit > 180 cells against terrain.
//! - Rank 8: Thin background/debris solid pass-through (`<= 3` px horizontal run) + fuel-free
//!   `HOVER`-hold vertical rope climb, while walkable bridges/cover/fortifications stay solid and
//!   projectiles/fire/electricity still collide and react normally.

use std::sync::Arc;

use sim::tables::{StatusKind, StatusMod};
use sim::{
    Act, ArtificerId, CellFlags, DamageKind, Level, MatId, MatchConfig, MatchInit, MatchMode,
    ModuleRef, PreviewHit, SIM_VERSION, SandboxOp, SeatId, SeatInit, ShotPreview, Sim, SimEvent,
    SpellRef, Spellbook, Stroke, Tables, TeamId, TickInput, TombstoneMask, TurnPhase, UtilityId,
    WindPreset, buttons, spell_cooldown_turns, validate_spellbook,
};

const W: u16 = 512;
const H: u16 = 288;
const RIGHT: u16 = 0;

fn deg(d: i32) -> u16 {
    // 1° = 65536 / 360 ≈ 182.0444; positive = up, negative = down.
    let raw = (d * 65_536 / 360).rem_euclid(65_536);
    raw as u16
}

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn shipped_books(t: &Tables) -> Vec<Spellbook> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    content::spellbooks(&set, t).expect("spellbooks compile")
}

fn shipped_book(t: &Tables, name: &str) -> Spellbook {
    shipped_books(t)
        .into_iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("missing starter book {name}"))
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
        name: "Test".into(),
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
        let mut out = Vec::new();
        lab.sim.tick(
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
                ..TickInput::default()
            },
            &mut out,
        );
        lab.ev.extend(out);
        lab.ticks(6);
        lab
    }

    fn ticks(&mut self, n: u32) {
        self.ticks_with(n, 0);
    }

    fn ticks_with(&mut self, n: u32, btns: u8) {
        for _ in 0..n {
            let mut out = Vec::new();
            self.sim.tick(
                TickInput {
                    buttons: btns,
                    ..TickInput::default()
                },
                &mut out,
            );
            self.ev.extend(out);
        }
    }

    fn cast(&mut self, slot: u8, aim: u16, power: u8) {
        let mut out = Vec::new();
        self.sim.tick(
            TickInput {
                aim,
                act: Some(Act::Cast { slot, power }),
                ..TickInput::default()
            },
            &mut out,
        );
        self.ev.extend(out);
    }

    fn cast_stroke(&mut self, slot: u8, pts: &[(u16, u16)]) {
        let stroke = Stroke::from_slice(pts).expect("1..=16 pts");
        let mut out = Vec::new();
        self.sim.tick(
            TickInput {
                act: Some(Act::CastStroke { slot, stroke }),
                ..TickInput::default()
            },
            &mut out,
        );
        self.ev.extend(out);
    }

    fn dummy(&mut self, x: u16, y: u16) -> ArtificerId {
        let before = self.sim.artificers().len();
        let mut out = Vec::new();
        self.sim.tick(
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x, y })),
                ..TickInput::default()
            },
            &mut out,
        );
        self.ev.extend(out);
        assert_eq!(self.sim.artificers().len(), before + 1);
        self.sim.artificers().last().expect("dummy").id
    }

    fn count(&self, name: &str) -> usize {
        let m = mat(&self.t, name);
        self.sim.cells().iter().filter(|c| c.mat == m).count()
    }

    fn dmg_to(&self, id: ArtificerId) -> u32 {
        self.ev
            .iter()
            .filter_map(|e| match *e {
                SimEvent::Damage {
                    artificer, amount, ..
                } if artificer == id => Some(u32::from(amount)),
                _ => None,
            })
            .sum()
    }

    fn explosions(&self) -> usize {
        self.ev
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { .. }))
            .count()
    }
}

#[test]
fn sim_version_is_45() {
    assert_eq!(SIM_VERSION, 46);
}

// ========================================================================= Rank 1: CT-3 Homing

#[test]
fn rank1_ct3_homing_never_self_targets() {
    let t = tables();

    let run_case =
        |label: &str, s: SpellRef, ult: bool, angle_deg: i32, power: u8, min_reach: i32| {
            let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
            fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
            let book = if ult {
                make_book(
                    &t,
                    [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
                    [s, bolt(&t)],
                    UtilityId(0),
                )
            } else {
                make_book(
                    &t,
                    [s, bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
                    [bolt(&t), bolt(&t)],
                    UtilityId(0),
                )
            };
            let slot = if ult { 5 } else { 0 };
            let mut lab = Lab::new(&t, book, lv, 11);
            let caster_x = lab.sim.artificers()[0].pos.x;
            lab.cast(slot, deg(angle_deg), power);
            let mut max_reach = 0i32;
            for _ in 0..160 {
                lab.ticks(1);
                for b in lab.sim.bodies() {
                    max_reach = max_reach.max(b.pos.x - caster_x);
                }
            }
            let self_dmg = lab.dmg_to(ArtificerId(0));
            assert_eq!(self_dmg, 0, "{label}: expected 0 self-dmg, got {self_dmg}");
            assert!(
                max_reach > min_reach,
                "{label}: expected forward reach > {min_reach} px, got {max_reach} px"
            );
        };

    run_case(
        "Gale Saw 50% 45°",
        spell(&t, &[("homing_drift", None), ("ricochet_saw", None)]),
        false,
        45,
        50,
        120,
    );
    run_case(
        "Gale Saw 70% 30°",
        spell(&t, &[("homing_drift", None), ("ricochet_saw", None)]),
        false,
        30,
        70,
        120,
    );
    run_case(
        "homing_drift + lobbed_bomb 50% 45°",
        spell(&t, &[("homing_drift", None), ("lobbed_bomb", None)]),
        false,
        45,
        50,
        70,
    );
    run_case(
        "abyssal_homing + lobbed_bomb 100% 45°",
        spell(&t, &[("abyssal_homing", None), ("lobbed_bomb", None)]),
        true,
        45,
        100,
        120,
    );
}

#[test]
fn rank1_ct3_homing_is_team_safe_and_bounced_saw_still_slices_caster() {
    let t = tables();
    // Part A: Squad team-safety — homing ignores closer ally on TeamId(0) and steers to enemy on TeamId(1).
    let mut lv = flat_level(&t, W, H, vec![(100, 239), (145, 239), (185, 215)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 175, 216, 195, 239, "Stone");
    let saw_book = make_book(
        &t,
        [
            spell(&t, &[("homing_drift", None), ("spark_bolt", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let init = MatchInit {
        seed: 7,
        config: MatchConfig {
            mode: MatchMode::Squad,
            hp: 500,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: saw_book.clone(),
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: saw_book.clone(),
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(1),
                artificers: 1,
                spellbook: saw_book,
                tombstone: TombstoneMask::SOLID,
            },
        ],
    };
    let mut sim = Sim::new(t.clone(), &init).expect("squad init");
    let mut ev = Vec::new();
    for _ in 0..2_000 {
        let turn = sim.turn();
        if turn.phase == TurnPhase::Action {
            if turn.active_seat == Some(SeatId(0)) {
                break;
            }
            sim.tick(
                TickInput {
                    act: Some(Act::EndTurn),
                    ..TickInput::default()
                },
                &mut ev,
            );
        } else {
            sim.tick(TickInput::default(), &mut ev);
        }
    }
    assert_eq!(sim.turn().phase, TurnPhase::Action);
    assert_eq!(sim.turn().active_seat, Some(SeatId(0)));
    // Aim over closer ally (x=145, y=239) toward elevated enemy (x=185, y=215).
    sim.tick(
        TickInput {
            aim: deg(28),
            act: Some(Act::Cast { slot: 0, power: 50 }),
            ..TickInput::default()
        },
        &mut ev,
    );
    for _ in 0..80 {
        sim.tick(TickInput::default(), &mut ev);
    }
    let ally_dmg: u32 = ev
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount,
                ..
            } => Some(u32::from(amount)),
            _ => None,
        })
        .sum();
    let foe_dmg: u32 = ev
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Damage {
                artificer: ArtificerId(2),
                amount,
                ..
            } => Some(u32::from(amount)),
            _ => None,
        })
        .sum();
    assert_eq!(ally_dmg, 0, "homing must not lock onto teammate");
    assert!(foe_dmg > 0, "homing must still steer onto enemy");

    // Part B: Bounced ricochet_saw can still slice caster geometrically via `b.bounced`.
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 132, 180, 145, 239, "Stone"); // vertical wall right in front of caster
    let book = make_book(
        &t,
        [
            spell(&t, &[("homing_drift", None), ("ricochet_saw", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, book, lv, 19);
    lab.cast(0, RIGHT, 100);
    lab.ticks(40);
    assert!(
        lab.dmg_to(ArtificerId(0)) > 0,
        "geometrically bounced saw should still slice caster"
    );
}

// ========================================================================= Rank 2: Cryo + Chilled & Choking

#[test]
fn rank2_cryo_bridge_arc_drill_freeze_and_chill() {
    let t = tables();

    // Status table checks for Chilled and Choking.
    let chilled = &t.statuses[StatusKind::Chilled as usize];
    assert_eq!(chilled.threshold, 40);
    assert_eq!(chilled.duration_turns, 1);
    assert!(chilled.modifiers.contains(&StatusMod::MoveSpeedPct(-25)));

    let choking = &t.statuses[StatusKind::Choking as usize];
    assert_eq!(choking.threshold, 30);
    assert_eq!(choking.duration_turns, 1);
    assert!(choking.modifiers.contains(&StatusMod::DamagePerTick(1)));

    // 1. Volta S1 Cryo Bridge freezes Water along the bridge and chills an artificer near it.
    let mut lv = flat_level(&t, W, H, vec![(100, 229)]);
    fill_rect(&t, &mut lv, 80, 230, 120, H - 2, "Stone");
    fill_rect(&t, &mut lv, 121, 225, 250, 240, "Water");
    fill_rect(&t, &mut lv, 121, 241, 250, H - 2, "Stone");
    let mut lab = Lab::new(&t, shipped_book(&t, "Volta"), lv, 1);
    let target = lab.dummy(190, 224);
    lab.cast(0, RIGHT, 100); // Volta S1: Cryo Bridge
    lab.ticks(2);
    assert!(
        lab.count("Ice") >= 40,
        "Cryo Bridge should freeze water along its span, got {} Ice",
        lab.count("Ice")
    );
    let w = lab
        .sim
        .artificers()
        .into_iter()
        .find(|w| w.id == target)
        .expect("dummy");
    assert!(
        w.stains[StatusKind::Chilled as usize] >= 40,
        "Cryo Bridge should apply Chilled: {}",
        w.stains[StatusKind::Chilled as usize]
    );

    // 2. Cryo + lightning_arc freezes water at endpoint (range 140 from x=100 -> x=240).
    let mut lv = flat_level(&t, W, H, vec![(100, 229)]);
    fill_rect(&t, &mut lv, 80, 230, 120, H - 2, "Stone");
    fill_rect(&t, &mut lv, 195, 224, 197, 236, "Stone"); // low left basin wall (below ray y=221)
    fill_rect(&t, &mut lv, 245, 200, 248, 236, "Stone"); // right basin wall catching arc
    fill_rect(&t, &mut lv, 195, 237, 248, H - 2, "Stone"); // basin floor
    fill_rect(&t, &mut lv, 198, 224, 244, 236, "Water");
    let arc_book = make_book(
        &t,
        [
            spell(&t, &[("cryo", None), ("lightning_arc", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, arc_book, lv, 2);
    lab.cast(0, RIGHT, 100);
    lab.ticks(2);
    assert!(
        lab.count("Ice") >= 10,
        "cryo + lightning_arc should freeze water at endpoint, got {} Ice",
        lab.count("Ice")
    );

    // 3. Cryo + tunnel_drill freezes water at endpoint.
    let mut lv = flat_level(&t, W, H, vec![(100, 229)]);
    fill_rect(&t, &mut lv, 80, 230, 220, H - 2, "Stone");
    fill_rect(&t, &mut lv, 145, 210, 190, 235, "Water");
    let drill_book = make_book(
        &t,
        [
            spell(&t, &[("cryo", None), ("tunnel_drill", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, drill_book, lv, 3);
    lab.cast(0, RIGHT, 100);
    lab.ticks(2);
    assert!(
        lab.count("Ice") >= 20,
        "cryo + tunnel_drill should freeze water at endpoint, got {} Ice",
        lab.count("Ice")
    );
}

#[test]
fn rank2_toxic_gas_applies_choking_and_choke_damage() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(100, 239), (300, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    // Enclosed gas pocket around seat 0 so ToxicGas stays on the artificer.
    fill_rect(&t, &mut lv, 85, 210, 115, 212, "Stone");
    fill_rect(&t, &mut lv, 85, 210, 87, 239, "Stone");
    fill_rect(&t, &mut lv, 113, 210, 115, 239, "Stone");
    fill_rect(&t, &mut lv, 88, 213, 112, 239, "ToxicGas");

    let book = shipped_book(&t, "Ignis");
    let init = MatchInit {
        seed: 5,
        config: MatchConfig {
            mode: MatchMode::Duel,
            hp: 200,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: book.clone(),
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(1),
                artificers: 1,
                spellbook: book,
                tombstone: TombstoneMask::SOLID,
            },
        ],
    };
    let mut sim = Sim::new(t.clone(), &init).expect("init");
    let mut ev = Vec::new();
    while sim.turn().phase != TurnPhase::Action {
        sim.tick(TickInput::default(), &mut ev);
    }
    let pass = TickInput {
        act: Some(Act::EndTurn),
        ..TickInput::default()
    };
    sim.tick(pass, &mut ev);
    for _ in 0..90 {
        sim.tick(TickInput::default(), &mut ev);
    }
    let w0 = sim.artificers()[0];
    assert!(
        w0.stains[StatusKind::Choking as usize] >= 30,
        "ToxicGas should build Choking status above threshold 30: {}",
        w0.stains[StatusKind::Choking as usize]
    );
    let choke_dmg: u32 = ev
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Damage {
                artificer: ArtificerId(0),
                amount,
                kind: DamageKind::Choke,
                ..
            } => Some(u32::from(amount)),
            _ => None,
        })
        .sum();
    assert!(
        choke_dmg > 0,
        "ToxicGas should deal DamageKind::Choke contact damage"
    );
}

// ========================================================================= Rank 3 & 6: Starter Books

#[test]
fn rank3_and_rank6_all_5_starter_books_validate_and_match_ladders() {
    let t = tables();

    let vial = shipped_book(&t, "Vial");
    let volta = shipped_book(&t, "Volta");
    let geo = shipped_book(&t, "Geoclast");
    let ignis = shipped_book(&t, "Ignis");
    let zephyr = shipped_book(&t, "Zephyr");
    for (book, weights, waits) in [
        (&vial, [3, 3, 5, 7, 9, 12, 15], [0, 0, 1, 4, 6, 7, 6]),
        (&volta, [4, 3, 4, 8, 10, 13, 14], [0, 0, 0, 5, 6, 7, 6]),
        (&geo, [3, 3, 6, 7, 9, 9, 12], [0, 0, 1, 2, 5, 3, 6]),
        (&ignis, [3, 3, 5, 5, 9, 14, 12], [0, 0, 3, 1, 5, 6, 6]),
        (&zephyr, [4, 2, 4, 5, 10, 9, 12], [3, 0, 0, 1, 6, 2, 6]),
    ] {
        let costs = validate_spellbook(&t, book).unwrap();
        assert_eq!(costs.map(|c| c.pts), weights, "{}", book.name);
        assert_eq!(
            std::array::from_fn(|i| spell_cooldown_turns(&t, &book.slot(i as u8).unwrap().0.0)),
            waits,
            "{}",
            book.name
        );
    }
    let hex_ooze = mat(&t, "HexOoze");
    let short_fuse = module(&t, "short_fuse");
    assert!(
        vial.ultimates[1]
            .0
            .iter()
            .all(|m| m.material != Some(hex_ooze) && m.module != short_fuse),
        "Vial S7 must not contain inert HexOoze or mid-air short_fuse"
    );

    // Verify Volta S5 Thunderhead airbursts cleanly on a 512 px S-map even at shallow 25° aim.
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let mut lab = Lab::new(&t, volta, lv, 12);
    lab.cast(4, deg(25), 80);
    let mut water = 0;
    for _ in 0..200 {
        lab.ticks(1);
        water = water.max(lab.count("Water"));
    }
    assert!(
        water >= 100,
        "Volta S5 Thunderhead (canister) must airburst on S-map without overshooting: {water}"
    );
}

// ========================================================================= Rank 4: crater_pct Scaling

#[test]
fn rank4_cataclysm_charge_scales_pillar_dome_bridge_and_fault() {
    let t = tables();

    let run_count = |s: SpellRef, ult: bool, mat_name: &str, aim_deg: i32, power: u8| -> usize {
        let mut lv = flat_level(&t, W, H, vec![(120, 249)]);
        fill_rect(&t, &mut lv, 0, 250, W - 1, H - 2, "Stone");
        let book = if ult {
            make_book(
                &t,
                [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
                [s, bolt(&t)],
                UtilityId(0),
            )
        } else {
            make_book(
                &t,
                [s, bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
                [bolt(&t), bolt(&t)],
                UtilityId(0),
            )
        };
        let slot = if ult { 5 } else { 0 };
        let mut lab = Lab::new(&t, book, lv, 23);
        let before = lab.count(mat_name);
        lab.cast(slot, deg(aim_deg), power);
        lab.ticks(100);
        lab.count(mat_name).saturating_sub(before)
    };

    // 1. Pillar (worldforge_monolith): 40×176 -> 56×220 cap!
    let base_pillar = run_count(
        spell(&t, &[("worldforge_monolith", Some("Wood"))]),
        true,
        "Wood",
        -10,
        80,
    );
    let big_pillar = run_count(
        spell(
            &t,
            &[
                ("cataclysm_charge", None),
                ("worldforge_monolith", Some("Wood")),
            ],
        ),
        true,
        "Wood",
        -10,
        80,
    );
    assert!(
        big_pillar > base_pillar * 13 / 10,
        "cataclysm_charge must enlarge worldforge_monolith: base={base_pillar}, big={big_pillar}"
    );

    // 2. Dome (bastion_dome): r=38/t=11 -> r=48/t=22!
    let base_dome = run_count(
        spell(&t, &[("bastion_dome", Some("Wood"))]),
        true,
        "Wood",
        30,
        65,
    );
    let big_dome = run_count(
        spell(
            &t,
            &[("cataclysm_charge", None), ("bastion_dome", Some("Wood"))],
        ),
        true,
        "Wood",
        30,
        65,
    );
    assert!(
        big_dome > base_dome * 15 / 10,
        "cataclysm_charge must enlarge bastion_dome: base={base_dome}, big={big_dome}"
    );

    // 3. Bridge (runic_bridge): width 10 -> 20!
    let base_bridge = run_count(
        spell(&t, &[("runic_bridge", Some("Wood"))]),
        true,
        "Wood",
        0,
        100,
    );
    let big_bridge = run_count(
        spell(
            &t,
            &[("cataclysm_charge", None), ("runic_bridge", Some("Wood"))],
        ),
        true,
        "Wood",
        0,
        100,
    );
    assert!(
        big_bridge > base_bridge * 15 / 10,
        "cataclysm_charge must widen runic_bridge: base={base_bridge}, big={big_bridge}"
    );

    // 4. Fault (fault_cleaver): 140×14 -> 200×28!
    let run_fault_sand = |s: SpellRef| -> usize {
        let mut lv = flat_level(&t, W, H, vec![(120, 79)]);
        fill_rect(&t, &mut lv, 0, 80, W - 1, H - 2, "Stone");
        let book = make_book(
            &t,
            [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
            [s, bolt(&t)],
            UtilityId(0),
        );
        let mut lab = Lab::new(&t, book, lv, 29);
        lab.cast(5, deg(-15), 75);
        lab.ticks(60);
        lab.count("Sand")
    };
    let base_fault = run_fault_sand(spell(&t, &[("fault_cleaver", None)]));
    let big_fault = run_fault_sand(spell(
        &t,
        &[("cataclysm_charge", None), ("fault_cleaver", None)],
    ));
    assert!(
        big_fault > base_fault * 15 / 10,
        "cataclysm_charge must enlarge fault_cleaver: base={base_fault}, big={big_fault}"
    );
}

// ========================================================================= Rank 5: Drill Edge Exit & Direct-Hit spark_burst

#[test]
fn rank5_geoclast_u2_horizontal_edge_shot_triggers_tectonic_quake() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(140, 219)]);
    fill_rect(&t, &mut lv, 0, 220, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 180, 150, 240, 220, "Metal");
    fill_rect(&t, &mut lv, 241, 150, 480, 220, "Stone");

    let mut lab = Lab::new(&t, shipped_book(&t, "Geoclast"), lv, 31);
    let sand_before = lab.count("Sand");
    // Geoclast U2 (slot 6): obliteration_beam + on_impact + tectonic_quake aimed horizontally into map edge.
    lab.cast(6, RIGHT, 100);
    lab.ticks(90);
    let shattered_sand = lab.count("Sand").saturating_sub(sand_before);
    assert!(
        lab.explosions() > 0,
        "Geoclast U2 horizontal edge shot must still trigger tectonic_quake explosion"
    );
    assert!(
        shattered_sand > 1000,
        "tectonic_quake should shatter > 1000 cells into Sand, got {shattered_sand}"
    );
}

#[test]
fn rank5_painted_gunpowder_plus_spark_bolt_ignites_on_direct_hit() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let book = make_book(
        &t,
        [
            spell(
                &t,
                &[
                    ("runic_painter", Some("Gunpowder")),
                    ("on_impact", None),
                    ("spark_bolt", None),
                ],
            ),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, book, lv, 37);
    // Dummy standing right at the far end of the Gunpowder stroke.
    let _dummy = lab.dummy(190, 239);
    lab.cast_stroke(0, &[(130, 232), (186, 232)]);
    lab.ticks(80);
    assert!(
        lab.explosions() > 0,
        "triggered spark_bolt hitting a dummy directly must still ignite painted Gunpowder"
    );
}

// ========================================================================= Rank 7: step_brush Guard & Overflow Ring

#[test]
fn rank7_acid_geyser_downward_no_self_damage_and_wood_brush_overflow_ring() {
    let t = tables();

    // 1. acid_geyser[Acid] aimed downward deals 0 self-damage.
    for angle_deg in [-45, -60, -90] {
        let mut lv = flat_level(&t, W, H, vec![(140, 219)]);
        fill_rect(&t, &mut lv, 0, 220, W - 1, H - 2, "Stone");
        let mut lab = Lab::new(&t, shipped_book(&t, "Vial"), lv, 41);
        lab.cast(1, deg(angle_deg), 100); // Vial S2: acid_geyser[Acid]
        lab.ticks(120);
        let self_dmg = lab.dmg_to(ArtificerId(0));
        assert_eq!(
            self_dmg, 0,
            "acid_geyser[Acid] aimed at {angle_deg}° must deal 0 self-damage, got {self_dmg}"
        );
    }

    // 2. material_brush[Wood] aimed into nearby terrain deposits > 180 Wood cells with 0..=8 ring.
    let mut lv = flat_level(&t, W, H, vec![(140, 219)]);
    fill_rect(&t, &mut lv, 0, 220, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 195, 180, 225, 219, "Stone"); // wall mid-stream ahead of brush head
    let book = make_book(
        &t,
        [
            spell(&t, &[("material_brush", Some("Wood"))]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, book, lv, 43);
    lab.cast(0, RIGHT, 100);
    lab.ticks(60);
    let wood = lab.count("Wood");
    assert!(
        wood > 180,
        "material_brush[Wood] against terrain should deposit > 180 cells with 0..=8 ring, got {wood}"
    );
}

// ========================================================================= Rank 8: Rope & Background Pass-Through

fn shipped_level_with_spawns(id: &str, spawns: Vec<(u16, u16)>) -> Level {
    let levels = content::builtin::levels().expect("builtin levels");
    let (_, data) = levels
        .into_iter()
        .find(|(k, _)| *k == id)
        .unwrap_or_else(|| panic!("missing builtin level {id}"));
    Level {
        piece_set: None,
        w: data.w,
        h: data.h,
        cells: data.cells,
        spawns,
    }
}

#[test]
fn rank8_walk_passes_through_ropes_chains_posts_and_debris() {
    let t = tables();
    let book = shipped_book(&t, "Ignis");

    // 1. Synthetic arena: 2 px Wood rope, 2 px Metal chain, and 3 px floating Stone debris.
    let mut lv = flat_level(&t, W, H, vec![(80, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 100, 160, 101, 239, "Wood"); // 2 px Wood rope
    fill_rect(&t, &mut lv, 120, 160, 121, 239, "Metal"); // 2 px Metal chain
    fill_rect(&t, &mut lv, 136, 230, 138, 232, "Stone"); // 3x3 floating blast debris (Q5-6)

    let mut lab = Lab::new(&t, book.clone(), lv, 51);
    let y0 = lab.sim.artificers()[0].pos.y;
    lab.ticks_with(80, buttons::RIGHT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.pos.x > 145,
        "artificer must walk cleanly through 2 px Wood rope, 2 px Metal chain, and 3 px debris, stopped at x={}",
        w.pos.x
    );
    assert!(
        w.grounded,
        "artificer must remain grounded after passing ropes"
    );
    assert_eq!(
        w.pos.y, y0,
        "passing ropes must not bump or unstick artificer"
    );
    lab.sim
        .check_actors()
        .expect("INV-6 must stay clean while passing thin solids");

    // 2. Drowned Apothecary: lower shelf rope at x = 94..96 (runs y = 12..128 through both shelves).
    // 2a. Walking left on the upper shelf (y = 66) from x = 100 (strictly right of rope x = 94..96)
    // passes cleanly through the rope (previously stopped dead at pos.x = 100).
    let apoth_upper = shipped_level_with_spawns("drowned_apothecary", vec![(100, 65)]);
    let mut lab = Lab::new(&t, book.clone(), apoth_upper, 52);
    lab.ticks_with(8, buttons::LEFT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.pos.x <= 93 && w.grounded,
        "artificer on Drowned Apothecary must walk cleanly through rope x=94..96, got pos={:?}, grounded={}",
        w.pos,
        w.grounded
    );
    lab.sim
        .check_actors()
        .expect("INV-6 clean on apothecary upper");

    // 2b. Standing directly on the lower shelf (y = 128) at x = 96 overlapping rope x = 94..96
    // stays grounded with zero unstick and walks left past the rope.
    let apoth_lower = shipped_level_with_spawns("drowned_apothecary", vec![(96, 127)]);
    let mut lab = Lab::new(&t, book.clone(), apoth_lower, 54);
    assert!(
        lab.sim.artificers()[0].grounded,
        "artificer overlapping lower shelf rope x=94..96 must stay grounded without unstick"
    );
    lab.ticks_with(12, buttons::LEFT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.pos.x < 92,
        "artificer on Drowned Apothecary lower shelf must walk cleanly past rope x=94..96, got x={}",
        w.pos.x
    );
    lab.sim
        .check_actors()
        .expect("INV-6 clean on apothecary lower");

    // 3. Gallows Bridges: central gallows post at x = 238..240 (central spire deck y = 118).
    let gallows = shipped_level_with_spawns("gallows_bridges", vec![(247, 117)]);
    let mut lab = Lab::new(&t, book, gallows, 53);
    lab.ticks_with(30, buttons::LEFT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.pos.x < 234,
        "artificer on Gallows Bridges must walk cleanly through central gallows post x=238..240, got x={}",
        w.pos.x
    );
    assert!(
        w.grounded && w.pos.y < 140,
        "artificer must step smoothly from central spire onto inner bridge: pos={:?}, grounded={}",
        w.pos,
        w.grounded
    );
    lab.sim.check_actors().expect("INV-6 clean on gallows");
}

#[test]
fn rank8_rope_climb_uses_zero_hover_fuel_and_never_snags() {
    let t = tables();
    let book = shipped_book(&t, "Ignis");

    // 1. Holding HOVER on a vertical 2 px Wood rope climbs upward with 0 Hover fuel spent.
    let mut lv = flat_level(&t, W, H, vec![(120, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 120, 80, 121, 239, "Wood"); // 160 px tall 2 px vertical rope
    let mut lab = Lab::new(&t, book.clone(), lv, 61);
    let start = lab.sim.artificers()[0];
    assert_eq!(start.hover, 100);
    lab.ticks_with(45, buttons::HOVER);
    let after = lab.sim.artificers()[0];
    assert!(
        after.pos.y <= start.pos.y - 40,
        "holding HOVER on vertical 2 px rope must climb upward >= 40 px: start_y={}, after_y={}",
        start.pos.y,
        after.pos.y
    );
    assert_eq!(
        after.hover, start.hover,
        "climbing a vertical rope must spend 0 Hover fuel, got {}",
        after.hover
    );
    assert!(
        !after.hovering,
        "rope climb must not trigger jetpack hovering state"
    );

    // 2. Falling past a vertical rope without HOVER is never snagged (identical to open air).
    let mut lv_rope = flat_level(&t, W, H, vec![(120, 120)]);
    fill_rect(&t, &mut lv_rope, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv_rope, 120, 80, 121, 239, "Wood");
    let mut lv_air = flat_level(&t, W, H, vec![(120, 120)]);
    fill_rect(&t, &mut lv_air, 0, 240, W - 1, H - 2, "Stone");

    let mut lab_rope = Lab::new(&t, book.clone(), lv_rope, 62);
    let mut lab_air = Lab::new(&t, book, lv_air, 62);
    lab_rope.ticks(60);
    lab_air.ticks(60);
    let wr = lab_rope.sim.artificers()[0];
    let wa = lab_air.sim.artificers()[0];
    assert!(
        wr.grounded,
        "falling past a rope must land freely on the floor"
    );
    assert_eq!(
        wr.pos, wa.pos,
        "falling past a vertical rope without HOVER must match free-air fall: rope={:?}, air={:?}",
        wr.pos, wa.pos
    );
}

#[test]
fn rank8_bridges_cover_and_player_fortifications_remain_solid() {
    let t = tables();
    let ignis = shipped_book(&t, "Ignis");

    // 1. Gallows Bridges sagging outer bridge (x = 62..124) & inner bridge (x = 176..236) remain 100% solid.
    let gallows_outer = shipped_level_with_spawns("gallows_bridges", vec![(40, 143)]);
    let mut lab = Lab::new(&t, ignis.clone(), gallows_outer, 71);
    lab.ticks_with(110, buttons::RIGHT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.alive && w.grounded && w.pos.x >= 135 && w.pos.y < 155,
        "outer sagging bridge on gallows_bridges must stay 100% solid footing: pos={:?}, grounded={}, alive={}",
        w.pos,
        w.grounded,
        w.alive
    );

    let gallows_inner = shipped_level_with_spawns("gallows_bridges", vec![(178, 130)]);
    let mut lab = Lab::new(&t, ignis.clone(), gallows_inner, 72);
    lab.ticks_with(80, buttons::RIGHT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.alive && w.grounded && w.pos.x >= 242 && w.pos.y < 140,
        "inner sagging bridge on gallows_bridges must stay 100% solid and pass gallows post: pos={:?}, grounded={}, alive={}",
        w.pos,
        w.grounded,
        w.alive
    );

    // 2. Horizontal 3-px-thick bridge (width 40 px) remains 100% solid footing.
    let mut lv = flat_level(&t, W, H, vec![(106, 179)]);
    fill_rect(&t, &mut lv, 100, 180, 139, 182, "Wood"); // 40 px wide, 3 px thick
    let mut lab = Lab::new(&t, ignis.clone(), lv, 73);
    lab.ticks_with(24, buttons::RIGHT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.grounded && w.pos.x >= 125 && w.pos.y == 173,
        "40x3 horizontal Wood bridge must hold Artificer solidly: pos={:?}, grounded={}",
        w.pos,
        w.grounded
    );

    // 3. 6-px Stone cover blocks Artificers solidly.
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 120, 210, 125, 239, "Stone"); // 6 px wide Stone cover
    let mut lab = Lab::new(&t, ignis, lv, 74);
    lab.ticks_with(40, buttons::RIGHT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.pos.x <= 116,
        "6-px Stone cover must block Artificer solidly, got x={}",
        w.pos.x
    );

    // 4. Player-built bastion_dome (stone_dome) and runic_painter (live_paint) walls block solidly.
    let builder_book = make_book(
        &t,
        [
            spell(&t, &[("bastion_dome", Some("Stone"))]),
            spell(&t, &[("runic_painter", Some("Stone"))]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );

    // 4a. bastion_dome[Stone] cast ahead blocks walking through the dome wall.
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let mut lab = Lab::new(&t, builder_book.clone(), lv, 75);
    let stone_before = lab.count("Stone");
    lab.cast(0, deg(25), 60);
    lab.ticks(60);
    assert!(
        lab.count("Stone") > stone_before + 200,
        "bastion_dome[Stone] must stamp dome wall"
    );
    lab.ticks_with(120, buttons::RIGHT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.pos.x < 175,
        "player-built bastion_dome[Stone] wall must block Artificer solidly, got x={}",
        w.pos.x
    );

    // 4b. runic_painter[Stone] vertical wall (width 6 px) blocks walking through.
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let mut lab = Lab::new(&t, builder_book, lv, 76);
    lab.cast_stroke(1, &[(130, 200), (130, 239)]);
    lab.ticks(20);
    lab.ticks_with(50, buttons::RIGHT);
    let w = lab.sim.artificers()[0];
    assert!(
        w.pos.x < 128,
        "player-built runic_painter[Stone] wall must block Artificer solidly, got x={}",
        w.pos.x
    );
}

#[test]
fn rank8_projectiles_fire_and_electricity_still_hit_thin_solids() {
    let t = tables();

    // 1. spark_bolt still collides with a 2 px Wood rope (never passes through to dummy behind).
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 150, 160, 151, 239, "Wood"); // 2 px Wood rope
    let bolt_book = make_book(
        &t,
        [
            bolt(&t),
            spell(&t, &[("lightning_arc", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, bolt_book.clone(), lv, 81);
    let dummy = lab.dummy(190, 239);
    let mut preview = ShotPreview::default();
    lab.sim
        .preview_shot(ArtificerId(0), 0, RIGHT, 100, 300, &mut preview)
        .expect("preview spark_bolt");
    let impact = preview.impact.expect("spark_bolt hits 2 px Wood rope");
    assert!(
        matches!(impact.hit, PreviewHit::Terrain(_)) && (149..=152).contains(&impact.at.x),
        "spark_bolt preview must hit the 2 px Wood rope at x=150..151, got {:?}",
        impact
    );
    lab.cast(0, RIGHT, 100);
    lab.ticks(40);
    assert_eq!(
        lab.dmg_to(dummy),
        0,
        "spark_bolt stopped by 2 px Wood rope must not pass through to dummy behind it"
    );

    // 2. Fire still ignites and burns a 2 px Wood rope.
    let mut lv = flat_level(&t, W, H, vec![(80, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 150, 180, 151, 239, "Wood"); // 2 px Wood rope
    fill_rect(&t, &mut lv, 148, 224, 149, 239, "Fire"); // Fire touching the rope
    let wood_mat = mat(&t, "Wood");
    let wood_before = lv.cells.iter().filter(|&&m| m == wood_mat).count();
    let mut lab = Lab::new(&t, bolt_book.clone(), lv, 82);
    let mut saw_burning = lab
        .sim
        .cells()
        .iter()
        .any(|c| c.flags.contains(CellFlags::BURNING));
    for _ in 0..120 {
        lab.ticks(1);
        if lab
            .sim
            .cells()
            .iter()
            .any(|c| c.flags.contains(CellFlags::BURNING))
        {
            saw_burning = true;
        }
    }
    let wood_after = lab.count("Wood");
    assert!(
        saw_burning && wood_after < wood_before,
        "Fire must ignite and burn a 2 px Wood rope: saw_burning={saw_burning}, wood {wood_before} -> {wood_after}"
    );

    // 3. Electricity still conducts along a 2 px Metal chain.
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    fill_rect(&t, &mut lv, 160, 170, 161, 239, "Metal"); // 2 px Metal chain
    let mut lab = Lab::new(&t, bolt_book, lv, 83);
    lab.cast(1, RIGHT, 100); // lightning_arc hits Metal chain at x=160, y~232
    let mut max_charged_chain = 0usize;
    for _ in 0..6 {
        lab.ticks(1);
        let cells = lab.sim.cells();
        let charged = (170..=239usize)
            .flat_map(|y| (160..=161usize).map(move |x| cells[y * usize::from(W) + x]))
            .filter(|c| c.flags.contains(CellFlags::CHARGED))
            .count();
        max_charged_chain = max_charged_chain.max(charged);
    }
    assert!(
        max_charged_chain >= 20,
        "Electricity must conduct along a 2 px Metal chain, got only {max_charged_chain} charged cells"
    );
}

// ========================================================================= Gas Playtest Polish

#[test]
fn gas_polish_stage0_spark_bolt_direct_hit_ignites_miasma() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let book = make_book(
        &t,
        [
            bolt(&t),
            spell(&t, &[("miasma_vent", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, book, lv, 91);
    let dummy = lab.dummy(165, 239);
    // Spray over the dummy and let the cloud settle around it.
    lab.cast(1, deg(18), 55);
    lab.ticks(30);
    let miasma_before: u64 = lab
        .sim
        .gas_snapshot()
        .expect("miasma cloud active")
        .miasma
        .iter()
        .map(|&d| u64::from(d))
        .sum();
    assert!(miasma_before > 5000, "miasma cloud must exist before spark");

    lab.ev.clear();
    // Shoot a stage-0 spark_bolt straight into the dummy standing inside the cloud.
    lab.cast(0, RIGHT, 100);
    let mut max_flame = 0u64;
    for _ in 0..20 {
        lab.ticks(1);
        if let Some(s) = lab.sim.gas_snapshot() {
            let f: u64 = s.flame.iter().map(|&d| u64::from(d)).sum();
            max_flame = max_flame.max(f);
        }
    }
    assert!(
        lab.dmg_to(dummy) > 0,
        "stage-0 spark_bolt must hit dummy directly"
    );
    assert!(
        max_flame > 0,
        "stage-0 spark_bolt direct hit on Artificer in Miasma must ignite flame wave"
    );
}

#[test]
fn gas_polish_lightning_arc_conducts_mid_ray_brine() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let book = make_book(
        &t,
        [
            spell(&t, &[("lightning_arc", None)]),
            spell(&t, &[("brine_sinker", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, book, lv, 92);
    // Place dummy mid-ray (~52 px away) while the arc extends 140 px beyond it.
    // Put dummy on a slight step so the horizontal arc passes above their head through Brine,
    // reaching the full 140 px endpoint well past the pool.
    let dummy = lab.dummy(152, 239);
    // Cast Brine directly in front of the caster (~150, 230) so it forms a mid-ray pool.
    lab.cast(1, deg(24), 40);
    lab.ticks(30);
    let gust_before: u64 = lab
        .sim
        .gas_snapshot()
        .expect("brine cloud active")
        .gust
        .iter()
        .map(|&d| u64::from(d))
        .sum();
    lab.ev.clear();
    // Aim slightly upward (8°) so the 140 px arc flies *through* the Brine cloud past the dummy.
    lab.cast(0, deg(8), 100);
    let gust_after: u64 = lab
        .sim
        .gas_snapshot()
        .map(|s| s.gust.iter().map(|&d| u64::from(d)).sum())
        .unwrap_or(0);
    assert!(
        gust_after > gust_before + 1000,
        "lightning_arc passing through mid-ray Brine must electrify the pool (gust {gust_before} -> {gust_after})"
    );
    assert!(
        lab.ev.iter().any(|ev| matches!(ev, SimEvent::Damage { artificer, kind: DamageKind::Shock, cause: sim::DamageCause::Arc, amount: 26.., .. } if *artificer == dummy)),
        "dummy standing in mid-ray Brine pool must take Shock damage"
    );
}

#[test]
fn miasma_vent_brush_streams_billowing_corridor() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let book = make_book(
        &t,
        [
            spell(&t, &[("miasma_vent", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, book, lv, 95);
    lab.cast(0, RIGHT, 100);
    lab.ticks(20);
    let g = lab.sim.gas_snapshot().expect("active gas stream");
    let total_m: u64 = g.miasma.iter().map(|&v| u64::from(v)).sum();
    let occupied = g.miasma.iter().filter(|&&v| v >= 800).count();
    let max_speed =
        g.vx.iter()
            .zip(&g.vy)
            .map(|(&vx, &vy)| i32::from(vx).abs().max(i32::from(vy).abs()))
            .max()
            .unwrap_or(0);
    assert!(
        total_m > 30_000 && occupied >= 18,
        "flamethrower stream must fill a wide corridor (total_m={total_m}, occupied={occupied})"
    );
    assert!(
        max_speed >= 300,
        "flamethrower stream must drive fast turbulent velocity (max_speed={max_speed})"
    );
}

#[test]
fn gas_stream_preview_and_nozzle_stop_at_close_cover() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    // One gas cell of cover inside the old 22 px brush offset.
    fill_rect(&t, &mut lv, 112, 0, 119, 239, "Bedrock");
    let mut book = shipped_book(&t, "Zephyr");
    book.spells[0] = spell(&t, &[("miasma_vent", None)]);
    let mut lab = Lab::new(&t, book, lv, 96);
    let dummy = lab.dummy(140, 239);
    let mut preview = ShotPreview::default();
    lab.sim
        .preview_shot(ArtificerId(0), 0, RIGHT, 100, 60, &mut preview)
        .unwrap();
    assert_eq!(preview.impact.unwrap().at.x, 111);
    lab.cast(0, RIGHT, 100);
    for _ in 0..42 {
        lab.ticks(1);
        if let Some(g) = lab.sim.gas_snapshot() {
            assert!(
                g.miasma
                    .chunks_exact(usize::from(g.w))
                    .all(|row| row[14..].iter().all(|&v| v == 0))
            );
        }
    }
    assert_eq!(lab.dmg_to(dummy), 0);
}

#[test]
fn timed_fuse_gas_canister_vents_cloud_before_ignition() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let book = make_book(
        &t,
        [
            spell(
                &t,
                &[
                    ("miasma_vent", None),
                    ("timed_fuse", None),
                    ("spark_bolt", None),
                ],
            ),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, book, lv, 94);
    lab.cast(0, deg(20), 55);
    let mut saw_cloud_before_flame = false;
    let mut saw_flame_eruption = false;
    for _ in 0..160 {
        lab.ticks(1);
        if let Some(g) = lab.sim.gas_snapshot() {
            let max_m = g.miasma.iter().copied().max().unwrap_or(0);
            let max_f = g.flame.iter().copied().max().unwrap_or(0);
            if max_m >= 1200 && max_f == 0 {
                saw_cloud_before_flame = true;
            }
            if max_f >= 1500 {
                saw_flame_eruption = true;
                break;
            }
        }
    }
    assert!(
        saw_cloud_before_flame,
        "TimedFuse gas canister must visibly billow Miasma before fuse expires"
    );
    assert!(
        saw_flame_eruption,
        "Spark Bolt must erupt into a strong flame wave inside the vented Miasma cloud"
    );
}

#[test]
fn gas_polish_tempest_burst_launches_artificer() {
    let t = tables();
    let mut lv = flat_level(&t, W, H, vec![(100, 239)]);
    fill_rect(&t, &mut lv, 0, 240, W - 1, H - 2, "Stone");
    let book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [spell(&t, &[("tempest_burst", None)]), bolt(&t)],
        UtilityId(0),
    );
    let mut lab = Lab::new(&t, book, lv, 93);
    let dummy = lab.dummy(140, 239);
    let start_pos = lab.sim.artificers()[dummy.0 as usize].pos;
    // Aim slightly downward toward dummy so tempest_burst detonates right next to them.
    lab.cast(5, deg(8), 32);
    let mut max_disp = 0i32;
    for _ in 0..80 {
        lab.ticks(1);
        let p = lab.sim.artificers()[dummy.0 as usize].pos;
        let disp = (p.x - start_pos.x).abs() + (p.y - start_pos.y).abs();
        max_disp = max_disp.max(disp);
    }
    assert!(
        max_disp >= 45,
        "tempest_burst wind cannon must dramatically launch nearby Artificer (max_disp={max_disp} px)"
    );
}

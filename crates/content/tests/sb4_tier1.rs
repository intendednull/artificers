//! SB-4 Tier 1 Noita Runes (`artificer-spec.md` §14.1):
//! indices `26..=31` (`short_fuse`, `rail_lens`, `twin_fork`, `float_rune`, `abyssal_drill`,
//! `starburst_ring`). Verifies append-only indices, `ultimate_only` & budget validation, and
//! live execution in `Sim` including 72°-spaced 5-way `starburst_ring` radial rings and
//! symmetric 2-way `twin_fork` splits.

use std::sync::Arc;

use sim::tables::{DeliveryKind, ModuleKind, StatMod, TriggerKind};
use sim::{
    Act, ArtificerId, Level, MatId, MatchConfig, MatchInit, MatchMode, ModuleRef, Needs, SandboxOp,
    SeatInit, Sim, SimEvent, SpellRef, Spellbook, SpellbookError, Tables, TeamId, TickInput,
    TombstoneMask, UtilityId, validate_spellbook,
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

fn make_book(t: &Tables, std0: SpellRef, ult0: SpellRef) -> Spellbook {
    let b = Spellbook {
        name: "SB4".into(),
        spells: [std0, bolt(t), bolt(t), bolt(t), bolt(t)],
        ultimates: [ult0, bolt(t)],
        swift: UtilityId(0),
    };
    validate_spellbook(t, &b).expect("test spellbook validates");
    b
}

fn open_level(t: &Tables, spawn: (u16, u16)) -> Level {
    let mut lv = Level::flat(W, H);
    let bedrock = mat(t, "Bedrock");
    for c in &mut lv.cells[usize::from(H - 1) * usize::from(W)..] {
        *c = bedrock;
    }
    // Small pedestal under the caster when spawned mid-air.
    if spawn.1 < H - 2 {
        for x in spawn.0.saturating_sub(6)..=(spawn.0 + 6).min(W - 1) {
            lv.cells[usize::from(spawn.1 + 1) * usize::from(W) + usize::from(x)] = bedrock;
        }
    }
    lv.spawns = vec![spawn];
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
    sim: Sim,
    ev: Vec<SimEvent>,
}

impl Lab {
    fn new(t: &Arc<Tables>, book: Spellbook, lv: Level) -> Lab {
        let init = MatchInit {
            seed: 42,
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

    fn cell_mat(&self, x: u16, y: u16) -> MatId {
        self.sim.cells()[usize::from(y) * usize::from(W) + usize::from(x)].mat
    }
}

#[test]
fn tier1_indices_definitions_and_ultimate_rules_match_spec() {
    let t = tables();
    assert!(t.modules.len() >= 32, "expected at least 32 modules");

    // Indices 26..=31 match artificer-spec.md §14.1 verbatim.
    let short_fuse = &t.modules[26];
    assert_eq!(short_fuse.id, "short_fuse");
    assert_eq!(
        short_fuse.kind,
        ModuleKind::Trigger(TriggerKind::Timer { ticks: 30 })
    );
    assert_eq!(short_fuse.pts, 1);
    assert!(!short_fuse.ultimate_only);

    let rail_lens = &t.modules[27];
    assert_eq!(rail_lens.id, "rail_lens");
    assert_eq!(rail_lens.kind, ModuleKind::Modifier);
    assert_eq!(rail_lens.pts, 2);
    assert!(!rail_lens.ultimate_only);
    assert_eq!(
        rail_lens.mods,
        vec![StatMod::GravityPct(10), StatMod::DamagePct(120)]
    );

    let twin_fork = &t.modules[28];
    assert_eq!(twin_fork.id, "twin_fork");
    assert_eq!(twin_fork.kind, ModuleKind::Modifier);
    assert_eq!(twin_fork.pts, 2);
    assert!(!twin_fork.ultimate_only);
    // 44 deg in binary angle: (44 * 65536 + 180) / 360 = 8010.
    assert_eq!(
        twin_fork.mods,
        vec![
            StatMod::Copies(2),
            StatMod::Spread(8010),
            StatMod::DamagePct(75),
            StatMod::CellsPct(85),
        ]
    );

    let float_rune = &t.modules[29];
    assert_eq!(float_rune.id, "float_rune");
    assert_eq!(float_rune.kind, ModuleKind::Modifier);
    assert_eq!(float_rune.pts, 1);
    assert!(!float_rune.ultimate_only);
    assert_eq!(
        float_rune.mods,
        vec![StatMod::GravityPct(0), StatMod::Bounces(2)]
    );

    let abyssal_drill = &t.modules[30];
    assert_eq!(abyssal_drill.id, "abyssal_drill");
    assert_eq!(
        abyssal_drill.kind,
        ModuleKind::Delivery(DeliveryKind::Drill)
    );
    assert_eq!(abyssal_drill.pts, 4);
    assert!(abyssal_drill.ultimate_only);
    assert_eq!(abyssal_drill.stats.damage, 14);
    assert_eq!(abyssal_drill.stats.range, 150);

    let starburst_ring = &t.modules[31];
    assert_eq!(starburst_ring.id, "starburst_ring");
    assert_eq!(starburst_ring.kind, ModuleKind::Modifier);
    assert_eq!(starburst_ring.pts, 4);
    assert!(starburst_ring.ultimate_only);
    // 288 deg in binary angle: (288 * 65536 + 180) / 360 = 52429.
    assert_eq!(
        starburst_ring.mods,
        vec![
            StatMod::Copies(5),
            StatMod::Spread(52429),
            StatMod::DamagePct(60),
            StatMod::CellsPct(80),
        ]
    );

    // ultimate_only enforcement: abyssal_drill & starburst_ring rejected in standard slots.
    for apex in ["abyssal_drill", "starburst_ring"] {
        let bad_slot = if apex == "abyssal_drill" {
            spell(&t, &[(apex, None)])
        } else {
            spell(&t, &[(apex, None), ("spark_bolt", None)])
        };
        let bad_book = Spellbook {
            name: "Bad".into(),
            spells: [bad_slot, bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
            ultimates: [bolt(&t), bolt(&t)],
            swift: UtilityId(0),
        };
        let errs = validate_spellbook(&t, &bad_book).expect_err("must reject apex in std slot");
        assert!(
            errs.contains(&SpellbookError::UltimateOnlyInStandardSlot { slot: 0, pos: 0 }),
            "{apex}: got {errs:?}"
        );
    }

    // Standard budget check: twin_fork(2) + rail_lens(2) + float_rune(1) + lobbed_bomb(3) = 8 pts (<= 10).
    let std_combo = spell(
        &t,
        &[
            ("twin_fork", None),
            ("rail_lens", None),
            ("float_rune", None),
            ("lobbed_bomb", None),
        ],
    );
    let ult_combo = spell(
        &t,
        &[
            ("abyssal_drill", None),
            ("short_fuse", None),
            ("starburst_ring", None),
            ("cataclysm_charge", None),
            ("lobbed_bomb", None),
        ],
    );
    let costs = validate_spellbook(&t, &make_book(&t, std_combo, ult_combo)).expect("legal");
    assert_eq!(costs[0].pts, 8);
    assert_eq!(costs[5].pts, 16);
}

#[test]
fn short_fuse_detonates_at_30_ticks() {
    let t = tables();
    let book = make_book(
        &t,
        spell(
            &t,
            &[
                ("float_rune", None),
                ("canister", None),
                ("short_fuse", None),
                ("spark_bolt", None),
            ],
        ),
        bolt(&t),
    );
    let mut lab = Lab::new(&t, book, open_level(&t, (100, 150)));
    lab.cast(0, RIGHT, 80);
    // Cast tick itself advances age to 1; 28 more ticks reaches age 29 (still only the carrier).
    assert_eq!(lab.sim.bodies().len(), 1);
    lab.ticks(28);
    let spawns_before = lab
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    assert_eq!(spawns_before, 1);
    lab.ticks(1);
    // Tick 30: short_fuse fires payload.
    let spawns_after = lab
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    assert_eq!(spawns_after, 2, "short_fuse must fire at 30 ticks");
}

#[test]
fn rail_lens_flattens_arc_and_boosts_direct_damage() {
    let t = tables();
    let book = Spellbook {
        name: "Rail".into(),
        spells: [
            spell(&t, &[("lobbed_bomb", None)]),
            spell(&t, &[("rail_lens", None), ("lobbed_bomb", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        ultimates: [bolt(&t), bolt(&t)],
        swift: UtilityId(0),
    };
    validate_spellbook(&t, &book).expect("valid");

    // 1. Arc flatness: rail_lens cuts gravity to 10%, so after 20 ticks the projectile drops
    //    dramatically less than a plain lobbed_bomb.
    let mut plain = Lab::new(&t, book.clone(), open_level(&t, (60, 140)));
    plain.cast(0, RIGHT, 100);
    plain.ticks(20);
    let plain_y = plain.sim.bodies()[0].pos.y;

    let mut rail = Lab::new(&t, book.clone(), open_level(&t, (60, 140)));
    rail.cast(1, RIGHT, 100);
    rail.ticks(20);
    let rail_y = rail.sim.bodies()[0].pos.y;

    assert!(
        rail_y < plain_y - 20,
        "rail_lens should stay much flatter than plain lob: rail_y={rail_y}, plain_y={plain_y}"
    );

    // 2. Direct damage boost: rail_lens + spark_bolt (12 * 120% = 14) vs plain spark_bolt (12).
    let dmg_book = Spellbook {
        name: "RailDmg".into(),
        spells: [
            spell(&t, &[("spark_bolt", None)]),
            spell(&t, &[("rail_lens", None), ("spark_bolt", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        ultimates: [bolt(&t), bolt(&t)],
        swift: UtilityId(0),
    };
    let mut lab = Lab::new(&t, dmg_book, open_level(&t, (100, H - 2)));
    lab.step(TickInput {
        act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: 180, y: H - 2 })),
        ..TickInput::default()
    });
    let dummy_id = ArtificerId(1);
    let hp0 = lab
        .sim
        .artificers()
        .into_iter()
        .find(|w| w.id == dummy_id)
        .unwrap()
        .hp;
    lab.cast(1, RIGHT, 100);
    lab.ticks(25);
    let hp1 = lab
        .sim
        .artificers()
        .into_iter()
        .find(|w| w.id == dummy_id)
        .unwrap()
        .hp;
    assert!(
        hp0 - hp1 >= 14,
        "rail_lens spark_bolt should deal at least 14 direct dmg (12 * 120%), dealt {}",
        hp0 - hp1
    );
}

#[test]
fn twin_fork_splits_symmetrically_at_44_degrees() {
    let t = tables();
    let book = make_book(
        &t,
        spell(
            &t,
            &[
                ("twin_fork", None),
                ("float_rune", None),
                ("spark_bolt", None),
            ],
        ),
        bolt(&t),
    );
    let mut lab = Lab::new(&t, book, open_level(&t, (100, 150)));
    lab.cast(0, RIGHT, 100);
    let bodies = lab.sim.bodies();
    assert_eq!(bodies.len(), 2, "twin_fork must spawn 2 bodies");
    // Symmetric about RIGHT (angle 0): equal vx > 0, opposite vy (+/- 22 deg).
    assert_eq!(bodies[0].vx, bodies[1].vx);
    assert!(bodies[0].vx > 0);
    assert_eq!(bodies[0].vy, -bodies[1].vy);
    // sin(22 deg) ~ 0.3746, cos(22 deg) ~ 0.9272 => |vy| / vx ~ 0.404.
    let ratio_x1000 = i64::from(bodies[0].vy.abs()) * 1000 / i64::from(bodies[0].vx);
    assert!(
        (395..=415).contains(&ratio_x1000),
        "expected tan(22 deg) ~ 0.404, got {ratio_x1000}/1000"
    );
}

#[test]
fn float_rune_flies_weightless_and_bounces_twice() {
    let t = tables();
    let book = make_book(
        &t,
        spell(&t, &[("float_rune", None), ("spark_bolt", None)]),
        bolt(&t),
    );
    let mut lv = open_level(&t, (100, 200));
    // First check pure horizontal weightlessness over open air, then bounce twice inside an
    // overhead stone chamber so the returning bolt never clips the caster.
    let mut flat = Lab::new(&t, book.clone(), lv.clone());
    flat.cast(0, RIGHT, 100);
    let y0 = flat.sim.bodies()[0].pos.y;
    flat.ticks(10);
    let b = flat.sim.bodies()[0];
    assert_eq!(b.vy, 0, "float_rune must have zero vertical velocity");
    assert_eq!(b.pos.y, y0, "float_rune must not drop under gravity");

    // Angled up-right into a ceiling + right wall so it bounces twice in the air clear of caster.
    fill(&t, &mut lv, 100, 110, 240, 115, "Stone");
    fill(&t, &mut lv, 235, 110, 240, 220, "Stone");
    let mut lab = Lab::new(&t, book, lv);
    lab.cast(0, 8_192, 100); // 45 deg up-right
    let mut prev = (lab.sim.bodies()[0].vx, lab.sim.bodies()[0].vy);
    let mut bounces = 0u32;
    for _ in 0..100 {
        lab.ticks(1);
        if let Some(body) = lab.sim.bodies().first() {
            let flipped_x = body.vx.signum() != 0 && body.vx.signum() != prev.0.signum();
            let flipped_y = body.vy.signum() != 0 && body.vy.signum() != prev.1.signum();
            if flipped_x || flipped_y {
                bounces += 1;
                prev = (body.vx, body.vy);
            }
        } else {
            break;
        }
    }
    assert_eq!(bounces, 2, "float_rune must grant 2 bounces");
    assert!(
        lab.ev.iter().any(|e| matches!(e, SimEvent::Impact { .. })),
        "bolt should impact after spending its 2 bounces"
    );
}

#[test]
fn abyssal_drill_bores_150_px_through_stone() {
    let t = tables();
    let book = make_book(&t, bolt(&t), spell(&t, &[("abyssal_drill", None)]));
    let mut lv = open_level(&t, (80, 150));
    fill(&t, &mut lv, 100, 130, 300, 170, "Stone");
    let mut lab = Lab::new(&t, book, lv);
    let cy = lab.sim.artificers()[0].pos.y as u16;
    let cx = lab.sim.artificers()[0].pos.x as u16;
    lab.cast(5, RIGHT, 100);
    // tunnel_drill only bores 55 px; abyssal_drill bores 150 px cleanly through Stone.
    assert_eq!(
        lab.cell_mat(cx + 145, cy),
        MatId::AIR,
        "abyssal_drill must bore past 145 px"
    );
    assert_eq!(
        lab.cell_mat(cx + 165, cy),
        mat(&t, "Stone"),
        "abyssal_drill must stop at 150 px range"
    );
}

#[test]
fn starburst_ring_fans_five_copies_at_72_degree_intervals() {
    let t = tables();
    let book = make_book(
        &t,
        bolt(&t),
        spell(
            &t,
            &[
                ("starburst_ring", None),
                ("float_rune", None),
                ("spark_bolt", None),
            ],
        ),
    );
    let mut lab = Lab::new(&t, book, open_level(&t, (256, 200)));
    // Hover up into clear mid-air so downward ring prongs don't immediately bounce off the pedestal.
    for _ in 0..40 {
        lab.step(TickInput {
            buttons: sim::buttons::HOVER,
            ..TickInput::default()
        });
    }
    let origin = lab.sim.artificers()[0].pos;
    lab.cast(5, RIGHT, 100);
    let bodies = lab.sim.bodies();
    assert_eq!(bodies.len(), 5, "starburst_ring must spawn 5 copies");

    // Copies at -144°, -72°, 0°, +72°, +144°:
    // - Copy 2 (centre) flies straight right (vx > 0, vy == 0).
    // - Copies 1 & 3 sit at +/-72° (vx > 0, opposite vy).
    // - Copies 0 & 4 sit at +/-144° (vx < 0, opposite vy).
    // - Vector sum of all 5 velocities is ~0 (even 5-fold symmetry!).
    assert!(bodies[2].vx > 0 && bodies[2].vy == 0);
    assert_eq!(bodies[1].vx, bodies[3].vx);
    assert_eq!(bodies[1].vy, -bodies[3].vy);
    assert!(bodies[1].vx > 0 && bodies[1].vy.abs() > bodies[1].vx);

    assert_eq!(bodies[0].vx, bodies[4].vx);
    assert_eq!(bodies[0].vy, -bodies[4].vy);
    assert!(bodies[0].vx < 0 && bodies[0].vx.abs() > bodies[0].vy.abs());

    let sum_vx: i64 = bodies.iter().map(|b| i64::from(b.vx)).sum();
    let sum_vy: i64 = bodies.iter().map(|b| i64::from(b.vy)).sum();
    assert!(
        sum_vx.abs() <= 16 && sum_vy.abs() <= 16,
        "5-way 72° ring velocities should cancel symmetrically: sum=({sum_vx}, {sum_vy})"
    );

    // After 5 ticks, all 5 copies have fanned out into distinct directions in 4 quadrants + right.
    lab.ticks(5);
    let after = lab.sim.bodies();
    assert_eq!(after.len(), 5);
    assert!(after[0].pos.x < origin.x && after[0].pos.y > origin.y);
    assert!(after[1].pos.x > origin.x && after[1].pos.y > origin.y);
    assert!(after[2].pos.x > origin.x && after[2].pos.y == origin.y);
    assert!(after[3].pos.x > origin.x && after[3].pos.y < origin.y);
    assert!(after[4].pos.x < origin.x && after[4].pos.y < origin.y);
}

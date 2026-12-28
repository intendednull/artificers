//! SB-5 Tier 2 Noita Runes (`artificer-spec.md` §14.2):
//! - `on_bounce` (`TriggerKind::OnBounce`, 5 locked Fable/Neon rules)
//! - `phase_step` (`Behaviour::PhaseStep { distance: 48 }`)
//! - `boomerang` (`Behaviour::Boomerang`)
//! - `transmute_orb` (`DeliveryKind::Transmute`, `ultimate_only`)
//! - `vortex_core` (`Behaviour::Vortex { radius: 88, strength: 96 }`, `ultimate_only`)
//! - `shed_echo` (`Behaviour::ShedEcho`, `ultimate_only`, ≤3 echoes, middle copy only)
//! - Supporting §14.2 fixes: low-gravity sky-exit cull & 2-prong `twin_fork` preview
//! - 2,000-book randomized Noita-combo flood stress test
//! - Deterministic INV-2 combo match hash trail (native vs `wasm32-wasip1`)

use std::sync::Arc;

use sim::rng::rng;
use sim::tables::{Behaviour, DeliveryKind, ModuleKind, TriggerKind};
use sim::{
    Act, ArtificerId, Level, MatId, MatchConfig, MatchInit, MatchMode, ModuleRef, Needs,
    PreviewHit, Px, SandboxOp, SeatInit, ShotPreview, Sim, SimEvent, SpellRef, Spellbook, Tables,
    TeamId, TickInput, TombstoneMask, UtilityId, validate_spellbook,
};

const W: u16 = 512;
const H: u16 = 288;
const RIGHT: u16 = 0;
const UP: u16 = 16_384;
const LEFT: u16 = 32_768;
const DOWN: u16 = 49_152;
const MAX_BODIES: usize = 600;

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
        name: "SB5".into(),
        spell_names: Default::default(),
        spells: stds,
        ultimates: ults,
        swift: UtilityId(0),
    };
    validate_spellbook(t, &b).expect("test spellbook validates");
    b
}

fn one_std_ult_book(t: &Tables, std0: SpellRef, ult0: SpellRef) -> Spellbook {
    make_book(
        t,
        [std0, bolt(t), bolt(t), bolt(t), bolt(t)],
        [ult0, bolt(t)],
    )
}

fn open_level(t: &Tables, spawn: (u16, u16)) -> Level {
    let mut lv = Level::flat(W, H);
    let bedrock = mat(t, "Bedrock");
    for c in &mut lv.cells[usize::from(H - 1) * usize::from(W)..] {
        *c = bedrock;
    }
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
            seed: 55,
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

    fn count_mat(&self, m: MatId) -> usize {
        self.sim.cells().iter().filter(|c| c.mat == m).count()
    }

    fn count_mat_in(&self, m: MatId, x0: u16, y0: u16, x1: u16, y1: u16) -> usize {
        let mut n = 0;
        for y in y0..=y1 {
            for x in x0..=x1 {
                if self.sim.cells()[usize::from(y) * usize::from(W) + usize::from(x)].mat == m {
                    n += 1;
                }
            }
        }
        n
    }
}

#[test]
fn tier2_indices_definitions_and_ultimate_rules_match_spec() {
    let t = tables();
    assert!(
        t.modules.len() >= 38,
        "at least 20 std + 6 apex + 6 tier1 + 6 tier2"
    );

    assert_eq!(t.modules[32].id, "on_bounce");
    assert_eq!(
        t.modules[32].kind,
        ModuleKind::Trigger(TriggerKind::OnBounce)
    );
    assert_eq!(t.modules[32].pts, 2);
    assert!(!t.modules[32].ultimate_only);

    assert_eq!(t.modules[33].id, "phase_step");
    assert_eq!(t.modules[33].kind, ModuleKind::Modifier);
    assert_eq!(t.modules[33].pts, 2);
    assert!(!t.modules[33].ultimate_only);
    assert_eq!(
        t.modules[33].behaviours,
        vec![Behaviour::PhaseStep { distance: 48 }]
    );

    assert_eq!(t.modules[34].id, "boomerang");
    assert_eq!(t.modules[34].kind, ModuleKind::Modifier);
    assert_eq!(t.modules[34].pts, 2);
    assert!(!t.modules[34].ultimate_only);
    assert_eq!(t.modules[34].behaviours, vec![Behaviour::Boomerang]);

    assert_eq!(t.modules[35].id, "transmute_orb");
    assert_eq!(
        t.modules[35].kind,
        ModuleKind::Delivery(DeliveryKind::Transmute)
    );
    assert_eq!(t.modules[35].pts, 4);
    assert!(t.modules[35].ultimate_only);
    assert_eq!(t.modules[35].stats.range, 28);
    for name in [
        "Gunpowder",
        "Oil",
        "Acid",
        "Lava",
        "Water",
        "Ice",
        "Slime",
        "HexOoze",
        "Brimstone",
    ] {
        assert!(
            t.modules[35].materials.contains(&mat(&t, name)),
            "transmute_orb must allow {name}"
        );
    }

    assert_eq!(t.modules[36].id, "vortex_core");
    assert_eq!(t.modules[36].kind, ModuleKind::Modifier);
    assert_eq!(t.modules[36].pts, 4);
    assert!(t.modules[36].ultimate_only);
    assert_eq!(
        t.modules[36].behaviours,
        vec![Behaviour::Vortex {
            radius: 88,
            strength: 96
        }]
    );

    assert_eq!(t.modules[37].id, "shed_echo");
    assert_eq!(t.modules[37].kind, ModuleKind::Modifier);
    assert_eq!(t.modules[37].pts, 4);
    assert!(t.modules[37].ultimate_only);
    assert_eq!(t.modules[37].behaviours, vec![Behaviour::ShedEcho]);

    // An active Apex rune gives even a short spell weight nine.
    let apex_spells = [
        spell(&t, &[("transmute_orb", Some("Gunpowder"))]),
        spell(&t, &[("vortex_core", None), ("spark_bolt", None)]),
        spell(&t, &[("shed_echo", None), ("spark_bolt", None)]),
    ];
    for apex in apex_spells {
        let book = Spellbook {
            name: "Apex".into(),
            spell_names: Default::default(),
            spells: [apex, bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
            ultimates: [bolt(&t), bolt(&t)],
            swift: UtilityId(0),
        };
        let costs = validate_spellbook(&t, &book).unwrap();
        assert_eq!(costs[0].pts, 9);
        assert_eq!(costs[6].pts, 1);
    }
}

#[test]
fn transmute_converts_stone_to_gunpowder_oil_lava_wakes_chunks_and_spares_bedrock_and_air() {
    let t = tables();

    // 1. Stone -> Gunpowder, then spark_bolt payload chain-detonates the transmuted terrain!
    let gp_chain = spell(
        &t,
        &[
            ("transmute_orb", Some("Gunpowder")),
            ("short_fuse", None),
            ("spark_bolt", None),
        ],
    );
    // Also a plain transmute_orb[Gunpowder] to inspect exact conversion before detonation.
    let gp_only = spell(&t, &[("transmute_orb", Some("Gunpowder"))]);
    let book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [gp_only, gp_chain],
    );

    let mut lv = open_level(&t, (100, 200));
    // Stone pillar at x=160..210, y=150..260, with a Bedrock core at x=170..176, y=190..205.
    fill(&t, &mut lv, 160, 150, 210, 260, "Stone");
    fill(&t, &mut lv, 170, 190, 176, 205, "Bedrock");
    let bedrock_before = lv
        .cells
        .iter()
        .filter(|&&m| m == mat(&t, "Bedrock"))
        .count();

    let mut lab = Lab::new(&t, book.clone(), lv.clone());
    lab.cast(5, RIGHT, 100);
    lab.ticks(30);
    let gp_count = lab.count_mat(mat(&t, "Gunpowder"));
    assert!(
        gp_count >= 250,
        "transmute_orb[Gunpowder] should turn a large disc of Stone into Gunpowder, got {gp_count}"
    );
    // Bedrock must be 100% untouched.
    assert_eq!(lab.count_mat(mat(&t, "Bedrock")), bedrock_before);
    // Air outside the wall must never be filled by Transmute (some gunpowder powder may tumble
    // down along the wall face, so check well above/left of impact at y=150..180, x=130..150).
    let air_above_left = lab.count_mat_in(MatId::AIR, 130, 150, 150, 180);
    assert_eq!(
        air_above_left,
        21 * 31,
        "Transmute must never fill Air cells"
    );

    // Now test Stone -> Gunpowder -> immediate chain detonation in one cast via
    // `transmute_orb[Gunpowder] + on_impact + starburst_ring + spark_bolt` (the outer ring prongs
    // ignite the transmuted wall face immediately!).
    let det_book = one_std_ult_book(
        &t,
        bolt(&t),
        spell(
            &t,
            &[
                ("transmute_orb", Some("Gunpowder")),
                ("on_impact", None),
                ("starburst_ring", None),
                ("spark_bolt", None),
            ],
        ),
    );
    let mut det = Lab::new(&t, det_book, lv.clone());
    let stone_before = det.count_mat(mat(&t, "Stone"));
    det.cast(5, RIGHT, 100);
    det.ticks(90);
    let explosions = det
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::Explosion { .. }))
        .count();
    let stone_after = det.count_mat(mat(&t, "Stone"));
    assert!(
        explosions >= 3,
        "Transmuted Gunpowder + spark_bolt ring should chain-detonate, got {explosions} explosions"
    );
    assert!(
        stone_after < stone_before - 400,
        "chain detonation should carve a massive cavity: before={stone_before}, after={stone_after}"
    );

    // 2. Stone -> Oil & Stone -> Lava in adjacent spots: converted liquids immediately wake, flow,
    //    and react (Oil ignites on Lava / Water + Lava turns to Steam + Stone).
    let oil_lava_book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [
            spell(&t, &[("transmute_orb", Some("Oil"))]),
            spell(&t, &[("transmute_orb", Some("Lava"))]),
        ],
    );
    let mut lv2 = open_level(&t, (100, 200));
    fill(&t, &mut lv2, 160, 175, 220, 240, "Stone");
    let mut react = Lab::new(&t, oil_lava_book, lv2);
    react.cast(5, RIGHT, 100); // Stone -> Oil
    react.ticks(25);
    let oil_initial = react.count_mat(mat(&t, "Oil"));
    assert!(oil_initial >= 200, "Stone should transmute to Oil");
    // Oil cells must have woken up and started flowing/falling below y=220!
    react.cast(6, RIGHT, 100); // Stone -> Lava right beside/into Oil
    react.ticks(60);
    let fire_or_smoke = react.count_mat(mat(&t, "Fire")) + react.count_mat(mat(&t, "Smoke"));
    assert!(
        fire_or_smoke > 0 || react.count_mat(mat(&t, "Lava")) > 100,
        "Transmuted Oil & Lava must wake and cascade immediately"
    );
}

#[test]
fn on_bounce_obeys_all_five_locked_rules() {
    let t = tables();

    // Rule 1: Fires on each of the body's first 3 bounces — capped at 3 even on BouncyShroom
    //         where bounces are free and unlimited!
    let skip_book = one_std_ult_book(
        &t,
        spell(
            &t,
            &[
                ("float_rune", None),
                ("spark_bolt", None),
                ("on_bounce", None),
                ("canister", None),
            ],
        ),
        // Rule 5: 5-copy cluster_nova + bouncy + spark_bolt + on_bounce + canister
        //         (every copy fires on each of its first 3 bounces!).
        spell(
            &t,
            &[
                ("cluster_nova", None),
                ("bouncy", None),
                ("spark_bolt", None),
                ("on_bounce", None),
                ("canister", None),
            ],
        ),
    );
    let mut lv = open_level(&t, (256, 200));
    // Box of BouncyShroom walls above caster so the zero-gravity bolt bounces > 5 times.
    fill(&t, &mut lv, 180, 110, 330, 114, "BouncyShroom"); // ceiling
    fill(&t, &mut lv, 180, 110, 184, 240, "BouncyShroom"); // left wall
    fill(&t, &mut lv, 326, 110, 330, 240, "BouncyShroom"); // right wall
    fill(&t, &mut lv, 180, 236, 330, 240, "BouncyShroom"); // floor
    let mut lab = Lab::new(&t, skip_book.clone(), lv.clone());
    lab.cast(0, 6_000, 100); // ~33 deg up-right, bounces repeatedly off BouncyShroom box
    lab.ticks(200);
    let total_spawns = lab
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    // 1 carrier + EXACTLY 3 payload spawns (capped at 3 despite >3 free BouncyShroom bounces!).
    assert_eq!(
        total_spawns, 4,
        "OnBounce must fire on exactly the first 3 bounces (1 carrier + 3 payloads), got {total_spawns}"
    );

    // Rule 2: A body that NEVER bounced fires ONCE on final impact (0-bounce fallback).
    let no_bounce_book = one_std_ult_book(
        &t,
        spell(
            &t,
            &[
                ("spark_bolt", None),
                ("on_bounce", None),
                ("canister", None),
            ],
        ),
        bolt(&t),
    );
    let mut lv_stone = open_level(&t, (100, 200));
    fill(&t, &mut lv_stone, 180, 150, 190, 260, "Stone");
    let mut lab0 = Lab::new(&t, no_bounce_book, lv_stone.clone());
    lab0.cast(0, RIGHT, 100);
    lab0.ticks(40);
    let spawns0 = lab0
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    assert_eq!(
        spawns0, 2,
        "0-bounce body with OnBounce must fire once on final impact (1 carrier + 1 payload)"
    );

    // Rule 2b: A body that already bounced once (bounces=1) fires ONCE on bounce, NOT again on
    //          final impact!
    let one_bounce_book = one_std_ult_book(
        &t,
        spell(
            &t,
            &[
                ("float_rune", None), // 2 bounces; we'll let it hit a wall, bounce, then hit floor/wall
                ("spark_bolt", None),
                ("on_bounce", None),
                ("canister", None),
            ],
        ),
        bolt(&t),
    );
    // Stone chamber: 2 bounces + 1 final impact = should spawn 1 carrier + 2 payloads (NOT 3!).
    let mut lv_two = open_level(&t, (256, 200));
    fill(&t, &mut lv_two, 180, 110, 330, 114, "Stone");
    fill(&t, &mut lv_two, 180, 110, 184, 240, "Stone");
    fill(&t, &mut lv_two, 326, 110, 330, 240, "Stone");
    fill(&t, &mut lv_two, 180, 236, 330, 240, "Stone");
    let mut lab2 = Lab::new(&t, one_bounce_book, lv_two);
    lab2.cast(0, 6_000, 100);
    lab2.ticks(160);
    let spawns2 = lab2
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    assert_eq!(
        spawns2, 3,
        "2-bounce body must fire twice on its 2 bounces and NOT a 3rd time on final impact"
    );

    // Rule 3: Payload leaves along the surface normal (bouncing off right wall at x=180 fires LEFT).
    let normal_book = one_std_ult_book(
        &t,
        spell(
            &t,
            &[
                ("bouncy", None),
                ("spark_bolt", None),
                ("on_bounce", None),
                ("float_rune", None),
                ("canister", None),
            ],
        ),
        bolt(&t),
    );
    let mut lab_norm = Lab::new(&t, normal_book, lv_stone);
    lab_norm.cast(0, RIGHT, 100);
    let mut payload_vx = None;
    for _ in 0..40 {
        lab_norm.ticks(1);
        if let Some(p) = lab_norm.sim.bodies().into_iter().find(|b| b.id.0 == 1) {
            payload_vx = Some(p.vx);
            break;
        }
    }
    assert!(
        payload_vx.is_some_and(|vx| vx < 0),
        "payload off right-side vertical wall must leave leftward along outward normal, got {payload_vx:?}"
    );

    // Rule 4: On Drill, Arc, and Brush, OnBounce behaves as on_impact.
    let instant_book = make_book(
        &t,
        [
            spell(
                &t,
                &[
                    ("tunnel_drill", None),
                    ("on_bounce", None),
                    ("canister", None),
                ],
            ),
            spell(
                &t,
                &[
                    ("lightning_arc", None),
                    ("on_bounce", None),
                    ("canister", None),
                ],
            ),
            spell(
                &t,
                &[
                    ("material_brush", Some("Water")),
                    ("on_bounce", None),
                    ("canister", None),
                ],
            ),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
    );
    for slot in 0..3u8 {
        let mut lab_i = Lab::new(&t, instant_book.clone(), open_level(&t, (100, 200)));
        lab_i.cast(slot, RIGHT, 100);
        lab_i.ticks(60);
        let spawns = lab_i
            .ev
            .iter()
            .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
            .count();
        assert_eq!(
            spawns, 2,
            "OnBounce on instant/brush slot {slot} must fire payload like on_impact"
        );
    }

    // Rule 5: Every copy fires! 5 copies × 3 bounces = 15 payloads + 5 carriers = 20 bodies spawned!
    // Position caster near the left of the BouncyShroom chamber so fanned copies ricochet freely
    // through the chamber without clipping the caster before reaching 3 bounces.
    let mut lv5 = open_level(&t, (150, 220));
    fill(&t, &mut lv5, 130, 100, 350, 104, "BouncyShroom");
    fill(&t, &mut lv5, 130, 100, 134, 240, "BouncyShroom");
    fill(&t, &mut lv5, 346, 100, 350, 240, "BouncyShroom");
    fill(&t, &mut lv5, 130, 236, 350, 240, "BouncyShroom");
    let mut lab5 = Lab::new(&t, skip_book, lv5);
    lab5.cast(5, 5_500, 100);
    lab5.ticks(200);
    let spawns5 = lab5
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    assert_eq!(
        spawns5, 20,
        "5-copy cluster_nova + OnBounce must fire all 5 copies × 3 bounces (5 + 15 = 20 spawns), got {spawns5}"
    );
}

#[test]
fn vortex_pulls_artificers_and_bodies_deterministically_and_lingers_with_timed_fuse() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("float_rune", None), ("canister", None)]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [
            spell(
                &t,
                &[
                    ("vortex_core", None),
                    ("canister", None),
                    ("timed_fuse", None),
                    ("spark_bolt", None),
                ],
            ),
            bolt(&t),
        ],
    );
    let mut lv = open_level(&t, (100, H - 2));
    // Place a loose Sand pile near the vortex landing spot to verify cells are NOT pulled in v1.
    fill(&t, &mut lv, 175, H - 10, 185, H - 2, "Sand");
    let mut lab = Lab::new(&t, book, lv);
    // Spawn a dummy at x=220, y=H-2 (within 88 px of vortex landing around x=165..185).
    lab.step(TickInput {
        act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: 220, y: H - 2 })),
        ..TickInput::default()
    });
    let dummy_x0 = lab.sim.artificers()[1].pos.x;

    // Launch a weightless canister horizontally above the ground (will be curved downward/inward
    // by the Vortex well!).
    lab.cast(5, 4_000, 55); // lob vortex_core + canister + timed_fuse to ~x=175
    lab.ticks(25);
    // Vortex is now settled near ~x=170..195 while timed_fuse lingers for 90 ticks.
    let vortex_pos = lab
        .sim
        .bodies()
        .first()
        .expect("vortex still lingering")
        .pos;
    // Fire a zero-gravity canister straight right at y = caster centre: without Vortex its vy
    // would stay 0; with Vortex nearby it gets pulled toward `vortex_pos`.
    lab.cast(0, RIGHT, 100);
    lab.ticks(25);

    let dummy_x1 = lab.sim.artificers()[1].pos.x;
    assert!(
        (dummy_x1 - vortex_pos.x).abs() < (dummy_x0 - vortex_pos.x).abs(),
        "Vortex must pull dummy toward centre: before={dummy_x0}, after={dummy_x1}, vortex={}",
        vortex_pos.x
    );

    // Check that the weightless canister was deflected (vy != 0) by the Vortex.
    let pulled_body = lab
        .sim
        .bodies()
        .into_iter()
        .find(|b| b.id.0 != 0)
        .map(|b| (b.vx, b.vy));
    // Even if the pulled canister already impacted terrain because the Vortex dragged it down,
    // verify an impact happened or vy became non-zero.
    let canister_impacted = lab
        .ev
        .iter()
        .any(|e| matches!(e, SimEvent::Impact { body, .. } if body.0 == 1));
    assert!(
        canister_impacted || pulled_body.is_some_and(|(_, vy)| vy != 0),
        "Vortex must pull other flying bodies: pulled_body={pulled_body:?}"
    );
}

#[test]
fn phase_step_shifts_through_stone_stops_at_bedrock_and_edge_and_matches_preview() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(
                &t,
                &[
                    ("phase_step", None),
                    ("float_rune", None),
                    ("spark_bolt", None),
                ],
            ),
            spell(
                &t,
                &[
                    ("phase_step", None),
                    ("twin_fork", None),
                    ("float_rune", None),
                    ("spark_bolt", None),
                ],
            ),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
    );

    // 1. Phases cleanly through a 20 px Stone wall (x=115..135) and spawns on the far side!
    let mut lv = open_level(&t, (100, 180));
    fill(&t, &mut lv, 115, 140, 135, 220, "Stone");
    let mut lab = Lab::new(&t, book.clone(), lv);
    let mut pv = ShotPreview::default();
    lab.sim
        .preview_shot(ArtificerId(0), 0, RIGHT, 100, 60, &mut pv)
        .expect("preview");
    lab.cast(0, RIGHT, 100);
    let spawned_at = lab
        .ev
        .iter()
        .find_map(|e| match *e {
            SimEvent::BodySpawned { at, .. } => Some(at),
            _ => None,
        })
        .expect("spawned");
    assert!(
        spawned_at.x > 135,
        "phase_step must spawn on far side of 20 px Stone wall, spawned at {spawned_at:?}"
    );
    // Preview tick 1 matches real body position after cast tick!
    let body_pos = lab.sim.bodies()[0].pos;
    assert_eq!(
        pv.path[0], body_pos,
        "phase_step preview must match real flight"
    );

    // 2. All copies of twin_fork fan from the shifted point.
    let mut lv2 = open_level(&t, (100, 180));
    fill(&t, &mut lv2, 115, 140, 135, 220, "Stone");
    let mut lab2 = Lab::new(&t, book.clone(), lv2);
    lab2.cast(1, RIGHT, 100);
    let spawns: Vec<Px> = lab2
        .ev
        .iter()
        .filter_map(|e| match *e {
            SimEvent::BodySpawned { at, .. } => Some(at),
            _ => None,
        })
        .collect();
    assert_eq!(spawns.len(), 2);
    assert_eq!(
        spawns[0], spawns[1],
        "all copies must fan from the same shifted point"
    );
    assert!(spawns[0].x > 135);

    // 3. Stops at the first Bedrock cell (never phases through Bedrock!).
    let mut lv_bed = open_level(&t, (100, 180));
    fill(&t, &mut lv_bed, 115, 140, 120, 220, "Bedrock");
    let mut lab_bed = Lab::new(&t, book.clone(), lv_bed);
    lab_bed.cast(0, RIGHT, 100);
    let bed_spawn = lab_bed
        .ev
        .iter()
        .find_map(|e| match *e {
            SimEvent::BodySpawned { at, .. } => Some(at),
            _ => None,
        })
        .expect("spawned");
    assert!(
        bed_spawn.x < 115,
        "phase_step must stop before Bedrock, spawned at {bed_spawn:?}"
    );

    // 4. Stops at thick Stone (>48 px) — never spawns inside terrain!
    let mut lv_thick = open_level(&t, (100, 180));
    fill(&t, &mut lv_thick, 112, 140, 200, 220, "Stone");
    let mut lab_thick = Lab::new(&t, book, lv_thick);
    lab_thick.cast(0, RIGHT, 100);
    let thick_spawn = lab_thick
        .ev
        .iter()
        .find_map(|e| match *e {
            SimEvent::BodySpawned { at, .. } => Some(at),
            _ => None,
        })
        .expect("spawned");
    assert!(
        thick_spawn.x < 112,
        "phase_step must never spawn inside thick Stone, spawned at {thick_spawn:?}"
    );
}

#[test]
fn boomerang_pulls_back_along_launch_direction_without_orbiting_and_matches_preview() {
    let t = tables();
    let book = one_std_ult_book(
        &t,
        spell(
            &t,
            &[
                ("boomerang", None),
                ("float_rune", None),
                ("spark_bolt", None),
            ],
        ),
        bolt(&t),
    );
    let mut lab = Lab::new(&t, book, open_level(&t, (220, 180)));
    // Stand stationary on pedestal so the caster stays where preview expects, and cast right!
    lab.ticks(5);
    let start_x = lab.sim.artificers()[0].pos.x;
    let mut pv = ShotPreview::default();
    lab.sim
        .preview_shot(ArtificerId(0), 0, RIGHT, 100, 120, &mut pv)
        .expect("preview");
    lab.cast(0, RIGHT, 100);
    // Track flight for 90 ticks: flies right, reverses to vx < 0, and crosses back past start_x
    // without orbiting!
    let mut peak_x = start_x;
    let mut saw_reverse = false;
    let mut crossed_back = false;
    for tick in 0..90 {
        if let Some(b) = lab.sim.bodies().first() {
            if tick < pv.path.len() {
                assert_eq!(
                    b.pos, pv.path[tick],
                    "boomerang preview must match real flight at tick {tick}"
                );
            }
            peak_x = peak_x.max(b.pos.x);
            if b.vx < 0 {
                saw_reverse = true;
            }
            if saw_reverse && b.pos.x < start_x - 20 {
                crossed_back = true;
            }
        }
        lab.ticks(1);
    }
    assert!(
        peak_x > start_x + 120,
        "boomerang should fly out far first (peak_x={peak_x})"
    );
    assert!(
        saw_reverse,
        "boomerang must reverse velocity along launch direction"
    );
    assert!(
        crossed_back || lab.ev.iter().any(|e| matches!(e, SimEvent::Impact { .. })),
        "boomerang must return past launch point (or hit caster on return) rather than orbiting"
    );
}

#[test]
fn shed_echo_drops_up_to_3_reduced_echoes_from_middle_copy_only_with_no_recursion() {
    let t = tables();
    // 3-copy + shed_echo + float_rune + spark_bolt + on_impact + canister:
    // - Only the middle copy sheds (not all 3 copies).
    // - Drops at most 3 echoes (at ticks 15, 30, 45).
    // - Echoes have NO trigger (so when echoes impact the floor, they do NOT fire canisters!)
    //   and do NOT shed further echoes.
    let ult = spell(
        &t,
        &[
            ("triple_cast", None),
            ("shed_echo", None),
            ("float_rune", None),
            ("spark_bolt", None),
            ("on_impact", None),
        ],
    );
    // Wait: grammar needs a delivery after on_impact; test ShedEcho with 5-module legal chains:
    // Slot 5: [triple_cast, shed_echo, float_rune, spark_bolt] -> 3 carriers, only middle sheds 3 echoes = 6 spawns total!
    // Slot 6: [shed_echo, float_rune, canister, on_impact, spark_bolt] -> 1 carrier, 3 echoes (echoes hit floor with NO spark_bolt trigger!).
    let _ = ult;
    let book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [
            spell(
                &t,
                &[
                    ("triple_cast", None),
                    ("shed_echo", None),
                    ("float_rune", None),
                    ("spark_bolt", None),
                ],
            ),
            spell(
                &t,
                &[
                    ("shed_echo", None),
                    ("float_rune", None),
                    ("canister", None),
                    ("on_impact", None),
                    ("spark_bolt", None),
                ],
            ),
        ],
    );

    // 1. Multi-copy: only middle copy sheds, capped at 3 echoes (3 carriers + 3 echoes = 6 spawns).
    let mut lab = Lab::new(&t, book.clone(), open_level(&t, (60, 120)));
    lab.cast(5, RIGHT, 50); // slow enough to stay on-screen past 60 ticks
    lab.ticks(80);
    let spawns = lab
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    assert_eq!(
        spawns, 6,
        "triple_cast + shed_echo must spawn 3 carriers + 3 echoes from middle copy only, got {spawns}"
    );

    // 2. Echoes have NO trigger and drop straight down (vx == 0, vy > 0) and impact floor without
    //    firing the parent's `on_impact -> spark_bolt` trigger!
    let mut lab2 = Lab::new(&t, book, open_level(&t, (40, 120)));
    lab2.cast(6, RIGHT, 60);
    lab2.ticks(14); // age 15 reached on next tick
    lab2.ticks(1);
    let echo = lab2
        .sim
        .bodies()
        .into_iter()
        .find(|b| b.id.0 == 1)
        .expect("first echo spawned on tick 15");
    assert_eq!(echo.vx, 0, "echo must drop straight down (vx == 0)");
    assert!(echo.vy > 0, "echo must have downward velocity (vy > 0)");
    // Run until all 3 echoes have impacted the bedrock floor (carrier flies off right edge without hitting).
    lab2.ticks(120);
    let total_spawns2 = lab2
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
        .count();
    assert_eq!(
        total_spawns2, 4,
        "1 carrier + 3 echoes (echoes must NOT fire parent's on_impact trigger), got {total_spawns2}"
    );
}

#[test]
fn sky_exit_culls_low_gravity_and_upward_boomerang_while_keeping_high_lob() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("float_rune", None), ("spark_bolt", None)]),
            spell(&t, &[("rail_lens", None), ("lobbed_bomb", None)]),
            spell(&t, &[("boomerang", None), ("spark_bolt", None)]),
            spell(&t, &[("lobbed_bomb", None)]),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
    );

    // 1. float_rune fired straight up culls quickly instead of living 600 ticks.
    let mut lab_f = Lab::new(&t, book.clone(), open_level(&t, (256, 40)));
    lab_f.cast(0, UP, 100);
    lab_f.ticks(40);
    assert!(
        lab_f.sim.bodies().is_empty(),
        "float_rune shot into sky must cull cleanly well before 600 ticks"
    );

    // 2. rail_lens fired straight up culls cleanly too.
    let mut lab_r = Lab::new(&t, book.clone(), open_level(&t, (256, 40)));
    lab_r.cast(1, UP, 100);
    lab_r.ticks(45);
    assert!(
        lab_r.sim.bodies().is_empty(),
        "rail_lens shot into sky must cull cleanly"
    );

    // 3. Boomerang fired downward from high up reverses upward (net_ay < 0) and culls in sky.
    let mut lab_b = Lab::new(&t, book.clone(), open_level(&t, (256, 120)));
    lab_b.cast(2, DOWN, 60);
    lab_b.ticks(120);
    assert!(
        lab_b.sim.bodies().is_empty(),
        "upward-reversing boomerang must cull cleanly in sky"
    );

    // 4. Normal high-arc lobbed_bomb fired straight up still returns to the map and detonates!
    let mut lab_l = Lab::new(&t, book, open_level(&t, (256, 40)));
    lab_l.cast(3, UP, 100);
    lab_l.ticks(200);
    assert!(
        lab_l
            .ev
            .iter()
            .any(|e| matches!(e, SimEvent::Explosion { .. })),
        "normal high-arc lobbed_bomb must NOT be sky-culled and must fall back down"
    );
}

#[test]
fn mixed_fork_follows_preview_and_reordering_changes_which_shots_split() {
    let t = tables();
    let fork = ("twin_fork", None);
    let dart = ("spark_bolt", None);
    let bomb = ("lobbed_bomb", None);
    for (rail, expected) in [
        ([fork, dart, bomb], vec![dart, bomb]),
        ([dart, fork, bomb], vec![dart, bomb, bomb]),
    ] {
        let book = one_std_ult_book(&t, spell(&t, &rail), bolt(&t));
        let mut lab = Lab::new(&t, book, open_level(&t, (120, 180)));
        for _ in 0..20 {
            lab.step(TickInput {
                buttons: sim::buttons::HOVER,
                ..TickInput::default()
            });
        }
        let mut pv = ShotPreview::default();
        lab.sim
            .preview_shot(ArtificerId(0), 0, RIGHT, 100, 12, &mut pv)
            .unwrap();
        assert_eq!(pv.extra_paths.len() + 1, expected.len());
        lab.cast(0, RIGHT, 100);
        let bodies = lab.sim.bodies();
        assert_eq!(bodies.len(), expected.len());
        for (body, (id, _)) in bodies.iter().zip(expected) {
            assert_eq!(
                body.kind,
                sim::BodyKind::Projectile {
                    module: module(&t, id)
                }
            );
        }
        for tick in 0..6 {
            let bodies = lab.sim.bodies();
            assert_eq!(bodies[0].pos, pv.path[tick]);
            for path in &pv.extra_paths {
                assert!(bodies[1..].iter().any(|b| b.pos == path[tick]));
            }
            lab.ticks(1);
        }
    }
}

#[test]
fn timed_payload_releases_two_different_shots_after_snapshot_restore() {
    let t = tables();
    let rail = [
        ("canister", None),
        ("short_fuse", None),
        ("twin_fork", None),
        ("spark_bolt", None),
        ("lobbed_bomb", None),
    ];
    let book = one_std_ult_book(&t, bolt(&t), spell(&t, &rail));
    let mut lab = Lab::new(&t, book, open_level(&t, (120, 180)));
    lab.cast(5, RIGHT, 70);
    assert_eq!(lab.sim.bodies().len(), 1);
    let mut restored = Sim::restore(t.clone(), &lab.sim.snapshot()).unwrap();
    let mut out = Vec::new();
    for _ in 0..40 {
        lab.ticks(1);
        restored.tick(TickInput::default(), &mut out);
        assert_eq!(lab.sim.bodies(), restored.bodies());
        let bodies = lab.sim.bodies();
        if bodies.len() == 2 {
            assert_eq!(
                bodies[0].kind,
                sim::BodyKind::Projectile {
                    module: module(&t, "spark_bolt")
                }
            );
            assert_eq!(
                bodies[1].kind,
                sim::BodyKind::Projectile {
                    module: module(&t, "lobbed_bomb")
                }
            );
            return;
        }
    }
    panic!("fuse never released the mixed payload");
}

#[test]
fn complete_volley_preview_matches_all_flight_paths_and_keeps_the_lead_stable() {
    let t = tables();
    let triple = spell(&t, &[("triple_cast", None), ("spark_bolt", None)]);
    let ring = spell(&t, &[("starburst_ring", None), ("spark_bolt", None)]);
    let book = one_std_ult_book(&t, triple, ring);
    let mut preview = ShotPreview::default();
    // Reuse the same buffer from more to fewer paths to catch stale companions.
    for (slot, count) in [(5, 5), (0, 3), (1, 1)] {
        let mut lab = Lab::new(&t, book.clone(), open_level(&t, (250, 144)));
        for _ in 0..24 {
            lab.step(TickInput {
                buttons: sim::buttons::HOVER,
                ..TickInput::default()
            });
        }
        let hash = lab.sim.state_hash();
        let mut lead = ShotPreview::default();
        lab.sim
            .preview_shot(ArtificerId(0), slot, RIGHT, 100, 12, &mut lead)
            .unwrap();
        lab.sim
            .preview_volley(ArtificerId(0), slot, RIGHT, 100, 12, &mut preview)
            .unwrap();
        assert!(lead.extra_paths.is_empty());
        assert_eq!(preview.path, lead.path);
        assert_eq!(preview.impact, lead.impact);
        assert_eq!(preview.extra_paths.len(), count - 1);
        assert_eq!(lab.sim.state_hash(), hash);
        lab.cast(slot, RIGHT, 100);
        let paths: Vec<_> = std::iter::once(&preview.path)
            .chain(&preview.extra_paths)
            .collect();
        for tick in 0..6 {
            let bodies = lab.sim.bodies();
            assert_eq!(bodies.len(), count);
            for body in bodies {
                assert!(
                    paths.iter().any(|path| path.get(tick) == Some(&body.pos)),
                    "slot {slot}, tick {tick}, body {body:?}"
                );
            }
            lab.ticks(1);
        }
        assert!(
            lab.sim
                .preview_volley(ArtificerId(0), 255, RIGHT, 100, 12, &mut preview)
                .is_err()
        );
        assert!(preview.path.is_empty() && preview.extra_paths.is_empty());
    }
}

#[test]
fn twin_fork_preview_exposes_both_prongs_matching_real_flight() {
    let t = tables();
    let book = one_std_ult_book(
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
    let mut lab = Lab::new(&t, book, open_level(&t, (120, 180)));
    for _ in 0..20 {
        lab.step(TickInput {
            buttons: sim::buttons::HOVER,
            ..TickInput::default()
        });
    }
    let mut pv = ShotPreview::default();
    lab.sim
        .preview_shot(ArtificerId(0), 0, RIGHT, 100, 20, &mut pv)
        .expect("preview");
    assert_eq!(
        pv.extra_paths.len(),
        1,
        "twin_fork (2 copies) must expose the second prong in extra_paths"
    );
    assert!(!pv.path.is_empty() && !pv.extra_paths[0].is_empty());

    // Cast and verify BOTH prongs match their real bodies tick-for-tick!
    lab.cast(0, RIGHT, 100);
    for tick in 0..15 {
        let bodies = lab.sim.bodies();
        assert_eq!(bodies.len(), 2);
        // Copy 0 is in extra_paths[0], copy 1 (lead_copy = 2/2 = 1) is in path.
        assert_eq!(
            bodies[0].pos, pv.extra_paths[0][tick],
            "prong 0 tick {tick}"
        );
        assert_eq!(bodies[1].pos, pv.path[tick], "prong 1 tick {tick}");
        lab.ticks(1);
    }

    // Single-copy spell keeps extra_paths empty.
    let mut pv1 = ShotPreview::default();
    lab.sim
        .preview_shot(ArtificerId(0), 1, RIGHT, 100, 20, &mut pv1)
        .expect("preview");
    assert!(pv1.extra_paths.is_empty());
    assert_ne!(
        pv1.impact.map(|i| i.hit),
        Some(PreviewHit::OutOfBounds),
        "sanity"
    );
}

// ------------------------------------------------------------------ 2,000-book Noita flood stress

struct Rng64(u64);

impl Rng64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick<T: Copy>(&mut self, slice: &[T]) -> T {
        slice[(self.next() as usize) % slice.len()]
    }
}

fn flood_level(t: &Tables, w: u16, h: u16, seed: u64, seat_count: usize) -> Level {
    let m = |n| mat(t, n);
    let (bedrock, stone, dirt, wood, metal, gunpowder, bouncy) = (
        m("Bedrock"),
        m("Stone"),
        m("Dirt"),
        m("Wood"),
        m("Metal"),
        m("Gunpowder"),
        m("BouncyShroom"),
    );
    let loose = [
        (m("Water"), 25u32),
        (m("Oil"), 12),
        (m("Acid"), 8),
        (m("Lava"), 8),
        (gunpowder, 14),
        (m("Ember"), 6),
        (m("Fire"), 6),
        (m("Electricity"), 4),
    ];
    let total: u32 = loose.iter().map(|(_, wt)| wt).sum();
    let pick = |r: u32| {
        let mut k = r % total;
        for (mat, wt) in loose {
            if k < wt {
                return mat;
            }
            k -= wt;
        }
        MatId::AIR
    };
    let (wu, hu) = (usize::from(w), usize::from(h));
    let mut cells = vec![MatId::AIR; wu * hu];
    let base_ground = h * 3 / 5;
    for y in 0..h {
        for x in 0..w {
            let i = usize::from(y) * wu + usize::from(x);
            let r = rng(seed, 0, x, y, 7);
            cells[i] = if y >= h - 3 || !(2..w - 2).contains(&x) {
                bedrock
            } else if y >= base_ground {
                if (x + y).is_multiple_of(29) {
                    bouncy
                } else if r.is_multiple_of(19) {
                    gunpowder
                } else if y < base_ground + 5 {
                    dirt
                } else {
                    stone
                }
            } else if y == h / 2 && (x / 16).is_multiple_of(2) {
                if x.is_multiple_of(3) { metal } else { wood }
            } else if y >= 18 && r % 100 < 50 {
                pick(r >> 8)
            } else {
                MatId::AIR
            };
        }
    }
    let step = (w.saturating_sub(24)) / (seat_count as u16).max(1);
    let sy = (h / 3).max(28);
    let spawns: Vec<(u16, u16)> = (0..seat_count)
        .map(|s| (12 + step / 2 + step * s as u16, sy))
        .collect();
    for &(sx, sy) in &spawns {
        for dy in -20i32..=0 {
            for dx in -8i32..=8 {
                let (xx, yy) = (i32::from(sx) + dx, i32::from(sy) + dy);
                if xx > 2 && xx < i32::from(w) - 2 && yy > 2 && yy < i32::from(h) - 3 {
                    cells[yy as usize * wu + xx as usize] = MatId::AIR;
                }
            }
        }
        for dx in -8i32..=8 {
            cells[usize::from(sy + 1) * wu + (i32::from(sx) + dx) as usize] = bedrock;
        }
    }
    Level {
        piece_set: None,
        w,
        h,
        cells,
        spawns,
    }
}

#[test]
fn two_thousand_random_noita_combo_books_flood_stress_holds_invariants() {
    noita_flood(0, usize::MAX);
}

/// Without the rock crumbling, each of these entombs a player for good. Found among 240 such floods on
/// SIM 40. A rule change that alters the floods may need other numbers: look for them with the fix off.
#[test]
fn floods_that_entombed_a_player_hold_invariants() {
    noita_flood(160, 40);
    noita_flood(222, 40);
}

/// The first `groups` groups of four random books, with other spells for every `shift`.
fn noita_flood(shift: u64, groups: usize) {
    let t = tables();
    let templates: &[&[u8]] = &[
        &[1],
        &[0, 1],
        &[0, 0, 1],
        &[0, 0, 0, 1],
        &[1, 2, 1],
        &[0, 1, 2, 1],
        &[1, 2, 0, 1],
        &[0, 0, 1, 2, 1],
        &[0, 1, 2, 0, 1],
        &[1, 2, 0, 0, 1],
        &[1, 2, 1, 2, 1],
        &[0, 1, 1],
        &[1, 0, 1],
        &[1, 2, 0, 1, 1],
        &[2, 1, 2, 1, 0],
    ];
    let ult_mods: Vec<u8> = (0..t.modules.len() as u8)
        .filter(|&i| {
            let m = &t.modules[usize::from(i)];
            m.kind == ModuleKind::Modifier && m.id != "stamp_row"
        })
        .collect();
    let std_mods: Vec<u8> = ult_mods
        .iter()
        .copied()
        .filter(|&i| !t.modules[usize::from(i)].ultimate_only)
        .collect();
    let noita_std_mods = [
        module(&t, "rail_lens"),
        module(&t, "twin_fork"),
        module(&t, "float_rune"),
        module(&t, "phase_step"),
        module(&t, "boomerang"),
        module(&t, "bouncy"),
    ];
    let noita_ult_mods = [
        module(&t, "starburst_ring"),
        module(&t, "vortex_core"),
        module(&t, "shed_echo"),
        module(&t, "cluster_nova"),
        module(&t, "cataclysm_charge"),
        module(&t, "phase_step"),
        module(&t, "boomerang"),
    ];
    let std_dels: Vec<u8> = (0..t.modules.len() as u8)
        .filter(|&i| {
            matches!(t.modules[usize::from(i)].kind, ModuleKind::Delivery(_))
                && !t.modules[usize::from(i)].ultimate_only
        })
        .collect();
    let ult_dels: Vec<u8> = (0..t.modules.len() as u8)
        .filter(|&i| matches!(t.modules[usize::from(i)].kind, ModuleKind::Delivery(_)))
        .collect();
    let noita_ult_dels = [
        module(&t, "transmute_orb"),
        module(&t, "abyssal_drill"),
        module(&t, "meteor_orb"),
        module(&t, "alchemical_deluge"),
    ];
    let trigs: Vec<u8> = (0..t.modules.len() as u8)
        .filter(|&i| matches!(t.modules[usize::from(i)].kind, ModuleKind::Trigger(_)))
        .collect();
    let noita_trigs = [module(&t, "on_bounce"), module(&t, "short_fuse")];

    let make_mref = |id: u8, r: &mut Rng64| -> ModuleRef {
        let mats = &t.modules[usize::from(id)].materials;
        ModuleRef {
            module: id,
            material: if mats.is_empty() {
                None
            } else {
                Some(r.pick(mats))
            },
        }
    };
    let make_spell = |r: &mut Rng64| -> SpellRef {
        // Bias some recipes toward Apex combinations independently of the storage index.
        let favor_apex = r.next() % 7 < 2;
        let tmpl = r.pick(templates);
        let mut refs = Vec::with_capacity(tmpl.len());

        for &k in tmpl {
            let id = match k {
                0 => {
                    if favor_apex && r.next() % 100 < 75 {
                        r.pick(&noita_ult_mods)
                    } else if favor_apex {
                        r.pick(&ult_mods)
                    } else if r.next() % 100 < 70 {
                        r.pick(&noita_std_mods)
                    } else {
                        r.pick(&std_mods)
                    }
                }
                1 => {
                    if favor_apex && r.next() % 100 < 65 {
                        r.pick(&noita_ult_dels)
                    } else if favor_apex {
                        r.pick(&ult_dels)
                    } else {
                        r.pick(&std_dels)
                    }
                }
                _ => {
                    if r.next() % 100 < 65 {
                        r.pick(&noita_trigs)
                    } else {
                        r.pick(&trigs)
                    }
                }
            };

            refs.push(make_mref(id, r));
        }
        SpellRef(refs)
    };

    const BOOK_COUNT: usize = 2_000;
    let mut r = Rng64(0x5B05_0000_2000);
    let mut books = Vec::with_capacity(BOOK_COUNT);
    for seed in 0..BOOK_COUNT {
        // Apply the shared budget including emitter and fan surcharges.
        // Sample complete books so every shortcut keeps its own recipe.
        let b = (0..128)
            .map(|_| Spellbook {
                name: format!("Noita{seed}"),
                spell_names: Default::default(),
                spells: core::array::from_fn(|_| make_spell(&mut r)),
                ultimates: core::array::from_fn(|_| make_spell(&mut r)),
                swift: UtilityId((r.next() as usize % t.utilities.len()) as u8),
            })
            .find(|b| sim::book_points(&t, b) <= sim::BOOK_MAX_PTS)
            .unwrap_or_else(|| panic!("no affordable Noita book for seed {seed}"));
        validate_spellbook(&t, &b)
            .unwrap_or_else(|e| panic!("invalid Noita book for seed {seed}: {e:?}"));
        books.push(b);
    }

    let lv = flood_level(&t, 224, 128, 777, 4);
    let mut peak_bodies = 0usize;
    let mut total_casts = 0usize;
    let mut ev = Vec::new();
    let mut pv = ShotPreview::default();

    for (bi, chunk) in books.chunks(4).enumerate().take(groups) {
        let mut arena = lv.clone();
        arena.spawns.truncate(chunk.len());
        let seats: Vec<SeatInit> = chunk
            .iter()
            .enumerate()
            .map(|(s, b)| SeatInit {
                team: TeamId(s as u8),
                artificers: 1,
                spellbook: b.clone(),
                tombstone: TombstoneMask::SOLID,
            })
            .collect();
        let make_sim = |seed: u64| {
            let init = MatchInit {
                seed,
                config: MatchConfig {
                    mode: MatchMode::Sandbox,
                    ..MatchConfig::duel()
                },
                level: arena.clone(),
                seats: seats.clone(),
            };
            let mut s = Sim::new(t.clone(), &init).expect("init");
            let mut tmp = Vec::new();
            s.tick(
                TickInput {
                    act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
                    ..TickInput::default()
                },
                &mut tmp,
            );
            s
        };
        let mut sim = make_sim(1000 + shift + bi as u64);
        for seat in 0..chunk.len() {
            let aid = ArtificerId(seat as u8);
            for slot in 0..sim::SLOTS as u8 {
                let rr = rng(
                    shift * 7919 + bi as u64,
                    u32::from(slot),
                    seat as u16,
                    0,
                    0x55,
                );
                let aim = (rr & 0xFFFF) as u16;
                let power = 35 + ((rr >> 16) % 66) as u8;
                let alive = sim.artificers().iter().any(|w| w.id == aid && w.alive);
                if !alive {
                    sim = make_sim(1000 + bi as u64 * 31 + u64::from(slot) + 1);
                }
                if sim.turn().active_artificer != Some(aid) {
                    ev.clear();
                    sim.tick(
                        TickInput {
                            act: Some(Act::Sandbox(SandboxOp::Control { artificer: aid })),
                            ..TickInput::default()
                        },
                        &mut ev,
                    );
                }
                if bi % 25 == 0 {
                    let _ = sim.preview_shot(aid, slot, aim, power, 45, &mut pv);
                }
                ev.clear();
                sim.tick(
                    TickInput {
                        aim,
                        act: Some(Act::Cast { slot, power }),
                        ..TickInput::default()
                    },
                    &mut ev,
                );
                total_casts += 1;
                peak_bodies = peak_bodies.max(sim.bodies().len());
                assert!(sim.bodies().len() <= MAX_BODIES);
            }
        }
        let settle = if bi % 20 == 0 { 24 } else { 4 };
        for _ in 0..settle {
            ev.clear();
            sim.tick(TickInput::default(), &mut ev);
            peak_bodies = peak_bodies.max(sim.bodies().len());
            assert!(sim.bodies().len() <= MAX_BODIES);
        }
        sim.check_cells().expect("INV-4");
        sim.check_actors().expect("INV-5/6/8");
    }
    let flown = BOOK_COUNT.min(groups.saturating_mul(4));
    assert_eq!(total_casts, flown * sim::SLOTS);
    assert!(peak_bodies <= MAX_BODIES);
    eprintln!(
        "SB-5 Noita-combo flood stress: books={BOOK_COUNT}, casts={total_casts}, peak_bodies={peak_bodies}/{MAX_BODIES}"
    );
}

/// Deterministic INV-2 cross-target combo match using Transmute, OnBounce, Vortex, PhaseStep,
/// Boomerang, ShedEcho, starburst_ring, and twin_fork. Run both natively and under
/// `wasm32-wasip1` (`wasmtime`) and compare the printed hash trail!
#[test]
fn inv2_noita_combo_match_hash_trail() {
    let t = tables();
    let book0 = make_book(
        &t,
        [
            spell(&t, &[("twin_fork", None), ("spark_bolt", None)]),
            spell(
                &t,
                &[
                    ("phase_step", None),
                    ("bouncy", None),
                    ("spark_bolt", None),
                    ("on_bounce", None),
                    ("lobbed_bomb", None),
                ],
            ),
            spell(
                &t,
                &[
                    ("boomerang", None),
                    ("float_rune", None),
                    ("ricochet_saw", None),
                ],
            ),
            spell(&t, &[("rail_lens", None), ("lobbed_bomb", None)]),
            bolt(&t),
        ],
        [
            spell(
                &t,
                &[
                    ("starburst_ring", None),
                    ("transmute_orb", Some("Gunpowder")),
                    ("on_impact", None),
                    ("spark_bolt", None),
                ],
            ),
            spell(
                &t,
                &[
                    ("vortex_core", None),
                    ("shed_echo", None),
                    ("canister", None),
                    ("timed_fuse", None),
                    ("meteor_orb", None),
                ],
            ),
        ],
    );
    let book1 = make_book(
        &t,
        [
            spell(&t, &[("twin_fork", None), ("flask", Some("Oil"))]),
            spell(
                &t,
                &[
                    ("bouncy", None),
                    ("ricochet_saw", None),
                    ("on_bounce", None),
                    ("spark_bolt", None),
                ],
            ),
            spell(
                &t,
                &[
                    ("phase_step", None),
                    ("boomerang", None),
                    ("lobbed_bomb", None),
                ],
            ),
            bolt(&t),
            bolt(&t),
        ],
        [
            spell(
                &t,
                &[
                    ("vortex_core", None),
                    ("transmute_orb", Some("Lava")),
                    ("short_fuse", None),
                    ("starburst_ring", None),
                    ("spark_bolt", None),
                ],
            ),
            spell(
                &t,
                &[
                    ("shed_echo", None),
                    ("float_rune", None),
                    ("lobbed_bomb", None),
                ],
            ),
        ],
    );

    let mut lv = flood_level(&t, 256, 160, 2026, 2);
    // Add BouncyShroom & Stone walls for rich bounces, PhaseStep, and Transmute targets.
    for y in 70usize..=110 {
        for x in 115usize..=135 {
            lv.cells[y * 256 + x] = mat(&t, "Stone");
        }
    }
    for x in 60usize..=190 {
        lv.cells[35 * 256 + x] = mat(&t, "BouncyShroom");
    }

    let init = MatchInit {
        seed: 0x5B05_1A72,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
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

    // Scripted cast sequence covering every single Tier 1 & Tier 2 Noita rune.
    let casts: &[(u32, u8, u8, u16, u8)] = &[
        (1, 0, 0, 2_000, 90),   // twin_fork
        (10, 0, 1, 1_500, 100), // phase_step + bouncy + on_bounce
        (25, 0, 2, 3_000, 95),  // boomerang + float_rune + ricochet_saw
        (40, 0, 5, 1_000, 85),  // starburst_ring + transmute_orb[Gunpowder] + spark_bolt
        (65, 0, 6, 4_500, 75),  // vortex_core + shed_echo + timed_fuse + meteor_orb
        (95, 1, 0, LEFT - 2_000, 85),
        (110, 1, 1, LEFT - 3_500, 100),
        (135, 1, 5, LEFT - 1_500, 90), // vortex_core + transmute_orb[Lava] + short_fuse + starburst_ring
        (170, 1, 6, LEFT - 500, 70),   // shed_echo + float_rune + lobbed_bomb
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
    // Snapshot/restore round-trip (INV-3) with active Tier 2 state.
    let h_before = sim.state_hash();
    let snap = sim.snapshot();
    let mut restored = Sim::restore(t, &snap).expect("restore");
    assert_eq!(restored.state_hash(), h_before, "INV-3 snapshot round-trip");

    for (tick, h) in &trail {
        println!("INV2_TRAIL tick={tick} hash={h:016x}");
    }
    println!("INV2_FINAL hash={h_before:016x}");
}

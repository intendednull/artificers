//! TF-2 Terrain-Flux Live-Match Terrain Painting (`Act::CastStroke`, Runes `52..=53`, `Geoclast`
//! 4th starter book, `plan_stroke`, `Mode::Pen`, Perf Gate & INV-2 determinism) integration tests
//! (`terrain-flux-spec.md` §5, §6, §7, §9).

use std::sync::Arc;
use std::time::Instant;

use sim::tables::{DeliveryKind, ModuleKind};
use sim::{
    ARTIFICER_H, ARTIFICER_W, Act, ArtificerId, CellFlags, Level, MAX_LIVE_STROKES, MatId,
    MatchConfig, MatchInit, MatchMode, ModuleRef, Needs, Px, RejectReason, STROKE_MAX_INK,
    STROKE_MAX_PTS, SandboxOp, SeatInit, ShotPreview, Sim, SimEvent, SpellRef, Spellbook,
    SpellbookError, StampKind, Stroke, Tables, TeamId, TickInput, TombstoneMask, UtilityId,
    WindPreset, plan_stroke, validate_spellbook,
};

const W: u16 = 512;
const H: u16 = 288;
const RIGHT: u16 = 0;

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn shipped_book(t: &Tables, name: &str) -> Spellbook {
    let set = content::load(&content::builtin::files()).expect("content loads");
    content::spellbooks(&set, t)
        .expect("spellbooks compile")
        .into_iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no shipped spellbook named {name}"))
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
        name: "TF2".into(),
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

    fn step_allow_reject(&mut self, input: TickInput) -> Vec<SimEvent> {
        let mut out = Vec::new();
        self.sim.tick(input, &mut out);
        self.sim.check_cells().expect("INV-4");
        self.sim.check_actors().expect("INV-5/6/8");
        self.ev.extend(out.iter().cloned());
        out
    }

    fn cast(&mut self, slot: u8, aim: u16, power: u8) {
        self.step(TickInput {
            aim,
            act: Some(Act::Cast { slot, power }),
            ..TickInput::default()
        });
    }

    fn cast_stroke(&mut self, slot: u8, pts: &[(u16, u16)]) {
        let stroke = Stroke::from_slice(pts).expect("1..=16 pts");
        self.step(TickInput {
            act: Some(Act::CastStroke { slot, stroke }),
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

// -----------------------------------------------------------------------------
// 1. Runes 52..=53 & Geoclast starter book validation

#[test]
fn tf2_runes_52_53_and_geoclast_validation() {
    let t = tables();
    assert_eq!(
        t.modules.len(),
        54,
        "52 prior + 2 TF-2 Paint runes (52..=53)"
    );
    const { assert!(sim::SIM_VERSION >= 15) };

    let painter = &t.modules[52];
    assert_eq!(painter.id, "runic_painter");
    assert_eq!(painter.kind, ModuleKind::Delivery(DeliveryKind::Paint));
    assert_eq!(painter.pts, 3);
    assert!(!painter.ultimate_only);
    assert_eq!(painter.stats.range, 180);
    assert_eq!(painter.stats.cells, 220);
    assert_eq!(painter.stats.width, 6);
    assert_eq!(painter.stats.speed, 12 * 256);

    let brush = &t.modules[53];
    assert_eq!(brush.id, "world_brush");
    assert_eq!(brush.kind, ModuleKind::Delivery(DeliveryKind::Paint));
    assert_eq!(brush.pts, 5);
    assert!(brush.ultimate_only);
    assert_eq!(brush.stats.range, 380);
    assert_eq!(brush.stats.cells, 560);
    assert_eq!(brush.stats.width, 13);
    assert_eq!(brush.stats.speed, 12 * 256);

    // Metal restriction (§3.3): NO Metal on runic_painter; Metal allowed on world_brush.
    let metal = mat(&t, "Metal");
    assert!(
        !painter.materials.contains(&metal),
        "runic_painter must NOT allow Metal"
    );
    assert!(
        brush.materials.contains(&metal),
        "world_brush must allow Metal"
    );

    // Explicit spellbook rejections for runic_painter[Metal] and standard-slot world_brush.
    let bad_metal_book = Spellbook {
        name: "BadMetal".into(),
        spells: [
            spell(&t, &[("runic_painter", Some("Metal"))]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        ultimates: [bolt(&t), bolt(&t)],
        swift: UtilityId(0),
    };
    let errs = validate_spellbook(&t, &bad_metal_book).unwrap_err();
    assert!(
        errs.contains(&SpellbookError::BadMaterial { slot: 0, pos: 0 }),
        "expected BadMaterial for runic_painter[Metal], got {errs:?}"
    );

    let bad_ult_book = Spellbook {
        name: "BadUlt".into(),
        spells: [
            spell(&t, &[("world_brush", Some("Stone"))]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        ultimates: [bolt(&t), bolt(&t)],
        swift: UtilityId(0),
    };
    let errs = validate_spellbook(&t, &bad_ult_book).unwrap_err();
    assert!(
        errs.contains(&SpellbookError::UltimateOnlyInStandardSlot { slot: 0, pos: 0 }),
        "expected UltimateOnlyInStandardSlot for world_brush in slot 0, got {errs:?}"
    );

    // All 4 shipped starter books validate, including Geoclast!
    let set = content::load(&content::builtin::files()).expect("content loads");
    let books = content::spellbooks(&set, &t).expect("all 4 starter books compile");
    assert_eq!(books.len(), 4);
    for b in &books {
        validate_spellbook(&t, b).unwrap_or_else(|e| panic!("{} failed: {e:?}", b.name));
    }
    let geo = books
        .iter()
        .find(|b| b.name == "Geoclast")
        .expect("Geoclast");
    let costs = validate_spellbook(&t, geo).unwrap();
    let std_pts: u16 = costs[..sim::STANDARD_SLOTS].iter().map(|c| c.pts).sum();
    assert_eq!(std_pts, 23, "Geoclast standard total must be 23/35");
    assert_eq!(costs[5].pts, 9, "Worldforge Citadel Ultimate must be 9 pts");
    assert_eq!(
        costs[6].pts, 12,
        "Tectonic Obliteration Ultimate must be 12 pts"
    );
    assert_eq!(
        costs[..sim::STANDARD_SLOTS]
            .iter()
            .filter(|c| sim::spell_cooldown(c.pts, false) == 0)
            .count(),
        2,
        "Geoclast must have 2 zero-CD standard spells"
    );
}

// -----------------------------------------------------------------------------
// 2. Pure `plan_stroke`: clamping, 2/3 half-pixel ink truncation, rejections & fuzz (INV-9)

#[test]
fn plan_stroke_clamping_2_3_ink_and_malformed_rejection() {
    let origin = Px { x: 100, y: 150 };

    // Cardinal straight segment: 50 px right => 100 half-pixels (2 per straight step).
    let s_card = Stroke::from_slice(&[(100, 150), (150, 150)]).unwrap();
    let p_card = plan_stroke(W, H, origin, 150, 160, &s_card);
    assert_eq!(p_card.pixels.len(), 51);
    assert_eq!(p_card.ink_used_half, 100);
    assert!(!p_card.truncated);

    // Pure 45° diagonal segment: 40 diagonal steps => 120 half-pixels (3 per diagonal step).
    let s_diag = Stroke::from_slice(&[(100, 150), (140, 110)]).unwrap();
    let p_diag = plan_stroke(W, H, origin, 150, 160, &s_diag);
    assert_eq!(p_diag.pixels.len(), 41);
    assert_eq!(p_diag.ink_used_half, 120);
    assert!(!p_diag.truncated);

    // Diagonal truncation at ink = 30 px (= 60 half-pixels => exactly 20 diagonal steps!).
    let p_trunc = plan_stroke(W, H, origin, 150, 30, &s_diag);
    assert!(p_trunc.truncated);
    assert_eq!(p_trunc.ink_used_half, 60);
    assert_eq!(p_trunc.pixels.len(), 21);
    assert_eq!(*p_trunc.pixels.last().unwrap(), (120, 130));

    // Extreme out-of-bounds & out-of-reach waypoints are NEVER rejected; clamped to map then range.
    let s_far = Stroke::from_slice(&[(65_535, 65_535), (0, 0), (500, 150)]).unwrap();
    let p_far = plan_stroke(W, H, origin, 80, 600, &s_far);
    assert!(!p_far.pixels.is_empty());
    for &(x, y) in &p_far.pixels {
        assert!(x < W && y < H, "pixel ({x},{y}) off grid");
        let dx = i64::from(x) - i64::from(origin.x);
        let dy = i64::from(y) - i64::from(origin.y);
        assert!(
            dx * dx + dy * dy <= 80 * 80,
            "pixel ({x},{y}) exceeded range 80 (d2={})",
            dx * dx + dy * dy
        );
    }

    // Ink cap at STROKE_MAX_INK = 600 px (1200 half-pixels) even if caller passes 9999.
    let s_huge = Stroke::from_slice(&[
        (10, 10),
        (500, 10),
        (500, 200),
        (10, 200),
        (10, 50),
        (500, 50),
    ])
    .unwrap();
    let p_cap = plan_stroke(W, H, Px { x: 256, y: 144 }, 500, 9999, &s_huge);
    assert_eq!(p_cap.ink_budget_half, u32::from(STROKE_MAX_INK) * 2);
    assert!(p_cap.ink_used_half <= u32::from(STROKE_MAX_INK) * 2);
    assert!(p_cap.truncated);

    // Malformed Act::CastStroke rejections in Sim (`n == 0`, `n == 17`, non-Paint slot, bad slot).
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("runic_painter", Some("Stone"))]),
            bolt(&t),
            spell(
                &t,
                &[("phase_step", None), ("runic_painter", Some("Stone"))],
            ),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let lv = flat_level(&t, W, H, vec![(200, 200)]);
    let mut lab = Lab::new(&t, book, lv, 11);

    let zero_n = Stroke {
        n: 0,
        pts: [(200, 200); STROKE_MAX_PTS],
    };
    let ev0 = lab.step_allow_reject(TickInput {
        act: Some(Act::CastStroke {
            slot: 0,
            stroke: zero_n,
        }),
        ..TickInput::default()
    });
    assert!(ev0.iter().any(|e| matches!(
        e,
        SimEvent::InputRejected {
            reason: RejectReason::BadTarget,
            ..
        }
    )));

    let over_n = Stroke {
        n: 17,
        pts: [(200, 200); STROKE_MAX_PTS],
    };
    let ev17 = lab.step_allow_reject(TickInput {
        act: Some(Act::CastStroke {
            slot: 0,
            stroke: over_n,
        }),
        ..TickInput::default()
    });
    assert!(ev17.iter().any(|e| matches!(
        e,
        SimEvent::InputRejected {
            reason: RejectReason::BadTarget,
            ..
        }
    )));

    // CastStroke on a non-Paint slot (slot 1 = spark_bolt) -> BadSpell.
    let ok_stroke = Stroke::from_slice(&[(220, 200), (260, 200)]).unwrap();
    let ev_non_paint = lab.step_allow_reject(TickInput {
        act: Some(Act::CastStroke {
            slot: 1,
            stroke: ok_stroke,
        }),
        ..TickInput::default()
    });
    assert!(ev_non_paint.iter().any(|e| matches!(
        e,
        SimEvent::InputRejected {
            reason: RejectReason::BadSpell,
            ..
        }
    )));

    // `phase_step` adds +48 to reach (180 -> 228) in Sim::plan_stroke!
    let me = lab.sim.artificers()[0];
    let far_pt = ((me.pos.x + 220) as u16, me.pos.y as u16);
    let far_s = Stroke::from_slice(&[far_pt]).unwrap();
    let plan_base = lab.sim.plan_stroke(me.id, 0, &far_s).unwrap();
    let plan_phase = lab.sim.plan_stroke(me.id, 2, &far_s).unwrap();
    assert_eq!(plan_base.pixels[0].0, (me.pos.x + 180) as u16);
    assert_eq!(plan_phase.pixels[0].0, (me.pos.x + 220) as u16);

    // INV-9 fuzz: 120 arbitrary strokes (random n 0..=255, extreme u16 coords) never panic.
    let mut state = 0xCAFE_BABEu64;
    for k in 0..120u32 {
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            state
        };
        let n = (next() % 256) as u8;
        let mut pts = [(0u16, 0u16); STROKE_MAX_PTS];
        for p in &mut pts {
            *p = ((next() >> 16) as u16, (next() >> 32) as u16);
        }
        let stroke = Stroke { n, pts };
        let _ = plan_stroke(W, H, me.pos, 150, 160, &stroke);
        let _ = lab.step_allow_reject(TickInput {
            act: Some(Act::CastStroke {
                slot: (k % 8) as u8,
                stroke,
            }),
            ..TickInput::default()
        });
    }
    lab.ticks(60);
}

// -----------------------------------------------------------------------------
// 3. Tick-paced `runic_painter` (12 px/tick), plan == drawn, INV-6 & waking powders

#[test]
fn runic_painter_tick_paced_plan_matches_drawn_and_inv6_guard() {
    let t = tables();
    let book = make_book(
        &t,
        [
            spell(&t, &[("runic_painter", Some("Stone"))]),
            spell(&t, &[("runic_painter", Some("Sand"))]),
            bolt(&t),
            bolt(&t),
            bolt(&t),
        ],
        [bolt(&t), bolt(&t)],
        UtilityId(0),
    );
    let mut lv = flat_level(&t, W, H, vec![(150, 260)]);
    fill_rect(&t, &mut lv, 120, 261, 260, 266, "Bedrock");
    let mut lab = Lab::new(&t, book, lv, 22);
    let rival = lab.spawn_dummy(210, 260);
    let me = lab.sim.artificers()[0];
    let rival_v = lab
        .sim
        .artificers()
        .into_iter()
        .find(|w| w.id == rival)
        .unwrap();

    // Multi-waypoint stroke passing across open air and straight through both artificers!
    let pts = [
        (140, me.pos.y as u16),
        (170, 220),
        (rival_v.pos.x as u16, rival_v.pos.y as u16),
        (250, 220),
        (275, 250),
    ];
    let stroke = Stroke::from_slice(&pts).unwrap();
    let planned = lab.sim.plan_stroke(me.id, 0, &stroke).unwrap();
    assert!(planned.pixels.len() > 100);

    let stone_before = lab.count("Stone");
    lab.cast_stroke(0, &pts);

    // Stamp event emitted once at launch (TF-Sim-v15: runic_painter brush r = 6).
    assert!(lab.ev.iter().any(|e| matches!(
        e,
        SimEvent::Stamp {
            kind: StampKind::Fill,
            size: 6,
            ..
        }
    )));

    // After 1 tick, pen has drawn ~12 px (partial progress, NOT all at once!).
    lab.ticks(1);
    let stone_tick1 = lab.count("Stone") - stone_before;
    assert!(
        stone_tick1 > 50,
        "pen should draw on tick 1 ({stone_tick1})"
    );
    assert!(
        !lab.sim.bodies().is_empty(),
        "pen body must still be alive mid-stroke"
    );

    // Finish drawing (ceil(160 / 12) = 14 ticks; give 20).
    lab.ticks(20);
    let stone_done = lab.count("Stone") - stone_before;
    assert!(
        stone_done > stone_tick1 * 3,
        "tick-paced pen must keep drawing across ticks (tick1={stone_tick1}, done={stone_done})"
    );
    assert!(lab.sim.bodies().is_empty(), "pen body must finish cleanly");

    // Every planned pixel outside the 2 px INV-6 guard of both living artificers MUST be Stone!
    let stone = mat(&t, "Stone");
    let near_any = |x: u16, y: u16| {
        [me, rival_v].iter().any(|w| {
            let px = w.pos.x - i32::from(ARTIFICER_W) / 2;
            let py = w.pos.y - i32::from(ARTIFICER_H) / 2;
            i32::from(x) >= px - 2
                && i32::from(x) < px + i32::from(ARTIFICER_W) + 2
                && i32::from(y) >= py - 2
                && i32::from(y) < py + i32::from(ARTIFICER_H) + 2
        })
    };
    let mut checked_open = 0usize;
    for &(px, py) in &planned.pixels {
        if !near_any(px, py) {
            assert_eq!(
                lab.cell_at(px, py),
                stone,
                "planned pixel ({px},{py}) must be drawn as Stone"
            );
            checked_open += 1;
        }
    }
    assert!(checked_open > 60);

    // INV-6: neither artificer has any Stone inside its 2 px guard box!
    for w in [me, rival_v] {
        let px = w.pos.x - i32::from(ARTIFICER_W) / 2;
        let py = w.pos.y - i32::from(ARTIFICER_H) / 2;
        assert_eq!(
            lab.count_in(
                (px - 2) as u16,
                (py - 2) as u16,
                (px + i32::from(ARTIFICER_W) + 1) as u16,
                (py + i32::from(ARTIFICER_H) + 1) as u16,
                "Stone"
            ),
            0,
            "INV-6 guard violated around {:?}",
            w.id
        );
    }

    // Waking powders: paint a Sand ribbon high in mid-air and confirm it falls down onto the floor.
    lab.cast_stroke(1, &[(180, 150), (240, 150)]);
    lab.ticks(160);
    let sand_high = lab.count_in(170, 140, 250, 170, "Sand");
    let sand_low = lab.count_in(160, 200, 260, 286, "Sand");
    assert_eq!(
        sand_high, 0,
        "stamped Sand must wake and fall out of mid-air"
    );
    assert!(sand_low > 200, "fallen Sand must settle below ({sand_low})");
}

// -----------------------------------------------------------------------------
// 4. Gunpowder fuse snake + timed_fuse + spark_bolt, Metal + on_impact + lightning_arc,
//    twin_fork rotation, cryo at end point, flight modifiers no-op, Act::Cast fallback

#[test]
fn paint_combos_triggers_modifiers_and_cast_fallback() {
    let t = tables();

    // 4a. Gunpowder fuse snake + timed_fuse + spark_bolt
    let book_gp = make_book(
        &t,
        [
            spell(
                &t,
                &[
                    ("runic_painter", Some("Gunpowder")),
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
    let mut lv = flat_level(&t, W, H, vec![(120, 260)]);
    fill_rect(&t, &mut lv, 80, 261, 350, 286, "Stone");
    let mut lab = Lab::new(&t, book_gp, lv, 33);
    // Draw a Gunpowder fuse snake along the stone floor ending down into the settled pile!
    lab.cast_stroke(0, &[(145, 255), (185, 255), (225, 255), (255, 260)]);
    // Pen takes ~10 ticks, timed_fuse fires at age=90 ticks -> spark_bolt ignites Gunpowder!
    lab.ticks(150);
    let explosions = lab
        .ev
        .iter()
        .filter(|e| matches!(e, SimEvent::Explosion { .. }))
        .count();
    assert!(
        explosions >= 3,
        "Gunpowder fuse snake + timed_fuse + spark_bolt must detonate in a chain ({explosions})"
    );

    // 4b. world_brush[Metal] -> on_impact -> lightning_arc conducts along the Metal stroke!
    let book_arc = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [
            spell(
                &t,
                &[
                    ("world_brush", Some("Metal")),
                    ("on_impact", None),
                    ("lightning_arc", None),
                ],
            ),
            bolt(&t),
        ],
        UtilityId(0),
    );
    let lv = flat_level(&t, W, H, vec![(120, 260)]);
    let mut lab = Lab::new(&t, book_arc, lv, 34);
    lab.cast_stroke(5, &[(150, 240), (260, 240)]);
    // Pen draws ~110 px in 10 ticks, then on_impact fires lightning_arc at end -> Conduct!
    lab.ticks(14);
    let charged = lab
        .sim
        .cells()
        .iter()
        .filter(|c| c.flags.contains(CellFlags::CHARGED))
        .count();
    assert!(
        charged > 100,
        "world_brush[Metal] -> on_impact -> lightning_arc must conduct along Metal ({charged} charged cells)"
    );

    // 4c. twin_fork rotates the stroke about the caster (+22° and -22°), cryo acts at end point only,
    //     flight modifiers are no-ops, and plain Act::Cast paints a straight stroke!
    let book_mods = make_book(
        &t,
        [
            spell(&t, &[("twin_fork", None), ("runic_painter", Some("Stone"))]),
            spell(&t, &[("cryo", None), ("runic_painter", Some("Stone"))]),
            spell(
                &t,
                &[
                    ("bouncy", None),
                    ("burrow_mole", None),
                    ("runic_painter", Some("Stone")),
                ],
            ),
            spell(&t, &[("runic_painter", Some("Stone"))]),
            bolt(&t),
        ],
        [
            spell(
                &t,
                &[("starburst_ring", None), ("world_brush", Some("Stone"))],
            ),
            bolt(&t),
        ],
        UtilityId(0),
    );
    let mut lv = flat_level(&t, W, H, vec![(200, 180)]);
    fill_rect(&t, &mut lv, 185, 181, 215, 185, "Bedrock");
    let mut lab = Lab::new(&t, book_mods.clone(), lv, 35);
    // Horizontal stroke directly right of caster at y=173: twin_fork rotates it into upper & lower prongs!
    let me = lab.sim.artificers()[0];
    let y0 = me.pos.y as u16;
    lab.cast_stroke(
        0,
        &[((me.pos.x + 30) as u16, y0), ((me.pos.x + 110) as u16, y0)],
    );
    lab.ticks(20);
    let upper = lab.count_in(240, 120, 320, y0 - 15, "Stone");
    let lower = lab.count_in(240, y0 + 15, 320, 230, "Stone");
    assert!(
        upper > 100 && lower > 100,
        "twin_fork must rotate Paint stroke into both upper ({upper}) and lower ({lower}) prongs"
    );

    // cryo acts at the end point ONLY, not along the stroke!
    let mut lv_cryo = flat_level(&t, W, H, vec![(120, 240)]);
    fill_rect(&t, &mut lv_cryo, 105, 241, 135, 246, "Bedrock");
    // Two separate Water pools: mid-stroke at x=165..185 and end-point at x=230..255.
    fill_rect(&t, &mut lv_cryo, 160, 250, 190, 275, "Stone");
    fill_rect(&t, &mut lv_cryo, 164, 250, 186, 270, "Water");
    fill_rect(&t, &mut lv_cryo, 225, 250, 260, 275, "Stone");
    fill_rect(&t, &mut lv_cryo, 229, 250, 256, 270, "Water");
    let mut lab_cryo = Lab::new(&t, book_mods.clone(), lv_cryo, 36);
    // Stroke passes right above mid-pool (175, 245) and ends at end-pool (242, 248).
    lab_cryo.cast_stroke(1, &[(150, 245), (175, 245), (242, 248)]);
    lab_cryo.ticks(20);
    let ice_mid = lab_cryo.count_in(162, 248, 188, 272, "Ice");
    let ice_end = lab_cryo.count_in(227, 248, 258, 272, "Ice");
    assert_eq!(
        ice_mid, 0,
        "cryo must NOT freeze mid-stroke water ({ice_mid})"
    );
    assert!(
        ice_end > 20,
        "cryo MUST freeze water at the stroke end point ({ice_end})"
    );

    // Flight modifiers (bouncy + burrow_mole) are no-ops vs plain runic_painter.
    let lv_a = flat_level(&t, W, H, vec![(160, 250)]);
    let mut lab_a = Lab::new(&t, book_mods.clone(), lv_a.clone(), 37);
    let mut lab_b = Lab::new(&t, book_mods.clone(), lv_a, 37);
    let test_pts = [(190, 230), (260, 230)];
    lab_a.cast_stroke(2, &test_pts);
    lab_b.cast_stroke(3, &test_pts);
    lab_a.ticks(20);
    lab_b.ticks(20);
    assert_eq!(
        lab_a.count("Stone"),
        lab_b.count("Stone"),
        "flight modifiers must have zero effect on Paint"
    );

    // Plain Act::Cast fallback on a Paint slot: power=50 paints half as much as power=100,
    // and Sim::preview_shot matches!
    let lv_c = flat_level(&t, W, H, vec![(100, 250)]);
    let mut lab_half = Lab::new(&t, book_mods.clone(), lv_c.clone(), 38);
    let mut lab_full = Lab::new(&t, book_mods.clone(), lv_c, 38);
    let mut pv = ShotPreview::default();
    lab_full
        .sim
        .preview_shot(ArtificerId(0), 3, RIGHT, 100, 60, &mut pv)
        .expect("preview_shot on Paint slot");
    assert!(pv.instant);
    assert!(
        pv.path.len() > 100,
        "preview path should span straight stroke"
    );
    lab_half.cast(3, RIGHT, 50);
    lab_full.cast(3, RIGHT, 100);
    lab_half.ticks(25);
    lab_full.ticks(25);
    let stone_half = lab_half.count("Stone");
    let stone_full = lab_full.count("Stone");
    assert!(
        stone_half > 400,
        "Act::Cast fallback at 50% must paint Stone ({stone_half})"
    );
    assert!(
        stone_full > stone_half * 3 / 2,
        "Act::Cast fallback at 100% ({stone_full}) must paint substantially longer than 50% ({stone_half})"
    );

    // INV-8 live stroke cap (<= 32): spam 8x starburst_ring (40 strokes requested) -> never exceeds 32!
    let lv_cap = flat_level(&t, W, H, vec![(256, 144)]);
    let mut lab_cap = Lab::new(&t, book_mods, lv_cap, 39);
    for _ in 0..8 {
        lab_cap.cast_stroke(5, &[(280, 144), (450, 144)]);
    }
    assert!(
        lab_cap.sim.bodies().len() <= MAX_LIVE_STROKES,
        "live pen bodies capped at MAX_LIVE_STROKES (32), got {}",
        lab_cap.sim.bodies().len()
    );
    lab_cap.ticks(50);
    assert!(lab_cap.sim.bodies().is_empty());
}

// -----------------------------------------------------------------------------
// 5. Metal `world_brush`: 18 px rival keep-out vs 2 px self-bunker

#[test]
fn world_brush_metal_18px_rival_keep_out_vs_self_bunker() {
    let t = tables();
    let book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [
            spell(
                &t,
                &[("cataclysm_charge", None), ("world_brush", Some("Metal"))],
            ),
            bolt(&t),
        ],
        UtilityId(0),
    );
    let mut lv = flat_level(&t, W, H, vec![(140, 260)]);
    fill_rect(&t, &mut lv, 110, 261, 280, 266, "Bedrock");
    let mut lab = Lab::new(&t, book, lv, 44);
    let rival = lab.spawn_dummy(240, 260);
    let me = lab.sim.artificers()[0];
    let rv = lab
        .sim
        .artificers()
        .into_iter()
        .find(|w| w.id == rival)
        .unwrap();

    // Paint a thick r=16 Metal wall directly over BOTH caster and rival!
    lab.cast_stroke(5, &[(120, me.pos.y as u16), (270, rv.pos.y as u16)]);
    lab.ticks(30);

    let rpx = rv.pos.x - i32::from(ARTIFICER_W) / 2;
    let rpy = rv.pos.y - i32::from(ARTIFICER_H) / 2;
    // Rival: ZERO Metal inside the 18 px keep-out halo!
    let rival_halo = lab.count_in(
        (rpx - 18) as u16,
        (rpy - 18) as u16,
        (rpx + i32::from(ARTIFICER_W) + 17) as u16,
        (rpy + i32::from(ARTIFICER_H) + 17) as u16,
        "Metal",
    );
    assert_eq!(
        rival_halo, 0,
        "Metal world_brush must leave 18 px keep-out halo around rival ({rival_halo})"
    );

    // Caster: ZERO Metal inside 2 px guard, but PLENTY of Metal inside 18 px (self-bunker)!
    let mpx = me.pos.x - i32::from(ARTIFICER_W) / 2;
    let mpy = me.pos.y - i32::from(ARTIFICER_H) / 2;
    let self_guard = lab.count_in(
        (mpx - 2) as u16,
        (mpy - 2) as u16,
        (mpx + i32::from(ARTIFICER_W) + 1) as u16,
        (mpy + i32::from(ARTIFICER_H) + 1) as u16,
        "Metal",
    );
    let self_bunker = lab.count_in(
        (mpx - 18) as u16,
        (mpy - 18) as u16,
        (mpx + i32::from(ARTIFICER_W) + 17) as u16,
        (mpy + i32::from(ARTIFICER_H) + 17) as u16,
        "Metal",
    );
    assert_eq!(self_guard, 0, "caster keeps ordinary 2 px INV-6 guard");
    assert!(
        self_bunker > 200,
        "caster can armour their own Metal bunker inside 18 px ({self_bunker})"
    );
}

// -----------------------------------------------------------------------------
// 6. Geoclast 4th starter book: cast all 7 slots cleanly

#[test]
fn geoclast_all_7_slots_cast_cleanly() {
    let t = tables();
    let geo = shipped_book(&t, "Geoclast");
    let mut lv = flat_level(&t, W, H, vec![(120, 240)]);
    fill_rect(&t, &mut lv, 60, 241, 460, 286, "Stone");
    fill_rect(&t, &mut lv, 260, 200, 320, 240, "Stone");
    let mut lab = Lab::new(&t, geo, lv, 55);

    // Cast all 7 slots of Geoclast cleanly!
    lab.cast_stroke(0, &[(150, 225), (210, 225)]); // 0: runic_painter[Stone]
    lab.ticks(20);
    lab.cast(1, 10_000, 85); // 1: bastion_dome[Stone] arcing over the painted bar
    lab.ticks(70);
    lab.cast(2, 10_000, 75); // 2: Avalanche Drop (triple_cast + boulder_drop[Sand])
    lab.ticks(75);
    let sand_boulder = lab.count("Sand");
    assert!(
        sand_boulder > 300,
        "Avalanche Drop (boulder_drop[Sand]) deposited Sand ({sand_boulder})"
    );
    lab.cast(3, 2_000, 85); // 3: burrow_mole + heavy_mortar + crumble_wave
    lab.ticks(80);
    lab.cast(4, RIGHT, 100); // 4: heavy_mortar + carving_lance + on_impact + petrify_wave[Metal]
    lab.ticks(20);
    lab.cast_stroke(5, &[(155, 210), (155, 165)]); // 5 (Ult): cataclysm_charge + world_brush[Metal]
    lab.ticks(25);
    lab.cast(6, 500, 100); // 6 (Ult): obliteration_beam + on_impact + tectonic_quake
    lab.ticks(80);

    assert!(
        lab.count("Metal") > 200,
        "world_brush[Metal] & petrify_wave[Metal] painted"
    );
    assert!(
        lab.count("Sand") > 400,
        "Avalanche Drop / crumble_wave / tectonic_quake deposited & shattered Stone to Sand"
    );
}

// -----------------------------------------------------------------------------
// 7. Perf Gate (§7): full-ink Sand `world_brush` sweep on a 1024x576 L map

#[test]
fn tf2_perf_gate_sand_world_brush_l_map() {
    let t = tables();
    let book = make_book(
        &t,
        [bolt(&t), bolt(&t), bolt(&t), bolt(&t), bolt(&t)],
        [
            spell(
                &t,
                &[("cataclysm_charge", None), ("world_brush", Some("Sand"))],
            ),
            bolt(&t),
        ],
        UtilityId(0),
    );
    let (lw, lh) = (1024u16, 576u16);
    let mut lv = flat_level(&t, lw, lh, vec![(512, 220)]);
    // Solid L-map basin below so all ~18k falling Sand cells cascade, bounce and settle!
    fill_rect(&t, &mut lv, 490, 221, 534, 228, "Bedrock");
    fill_rect(&t, &mut lv, 120, 440, 900, 560, "Stone");
    fill_rect(&t, &mut lv, 260, 340, 420, 355, "Stone");
    fill_rect(&t, &mut lv, 600, 340, 760, 355, "Stone");

    let mut lab = Lab::new(&t, book, lv, 2002);
    // Full 560 px ink sweep at r=16 (cataclysm_charge + world_brush[Sand], reach=380) high above the basin!
    lab.cast_stroke(5, &[(220, 120), (512, 120), (804, 120)]);

    let mut times_us: Vec<u128> = Vec::with_capacity(140);
    for _ in 0..140 {
        let t0 = Instant::now();
        lab.ticks(1);
        times_us.push(t0.elapsed().as_micros());
    }
    let sand = lab.count("Sand");
    assert!(
        sand > 14_000,
        "full-ink cataclysm world_brush[Sand] (560px ink) must deposit >14k Sand cells ({sand})"
    );

    times_us.sort_unstable();
    let sum: u128 = times_us.iter().sum();
    let mean_ms = (sum as f64) / (times_us.len() as f64) / 1000.0;
    let p99_ms = (times_us[(times_us.len() * 99) / 100] as f64) / 1000.0;
    let max_ms = (*times_us.last().unwrap() as f64) / 1000.0;
    eprintln!(
        "TF2_PERF_GATE [cataclysm world_brush[Sand] r=16 560px ink on 1024x576 L map]: \
         sand={sand}, ticks={}, mean={mean_ms:.3} ms, p99={p99_ms:.3} ms, max={max_ms:.3} ms",
        times_us.len()
    );
}

// -----------------------------------------------------------------------------
// 8. INV-2 cross-target determinism (`native` vs `wasm32-wasip1`) + mid-stroke INV-3 snapshot

#[test]
fn inv2_tf2_geoclast_multistroke_combo_hash_trail() {
    let t = tables();
    let geo = shipped_book(&t, "Geoclast");
    let custom_paint = make_book(
        &t,
        [
            spell(
                &t,
                &[
                    ("runic_painter", Some("Gunpowder")),
                    ("timed_fuse", None),
                    ("spark_bolt", None),
                ],
            ),
            spell(&t, &[("twin_fork", None), ("runic_painter", Some("Ice"))]),
            spell(&t, &[("cryo", None), ("runic_painter", Some("Sand"))]),
            spell(&t, &[("phase_step", None), ("runic_painter", Some("Wood"))]),
            bolt(&t),
        ],
        [
            spell(
                &t,
                &[
                    ("world_brush", Some("Metal")),
                    ("on_impact", None),
                    ("lightning_arc", None),
                ],
            ),
            spell(
                &t,
                &[("starburst_ring", None), ("world_brush", Some("Stone"))],
            ),
        ],
        UtilityId(0),
    );

    let mut lv = flat_level(&t, 360, 220, vec![(80, 165), (270, 165)]);
    fill_rect(&t, &mut lv, 20, 166, 340, 218, "Stone");
    fill_rect(&t, &mut lv, 140, 140, 190, 165, "Water");

    let init = MatchInit {
        seed: 0x7F02_570C,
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
                spellbook: geo,
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(1),
                artificers: 1,
                spellbook: custom_paint,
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

    let mut trail = Vec::new();
    let mut checked_mid_stroke_snap = false;
    for tick in 1..=270u32 {
        let mut input = TickInput::default();
        let control = |sim: &mut Sim, art: u8, ev: &mut Vec<SimEvent>| {
            if sim.turn().active_artificer != Some(ArtificerId(art)) {
                ev.clear();
                sim.tick(
                    TickInput {
                        act: Some(Act::Sandbox(SandboxOp::Control {
                            artificer: ArtificerId(art),
                        })),
                        ..TickInput::default()
                    },
                    ev,
                );
            }
        };
        match tick {
            1 => {
                // Geoclast slot 0: runic_painter[Stone] 3-point shield + bridge
                control(&mut sim, 0, &mut ev);
                let s = Stroke::from_slice(&[(100, 160), (105, 130), (145, 130)]).unwrap();
                input.act = Some(Act::CastStroke { slot: 0, stroke: s });
            }
            20 => {
                // Custom slot 0: Gunpowder snake + timed_fuse + spark_bolt
                control(&mut sim, 1, &mut ev);
                let s = Stroke::from_slice(&[(250, 160), (220, 160), (195, 160)]).unwrap();
                input.act = Some(Act::CastStroke { slot: 0, stroke: s });
            }
            45 => {
                // Geoclast slot 5 (Ult): cataclysm_charge + world_brush[Metal] bunker
                control(&mut sim, 0, &mut ev);
                let s = Stroke::from_slice(&[(55, 160), (55, 120), (110, 120)]).unwrap();
                input.act = Some(Act::CastStroke { slot: 5, stroke: s });
            }
            80 => {
                // Custom slot 1: twin_fork + runic_painter[Ice]
                control(&mut sim, 1, &mut ev);
                let s = Stroke::from_slice(&[(240, 140), (180, 130)]).unwrap();
                input.act = Some(Act::CastStroke { slot: 1, stroke: s });
            }
            110 => {
                // Geoclast slot 6 (Ult): obliteration_beam + on_impact + tectonic_quake
                control(&mut sim, 0, &mut ev);
                input = TickInput {
                    aim: 500,
                    act: Some(Act::Cast {
                        slot: 6,
                        power: 100,
                    }),
                    ..TickInput::default()
                };
            }
            150 => {
                // Custom slot 5 (Ult): world_brush[Metal] -> on_impact -> lightning_arc
                control(&mut sim, 1, &mut ev);
                let s = Stroke::from_slice(&[(245, 150), (175, 150)]).unwrap();
                input.act = Some(Act::CastStroke { slot: 5, stroke: s });
            }
            195 => {
                // Geoclast plain Act::Cast fallback on runic_painter[Stone]
                control(&mut sim, 0, &mut ev);
                input = TickInput {
                    aim: RIGHT,
                    act: Some(Act::Cast { slot: 0, power: 80 }),
                    ..TickInput::default()
                };
            }
            _ => {}
        }

        ev.clear();
        sim.tick(input, &mut ev);
        sim.check_cells().expect("INV-4");
        sim.check_actors().expect("INV-5/6/8");

        // Mid-stroke INV-3 snapshot round-trip while Mode::Pen + state.strokes are LIVE!
        if tick == 48 {
            assert!(!sim.bodies().is_empty(), "pen must be live on tick 48");
            let h_mid = sim.state_hash();
            let snap_mid = sim.snapshot();
            let mut restored_mid = Sim::restore(t.clone(), &snap_mid).expect("mid-stroke restore");
            assert_eq!(restored_mid.state_hash(), h_mid, "INV-3 mid-stroke hash");
            checked_mid_stroke_snap = true;
        }
        if tick.is_multiple_of(30) {
            trail.push((tick, sim.state_hash()));
        }
    }
    assert!(checked_mid_stroke_snap);

    let h_before = sim.state_hash();
    let snap = sim.snapshot();
    let mut restored = Sim::restore(t, &snap).expect("restore");
    assert_eq!(
        restored.state_hash(),
        h_before,
        "INV-3 final snapshot round-trip"
    );

    for (tick, h) in &trail {
        println!("INV2_TF2_TRAIL tick={tick} hash={h:016x}");
    }
    println!("INV2_TF2_FINAL hash={h_before:016x}");
}

// -----------------------------------------------------------------------------
// 9. TF-Sim-v15 Generated Volume Overdrive: thick blob trails, caps & swift volume

#[test]
fn tf15_thick_trail_blobs_and_overdrive_caps() {
    let t = tables();

    // 1. Standard `material_trail` (5-cell blobs every 2 ticks) vs Ultimate `brimstone_wake`
    //    (13-cell blobs every 2 ticks): both deposit thick blobs, with Ultimate >= 2x denser.
    let book = make_book(
        &t,
        [
            spell(
                &t,
                &[("material_trail", Some("Water")), ("spark_bolt", None)],
            ),
            spell(
                &t,
                &[("heavy_mortar", None), ("boulder_drop", Some("Brimstone"))],
            ),
            spell(
                &t,
                &[("heavy_mortar", None), ("petrify_wave", Some("Stone"))],
            ),
            bolt(&t),
            bolt(&t),
        ],
        [
            spell(&t, &[("brimstone_wake", Some("Oil")), ("spark_bolt", None)]),
            spell(
                &t,
                &[
                    ("cataclysm_charge", None),
                    ("transmute_orb", Some("Gunpowder")),
                ],
            ),
        ],
        UtilityId(1), // bridge_wood 56x7
    );

    // Measure standard material_trail[Water] after 10 ticks of clear horizontal flight.
    let lv1 = flat_level(&t, W, H, vec![(60, 200)]);
    let mut lab1 = Lab::new(&t, book.clone(), lv1, 901);
    lab1.cast(0, RIGHT, 100);
    lab1.ticks(10);
    let std_water = lab1.count("Water");
    assert!(
        std_water >= 15,
        "material_trail thick r=2 (5-cell) blobs every 2 ticks should deposit >= 15 Water cells in 10 ticks, got {std_water}"
    );

    // Measure Ultimate brimstone_wake[Oil] over the exact same 10 ticks of flight.
    let lv2 = flat_level(&t, W, H, vec![(60, 200)]);
    let mut lab2 = Lab::new(&t, book.clone(), lv2, 901);
    lab2.cast(5, RIGHT, 100);
    lab2.ticks(10);
    let ult_oil = lab2.count("Oil");
    assert!(
        ult_oil >= std_water * 2,
        "brimstone_wake thick r=3 (13-cell) blobs ({ult_oil}) must be >= 2x material_trail ({std_water})"
    );

    // 2. Overdrive caps: boulder_drop r24 * 150% = 36 (cap 36), petrify_wave r30 * 150% = 45 -> cap 42,
    //    transmute_orb r28 * 200% = 56 -> cap 40.
    let lv3 = flat_level(&t, W, H, vec![(60, 240)]);
    let mut lab3 = Lab::new(&t, book.clone(), lv3, 902);
    lab3.cast(1, 5_500, 80); // heavy_mortar + boulder_drop[Brimstone] (r=36) onto flat floor
    lab3.ticks(90);
    let brim = lab3.count("Brimstone");
    // Half-disc of r=36 above flat floor is ~2035 cells (vs old cap 32's ~1600).
    assert!(
        brim > 1_800,
        "boulder_drop r=24 * 150% -> cap 36 should stamp large Brimstone disc ({brim})"
    );

    let mut lv4 = flat_level(&t, W, H, vec![(60, 220)]);
    fill_rect(&t, &mut lv4, 180, 120, 340, 286, "Dirt");
    let mut lab4 = Lab::new(&t, book.clone(), lv4, 903);
    lab4.cast(2, 1_500, 100); // heavy_mortar + petrify_wave[Stone] -> cap 42
    lab4.ticks(60);
    let petrified = lab4.count("Stone");
    assert!(
        petrified > 2_000,
        "petrify_wave cap 42 should transmute > 2000 Dirt cells into Stone ({petrified})"
    );

    let mut lv5 = flat_level(&t, W, H, vec![(60, 220)]);
    fill_rect(&t, &mut lv5, 180, 120, 340, 286, "Stone");
    let mut lab5 = Lab::new(&t, book.clone(), lv5, 904);
    lab5.cast(6, 1_500, 100); // cataclysm_charge + transmute_orb[Gunpowder] -> cap 40
    lab5.ticks(60);
    let trans_gp = lab5.count("Gunpowder");
    assert!(
        trans_gp > 1_800,
        "transmute_orb cap 40 should transmute > 1800 Stone cells into Gunpowder ({trans_gp})"
    );

    // 3. Swift bridge_wood 56x7 (>= 350 Wood cells).
    let lv6 = flat_level(&t, W, H, vec![(100, 200)]);
    let mut lab6 = Lab::new(&t, book, lv6, 905);
    lab6.step(TickInput {
        aim: RIGHT,
        act: Some(Act::Swift { power: 100 }),
        ..TickInput::default()
    });
    let wood = lab6.count("Wood");
    assert!(
        wood >= 350,
        "swift bridge_wood 56x7 must stamp >= 350 Wood cells ({wood})"
    );
}
